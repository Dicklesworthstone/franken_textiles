//! Whole garments stay inside independently qualified machines. Each cell reuses the serial
//! production solver, including setup, handling and finite fixture lifecycles. Explicit shared labor
//! serializes attendance; separately qualified common pools constrain concurrent fixture occupancy.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use ftx_core::{Refusal, RefusalCode, receipt::Sha256};
use ftx_pattern::Pattern;
use ftx_pattern::materials::{Evidence, Source};
use serde::{Deserialize, Serialize};

use super::routing::calendars;
use super::{handling, workholding};
use crate::sewing::{
    MAX_STATIONS, SewOptions, SewPlan, SewingMachine, SewingQualification, access, bad,
    consumables, ordering, qualified_text, sha256_text,
};
use crate::sewing_selection::Recipe;

const MAX_CELLS: usize = 8;
const MAX_WORK: usize = 200_000;
const MAX_EXACT_MILLISECONDS: u64 = 9_007_199_254_740_991;

pub mod operator;
pub mod shared_workholding;

/// Independent physical cells with an explicitly qualified shared (v1) or per-cell (v2) configuration.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// `independent_whole_garment_cells/1` or `/2`; no garment transfers are represented.
    pub model: String,
    /// `minimize_makespan`, `minimize_feed_milliseconds`, or
    /// `minimize_thread_observed_order_cost`; shared labor uses complete coupled dispatches.
    pub objective: String,
    /// Optional complete-order allocation search, with separately bounded scheduling and purchasing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_order_search: Option<ThreadOrderSearch>,
    /// Exact summed scheduled-feed objective with an optional inclusive job completion limit.
    /// Exclusive with thread-order search; shared labor retains its coupled dispatch authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed_time_search: Option<FeedTimeSearch>,
    /// `ceil_cell_feed_milliseconds/1`, or `ceil_operation_feed_milliseconds/1` with shared labor
    /// or independently qualified cell calendars.
    pub time_basis: String,
    /// `independent_machines_fixtures_and_handling_labor/1`, or the separately qualified
    /// `independent_machines_and_fixtures_shared_operator/1`; explicit shared pools instead require
    /// `independent_machines_shared_operator_and_workholding_pools/1`.
    pub independence: String,
    /// Shared upper bound for count schedules, baseline/selected replay and allocation transitions.
    pub max_search_nodes: usize,
    /// Complete outer serial-reference configuration; v1 shares it and v2 locks each cell separately.
    pub machine_sha256: String,
    /// Actual outer serial-reference qualifications; v2 additionally locks each cell's own sources.
    pub qualifications: BTreeMap<String, Vec<workholding::QualificationRef>>,
    /// One to eight separately identified physical cells, including their independent inventories.
    pub cells: Vec<Cell>,
    /// Optional qualified setup/handling authority with explicitly unattended machine feed.
    /// Its explicit pool model admits several people with independent clocks and cell eligibility.
    /// Machines remain independent; fixture inventory is independent unless explicitly pool-bound.
    /// All attended phases share this person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_operator: Option<operator::Policy>,
    /// Optional common inventory supplying explicitly bound cell-local fixture lifecycles.
    /// This requires shared-operator dispatch and independently qualifies access/release semantics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_workholding: Option<shared_workholding::Policy>,
    /// Optional independently qualified shifts and breaks for fully staffed cells. Complete
    /// handling/setup/feed phases and final unloading must each fit one opening. The source must
    /// qualify inactive garment and fixture retention; this is exclusive with shared-operator mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability_calendars: Option<calendars::Policy>,
    /// Source qualifying these instances, configurations, declared availability windows and
    /// concurrent independence.
    pub source: Source,
    /// Qualification protocol; must distinguish machine, fixtures and handling labor.
    pub method: String,
    /// Exact source applicability conditions, without inferred live-factory state.
    #[serde(default)]
    pub conditions: BTreeMap<String, String>,
    /// Evidence class independent of the underlying sewing and timing qualifications.
    pub evidence: Evidence,
    /// Separate consent for an estimated cell independence/applicability declaration.
    #[serde(default)]
    pub allow_estimates: bool,
}

/// Cost-directed whole-garment allocation; no partial demand or per-cell price is a job score.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadOrderSearch {
    /// Reserved portion of `parallel.max_search_nodes`, charging the seed and count-prefix choices.
    pub max_search_nodes: usize,
    /// At most 64 distinct complete allocations are priced, including admitted complete seeds.
    pub max_order_evaluations: usize,
    /// Inclusive job-origin finish limit, including every used cell's final unloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_deadline_milliseconds: Option<u64>,
}

/// Minimize the sum of the qualified feed clocks: per cell for independent labor, or per operation
/// under an explicitly qualified shared operator.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedTimeSearch {
    /// Inclusive job-origin finish limit, including every used cell's final unloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_deadline_milliseconds: Option<u64>,
}

/// Exact feed-work allocation and its proof, separate from elapsed completion optimality.
#[derive(Clone, Debug, Serialize)]
pub struct FeedTimeReport {
    /// Complete independent counts, or shared-operator counts/interleavings of retained serial
    /// incumbents. The relaxed lower bound also covers other admitted serial operation orders.
    pub search_scope: &'static str,
    /// Inclusive supplied limit, possibly tightened by outer recipe selection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_deadline_milliseconds: Option<u64>,
    /// Sum of the qualified feed clocks for every selected positive cell count.
    pub selected_feed_milliseconds: u64,
    /// Minimum feed sum when each cell/count's valid completion lower bound supplies feasibility.
    /// An unfinished serial search may admit cheaper counts here than its retained incumbent does.
    pub lower_bound_feed_milliseconds: u64,
    /// The complete incumbent reaches that independently relaxed bound.
    pub lower_bound_attained: bool,
    /// Exact feed proof from an attained relaxed bound, never a makespan proof or a claim that
    /// exhausting retained serial orders covers every coupled production schedule.
    pub optimality_proven: bool,
    /// Retained serial orders miss a cell window/deadline although their lower bounds still fit.
    pub unresolved_cell_counts: usize,
    /// The ordinary all-copies-on-first-cell baseline violated a window or the explicit deadline.
    pub baseline_replaced: bool,
}

/// Complete thread-order optimization, separate from the selected allocation's makespan proof.
#[derive(Clone, Debug, Serialize)]
pub struct ThreadOrderReport {
    /// Exact canonical purchasing currency; no exchange-rate conversion is inferred.
    pub currency: String,
    /// Complete count allocations over independently qualified cells and their retained schedules.
    pub search_scope: &'static str,
    /// Inclusive limit supplied directly or tightened by outer recipe selection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_deadline_milliseconds: Option<u64>,
    /// Complete selected order; absent when all examined orders were unavailable.
    pub selected_order_cost: Option<f64>,
    /// Charged seed and count-prefix choices, inside the enclosing parallel work reservation.
    pub search_nodes: usize,
    /// Whether every count allocation in this bounded domain was considered.
    pub search_complete: bool,
    /// Distinct complete allocations sent to the ordinary thread consumer, including refused prices.
    pub order_evaluations: usize,
    /// Examined orders with missing evidence or unproved supplier allocation.
    pub unresolved_assignments: usize,
    /// Cell/count incumbents missing a window or deadline which their valid lower bound still admits.
    /// These counts remain possible under another serial order until the complete joint search
    /// resolves the objective; a completed joint order/dispatch search reports zero here.
    pub unresolved_cell_counts: usize,
    /// The all-copies-on-first-cell baseline missed availability or the cost-search deadline.
    pub baseline_replaced: bool,
    /// Count-prefix search stopped at its explicit cap.
    pub assignment_budget_exhausted: bool,
    /// Complete-order pricing stopped at its separate explicit cap.
    pub order_budget_exhausted: bool,
    /// All feasible counts were covered and every relevant complete order was available and proved.
    /// This is a cost proof, never a minimum makespan or empirical factory claim.
    pub optimality_proven: bool,
    /// Legacy shared-labor proof restricted to retained serial orders. Joint order/dispatch reports
    /// omit this field and use the ordinary complete-objective proof above.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retained_order_optimality_proven: Option<bool>,
}

/// One physical instance of a fully qualified configuration. No per-operation transfers occur.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    /// Stable physical identity, unique across this concurrent job.
    pub id: String,
    /// Explicit time at which this cell is available, from the common job origin, at most one day.
    pub available_at_milliseconds: u32,
    /// Optional inclusive end of this source-qualified availability window, from the common job
    /// origin. Every used-cell phase, including final unloading, must finish by this instant.
    /// Omission preserves an open-ended window; equality with the start leaves the cell idle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_until_milliseconds: Option<u64>,
    /// Its explicit initial setup and complete directed time table; objective must include handling.
    pub ordering: ordering::Policy,
    /// Independent observed loading, transitions and final unloading for this cell.
    pub handling: handling::Policy,
    /// Admitted local fixture capacities and lifecycles, never multiplied from the serial reference.
    /// Explicit shared-workholding bindings may supply these resources from a common finite pool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workholding: Option<workholding::Policy>,
    /// Version-2 independent cell configuration and source-qualified process recipes. Version 1
    /// retains the parent geometry/configuration; version 2 requires this field for every cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<Configuration>,
}

/// A source-qualified cell configuration. Pattern topology, assemblies and garment identity stay
/// fixed; explicit recipe overrides change the actual needle, yarn, stitch pitch and feed rate.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    /// Complete machine envelope for this cell, admitted by the ordinary sewing planner.
    pub machine: SewingMachine,
    /// Full typed machine lock; a reused configuration name cannot preserve changed applicability.
    pub machine_sha256: String,
    /// Source process qualifications for this cell's exact materials, machine and recipe choices.
    pub qualifications: Vec<SewingQualification>,
    /// Full qualification locks covering each actually admitted operation on this physical cell.
    pub qualification_refs: BTreeMap<String, Vec<workholding::QualificationRef>>,
    /// Explicit fixed overrides by original operation ID. Omitted operations inherit the current
    /// parent template/candidate recipe and must still pass this cell's own qualifications.
    #[serde(default)]
    pub recipes: BTreeMap<String, Recipe>,
    /// Independently qualified tool/fixture geometry for existing operations. Omission retains
    /// parent access; changing machine never silently drops an inherited clearance requirement.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub access: BTreeMap<String, access::Policy>,
}

impl Cell {
    /// Prepare one ordinary source job for this cell without a recursive production, ordering or
    /// purchasing request. Explicit recipe overrides stay fixed; every other recipe is inherited.
    /// The returned options still need ordinary [`SewPlan::build`] admission on the actual pattern.
    ///
    /// # Errors
    /// Configuration locks or referenced operation/recipe identities are invalid.
    pub fn configured_options(&self, parent: &SewOptions) -> Result<Option<SewOptions>, Refusal> {
        let Some(configuration) = &self.configuration else {
            return Ok(None);
        };
        if !sha256_text(&configuration.machine_sha256)
            || configuration.machine_sha256 != workholding::machine_sha256(&configuration.machine)?
        {
            return Err(bad(
                "parallel cell machine configuration content lock mismatch",
            ));
        }
        let ids: BTreeSet<_> = parent
            .passes
            .iter()
            .map(|pass| pass.operation_id())
            .collect();
        if configuration
            .recipes
            .keys()
            .chain(configuration.access.keys())
            .any(|id| !ids.contains(id.as_str()))
            || configuration
                .recipes
                .values()
                .any(|recipe| !qualified_text(&recipe.id) || recipe.id == "template")
        {
            return Err(bad(
                "parallel cell overrides need existing operation IDs and nonreserved recipe identities",
            ));
        }
        let mut options = SewOptions {
            machine: configuration.machine.clone(),
            passes: parent.passes.clone(),
            ordering: None,
            production: None,
            qualifications: configuration.qualifications.clone(),
            require_qualification: true,
            consumables: None,
            seam_tolerance_mm: parent.seam_tolerance_mm,
            seam_allowance_mm: parent.seam_allowance_mm,
        };
        for pass in &mut options.passes {
            if let Some(recipe) = configuration.recipes.get(pass.operation_id()) {
                recipe.apply(pass);
            }
            if let Some(access) = configuration.access.get(pass.operation_id()) {
                pass.access = Some(access.clone());
            }
        }
        Ok(Some(options))
    }
}

/// One admitted cell-specific source plan, retained once rather than per copy/count schedule.
#[derive(Clone, Debug, Serialize)]
pub struct CellPlan {
    /// Physical cell identity used by assignments and emitted stitch streams.
    pub cell: String,
    /// Full configuration digest qualified for this cell.
    pub machine_sha256: String,
    /// Actual admitted full source qualification locks, distinct from the outer serial reference.
    pub qualifications: BTreeMap<String, workholding::QualificationRef>,
    /// Fresh ordinary source geometry, materials, recipes and machine admission. Contains no
    /// production or consumables request; cell schedules reference its own seam indices.
    pub plan: Box<SewPlan>,
}

/// Complete serial schedule at one cell and the exact mapping to physical garment copies.
#[derive(Clone, Debug, Serialize)]
pub struct CellSchedule {
    /// Physical cell identity from the qualification.
    pub cell: String,
    /// Local schedule copy index -> global physical garment index. Every garment appears once.
    pub copies: Vec<usize>,
    /// Declared common-origin availability; unused cells perform no work and have no finish time.
    pub available_at_milliseconds: u32,
    /// Inclusive source-qualified finish limit, when supplied. An idle cell consumes no window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_until_milliseconds: Option<u64>,
    /// Exact inner search cap used, retained alongside the unchanged source policy for replay.
    pub schedule_node_limit: usize,
    /// Generated feed ceiled once per used cell, or once per operation with shared labor/calendars.
    pub scheduled_feed_milliseconds: u64,
    /// Numerical feed-ceiling padding; below 1 ms per cell or per operation under the chosen model.
    pub feed_padding_seconds: f64,
    /// Common-origin completion of a used cell including its actual final unloading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_milliseconds: Option<u64>,
    /// Complete operating intervals under independently qualified cell calendars. Idle cells omit
    /// this field; gaps retain setup and local fixture state without inventing production work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_timeline: Option<CellTimeline>,
    /// Complete ordinary schedule with cell-local IDs and independently qualified resource history.
    /// Version 2 seam indices resolve in this cell's retained `CellPlan`, not the outer plan.
    /// The `copies` map applies to every operation, dependency, hold, handling transition and stitch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<super::Report>,
}

/// One nonpreemptive operation, or the final unloading, on a fully staffed independent cell.
#[derive(Clone, Debug, Serialize)]
pub struct CellStep {
    /// Cell-local scoped operation identity; absent for final batch unloading.
    pub operation: Option<String>,
    /// Global physical garment copy; absent for final batch unloading.
    pub copy: Option<usize>,
    /// Start of the existing source-qualified handling transition.
    pub handling_start_milliseconds: u64,
    /// Handling completion and setup start.
    pub setup_start_milliseconds: u64,
    /// Setup completion and complete operation feed start.
    pub feed_start_milliseconds: u64,
    /// Complete feed finish, or final unloading completion.
    pub finish_milliseconds: u64,
}

/// Exact replay of one retained complete cell order through its independently qualified openings.
#[derive(Clone, Debug, Serialize)]
pub struct CellTimeline {
    /// Every actual operation followed by final unloading, with no partial phases.
    pub steps: Vec<CellStep>,
    /// Unoccupied time introduced by openings, excluding ordinary setup, handling and feed.
    pub calendar_delay_milliseconds: u64,
}

/// A complete feasible whole-garment allocation, with elapsed time separate from aggregate work.
#[derive(Clone, Debug, Serialize)]
pub struct Assignment {
    /// Cells in lexicographic physical-ID order, including explicitly idle cells.
    pub cells: Vec<CellSchedule>,
    /// Maximum used-cell finish under the stated planning convention, not a sum of durations.
    pub makespan_milliseconds: u64,
    /// Aggregate generated continuous feed across the assigned physical copies, without rounding.
    pub feed_seconds: f64,
    /// Sum of feed ceilings under the chosen model; distinct from the elapsed makespan.
    pub scheduled_feed_milliseconds: u64,
    /// Aggregate actual selected-cell setup work, including each used cell's initial setup.
    pub setup_milliseconds: u64,
    /// Aggregate actual selected-cell handling work, including each used cell's final unload.
    pub handling_milliseconds: u64,
}

/// Bounded timing evidence for one cell/count choice under its declared availability window.
#[derive(Clone, Debug, Serialize)]
pub struct CountAvailability {
    /// Whole garments assigned to this cell in the independently solved subproblem.
    pub copies: usize,
    /// Finish of the complete retained serial incumbent, including final unloading. Absent when
    /// that order cannot fit the cell's calendars; no partial schedule supplies a finish time.
    pub incumbent_finish_milliseconds: Option<u64>,
    /// Valid finish lower bound; an incomplete search may still find a shorter serial schedule.
    pub lower_bound_finish_milliseconds: u64,
    /// The complete incumbent finishes inside this cell's inclusive window.
    pub feasible: bool,
    /// Even the valid lower bound exceeds the window. False with `feasible: false` means unresolved.
    pub infeasibility_proven: bool,
}

/// All cell/count admission evidence. Count receipts never duplicate operation or stitch histories.
#[derive(Clone, Debug, Serialize)]
pub struct CellAvailability {
    /// Source-qualified physical identity, including cells left idle in the chosen assignment.
    pub cell: String,
    /// Inclusive end, absent for an open-ended cell in an otherwise window-constrained job.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_until_milliseconds: Option<u64>,
    /// One receipt for every positive count considered, in ascending count order.
    pub counts: Vec<CountAvailability>,
}

/// Availability constraints applied by the same complete assignment and lower-bound solvers.
#[derive(Clone, Debug, Serialize)]
pub struct AvailabilityReport {
    /// Every positive cell/count choice, including proven exclusions and unresolved searches.
    pub cells: Vec<CellAvailability>,
    /// The old all-garments-on-first-cell baseline failed a cell/operator window. The baseline then
    /// equals the complete selected feasible assignment; no infeasible schedule is published as a seed.
    pub baseline_replaced: bool,
}

/// Bounded assignment with exact replay and proof conditional on the declared integer time model.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// `/1` shared geometry; `/2` configured sources; `/3` windows; `/4` shared labor; `/5` shared pools;
    /// `/6` operator calendars; `/7` configured-cell thread-order allocation;
    /// `/8` independent configured-cell exact feed allocation; `/9` shared-operator feed allocation;
    /// `/10` independently staffed cell calendars, with complete per-operation feed slots.
    /// `/11` shared-operator purchasing; `/12` joint local operation orders and operator dispatches.
    pub schema: &'static str,
    /// Same explicit time convention as the qualified input.
    pub time_basis: &'static str,
    /// Complete outer reference configuration digest; cell/concurrency evidence stays in options.
    pub machine_sha256: String,
    /// Exact outer reference qualifications; v2 cell plans retain their distinct actual sources.
    pub qualifications: BTreeMap<String, workholding::QualificationRef>,
    /// Version-2 cell-specific source geometry/configuration, including finally idle cells.
    /// Version 1 omits this field and references the parent plan's single source station table.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cell_plans: Vec<CellPlan>,
    /// All copies on the first lexicographic cell when feasible. An availability-constrained job
    /// otherwise retains its selected complete feasible assignment as the explicit replacement.
    pub baseline: Assignment,
    /// Complete best feasible assignment, retaining every used cell's full schedule.
    pub selected: Assignment,
    /// Present when at least one cell has an explicit availability end or calendars are requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub availability: Option<AvailabilityReport>,
    /// Exact independent cell calendar source, including qualifications for finally idle cells.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub availability_calendars: Option<calendars::Policy>,
    /// Calendars search admitted operation orders inside each cell/count's original prefix cap.
    /// Complete calendar bounds remain separate from uninterrupted productive-work bounds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_order_scope: Option<&'static str>,
    /// Exact exclusive operator and concurrent autonomous-feed replay, when explicitly qualified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_operator: Option<operator::Report>,
    /// Complete common-pool holds and exact capacity replay on both retained assignments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_workholding: Option<shared_workholding::Report>,
    /// Complete selected-order search, whose cost proof does not replace the makespan proof below.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_order_search: Option<ThreadOrderReport>,
    /// Exact selected feed objective and its independently relaxed allocation proof.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed_time_search: Option<FeedTimeReport>,
    /// Allocation optimum over the valid lower bounds of every cell/count serial subproblem.
    pub lower_bound_makespan_milliseconds: u64,
    /// Actual nested examinations, including reconstruction, plus both allocation DP transitions.
    pub search_nodes: usize,
    /// All nested schedules and allocation subproblems completed their declared search.
    pub search_complete: bool,
    /// The complete incumbent meets the independently relaxed global completion lower bound.
    pub optimality_proven: bool,
    /// At least one nested serial search stopped at its assigned work limit without a proof.
    pub budget_exhausted: bool,
    /// Whole garments remain in one cell; this report never schedules or qualifies transfers.
    pub intercell_transfers: usize,
    /// Source qualification and software scheduling do not grant device execution permission.
    pub hardware_execution_authorized: bool,
}

struct Budget {
    per_trial: usize,
    allocation: usize,
    bound: usize,
}

fn budget(message: &str) -> Refusal {
    Refusal::new(RefusalCode::BudgetExceeded, message)
}

impl Policy {
    pub(crate) fn cost_directed(&self) -> bool {
        self.objective == "minimize_thread_observed_order_cost"
    }

    pub(crate) fn feed_directed(&self) -> bool {
        self.objective == "minimize_feed_milliseconds"
    }

    fn completion_deadline(&self) -> Option<u64> {
        self.thread_order_search
            .as_ref()
            .and_then(|search| search.completion_deadline_milliseconds)
            .or_else(|| {
                self.feed_time_search
                    .as_ref()
                    .and_then(|search| search.completion_deadline_milliseconds)
            })
    }

    fn budget(&self, copies: usize, serial_nodes: usize) -> Result<Budget, Refusal> {
        if !(1..=MAX_CELLS).contains(&self.cells.len())
            || !(1..=ordering::MAX_PRODUCTION_PASSES).contains(&copies)
            || !(1..=MAX_WORK).contains(&self.max_search_nodes)
        {
            return Err(budget(
                "parallel production supports 1..8 cells, 1..256 copies and at most 200000 total scheduling work units",
            ));
        }
        // Two makespan DPs; feed selection adds two additive DPs over the same complete count
        // domain. Shared labor instead adds its existing attended-work lower-bound DP.
        let allocation = self.cells.len()
            * (copies + 1)
            * (copies + 2)
            * (2 + usize::from(self.shared_operator.is_some())
                + 2 * usize::from(self.feed_time_search.is_some()))
            / 2;
        let operator_work = self
            .shared_operator
            .as_ref()
            .map_or(0, |policy| policy.max_search_nodes);
        if self.shared_operator.is_some() && !(1..=MAX_WORK).contains(&operator_work) {
            return Err(budget(
                "shared operator search needs 1..200000 reserved work units",
            ));
        }
        let order_work = self
            .thread_order_search
            .as_ref()
            .map_or(0, |search| search.max_search_nodes);
        if self.thread_order_search.as_ref().is_some_and(|search| {
            !(1..=MAX_WORK).contains(&search.max_search_nodes)
                || !(1..=64).contains(&search.max_order_evaluations)
                || search
                    .completion_deadline_milliseconds
                    .is_some_and(|end| end > MAX_EXACT_MILLISECONDS)
        }) {
            return Err(budget(
                "parallel thread-order search needs 1..200000 reserved count-prefix nodes, 1..64 complete prices and an exact millisecond deadline",
            ));
        }
        if self.feed_time_search.as_ref().is_some_and(|search| {
            search
                .completion_deadline_milliseconds
                .is_some_and(|end| end > MAX_EXACT_MILLISECONDS)
        }) {
            return Err(budget(
                "parallel feed search requires an exactly representable millisecond deadline",
            ));
        }
        let trials = self.cells.len() * copies;
        let replays = 1 + self.cells.len().min(copies);
        let remaining = self
            .max_search_nodes
            .checked_sub(allocation + operator_work + order_work)
            .ok_or_else(|| {
                budget("parallel work limit cannot cover the complete allocation dynamic programs and requested operator or thread-order search")
            })?;
        let per_trial = remaining / (trials + replays);
        if per_trial == 0 {
            return Err(budget(
                "parallel work limit must reserve at least one search node for every cell/copy-count schedule and baseline/selected replay",
            ));
        }
        let bound = serial_nodes
            .checked_add(self.max_search_nodes)
            .ok_or_else(|| budget("parallel scheduling work reservation overflows"))?;
        if bound > MAX_WORK {
            return Err(budget(
                "serial reference, all parallel cell schedules and allocation work together exceed 200000; reduce the declared node limits",
            ));
        }
        Ok(Budget {
            per_trial,
            allocation,
            bound,
        })
    }

    /// Complete configured work reservation, including the outer serial reference and all nested
    /// count/cell solves. Consumers must multiply this once across their own declared alternatives.
    ///
    /// # Errors
    /// Bounds, checked allocation arithmetic or total work exceed the supported policy.
    pub fn work_bound(&self, copies: usize, serial_nodes: usize) -> Result<usize, Refusal> {
        Ok(self.budget(copies, serial_nodes)?.bound)
    }

    fn validate(
        &self,
        plan: &SewPlan,
    ) -> Result<BTreeMap<String, workholding::QualificationRef>, Refusal> {
        let configured = self.model == "independent_whole_garment_cells/2";
        let shared_operator = self.shared_operator.is_some();
        if (!configured && self.model != "independent_whole_garment_cells/1")
            || self.shared_workholding.is_some() && !shared_operator
            || self.availability_calendars.is_some() && shared_operator
            || !(self.objective == "minimize_makespan"
                && self.thread_order_search.is_none()
                && self.feed_time_search.is_none()
                || self.cost_directed()
                    && configured
                    && self.thread_order_search.is_some()
                    && self.feed_time_search.is_none()
                || self.feed_directed()
                    && configured
                    && self.feed_time_search.is_some()
                    && self.thread_order_search.is_none())
            || self.time_basis
                != if shared_operator || self.availability_calendars.is_some() {
                    "ceil_operation_feed_milliseconds/1"
                } else {
                    "ceil_cell_feed_milliseconds/1"
                }
            || self.independence
                != if self.shared_workholding.is_some() {
                    "independent_machines_shared_operator_and_workholding_pools/1"
                } else if shared_operator {
                    "independent_machines_and_fixtures_shared_operator/1"
                } else {
                    "independent_machines_fixtures_and_handling_labor/1"
                }
            || !sha256_text(&self.machine_sha256)
            || self.machine_sha256 != workholding::machine_sha256(&plan.options.machine)?
            || !qualified_text(&self.source.reference)
            || !qualified_text(&self.source.accessed_on)
            || !qualified_text(&self.source.note)
            || !qualified_text(&self.method)
            || self.conditions.len() > 64
            || self
                .conditions
                .iter()
                .any(|(key, value)| !qualified_text(key) || !qualified_text(value))
        {
            return Err(bad(
                "invalid parallel model, explicit timing/independence declaration, source or full machine lock",
            ));
        }
        if self.evidence == Evidence::Estimate && !self.allow_estimates {
            return Err(bad(
                "estimated parallel-cell independence needs its own explicit consent",
            ));
        }
        if self.cost_directed()
            && plan
                .options
                .consumables
                .as_ref()
                .and_then(|request| request.purchasing.as_ref())
                .is_none()
        {
            return Err(bad(
                "cost-directed configured cells require complete thread purchasing in one explicit market",
            ));
        }
        if self.qualifications.values().map(Vec::len).sum::<usize>() > 256 {
            return Err(budget(
                "parallel cells support at most 256 qualification references",
            ));
        }
        let mut cells = BTreeSet::new();
        for cell in &self.cells {
            if !qualified_text(&cell.id)
                || !cells.insert(&cell.id)
                || cell.available_at_milliseconds > 86_400_000
                || cell.available_until_milliseconds.is_some_and(|end| {
                    end < u64::from(cell.available_at_milliseconds) || end > MAX_EXACT_MILLISECONDS
                })
                || cell.ordering.objective != ordering::Objective::MinimizeProductionTime
                || cell.configuration.is_some() != configured
            {
                return Err(bad(
                    "parallel cells need unique physical IDs, a start within one day, an optional exact inclusive finish limit no earlier than the start, and complete production-time ordering",
                ));
            }
            // Validate the caller's complete policy before assigning a smaller shared-work cap.
            // Budget partitioning must not conceal malformed original limits or timing evidence.
            cell.ordering.validate_production(
                plan.seams.len(),
                cell.configuration
                    .as_ref()
                    .map_or(&plan.options.machine.id, |configuration| {
                        &configuration.machine.id
                    }),
            )?;
        }
        if let Some(calendars) = &self.availability_calendars {
            calendars.validate_resources(
                &self
                    .cells
                    .iter()
                    .map(|cell| {
                        (
                            cell.id.as_str(),
                            (
                                u64::from(cell.available_at_milliseconds),
                                cell.available_until_milliseconds,
                            ),
                        )
                    })
                    .collect(),
            )?;
        }
        qualification_refs(plan, &self.qualifications)
    }
}

pub(super) fn qualification_refs(
    plan: &SewPlan,
    references: &BTreeMap<String, Vec<workholding::QualificationRef>>,
) -> Result<BTreeMap<String, workholding::QualificationRef>, Refusal> {
    if references.values().map(Vec::len).sum::<usize>() > 256 {
        return Err(budget(
            "parallel cells support at most 256 qualification references per configuration",
        ));
    }
    let operations: BTreeSet<_> = plan
        .seams
        .iter()
        .map(|seam| seam.pass.operation_id())
        .collect();
    if references
        .keys()
        .any(|id| !operations.contains(id.as_str()))
    {
        return Err(bad(
            "parallel applicability names an unknown original operation",
        ));
    }
    let declared: BTreeMap<_, _> = plan
        .options
        .qualifications
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();
    let mut admitted = BTreeMap::new();
    for seam in &plan.seams {
        let operation = seam.pass.operation_id();
        let refs = references.get(operation).ok_or_else(|| {
            Refusal::new(
                RefusalCode::NotConverged,
                format!("{operation}: missing parallel-cell qualification evidence"),
            )
        })?;
        let mut seen = BTreeSet::new();
        for reference in refs {
            let qualification = declared
                .get(reference.id.as_str())
                .ok_or_else(|| bad("parallel policy references an absent sewing qualification"))?;
            if !sha256_text(&reference.sha256)
                || !seen.insert(reference.id.as_str())
                || reference.sha256 != workholding::qualification_sha256(qualification)?
            {
                return Err(bad(
                    "parallel sewing qualification content lock mismatch or duplicate reference",
                ));
            }
        }
        let actual = seam.qualification_id.as_ref().and_then(|id| refs.iter().find(|r| &r.id == id))
                .ok_or_else(|| Refusal::new(RefusalCode::NotConverged, format!("{operation}: actual admitted qualification is not qualified for all parallel cells")))?;
        admitted.insert(operation.to_string(), actual.clone());
    }
    Ok(admitted)
}

// Fixed-size receipts keep source operation and fixture histories out of the count cache.
#[derive(Clone, Debug, PartialEq)]
struct Trial {
    node_limit: usize,
    feed_seconds: f64,
    setup_milliseconds: u64,
    handling_milliseconds: u64,
    feed_milliseconds: u64,
    padding_seconds: f64,
    finish: Option<u64>,
    lower: u64,
    attended_lower: u64,
    search_nodes: usize,
    search_complete: bool,
    budget_exhausted: bool,
    calendar_infeasibility_proven: bool,
    schedule_sha256: [u8; 32],
    // Compact integer phase durations and operation indices, never duplicated station/history data.
    phases: Vec<operator::Phase>,
}

struct ScheduleDigest(Sha256);

impl Write for ScheduleDigest {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn schedule_sha256(schedule: &super::Report) -> Result<[u8; 32], Refusal> {
    let mut digest = ScheduleDigest(Sha256::new());
    serde_json::to_writer(&mut digest, schedule)
        .map_err(|error| bad(format!("parallel schedule digest: {error}")))?;
    Ok(digest.0.finalize())
}

fn sum_time(a: u64, b: u64) -> Result<u64, Refusal> {
    a.checked_add(b)
        .filter(|&value| value <= MAX_EXACT_MILLISECONDS)
        .ok_or_else(|| {
            budget("parallel time exceeds exactly representable JSON millisecond bounds")
        })
}

fn calendar_intervals(
    cell: &Cell,
    phases: &[operator::Phase],
    calendars: &calendars::Policy,
) -> Result<Option<Vec<[u64; 4]>>, Refusal> {
    let mut ready = u64::from(cell.available_at_milliseconds);
    let mut intervals = Vec::with_capacity(phases.len());
    for phase in phases {
        let duration = phase.duration()?;
        let Some(start) = calendars.earliest_start(&cell.id, ready, duration)? else {
            return Ok(None);
        };
        if duration > MAX_EXACT_MILLISECONDS - start
            || cell
                .available_until_milliseconds
                .is_some_and(|end| start > end || duration > end - start)
        {
            return Ok(None);
        }
        let setup = sum_time(start, phase.handling)?;
        let feed = sum_time(setup, phase.setup)?;
        ready = sum_time(feed, phase.feed)?;
        intervals.push([start, setup, feed, ready]);
    }
    Ok(Some(intervals))
}

fn trial(
    plan: &SewPlan,
    cell: &Cell,
    copies: usize,
    node_limit: usize,
    pattern: &Pattern,
    parallel: &Policy,
) -> Result<(Trial, super::Report), Refusal> {
    let mut ordering = cell.ordering.clone();
    ordering.max_search_nodes = node_limit;
    let policy = super::Policy {
        production_copies: Some(copies),
        ordering,
        workholding: cell.workholding.clone(),
        handling: Some(cell.handling.clone()),
        parallel: None,
        routing: None,
    };
    let schedule = super::evaluate_in_calendar(
        plan,
        &policy,
        pattern,
        parallel
            .availability_calendars
            .as_ref()
            .map(|calendar| (cell, calendar)),
    )?;
    let feed = schedule.feed_seconds * 1000.0;
    let per_operation =
        parallel.shared_operator.is_some() || parallel.availability_calendars.is_some();
    let rounded = if per_operation {
        schedule
            .operations
            .iter()
            .try_fold(0_u64, |sum, operation| {
                sum_time(sum, operator::feed_milliseconds(operation.feed_seconds)?)
            })? as f64
    } else {
        feed.ceil()
    };
    if !rounded.is_finite() || !(0.0..=MAX_EXACT_MILLISECONDS as f64).contains(&rounded) {
        return Err(budget(
            "parallel feed duration exceeds exactly representable millisecond bounds",
        ));
    }
    let feed_milliseconds = rounded as u64;
    let setup = schedule
        .ordering
        .timing
        .as_ref()
        .expect("qualified timed schedule");
    let handling = schedule
        .ordering
        .handling_timing
        .as_ref()
        .expect("qualified handling schedule");
    let start = sum_time(u64::from(cell.available_at_milliseconds), feed_milliseconds)?;
    let finish = sum_time(
        start,
        sum_time(
            setup.selected_setup_milliseconds,
            handling.selected_handling_milliseconds,
        )?,
    )?;
    let calendar_timing = schedule.ordering.calendar_timing.as_ref();
    let lower = calendar_timing.map_or_else(
        || sum_time(start, handling.lower_bound_setup_and_handling_milliseconds),
        |calendar| Ok(calendar.lower_bound_finish_milliseconds),
    )?;
    let phases = if per_operation {
        operator::phases(
            plan,
            cell,
            &schedule,
            feed_milliseconds,
            parallel.shared_workholding.as_ref(),
        )?
    } else {
        Vec::new()
    };
    let finish = if let Some(calendars) = &parallel.availability_calendars {
        calendar_intervals(cell, &phases, calendars)?
            .map(|intervals| intervals.last().expect("complete final unloading")[3])
    } else {
        Some(finish)
    };
    if calendar_timing.is_some_and(|calendar| calendar.selected_finish_milliseconds != finish) {
        return Err(bad(
            "calendar order search did not replay its complete phase timing",
        ));
    }
    let receipt = Trial {
        node_limit,
        feed_seconds: schedule.feed_seconds,
        setup_milliseconds: setup.selected_setup_milliseconds,
        handling_milliseconds: handling.selected_handling_milliseconds,
        feed_milliseconds,
        padding_seconds: (rounded - feed) / 1000.0,
        finish,
        lower,
        attended_lower: handling.lower_bound_setup_and_handling_milliseconds,
        search_nodes: schedule.ordering.search_nodes,
        search_complete: calendar_timing.map_or(schedule.ordering.search_complete, |calendar| {
            calendar.search_complete
        }),
        budget_exhausted: schedule.ordering.budget_exhausted,
        calendar_infeasibility_proven: calendar_timing
            .is_some_and(|calendar| calendar.infeasibility_proven),
        schedule_sha256: schedule_sha256(&schedule)?,
        phases: if parallel.shared_operator.is_some() {
            phases
        } else {
            Vec::new()
        },
    };
    Ok((receipt, schedule))
}

// Dynamic programming over complete count assignments. A cell's zero-count cost is exactly zero:
// no unused cell's availability, first setup/load or final unload enters the objective.
fn allocate(
    trials: &[Vec<Trial>],
    cells: &[&Cell],
    copies: usize,
    lower: bool,
    feed: Option<&FeedTimeSearch>,
) -> (Option<(u64, Vec<usize>)>, usize) {
    // For each prefix and garment count, a lower additive feed wins under every suffix.
    // At equal feed, an earlier makespan can never make the final maximum later. Makespan-only
    // allocation uses a zero feed component and keeps its original iteration tie order.
    let mut costs = vec![None; copies + 1];
    costs[0] = Some((0_u64, 0_u64));
    let mut parents = vec![vec![0; copies + 1]; trials.len()];
    let mut work = 0;
    for (cell, row) in trials.iter().enumerate() {
        let mut next = vec![None; copies + 1];
        for total in 0..=copies {
            for count in 0..=total {
                work += 1;
                let Some((previous_feed, previous_finish)) = costs[total - count] else {
                    continue;
                };
                let finish = if count == 0 {
                    Some(0)
                } else if row[count - 1].calendar_infeasibility_proven {
                    None
                } else if lower {
                    Some(row[count - 1].lower)
                } else {
                    row[count - 1].finish
                };
                let Some(finish) = finish else {
                    continue;
                };
                if count > 0
                    && (cells[cell]
                        .available_until_milliseconds
                        .is_some_and(|end| finish > end)
                        || feed
                            .and_then(|search| search.completion_deadline_milliseconds)
                            .is_some_and(|end| finish > end))
                {
                    continue;
                }
                let cell_feed = if feed.is_some() && count > 0 {
                    row[count - 1].feed_milliseconds
                } else {
                    0
                };
                if cell_feed > MAX_EXACT_MILLISECONDS - previous_feed {
                    continue;
                }
                let candidate = (previous_feed + cell_feed, previous_finish.max(finish));
                if next[total].is_none_or(|old| candidate < old) {
                    next[total] = Some(candidate);
                    parents[cell][total] = count;
                }
            }
        }
        costs = next;
    }
    let Some((total_feed, finish)) = costs[copies] else {
        return (None, work);
    };
    let mut allocation = vec![0; trials.len()];
    let mut total = copies;
    for cell in (0..trials.len()).rev() {
        allocation[cell] = parents[cell][total];
        total -= allocation[cell];
    }
    let objective = if feed.is_some() { total_feed } else { finish };
    (Some((objective, allocation)), work)
}

fn unresolved_cell_counts(cells: &[&Cell], trials: &[Vec<Trial>], deadline: Option<u64>) -> usize {
    cells
        .iter()
        .zip(trials)
        .map(|(cell, row)| {
            let limit = cell
                .available_until_milliseconds
                .unwrap_or(MAX_EXACT_MILLISECONDS)
                .min(deadline.unwrap_or(MAX_EXACT_MILLISECONDS));
            row.iter()
                .filter(|trial| {
                    !trial.calendar_infeasibility_proven
                        && trial.finish.is_none_or(|finish| finish > limit)
                        && trial.lower <= limit
                })
                .count()
        })
        .sum()
}

struct CostSearch<'a> {
    plan: &'a SewPlan,
    cell_plans: &'a [CellPlan],
    cells: &'a [&'a Cell],
    trials: &'a [Vec<Trial>],
    policy: &'a ThreadOrderSearch,
    request: &'a consumables::Request,
    currency: String,
    prices: BTreeMap<Vec<usize>, Option<f64>>,
    counts: Vec<usize>,
    finish: u64,
    best_cost: Option<f64>,
    nodes: usize,
    unresolved: usize,
    assignment_exhausted: bool,
    order_exhausted: bool,
}

impl<'a> CostSearch<'a> {
    fn new(
        plan: &'a SewPlan,
        cell_plans: &'a [CellPlan],
        cells: &'a [&'a Cell],
        trials: &'a [Vec<Trial>],
        policy: &'a ThreadOrderSearch,
        seed: (u64, &[usize]),
    ) -> Self {
        let request = plan
            .options
            .consumables
            .as_ref()
            .expect("admitted cost request");
        let currency = request
            .purchasing
            .as_ref()
            .expect("admitted purchasing")
            .market
            .currency
            .clone();
        Self {
            plan,
            cell_plans,
            cells,
            trials,
            policy,
            request,
            currency,
            prices: BTreeMap::new(),
            counts: seed.1.to_vec(),
            finish: seed.0,
            best_cost: None,
            nodes: 0,
            unresolved: 0,
            assignment_exhausted: false,
            order_exhausted: false,
        }
    }

    fn tick(&mut self) -> bool {
        if self.nodes == self.policy.max_search_nodes {
            self.assignment_exhausted = true;
            false
        } else {
            self.nodes += 1;
            true
        }
    }

    fn price(&mut self, counts: &[usize]) -> Option<f64> {
        if let Some(price) = self.prices.get(counts) {
            return *price;
        }
        if self.prices.len() == self.policy.max_order_evaluations {
            self.order_exhausted = true;
            return None;
        }
        // Use the same complete physical-copy IDs as final assignment replay. Pricing receives
        // every actual cell/operation once per garment, never a partial count or independent quote.
        let mut assignments = Vec::new();
        let mut first_copy = 0;
        for (source, &count) in self.cell_plans.iter().zip(counts) {
            for copy in first_copy..first_copy + count {
                for seam in &source.plan.seams {
                    assignments.push(consumables::RoutedAssignment {
                        cell: &source.cell,
                        operation_id: seam.pass.operation_id(),
                        copy,
                    });
                }
            }
            first_copy += count;
        }
        let priced = consumables::evaluate_routed(
            self.plan,
            self.request,
            Some((self.cell_plans, &assignments)),
        )
        .and_then(|report| consumables::complete_order_cost(&report, &self.currency));
        let score = match priced {
            Ok((value, proof)) => {
                if proof == Some(false) {
                    self.unresolved += 1;
                }
                Some(value)
            }
            Err(_) => {
                self.unresolved += 1;
                None
            }
        };
        self.prices.insert(counts.to_vec(), score);
        score
    }

    fn consider(&mut self, counts: &[usize], finish: u64) {
        if let Some(score) = self.price(counts)
            && self.best_cost.is_none_or(|old| score < old)
        {
            self.best_cost = Some(score);
            self.counts = counts.to_vec();
            self.finish = finish;
        }
    }

    fn visit(&mut self, counts: &mut [usize], cell: usize, remaining: usize, finish: u64) {
        if self.assignment_exhausted || self.order_exhausted {
            return;
        }
        if cell == counts.len() {
            if remaining == 0 {
                self.consider(counts, finish);
            }
            return;
        }
        let first = if cell + 1 == counts.len() {
            remaining
        } else {
            0
        };
        for count in first..=remaining {
            if !self.tick() {
                return;
            }
            let next = if count == 0 {
                Some(0)
            } else {
                self.trials[cell][count - 1].finish
            };
            let Some(next) = next else {
                continue;
            };
            if count > 0
                && (self.cells[cell]
                    .available_until_milliseconds
                    .is_some_and(|end| next > end)
                    || self
                        .policy
                        .completion_deadline_milliseconds
                        .is_some_and(|end| next > end))
            {
                continue;
            }
            counts[cell] = count;
            self.visit(counts, cell + 1, remaining - count, finish.max(next));
            if self.assignment_exhausted || self.order_exhausted {
                return;
            }
        }
        counts[cell] = 0;
    }
}

struct CostOutcome {
    counts: Vec<usize>,
    finish: u64,
    report: ThreadOrderReport,
}

fn cheapest_assignment(
    plan: &SewPlan,
    policy: &ThreadOrderSearch,
    cells: &[&Cell],
    cell_plans: &[CellPlan],
    trials: &[Vec<Trial>],
    seed: (u64, &[usize]),
    lower: u64,
) -> Result<CostOutcome, Refusal> {
    let calendar_constrained = plan
        .options
        .production
        .as_ref()
        .and_then(|production| production.parallel.as_ref())
        .is_some_and(|parallel| parallel.availability_calendars.is_some());
    if policy
        .completion_deadline_milliseconds
        .is_some_and(|end| seed.0 > end)
    {
        return Err(
            if policy
                .completion_deadline_milliseconds
                .is_some_and(|end| lower > end)
            {
                bad("parallel completion lower bound exceeds the thread-order search deadline")
            } else {
                Refusal::new(RefusalCode::NotConverged,
                if calendar_constrained {
                    "no retained complete cell allocation meets the calendar-constrained thread-order deadline; unfinished calendar-specific operation orders remain unresolved"
                } else {
                    "no retained complete cell allocation meets the thread-order search deadline; unfinished serial orders remain unresolved"
                })
                .repair("increase the bounded serial/parallel schedule allowance or supply a longer completion deadline")
            },
        );
    }
    let unresolved_cell_counts =
        unresolved_cell_counts(cells, trials, policy.completion_deadline_milliseconds);
    let copies = seed.1.iter().sum();
    let mut search = CostSearch::new(plan, cell_plans, cells, trials, policy, seed);
    search.tick();
    search.consider(seed.1, seed.0);
    search.visit(&mut vec![0; cells.len()], 0, copies, 0);
    let complete = !search.assignment_exhausted && !search.order_exhausted;
    let optimality_proven = complete
        && search.best_cost.is_some()
        && search.unresolved == 0
        && unresolved_cell_counts == 0;
    Ok(CostOutcome {
        counts: search.counts,
        finish: search.finish,
        report: ThreadOrderReport {
            currency: search.currency,
            search_scope: "complete_cell_count_assignments/1",
            completion_deadline_milliseconds: policy.completion_deadline_milliseconds,
            selected_order_cost: search.best_cost,
            search_nodes: search.nodes,
            search_complete: complete,
            order_evaluations: search.prices.len(),
            unresolved_assignments: search.unresolved,
            unresolved_cell_counts,
            baseline_replaced: false,
            assignment_budget_exhausted: search.assignment_exhausted,
            order_budget_exhausted: search.order_exhausted,
            optimality_proven,
            retained_order_optimality_proven: None,
        },
    })
}

fn assignment(
    plan: &SewPlan,
    cell_plans: &[CellPlan],
    cells: &[&Cell],
    trials: &[Vec<Trial>],
    counts: &[usize],
    search_nodes: &mut usize,
    pattern: &Pattern,
) -> Result<Assignment, Refusal> {
    let parallel = plan
        .options
        .production
        .as_ref()
        .expect("production caller")
        .parallel
        .as_ref()
        .expect("parallel caller");
    let mut out = Assignment {
        cells: Vec::with_capacity(cells.len()),
        makespan_milliseconds: 0,
        feed_seconds: 0.0,
        scheduled_feed_milliseconds: 0,
        setup_milliseconds: 0,
        handling_milliseconds: 0,
    };
    let mut first_copy = 0;
    for ((cell, row), &count) in cells.iter().zip(trials).zip(counts) {
        let active = count.checked_sub(1).map(|index| &row[index]);
        let copies: Vec<_> = (first_copy..first_copy + count).collect();
        first_copy += count;
        let mut calendar_timeline = None;
        let schedule = if let Some(expected) = active {
            let source = cell_plans
                .iter()
                .find(|source| source.cell == cell.id)
                .map_or(plan, |source| source.plan.as_ref());
            let (replayed, schedule) =
                trial(source, cell, count, expected.node_limit, pattern, parallel)?;
            if &replayed != expected {
                return Err(Refusal::new(
                    RefusalCode::NotConverged,
                    "parallel baseline/selected schedule did not exactly replay its cached receipt",
                ));
            }
            *search_nodes += replayed.search_nodes;
            let finish = replayed.finish.ok_or_else(|| {
                bad("parallel assignment contains an unavailable cell calendar order")
            })?;
            if let Some(calendars) = &parallel.availability_calendars {
                let phases =
                    operator::phases(source, cell, &schedule, replayed.feed_milliseconds, None)?;
                let intervals = calendar_intervals(cell, &phases, calendars)?
                    .ok_or_else(|| bad("parallel cell calendar intervals did not replay"))?;
                let mut ready = u64::from(cell.available_at_milliseconds);
                let mut delay = 0;
                let mut steps = Vec::with_capacity(phases.len());
                for (phase, [start, setup, feed, end]) in phases.iter().zip(intervals) {
                    let operation = phase.operation.map(|index| &schedule.operations[index]);
                    delay = sum_time(delay, start - ready)?;
                    steps.push(CellStep {
                        operation: operation.map(|operation| operation.id.clone()),
                        copy: operation.map(|operation| copies[operation.copy]),
                        handling_start_milliseconds: start,
                        setup_start_milliseconds: setup,
                        feed_start_milliseconds: feed,
                        finish_milliseconds: end,
                    });
                    ready = end;
                }
                if ready != finish {
                    return Err(bad("parallel cell calendar finish did not replay"));
                }
                calendar_timeline = Some(CellTimeline {
                    steps,
                    calendar_delay_milliseconds: delay,
                });
            }
            out.makespan_milliseconds = out.makespan_milliseconds.max(finish);
            out.feed_seconds += replayed.feed_seconds;
            out.scheduled_feed_milliseconds =
                sum_time(out.scheduled_feed_milliseconds, replayed.feed_milliseconds)?;
            out.setup_milliseconds = sum_time(out.setup_milliseconds, replayed.setup_milliseconds)?;
            out.handling_milliseconds =
                sum_time(out.handling_milliseconds, replayed.handling_milliseconds)?;
            Some(schedule)
        } else {
            None
        };
        out.cells.push(CellSchedule {
            cell: cell.id.clone(),
            copies,
            available_at_milliseconds: cell.available_at_milliseconds,
            available_until_milliseconds: cell.available_until_milliseconds,
            schedule_node_limit: active.map_or(0, |trial| trial.node_limit),
            scheduled_feed_milliseconds: active.map_or(0, |trial| trial.feed_milliseconds),
            feed_padding_seconds: active.map_or(0.0, |trial| trial.padding_seconds),
            finish_milliseconds: active.and_then(|trial| trial.finish),
            calendar_timeline,
            schedule,
        });
    }
    Ok(out)
}

pub(super) fn evaluate(
    plan: &SewPlan,
    policy: &Policy,
    copies: usize,
    pattern: &Pattern,
) -> Result<Report, Refusal> {
    let serial_nodes = plan
        .options
        .production
        .as_ref()
        .expect("production caller")
        .ordering
        .max_search_nodes;
    let reservation = policy.budget(copies, serial_nodes)?;
    let qualifications = policy.validate(plan)?;
    // The outer production report is not attached to plan yet: its source interval count must be
    // expanded explicitly. Reuse the ordinary stitch-program bound before any count/cell search.
    if plan
        .stitch_intervals
        .checked_mul(copies)
        .is_none_or(|intervals| intervals > MAX_STATIONS)
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "parallel production exceeds the ordinary expanded stitch-program interval budget",
        ));
    }
    let mut cells: Vec<_> = policy.cells.iter().collect();
    cells.sort_by_key(|cell| &cell.id);
    if let Some(operator) = &policy.shared_operator {
        operator.validate(plan, &cells, copies)?;
    }
    if let Some(workholding) = &policy.shared_workholding {
        workholding.validate(plan, &cells)?;
    }
    let mut cell_plans = Vec::new();
    let mut station_count: usize = plan.seams.iter().map(|seam| seam.stations.fa.len()).sum();
    for cell in &cells {
        if let Some(options) = cell.configured_options(&plan.options)? {
            let source = SewPlan::build(pattern, &options)?;
            // Every count, including all copies on this cell, participates in the bounded search.
            // Checking its actual geometry also bounds the interval count of every mixed allocation.
            if source
                .stitch_intervals
                .checked_mul(copies)
                .is_none_or(|intervals| intervals > MAX_STATIONS)
            {
                return Err(budget(
                    "configured parallel cell exceeds the ordinary expanded stitch-program interval budget",
                ));
            }
            station_count = station_count
                .checked_add(
                    source
                        .seams
                        .iter()
                        .map(|seam| seam.stations.fa.len())
                        .sum::<usize>(),
                )
                .ok_or_else(|| budget("parallel source station count overflows"))?;
            if station_count > MAX_STATIONS {
                return Err(budget(
                    "serial reference and configured cell source plans together exceed 250000 station slots",
                ));
            }
            let configuration = cell.configuration.as_ref().expect("configured cell");
            cell_plans.push(CellPlan {
                cell: cell.id.clone(),
                machine_sha256: configuration.machine_sha256.clone(),
                qualifications: qualification_refs(&source, &configuration.qualification_refs)?,
                plan: Box::new(source),
            });
        }
    }
    let mut trials = Vec::with_capacity(cells.len());
    let mut local_orders = Vec::with_capacity(cells.len());
    let mut search_nodes = 0;
    let mut search_complete = true;
    let mut budget_exhausted = false;
    let operators = policy
        .shared_operator
        .as_ref()
        .map(|policy| policy.operators(&cells));
    for cell in &cells {
        let source = cell_plans
            .iter()
            .find(|source| source.cell == cell.id)
            .map_or(plan, |source| source.plan.as_ref());
        let node_limit = cell.ordering.max_search_nodes.min(reservation.per_trial);
        let mut row = Vec::with_capacity(copies);
        for count in 1..=copies {
            let (receipt, schedule) = trial(source, cell, count, node_limit, pattern, policy)?;
            if count == copies
                && let Some(operators) = &operators
            {
                local_orders.push(operator::LocalOrder::compile(
                    source,
                    cell,
                    &schedule,
                    policy.shared_workholding.as_ref(),
                    operators,
                )?);
            }
            search_nodes += receipt.search_nodes;
            search_complete &= receipt.search_complete;
            budget_exhausted |= receipt.budget_exhausted;
            row.push(receipt);
        }
        trials.push(row);
    }
    let (incumbent, incumbent_work) = allocate(&trials, &cells, copies, false, None);
    let (bound, bound_work) = allocate(&trials, &cells, copies, true, None);
    search_nodes += incumbent_work + bound_work;
    let (mut cost, mut counts) = match incumbent {
        Some(incumbent) => incumbent,
        None if policy.shared_operator.is_some() && bound.is_some() => {
            // An unfinished local serial solve cannot exclude a different joint order. Its valid
            // bound admits continued operator search, but this vector is only a seed, not a receipt.
            let mut counts = vec![0; cells.len()];
            counts[0] = copies;
            (bound.as_ref().expect("available lower bound").0, counts)
        }
        None => {
            return Err(if bound.is_some() {
                Refusal::new(
                RefusalCode::NotConverged,
                if policy.availability_calendars.is_some() {
                    "no complete operation order was found inside the qualified cell calendars; unfinished calendar searches still permit a feasible assignment, so production infeasibility is not proved"
                } else {
                    "no complete parallel assignment was found inside the qualified cell availability windows; unfinished serial searches still permit a feasible assignment, so infeasibility is not proved"
                },
            )
            .repair("increase the bounded serial and shared parallel search allowances")
            .repair("supply independently qualified longer availability windows or additional cells")
            } else {
                bad("qualified cell availability windows cannot accommodate all garment copies: even the complete allocation over valid serial finish lower bounds is infeasible")
                .repair("supply independently qualified longer availability windows or additional cells, or reduce the production quantity")
            });
        }
    };
    let mut lower_bound_makespan_milliseconds =
        bound.expect("a feasible incumbent has a valid bound").0;
    let operator = policy
        .shared_operator
        .as_ref()
        .map(|_| {
            operator::evaluate(
                plan,
                &cell_plans,
                policy,
                &cells,
                &trials,
                &local_orders,
                copies,
                &counts,
                lower_bound_makespan_milliseconds,
            )
        })
        .transpose()?;
    if let Some(operator) = &operator {
        search_nodes += operator.nodes + operator.bound_work;
        search_complete &= operator.complete;
        budget_exhausted |= operator.exhausted;
        lower_bound_makespan_milliseconds = operator.lower;
        cost = operator.selected.makespan;
        counts.clone_from(&operator.selected.counts);
    }
    let mut thread_order_search = if let Some(operator) = &operator {
        if let Some(search) = &operator.thread_order_search {
            search_nodes += search.search_nodes;
            search_complete &= search.search_complete;
            budget_exhausted |= search.assignment_budget_exhausted || search.order_budget_exhausted;
        }
        operator.thread_order_search.clone()
    } else if let Some(search) = &policy.thread_order_search {
        let selected = cheapest_assignment(
            plan,
            search,
            &cells,
            &cell_plans,
            &trials,
            (cost, &counts),
            lower_bound_makespan_milliseconds,
        )?;
        search_nodes += selected.report.search_nodes;
        search_complete &= selected.report.search_complete;
        budget_exhausted |=
            selected.report.assignment_budget_exhausted || selected.report.order_budget_exhausted;
        counts = selected.counts;
        cost = selected.finish;
        Some(selected.report)
    } else {
        None
    };
    let mut feed_work = 0;
    let mut feed_time_search = if let Some(operator) = &operator {
        operator.feed_time_search.clone()
    } else if let Some(search) = &policy.feed_time_search {
        if search
            .completion_deadline_milliseconds
            .is_some_and(|end| cost > end)
        {
            return Err(
                if search
                    .completion_deadline_milliseconds
                    .is_some_and(|end| lower_bound_makespan_milliseconds > end)
                {
                    bad("parallel completion lower bound exceeds the feed search deadline")
                } else {
                    Refusal::new(
                    RefusalCode::NotConverged,
                    if policy.availability_calendars.is_some() {
                        "no retained complete cell allocation meets the calendar-constrained feed deadline; unfinished calendar-specific operation orders remain unresolved"
                    } else {
                        "no retained complete cell allocation meets the feed search deadline; unfinished serial orders remain unresolved"
                    },
                )
                .repair("increase the bounded serial/parallel schedule allowance or supply a longer completion deadline")
                },
            );
        }
        let (selected, selected_work) = allocate(&trials, &cells, copies, false, Some(search));
        let (lower, lower_work) = allocate(&trials, &cells, copies, true, Some(search));
        feed_work = selected_work + lower_work;
        search_nodes += feed_work;
        let (feed, selected_counts) = selected.ok_or_else(|| {
            budget("complete parallel feed sums exceed the exact native/browser millisecond clock")
        })?;
        let (lower_feed, _) = lower.expect("a feasible feed allocation has a valid relaxed bound");
        let incumbent_feed = counts
            .iter()
            .zip(&trials)
            .try_fold(0_u64, |sum, (&count, row)| {
                sum.checked_add(
                    count
                        .checked_sub(1)
                        .map_or(0, |index| row[index].feed_milliseconds),
                )
                .filter(|&value| value <= MAX_EXACT_MILLISECONDS)
            });
        // The fastest retained complete allocation already satisfies the deadline above.
        // Preserve it when its exact feed is minimal: a deterministic DP tie must not delay
        // completion or lose an existing makespan proof without saving any feed work.
        if incumbent_feed != Some(feed) {
            counts = selected_counts;
            cost = counts
                .iter()
                .zip(&trials)
                .filter_map(|(&count, row)| {
                    count.checked_sub(1).and_then(|index| row[index].finish)
                })
                .max()
                .expect("positive complete garment quantity");
        }
        Some(FeedTimeReport {
            search_scope: "complete_cell_count_assignments/1",
            completion_deadline_milliseconds: search.completion_deadline_milliseconds,
            selected_feed_milliseconds: feed,
            lower_bound_feed_milliseconds: lower_feed,
            lower_bound_attained: feed == lower_feed,
            optimality_proven: feed == lower_feed,
            unresolved_cell_counts: unresolved_cell_counts(
                &cells,
                &trials,
                search.completion_deadline_milliseconds,
            ),
            baseline_replaced: false,
        })
    } else {
        None
    };
    let baseline_replaced = operator.as_ref().map_or_else(
        || {
            trials[0][copies - 1].finish.is_none_or(|finish| {
                cells[0]
                    .available_until_milliseconds
                    .is_some_and(|end| finish > end)
                    || policy.completion_deadline().is_some_and(|end| finish > end)
            })
        },
        |operator| operator.baseline_replaced,
    );
    if let Some(search) = &mut thread_order_search {
        search.baseline_replaced = baseline_replaced;
    }
    if let Some(search) = &mut feed_time_search {
        search.baseline_replaced = baseline_replaced;
    }
    let mut baseline_counts = vec![0; cells.len()];
    if let Some(operator) = &operator {
        baseline_counts.clone_from(&operator.baseline.counts);
    } else if baseline_replaced {
        baseline_counts.clone_from(&counts);
    } else {
        baseline_counts[0] = copies;
    }
    let mut baseline = assignment(
        plan,
        &cell_plans,
        &cells,
        &trials,
        &baseline_counts,
        &mut search_nodes,
        pattern,
    )?;
    let mut selected = if counts != baseline_counts
        && (operator.is_some()
            || thread_order_search.is_some()
            || feed_time_search.is_some()
            || cost < baseline.makespan_milliseconds)
    {
        assignment(
            plan,
            &cell_plans,
            &cells,
            &trials,
            &counts,
            &mut search_nodes,
            pattern,
        )?
    } else {
        baseline.clone()
    };
    if feed_time_search.as_ref().is_some_and(|search| {
        search.selected_feed_milliseconds != selected.scheduled_feed_milliseconds
    }) {
        return Err(bad(
            "selected parallel feed changed during exact schedule replay",
        ));
    }
    let shared_operator = operator
        .as_ref()
        .map(|result| {
            result.report(
                plan,
                &cell_plans,
                &cells,
                &mut baseline,
                &mut selected,
                &trials,
            )
        })
        .transpose()?;
    let shared_workholding = policy
        .shared_workholding
        .as_ref()
        .map(|workholding| {
            workholding.report(
                &baseline,
                &selected,
                shared_operator.as_ref().expect("qualified shared operator"),
            )
        })
        .transpose()?;
    let availability = (policy.availability_calendars.is_some()
        || cells
            .iter()
            .any(|cell| cell.available_until_milliseconds.is_some()))
    .then(|| AvailabilityReport {
        cells: cells
            .iter()
            .zip(&trials)
            .map(|(cell, row)| CellAvailability {
                cell: cell.id.clone(),
                available_until_milliseconds: cell.available_until_milliseconds,
                counts: row
                    .iter()
                    .enumerate()
                    .map(|(index, trial)| CountAvailability {
                        copies: index + 1,
                        incumbent_finish_milliseconds: trial.finish,
                        lower_bound_finish_milliseconds: trial.lower,
                        feasible: trial.finish.is_some_and(|finish| {
                            cell.available_until_milliseconds
                                .is_none_or(|end| finish <= end)
                        }),
                        infeasibility_proven: trial.calendar_infeasibility_proven
                            || cell
                                .available_until_milliseconds
                                .is_some_and(|end| trial.lower > end),
                    })
                    .collect(),
            })
            .collect(),
        baseline_replaced,
    });
    debug_assert_eq!(
        incumbent_work
            + bound_work
            + feed_work
            + operator.as_ref().map_or(0, |operator| operator.bound_work),
        reservation.allocation
    );
    debug_assert!(search_nodes <= policy.max_search_nodes);
    let optimality_proven = selected.makespan_milliseconds == lower_bound_makespan_milliseconds;
    Ok(Report {
        schema: if policy
            .shared_operator
            .as_ref()
            .is_some_and(operator::Policy::uses_operator_pool)
        {
            "ftx-sewing-parallel/13"
        } else if shared_operator.is_some() {
            "ftx-sewing-parallel/12"
        } else if policy.availability_calendars.is_some() {
            "ftx-sewing-parallel/10"
        } else if feed_time_search.is_some() {
            "ftx-sewing-parallel/8"
        } else if thread_order_search.is_some() {
            "ftx-sewing-parallel/7"
        } else if availability.is_some() {
            "ftx-sewing-parallel/3"
        } else if cell_plans.is_empty() {
            "ftx-sewing-parallel/1"
        } else {
            "ftx-sewing-parallel/2"
        },
        time_basis: if shared_operator.is_some() || policy.availability_calendars.is_some() {
            "ceil_operation_feed_milliseconds/1"
        } else {
            "ceil_cell_feed_milliseconds/1"
        },
        machine_sha256: policy.machine_sha256.clone(),
        qualifications,
        cell_plans,
        baseline,
        selected,
        availability,
        availability_calendars: policy.availability_calendars.clone(),
        calendar_order_scope: policy
            .availability_calendars
            .as_ref()
            .map(|_| "bounded_calendar_order_search/1"),
        shared_operator,
        shared_workholding,
        thread_order_search,
        feed_time_search,
        lower_bound_makespan_milliseconds,
        search_nodes,
        search_complete,
        optimality_proven,
        budget_exhausted,
        intercell_transfers: 0,
        hardware_execution_authorized: false,
    })
}
