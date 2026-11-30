//! Qualified operators attend setup and handling while independently qualified machines feed.
//! Whole garments stay in their original physical cell; admitted operation orders and dispatches
//! are searched jointly within the existing shared-operator work cap.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode, receipt::sha256_hex};
use ftx_pattern::materials::{Evidence, Source};
use serde::{Deserialize, Serialize};

use super::{
    Assignment, Cell, MAX_EXACT_MILLISECONDS, MAX_WORK, Trial, budget, shared_workholding, sum_time,
};
use crate::sewing::production::routing::calendars;
use crate::sewing::{
    SewOptions, SewPlan, bad,
    ordering::{self, Setup},
    qualified_text, sha256_text,
};

// Keep memory bounded independently of the authored node allowance. Saturation only stops new
// cache entries; ordinary exhaustive traversal and its original shared work cap remain authoritative.
const MAX_CONTINUATIONS: usize = 4096;
const MAX_OPERATORS: usize = 8;

/// A separately qualified operating protocol. Every operation is handled, set up and then fed;
/// handling and setup form one nonpreemptive interval held by one eligible person. Feed releases them.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// `exclusive_setup_handling_autonomous_feed/1`, or the explicit multi-person
    /// `eligible_setup_handling_autonomous_feed/1`; no other autonomous phase is inferred.
    pub model: String,
    /// Stable identity of the primary operator; legacy policy shares this person across all cells.
    pub operator: String,
    /// Eligible physical cells for the primary person in the multi-person model. Omission
    /// retains qualification for every declared cell. Exact cell locks always cover all cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eligible_cells: Option<Vec<String>>,
    /// Optional exact skills for each eligible cell. Omission qualifies all phases in that cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attendance_by_cell: Option<BTreeMap<String, CellAttendance>>,
    /// Up to seven additional physical people under this complete source-qualified protocol.
    /// Their clocks, travel and eligibility never duplicate the primary person's availability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_operators: Vec<Operator>,
    /// Source-qualified availability from the common job origin, at most one day.
    pub available_at_milliseconds: u32,
    /// Optional inclusive operator-shift end, covering all travel, waiting and final unloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_until_milliseconds: Option<u64>,
    /// Optional independently qualified operating windows for this person and the declared cells.
    /// Travel/wait/attendance and each complete machine phase remain indivisible. Unnamed resources
    /// retain their outer availability; idle garment and fixture retention must stay qualified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability_calendars: Option<calendars::Policy>,
    /// Full cell and effective recipe/timing locks, including cells that ultimately remain idle.
    pub cells: BTreeMap<String, String>,
    /// Explicit travel from the primary person's declared initial location to every eligible cell.
    /// Missing rows are unknown; zero travel must be supplied as an observation or admitted estimate.
    pub initial_arrival_milliseconds: BTreeMap<String, u32>,
    /// Every directed pair of distinct eligible cells. Remaining at a cell adds no travel.
    pub transfers: Vec<Transfer>,
    /// Reserved part of the enclosing parallel cap, including seeds, allocations and dispatches.
    pub max_search_nodes: usize,
    /// Evidence for this complete person/cell protocol, unattended feed and arrival/transfer times.
    pub source: Source,
    /// Acquisition and phase protocol, including safe waiting and separation of travel from handling.
    pub method: String,
    /// Explicit applicability; no live worker state, robotics permission or timing bound is inferred.
    #[serde(default)]
    pub conditions: BTreeMap<String, String>,
    /// Evidence class independent of process, setup, handling and fixture qualifications.
    pub evidence: Evidence,
    /// Separate explicit consent for estimated operator applicability and travel observations.
    #[serde(default)]
    pub allow_estimates: bool,
}

/// One additional physical person. The enclosing policy's source, method and evidence qualify
/// this exact eligibility, travel and availability declaration, including unattended machine feed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    /// Unique identity, distinct from every other person and physical cell.
    pub operator: String,
    /// Nonempty unique subset of declared cells this person may handle, set up and unload.
    pub eligible_cells: Vec<String>,
    /// Optional exact skills for each eligible cell. Omission qualifies all phases in that cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attendance_by_cell: Option<BTreeMap<String, CellAttendance>>,
    /// Source-qualified availability from the common job origin, at most one day.
    pub available_at_milliseconds: u32,
    /// Inclusive shift end covering travel, waiting, attendance and final unloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_until_milliseconds: Option<u64>,
    /// Exact initial travel observations for every eligible cell and no other cells.
    pub initial_arrival_milliseconds: BTreeMap<String, u32>,
    /// Complete directed travel observations between distinct eligible cells.
    pub transfers: Vec<Transfer>,
}

/// An explicit qualification for handling/setup of original sewing passes and final unloading.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellAttendance {
    /// Exact original pass IDs across all garment copies. An unloading specialist may have none.
    pub operations: Vec<String>,
    /// Qualification for final unloading after the last autonomous feed.
    pub final_unload: bool,
}

pub(crate) fn admits_attendance(
    skills: Option<&BTreeMap<String, CellAttendance>>,
    cell: &str,
    operation: Option<&str>,
) -> bool {
    skills.is_none_or(|skills| {
        skills.get(cell).is_some_and(|row| match operation {
            Some(id) => row.operations.iter().any(|allowed| allowed == id),
            None => row.final_unload,
        })
    })
}

/// A complete directed operator transfer, excluding the destination's existing handling and setup.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    /// Previous attended cell.
    pub from: String,
    /// Next attended cell; must differ from `from`.
    pub to: String,
    /// Nonpreemptive travel duration, at most one day. Zero is an explicit input.
    pub milliseconds: u32,
}

/// Exact resource interval for one operation, or for a cell's final unloading. Milliseconds use the
/// qualified per-operation feed ceiling convention; local operation identities map through the cell.
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    /// Actual qualified person in a multi-person dispatch. Omitted for the legacy one-person path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator: Option<String>,
    /// Physical machine cell attended by the selected operator.
    pub cell: String,
    /// Previous cell, absent for travel from the declared initial operator location.
    pub from_cell: Option<String>,
    /// Scoped cell-local operation, absent for final unloading.
    pub operation: Option<String>,
    /// Global physical garment copy, absent for final batch unloading.
    pub copy: Option<usize>,
    /// Previous and next local operation identities of the exact qualified handling transition.
    pub handling_from: Option<String>,
    /// Successor local operation, absent for final unloading.
    pub handling_to: Option<String>,
    /// Operator departure, immediately after the previous attended interval or shift start.
    pub departure_milliseconds: u64,
    /// Arrival after the exact initial or directed cell-transfer duration.
    pub arrival_milliseconds: u64,
    /// Start after arrival and previous autonomous feed/cell availability. Waiting holds the person.
    pub handling_start_milliseconds: u64,
    /// Handling ends and the source-qualified setup interval starts at this time.
    pub setup_start_milliseconds: u64,
    /// Setup ends, the operator is free, and this operation's autonomous feed starts.
    pub operator_release_milliseconds: u64,
    /// End of scheduled autonomous feed; equals release for final unloading.
    pub feed_finish_milliseconds: u64,
}

/// Complete replay of each person's exclusive attendance and all autonomous cell feed.
#[derive(Clone, Debug, Serialize)]
pub struct Timeline {
    /// Dispatch order. Travel, waiting, setup and handling never overlap on the same person;
    /// different qualified people may overlap. Pool handling starts are chronological.
    pub steps: Vec<Step>,
    /// Sum of explicit initial arrival and directed transfer work.
    pub transfer_milliseconds: u64,
    /// Time spent at a chosen cell waiting for its availability or previous autonomous feed.
    pub waiting_milliseconds: u64,
    /// Travel plus setup and handling, excluding waiting and unattended feed.
    pub busy_milliseconds: u64,
    /// Unoccupied delay before departure introduced by the operating calendars, separate from
    /// destination waiting that occupies the person. Absent when calendars were not requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_delay_milliseconds: Option<u64>,
    /// Exact per-person totals, including explicitly unused people, in primary/authored order.
    /// Omitted for the legacy one-person path.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub operator_usage: Vec<OperatorUsage>,
}

/// Independently replayed attendance totals for one declared member of the operator pool.
#[derive(Clone, Debug, Serialize)]
pub struct OperatorUsage {
    /// Exact physical identity in the admitted operator pool.
    pub operator: String,
    /// Sum of qualified initial-arrival and directed travel durations, in milliseconds.
    pub transfer_milliseconds: u64,
    /// Milliseconds spent at a selected cell awaiting machine or fixture availability.
    pub waiting_milliseconds: u64,
    /// Transfer plus setup and handling; waiting and autonomous feed stay separate.
    pub busy_milliseconds: u64,
    /// Unoccupied milliseconds before departure due to operating calendars; omitted without them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_delay_milliseconds: Option<u64>,
    /// Last actual attended release. An unused person's later shift start adds no completion time.
    pub finish_milliseconds: Option<u64>,
}

/// Bounded operator search, separate from the unrestricted global makespan proof in its parent.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// `/3` for one person, `/4` for an eligible operator pool; both search joint operation orders
    /// and dispatches with qualified resource calendars.
    pub schema: &'static str,
    /// The source-qualified primary operator, never multiplied by the number of cells.
    pub operator: String,
    /// Complete primary/additional identities for the multi-person protocol; omitted otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub operators: Vec<String>,
    /// Exact calendar policy, including idle cells and its separate evidence and estimate consent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub availability_calendars: Option<calendars::Policy>,
    /// Complete feasible first-cell seed, or the selected feasible replacement when that seed fails.
    pub baseline: Timeline,
    /// All attended intervals in the selected complete whole-garment allocation.
    pub selected: Timeline,
    /// Whether the first-cell seed was unavailable under operator/cell timing and shift constraints.
    pub baseline_replaced: bool,
    /// `bounded_joint_operation_order_search/1`: allocation, admitted local operation orders and
    /// operator dispatches share the declared cap; complete serial incumbents seed the search.
    pub serial_order_scope: &'static str,
    /// Actual seed, allocation-prefix and dispatch extensions charged to the enclosing shared cap.
    pub search_nodes: usize,
    /// The joint allocation/order/dispatch search completed or met the independent global bound.
    /// Objective-specific proof fields remain separate from physical timing validation.
    pub search_complete: bool,
    /// The declared operator cap stopped a search that had not met the independent global bound.
    pub budget_exhausted: bool,
    /// Declared source observations and numerical scheduling do not validate physical factory timing.
    pub physical_timing_validated: bool,
}

/// Lock a physical cell and its actual inherited/overridden recipe, access, qualification and timing
/// inputs. Production quantity, global allocation and purchasing are excluded from the source job.
/// Hashing does not validate the cell or qualify autonomous operation.
///
/// # Errors
/// The configured source options or canonical typed serialization are invalid.
pub fn cell_sha256(cell: &Cell, parent: &SewOptions) -> Result<String, Refusal> {
    let mut source = cell
        .configured_options(parent)?
        .unwrap_or_else(|| parent.clone());
    source.ordering = None;
    source.production = None;
    source.consumables = None;
    let value = serde_json::to_value((cell, source)).map_err(|error| bad(error.to_string()))?;
    Ok(sha256_hex(
        &serde_json::to_vec(&value).map_err(|error| bad(error.to_string()))?,
    ))
}

impl Policy {
    pub(crate) fn uses_operator_pool(&self) -> bool {
        self.model == "eligible_setup_handling_autonomous_feed/1"
    }

    pub(super) fn operators(&self, cells: &[&Cell]) -> Vec<Operator> {
        let mut operators = Vec::with_capacity(1 + self.additional_operators.len());
        operators.push(Operator {
            operator: self.operator.clone(),
            eligible_cells: self
                .eligible_cells
                .clone()
                .unwrap_or_else(|| cells.iter().map(|cell| cell.id.clone()).collect()),
            attendance_by_cell: self.attendance_by_cell.clone(),
            available_at_milliseconds: self.available_at_milliseconds,
            available_until_milliseconds: self.available_until_milliseconds,
            initial_arrival_milliseconds: self.initial_arrival_milliseconds.clone(),
            transfers: self.transfers.clone(),
        });
        operators.extend(self.additional_operators.iter().cloned());
        operators
    }

    pub(super) fn validate(
        &self,
        plan: &SewPlan,
        cells: &[&Cell],
        copies: usize,
    ) -> Result<(), Refusal> {
        if self.max_search_nodes < plan.seams.len() * copies + 1 {
            return Err(budget(
                "shared operator cap must reserve every operation and final unloading of one complete first-cell seed",
            ));
        }
        let pooled = self.uses_operator_pool();
        if (!pooled && self.model != "exclusive_setup_handling_autonomous_feed/1")
            || !pooled
                && (self.eligible_cells.is_some()
                    || self.attendance_by_cell.is_some()
                    || !self.additional_operators.is_empty())
            || pooled && !(1..MAX_OPERATORS).contains(&self.additional_operators.len())
            || !(1..=MAX_WORK).contains(&self.max_search_nodes)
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
                "invalid qualified shared-operator model, source, availability or work cap",
            ));
        }
        if self.evidence == Evidence::Estimate && !self.allow_estimates {
            return Err(bad(
                "estimated shared-operator applicability and travel need separate explicit consent",
            ));
        }
        if self.cells.len() != cells.len() {
            return Err(Refusal::new(
                RefusalCode::NotConverged,
                "shared operators need exact locks for every physical cell",
            ));
        }
        let ids: BTreeSet<_> = cells.iter().map(|cell| cell.id.as_str()).collect();
        for cell in cells {
            let lock = self
                .cells
                .get(&cell.id)
                .ok_or_else(|| bad("shared operator omits a physical cell lock"))?;
            if !sha256_text(lock) || *lock != cell_sha256(cell, &plan.options)? {
                return Err(bad(
                    "shared operator cell/recipe/timing content lock mismatch",
                ));
            }
        }
        let operators = self.operators(cells);
        let mut names = BTreeSet::new();
        let mut covered = BTreeSet::new();
        let passes: BTreeSet<_> = plan
            .seams
            .iter()
            .map(|seam| seam.pass.operation_id())
            .collect();
        for operator in &operators {
            let eligible: BTreeSet<_> =
                operator.eligible_cells.iter().map(String::as_str).collect();
            if !qualified_text(&operator.operator)
                || !names.insert(operator.operator.as_str())
                || pooled && ids.contains(operator.operator.as_str())
                || operator.available_at_milliseconds > 86_400_000
                || operator.available_until_milliseconds.is_some_and(|end| {
                    end < u64::from(operator.available_at_milliseconds)
                        || end > MAX_EXACT_MILLISECONDS
                })
                || eligible.is_empty()
                || eligible.len() != operator.eligible_cells.len()
                || !eligible.is_subset(&ids)
                || operator.initial_arrival_milliseconds.len() != eligible.len()
                || operator.transfers.len() != eligible.len() * (eligible.len() - 1)
            {
                return Err(bad(
                    "invalid shared-operator identity, eligibility, availability or complete travel domain",
                ));
            }
            if let Some(skills) = &operator.attendance_by_cell {
                if skills.len() != eligible.len() {
                    return Err(bad("operator skills must cover exactly the eligible cells"));
                }
                for (cell, row) in skills {
                    let declared: BTreeSet<_> = row.operations.iter().map(String::as_str).collect();
                    if !eligible.contains(cell.as_str())
                        || declared.len() != row.operations.len()
                        || !declared.is_subset(&passes)
                        || declared.is_empty() && !row.final_unload
                    {
                        return Err(bad(
                            "invalid cell, repeated or unknown pass, or empty operator skill domain",
                        ));
                    }
                }
            }
            for cell in &eligible {
                if operator
                    .initial_arrival_milliseconds
                    .get(*cell)
                    .is_none_or(|&value| value > 86_400_000)
                {
                    return Err(bad(
                        "each operator needs a bounded explicit initial arrival for every eligible cell",
                    ));
                }
            }
            let mut seen = BTreeSet::new();
            for transfer in &operator.transfers {
                if transfer.from == transfer.to
                    || !eligible.contains(transfer.from.as_str())
                    || !eligible.contains(transfer.to.as_str())
                    || transfer.milliseconds > 86_400_000
                    || !seen.insert((&transfer.from, &transfer.to))
                {
                    return Err(bad(
                        "invalid, repeated or unqualified directed shared-operator transfer",
                    ));
                }
            }
            covered.extend(eligible);
        }
        if covered != ids {
            return Err(bad(
                "every physical cell needs at least one explicitly qualified attending operator",
            ));
        }
        if operators
            .iter()
            .any(|operator| operator.attendance_by_cell.is_some())
        {
            for cell in cells {
                for operation in passes
                    .iter()
                    .copied()
                    .map(Some)
                    .chain(std::iter::once(None))
                {
                    if !operators.iter().any(|operator| {
                        operator.initial_arrival_milliseconds.contains_key(&cell.id)
                            && admits_attendance(
                                operator.attendance_by_cell.as_ref(),
                                &cell.id,
                                operation,
                            )
                    }) {
                        return Err(bad(
                            "operator pool omits a required pass or final unloading on a physical cell",
                        ));
                    }
                }
            }
        }
        if let Some(calendars) = &self.availability_calendars {
            let mut bounds: BTreeMap<_, _> = cells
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
                .collect();
            for operator in &operators {
                if bounds
                    .insert(
                        &operator.operator,
                        (
                            u64::from(operator.available_at_milliseconds),
                            operator.available_until_milliseconds,
                        ),
                    )
                    .is_some()
                {
                    return Err(bad(
                        "shared-operator calendars need distinct person and cell identities",
                    ));
                }
            }
            calendars.validate_resources(&bounds)?;
        }
        Ok(())
    }
}

// Count candidates retain only integer phase durations and source operation indices. Full handling,
// fixture, operation and geometry histories are still reconstructed only for returned assignments.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Phase {
    pub(super) operation: Option<usize>,
    pub(super) handling: u64,
    pub(super) setup: u64,
    pub(super) feed: u64,
    shared_workholding: Option<Box<shared_workholding::Phase>>,
}

impl Phase {
    fn attended(&self) -> Result<u64, Refusal> {
        sum_time(self.handling, self.setup)
    }
    pub(super) fn duration(&self) -> Result<u64, Refusal> {
        sum_time(self.attended()?, self.feed)
    }
}

pub(super) fn phases(
    plan: &SewPlan,
    cell: &Cell,
    schedule: &super::super::Report,
    total_feed: u64,
    shared_workholding: Option<&shared_workholding::Policy>,
) -> Result<Vec<Phase>, Refusal> {
    let mut resource_phases = shared_workholding
        .map(|policy| policy.phases(cell, schedule))
        .transpose()?
        .map(Vec::into_iter);
    let times = cell
        .ordering
        .setup_times
        .as_ref()
        .expect("admitted timed order");
    let transitions: BTreeMap<_, _> = times
        .transitions
        .iter()
        .map(|row| ((&row.from, &row.to), u64::from(row.milliseconds)))
        .collect();
    let handling = &schedule
        .handling
        .as_ref()
        .expect("admitted cell handling")
        .selected;
    let mut previous = cell
        .ordering
        .initial_setup
        .clone()
        .expect("admitted initial setup");
    let mut scheduled_feed = 0;
    let mut result = Vec::with_capacity(schedule.operations.len() + 1);
    for (position, id) in schedule.ordering.selected_order.iter().enumerate() {
        let index = schedule
            .operations
            .iter()
            .position(|operation| &operation.id == id)
            .expect("complete serial operation order");
        let operation = &schedule.operations[index];
        let pass = &plan.seams[operation.seam_index].pass;
        let setup = Setup {
            needle: pass.needle.clone(),
            thread: pass.thread.clone(),
        };
        let duration = if previous == setup {
            0
        } else {
            *transitions
                .get(&(&previous, &setup))
                .expect("ordinary scheduler admitted directed setup")
        };
        // Each feed holds its machine for its own full ceiling. Padding before an intervening
        // attended interval cannot be borrowed to release a later positive feed early.
        let feed = feed_milliseconds(operation.feed_seconds)?;
        result.push(Phase {
            operation: Some(index),
            handling: handling.steps[position].milliseconds,
            setup: duration,
            feed,
            shared_workholding: resource_phases
                .as_mut()
                .and_then(Iterator::next)
                .map(Box::new),
        });
        scheduled_feed = sum_time(scheduled_feed, feed)?;
        previous = setup;
    }
    if scheduled_feed != total_feed {
        return Err(bad(
            "shared operator phase feed does not replay its complete cell duration",
        ));
    }
    result.push(Phase {
        operation: None,
        handling: handling.steps.last().expect("final unloading").milliseconds,
        setup: 0,
        feed: 0,
        shared_workholding: resource_phases
            .as_mut()
            .and_then(Iterator::next)
            .map(Box::new),
    });
    Ok(result)
}

pub(in crate::sewing::production) fn feed_milliseconds(seconds: f64) -> Result<u64, Refusal> {
    let rounded = (seconds * 1000.0).ceil();
    if !rounded.is_finite() || !(0.0..=MAX_EXACT_MILLISECONDS as f64).contains(&rounded) {
        return Err(budget(
            "shared operator feed exceeds exact millisecond bounds",
        ));
    }
    Ok(rounded as u64)
}

// Compile once for the largest admitted count in each physical cell, rather than retaining a
// quadratic transition matrix for every count trial. A smaller count selects exactly its copies;
// all qualified transitions and per-copy fixture lifecycles use the same bounded indices.
pub(super) struct LocalOrder {
    copies: Vec<usize>,
    operations_per_copy: usize,
    operation_indices: Vec<usize>,
    // Original source indices, followed by the final unload; one bit per qualified person.
    operator_masks: Vec<u8>,
    sorted_indices: Vec<usize>,
    predecessors: Vec<ordering::OperationSet>,
    setup: Vec<Vec<u64>>,
    handling: ordering::HandlingCosts,
    resources: Option<ordering::ResourceLimits>,
    feed: Vec<u64>,
    minimum_attended: Vec<u64>,
    shared: Vec<Option<Box<shared_workholding::Phase>>>,
    shared_unload: Option<Box<shared_workholding::Phase>>,
}

impl LocalOrder {
    pub(super) fn compile(
        plan: &SewPlan,
        cell: &Cell,
        schedule: &super::super::Report,
        shared: Option<&shared_workholding::Policy>,
        operators: &[Operator],
    ) -> Result<Self, Refusal> {
        let mut operations = schedule.operations.clone();
        let resources = cell
            .workholding
            .as_ref()
            .map(|policy| super::super::workholding::compile(plan, policy, &mut operations))
            .transpose()?
            .map(|compiled| compiled.limits);
        let handling = super::super::handling::compile(plan, &cell.handling, &operations)?.costs;
        let mut sorted: Vec<_> = operations.iter().enumerate().collect();
        sorted.sort_by_key(|(_, operation)| &operation.id);
        let ids: BTreeMap<_, _> = sorted
            .iter()
            .enumerate()
            .map(|(index, (_, operation))| (operation.id.as_str(), index))
            .collect();
        let setups: Vec<_> = sorted
            .iter()
            .map(|(_, operation)| {
                let pass = &plan.seams[operation.seam_index].pass;
                Setup {
                    needle: pass.needle.clone(),
                    thread: pass.thread.clone(),
                }
            })
            .collect();
        let setup = ordering::setup_matrix(&cell.ordering, &setups)?;
        let predecessors = sorted
            .iter()
            .map(|(_, operation)| {
                let mut mask = ordering::OperationSet::default();
                for predecessor in &operation.after {
                    mask.insert(ids[predecessor.as_str()]);
                }
                mask
            })
            .collect();
        let feed = sorted
            .iter()
            .map(|(_, operation)| feed_milliseconds(operation.feed_seconds))
            .collect::<Result<_, _>>()?;
        let minimum_attended = (0..operations.len())
            .map(|next| {
                (0..=operations.len())
                    .filter(|&from| from != next)
                    .map(|from| setup[from][next] + handling.transitions[from][next])
                    .min()
                    .expect("qualified initial transition")
            })
            .collect();
        let mut shared_phases = vec![None; operations.len()];
        let mut shared_unload = None;
        if let Some(policy) = shared {
            let phases = policy.phases(cell, schedule)?;
            for (id, phase) in schedule.ordering.selected_order.iter().zip(&phases) {
                shared_phases[ids[id.as_str()]] = Some(Box::new(phase.clone()));
            }
            shared_unload = phases.last().cloned().map(Box::new);
        }
        let mut sorted_indices = vec![0; operations.len()];
        for (index, &(original, _)) in sorted.iter().enumerate() {
            sorted_indices[original] = index;
        }
        Ok(Self {
            copies: sorted.iter().map(|(_, operation)| operation.copy).collect(),
            operations_per_copy: plan.seams.len(),
            operator_masks: operations
                .iter()
                .map(|op| Some(op.operation_id.as_str()))
                .chain(std::iter::once(None))
                .map(|operation| {
                    operators
                        .iter()
                        .enumerate()
                        .fold(0u8, |mask, (index, worker)| {
                            if worker.initial_arrival_milliseconds.contains_key(&cell.id)
                                && admits_attendance(
                                    worker.attendance_by_cell.as_ref(),
                                    &cell.id,
                                    operation,
                                )
                            {
                                mask | (1 << index)
                            } else {
                                mask
                            }
                        })
                })
                .collect(),
            operation_indices: sorted.iter().map(|&(index, _)| index).collect(),
            sorted_indices,
            predecessors,
            setup,
            handling,
            resources,
            feed,
            minimum_attended,
            shared: shared_phases,
            shared_unload,
        })
    }

    fn eligible(&self, operator: usize, phase: &Phase) -> bool {
        let index = phase.operation.unwrap_or(self.operator_masks.len() - 1);
        self.operator_masks[index] & (1 << operator) != 0
    }

    fn remaining(&self, done: ordering::OperationSet, count: usize) -> Vec<usize> {
        self.copies
            .iter()
            .enumerate()
            .filter_map(|(index, &copy)| (copy < count && !done.contains(index)).then_some(index))
            .collect()
    }

    fn next(&self, done: ordering::OperationSet, last: Option<usize>, count: usize) -> Vec<Phase> {
        let remaining = self.remaining(done, count);
        if remaining.is_empty() {
            return vec![Phase {
                operation: None,
                handling: self.handling.final_milliseconds[last.expect("nonempty active cell")],
                setup: 0,
                feed: 0,
                shared_workholding: self.shared_unload.clone(),
            }];
        }
        let occupied = self.resources.as_ref().map(|limits| limits.occupied(done));
        let previous = last.unwrap_or(self.copies.len());
        let mut started = ordering::OperationSet::default();
        for (index, &copy) in self.copies.iter().enumerate() {
            if done.contains(index) {
                started.insert(copy);
            }
        }
        // Untouched copies have identical recipes, local prerequisites and fixture lifecycles;
        // handling distinguishes only same versus different copy. They have no individual
        // calendars or arrivals. Swapping two untouched identities therefore preserves every
        // phase and resource clock. Keep their first representative in the existing ID order,
        // including lexicographic multi-digit IDs, so equal incumbents retain traversal order.
        // Started copies remain distinct: their outstanding operations/holds may differ.
        let first_untouched = self
            .copies
            .iter()
            .copied()
            .find(|&copy| copy < count && !started.contains(copy));
        let mut next: Vec<_> = remaining
            .into_iter()
            .filter(|&next| {
                (started.contains(self.copies[next]) || Some(self.copies[next]) == first_untouched)
                    && done.contains_all(self.predecessors[next])
                    && self.resources.as_ref().is_none_or(|limits| {
                        limits.admits(occupied.as_ref().expect("local fixture occupancy"), next)
                    })
            })
            .collect();
        next.sort_by_key(|&next| {
            (
                self.setup[previous][next] + self.handling.transitions[previous][next],
                std::cmp::Reverse(self.feed[next]),
                next,
            )
        });
        next.into_iter()
            .map(|next| Phase {
                operation: Some(self.operation_indices[next]),
                handling: self.handling.transitions[previous][next],
                setup: self.setup[previous][next],
                feed: self.feed[next],
                shared_workholding: self.shared[next].clone(),
            })
            .collect()
    }

    // Relax dependencies, inactive/finished possible predecessors and fixture occupancy. Every
    // real remaining transition costs at least its independently minimal admitted incoming edge.
    fn remaining_bound(
        &self,
        done: ordering::OperationSet,
        last: Option<usize>,
        count: usize,
    ) -> Result<(u64, u64), Refusal> {
        let remaining = self.remaining(done, count);
        let mut attended = remaining
            .iter()
            .map(|&next| self.handling.final_milliseconds[next])
            .min()
            .unwrap_or_else(|| {
                self.handling.final_milliseconds[last.expect("completed local work")]
            });
        let mut feed = 0;
        for next in remaining {
            attended = sum_time(attended, self.minimum_attended[next])?;
            feed = sum_time(feed, self.feed[next])?;
        }
        Ok((attended, feed))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Dispatch {
    operator: usize,
    cell: usize,
    phase: usize,
    source: Phase,
    previous: Option<usize>,
    departure: u64,
    arrival: u64,
    start: u64,
    release: u64,
    finish: u64,
}

#[derive(Clone)]
pub(super) struct Candidate {
    pub counts: Vec<usize>,
    pub makespan: u64,
    order_cost: Option<f64>,
    feed: u64,
    steps: Vec<Dispatch>,
    finishes: Vec<Option<u64>>,
}

pub(super) struct Outcome {
    pub baseline: Candidate,
    pub selected: Candidate,
    pub baseline_replaced: bool,
    pub lower: u64,
    pub nodes: usize,
    pub bound_work: usize,
    pub complete: bool,
    pub exhausted: bool,
    pub feed_time_search: Option<super::FeedTimeReport>,
    pub thread_order_search: Option<super::ThreadOrderReport>,
}

// A separate complete DP relaxes all operator travel, waiting and autonomous-feed timing. Each
// serial subproblem's valid setup+handling bound remains valid for every admitted operation order.
fn attended_bound(cells: &[&Cell], trials: &[Vec<Trial>], copies: usize) -> (u64, usize) {
    let mut costs = vec![u64::MAX; copies + 1];
    costs[0] = 0;
    let mut work = 0;
    for (cell, row) in cells.iter().zip(trials) {
        let mut next = vec![u64::MAX; copies + 1];
        for total in 0..=copies {
            for count in 0..=total {
                work += 1;
                if costs[total - count] == u64::MAX
                    || count > 0
                        && cell
                            .available_until_milliseconds
                            .is_some_and(|end| row[count - 1].lower > end)
                {
                    continue;
                }
                // Every constituent is at most 256 one-day setup/handling durations. This addition
                // cannot reach u64 or the exact JSON bound under the ordinary production limits.
                let candidate = costs[total - count]
                    + if count == 0 {
                        0
                    } else {
                        row[count - 1].attended_lower
                    };
                next[total] = next[total].min(candidate);
            }
        }
        costs = next;
    }
    (costs[copies], work)
}

struct Search<'a> {
    policy: &'a Policy,
    cells: &'a [&'a Cell],
    trials: &'a [Vec<Trial>],
    local_orders: &'a [LocalOrder],
    operators: Vec<Operator>,
    arrivals: Vec<Vec<Option<u64>>>,
    transfers: Vec<Vec<Vec<u64>>>,
    nodes: usize,
    exhausted: bool,
    best: Option<Candidate>,
    lower: u64,
    feed_lower: Option<u64>,
    deadline: Option<u64>,
    cost: Option<super::CostSearch<'a>>,
    shared_workholding: Option<&'a shared_workholding::Policy>,
    continuations: BTreeSet<Continuation>,
}

impl Search<'_> {
    fn tick(&mut self) -> bool {
        if self.nodes == self.policy.max_search_nodes {
            self.exhausted = true;
            false
        } else {
            self.nodes += 1;
            true
        }
    }

    fn proved(&self) -> bool {
        // A makespan bound cannot prove a purchasing minimum. Cost mode must inspect every
        // admitted count/order candidate, or explicitly retain an incomplete incumbent.
        if self.cost.is_some() {
            return false;
        }
        // A feed-bound match proves the primary objective but must not stop improvements to
        // completion at the same feed. Early stopping requires both independently valid bounds.
        self.best.as_ref().is_some_and(|best| {
            best.makespan == self.lower && self.feed_lower.is_none_or(|lower| best.feed == lower)
        })
    }

    fn stopped(&self) -> bool {
        self.exhausted
            || self
                .cost
                .as_ref()
                .is_some_and(|cost| cost.assignment_exhausted || cost.order_exhausted)
    }

    fn allocation_tick(&mut self) -> bool {
        // Count prefixes use the separately reserved purchasing-search allowance. Operator
        // dispatches keep their own cap; neither reservation can silently spend the other.
        self.cost.as_mut().is_none_or(super::CostSearch::tick) && self.tick()
    }

    fn feed(&self, counts: &[usize]) -> Option<u64> {
        counts
            .iter()
            .zip(self.trials)
            .try_fold(0_u64, |sum, (&count, row)| {
                sum.checked_add(
                    count
                        .checked_sub(1)
                        .map_or(0, |index| row[index].feed_milliseconds),
                )
                .filter(|&value| value <= MAX_EXACT_MILLISECONDS)
            })
    }

    fn phase(&self, counts: &[usize], cell: usize, phase: usize) -> &Phase {
        &self.trials[cell][counts[cell] - 1].phases[phase]
    }

    fn dispatch(
        &self,
        state: &State,
        operator: usize,
        cell: usize,
        phase: Phase,
    ) -> Result<Option<Dispatch>, Refusal> {
        let Some(initial) = self.arrivals[operator][cell] else {
            return Ok(None);
        };
        let worker = &self.operators[operator];
        let clock = &state.operators[operator];
        let travel = clock
            .previous
            .map_or(initial, |from| self.transfers[operator][from][cell]);
        let mut departure = clock.free;
        if travel > MAX_EXACT_MILLISECONDS - departure {
            return Ok(None);
        }
        let mut arrival = sum_time(departure, travel)?;
        // Shared inventory is evolved in acquisition-time order. Another person's travel and
        // attendance may overlap this phase, but a later dispatch cannot resurrect an old hold.
        let mut start = arrival.max(state.ready[cell]).max(state.start_floor);
        let attended = phase.attended()?;
        let duration = phase.duration()?;
        if let Some(policy) = self.shared_workholding {
            let Some(available) = policy.earliest_start(
                state
                    .shared_workholding
                    .as_ref()
                    .expect("shared pool state"),
                phase
                    .shared_workholding
                    .as_ref()
                    .expect("shared pool phase"),
                start,
            )?
            else {
                return Ok(None);
            };
            start = available;
        }
        if let Some(calendars) = &self.policy.availability_calendars {
            // Every strict advance crosses a worker/cell window opening or one of at most eight
            // pending pool releases. Calendar delays cannot drop a persistent fixture hold.
            let mut fitted = false;
            for _ in 0..=2 * calendars::MAX_WINDOWS + super::MAX_CELLS {
                let previous = start;
                let Some(next) = calendars.earliest_start(&self.cells[cell].id, start, duration)?
                else {
                    return Ok(None);
                };
                start = next;
                if let Some(policy) = self.shared_workholding {
                    let Some(next) = policy.earliest_start(
                        state
                            .shared_workholding
                            .as_ref()
                            .expect("shared pool state"),
                        phase
                            .shared_workholding
                            .as_ref()
                            .expect("shared pool phase"),
                        start,
                    )?
                    else {
                        return Ok(None);
                    };
                    start = next;
                }
                let Some(next) = calendars::fit_departure(
                    calendars.windows(&worker.operator),
                    clock.free,
                    travel,
                    start,
                    attended,
                )?
                else {
                    return Ok(None);
                };
                [departure, arrival, start] = next;
                if start == previous {
                    fitted = true;
                    break;
                }
            }
            if !fitted {
                return Err(budget(
                    "shared-operator calendar and fixture intersection exceeded its finite event bound",
                ));
            }
        }
        // A calendar can move valid source phases beyond the exact clock domain. That makes
        // this dispatch unavailable; it must not abort other qualified cells or interleavings.
        if duration > MAX_EXACT_MILLISECONDS - start {
            return Ok(None);
        }
        let release = sum_time(start, attended)?;
        let finish = sum_time(release, phase.feed)?;
        if worker
            .available_until_milliseconds
            .is_some_and(|end| release > end)
            || self.cells[cell]
                .available_until_milliseconds
                .is_some_and(|end| finish > end)
            || self.deadline.is_some_and(|end| finish > end)
        {
            return Ok(None);
        }
        Ok(Some(Dispatch {
            operator,
            cell,
            phase: state.positions[cell],
            source: phase,
            previous: clock.previous,
            departure,
            arrival,
            start,
            release,
            finish,
        }))
    }

    fn initial(&self) -> State {
        State {
            positions: vec![0; self.cells.len()],
            done: vec![ordering::OperationSet::default(); self.cells.len()],
            last: vec![None; self.cells.len()],
            ready: self
                .cells
                .iter()
                .map(|cell| u64::from(cell.available_at_milliseconds))
                .collect(),
            operators: self
                .operators
                .iter()
                .map(|operator| OperatorClock {
                    previous: None,
                    free: u64::from(operator.available_at_milliseconds),
                })
                .collect(),
            start_floor: 0,
            steps: Vec::new(),
            shared_workholding: self
                .shared_workholding
                .map(|_| shared_workholding::State::default()),
        }
    }

    fn push(&self, state: &mut State, dispatch: Dispatch) -> Result<(), Refusal> {
        if let Some(policy) = self.shared_workholding {
            policy.acquire(
                state
                    .shared_workholding
                    .as_mut()
                    .expect("shared pool state"),
                dispatch
                    .source
                    .shared_workholding
                    .as_ref()
                    .expect("shared pool phase"),
                dispatch.start,
                dispatch.finish,
            )?;
        }
        if let Some(operation) = dispatch.source.operation {
            let index = self.local_orders[dispatch.cell].sorted_indices[operation];
            state.done[dispatch.cell].insert(index);
            state.last[dispatch.cell] = Some(index);
        }
        state.push(dispatch, self.policy.uses_operator_pool());
        Ok(())
    }

    fn next_cells(&self, state: &State, counts: &[usize]) -> Vec<usize> {
        let mut choices: Vec<_> = (0..counts.len())
            .filter(|&cell| {
                counts[cell] > 0
                    && state.positions[cell] < self.trials[cell][counts[cell] - 1].phases.len()
            })
            .collect();
        choices.sort_by_key(|&cell| {
            (
                self.cells[cell]
                    .available_until_milliseconds
                    .unwrap_or(MAX_EXACT_MILLISECONDS),
                state.ready[cell].max(
                    state
                        .operators
                        .iter()
                        .enumerate()
                        .filter(|(operator, _)| self.arrivals[*operator][cell].is_some())
                        .map(|(_, operator)| operator.free)
                        .min()
                        .expect("every cell has an eligible operator"),
                ),
                cell,
            )
        });
        choices
    }

    fn candidate(&self, state: &State, counts: &[usize]) -> Result<Candidate, Refusal> {
        let finishes: Vec<_> = counts
            .iter()
            .enumerate()
            .map(|(cell, &count)| (count > 0).then_some(state.ready[cell]))
            .collect();
        let makespan = finishes.iter().flatten().copied().max().unwrap_or(0);
        if let Some(workholding) = &state.shared_workholding {
            workholding.complete(makespan)?;
        }
        Ok(Candidate {
            counts: counts.to_vec(),
            makespan,
            order_cost: None,
            feed: self
                .feed(counts)
                .ok_or_else(|| budget("shared-operator feed sum exceeds the exact clock"))?,
            finishes,
            steps: state.steps.clone(),
        })
    }

    fn retain(&mut self, mut candidate: Candidate) {
        if let Some(cost) = &mut self.cost {
            candidate.order_cost = cost.price(&candidate.counts);
        }
        if self.best.as_ref().is_none_or(|best| {
            if self.cost.is_some() {
                match (candidate.order_cost, best.order_cost) {
                    (Some(a), Some(b)) => a < b || a == b && candidate.makespan < best.makespan,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => candidate.makespan < best.makespan,
                }
            } else if self.feed_lower.is_some() {
                (candidate.feed, candidate.makespan) < (best.feed, best.makespan)
            } else {
                candidate.makespan < best.makespan
            }
        }) {
            self.best = Some(candidate);
        }
    }

    fn seed(&mut self, counts: &[usize]) -> Result<Option<Candidate>, Refusal> {
        if self.feed(counts).is_none()
            || self.stopped()
            || self.cost.as_mut().is_some_and(|cost| !cost.tick())
        {
            return Ok(None);
        }
        let mut state = self.initial();
        loop {
            let Some(cell) = self.next_cells(&state, counts).first().copied() else {
                let candidate = self.candidate(&state, counts)?;
                self.retain(candidate.clone());
                return Ok(Some(candidate));
            };
            let phase = self.phase(counts, cell, state.positions[cell]).clone();
            let mut selected = None;
            for operator in 0..self.operators.len() {
                if !self.local_orders[cell].eligible(operator, &phase) {
                    continue;
                }
                if let Some(dispatch) = self.dispatch(&state, operator, cell, phase.clone())? {
                    selected = Some(dispatch);
                    break;
                }
            }
            let Some(dispatch) = selected else {
                return Ok(None);
            };
            // The deterministic seed expands only the first feasible worker's dispatch. At most
            // eight availability probes must not consume the reserved operation/unloading nodes:
            // an unavailable earlier worker cannot erase a complete seed on a qualified colleague.
            if !self.tick() {
                return Ok(None);
            }
            self.push(&mut state, dispatch)?;
        }
    }

    fn optimistic(&self, state: &State, counts: &[usize]) -> Result<Option<u64>, Refusal> {
        let mut finish = 0;
        let mut attended = 0;
        for (cell, &count) in counts.iter().enumerate() {
            if count == 0 {
                continue;
            }
            if state.positions[cell] > count * self.local_orders[cell].operations_per_copy {
                finish = finish.max(state.ready[cell]);
                continue;
            }
            let (local_attended, feed) = self.local_orders[cell].remaining_bound(
                state.done[cell],
                state.last[cell],
                count,
            )?;
            let remaining = sum_time(local_attended, feed)?;
            attended = sum_time(attended, local_attended)?;
            if remaining > MAX_EXACT_MILLISECONDS - state.ready[cell] {
                return Ok(None);
            }
            let end =
                sum_time(state.ready[cell], remaining)?.max(self.trials[cell][count - 1].lower);
            if self.cells[cell]
                .available_until_milliseconds
                .is_some_and(|limit| end > limit)
            {
                return Ok(None);
            }
            finish = finish.max(end);
        }
        // Relax eligibility, travel and calendars only for a lower bound: all remaining
        // attendance can be split over every declared person starting at the earliest free clock.
        // Idle/late workers may weaken this bound; they cannot make a feasible schedule disappear.
        let free = state
            .operators
            .iter()
            .map(|operator| operator.free)
            .min()
            .expect("nonempty operator pool")
            .max(state.start_floor);
        let attendance = attended.div_ceil(self.operators.len() as u64);
        if attendance > MAX_EXACT_MILLISECONDS - free {
            return Ok(None);
        }
        let operator_end = sum_time(free, attendance)?;
        if !self.policy.uses_operator_pool()
            && self
                .policy
                .available_until_milliseconds
                .is_some_and(|limit| operator_end > limit)
        {
            return Ok(None);
        }
        let finish = finish.max(operator_end);
        if self.deadline.is_some_and(|end| finish > end) {
            return Ok(None);
        }
        Ok(Some(finish))
    }

    fn interleave(&mut self, state: &mut State, counts: &[usize]) -> Result<(), Refusal> {
        if self.stopped() || self.proved() {
            return Ok(());
        }
        let Some(bound) = self.optimistic(state, counts)? else {
            return Ok(());
        };
        let Some(feed) = self.feed(counts) else {
            return Ok(());
        };
        if self.best.as_ref().is_some_and(|best| {
            if let Some(cost) = &self.cost {
                // A complete count vector has one source-bound thread order regardless of
                // interleaving. Only an already evaluated complete price can prune on cost.
                match (cost.prices.get(counts), best.order_cost) {
                    (Some(Some(price)), Some(best_price)) => {
                        *price > best_price || *price == best_price && bound >= best.makespan
                    }
                    _ => false,
                }
            } else if self.feed_lower.is_some() {
                feed > best.feed || feed == best.feed && bound >= best.makespan
            } else {
                bound >= best.makespan
            }
        }) {
            return Ok(());
        }
        let choices = self.next_cells(state, counts);
        if choices.is_empty() {
            self.retain(self.candidate(state, counts)?);
            return Ok(());
        }
        let continuation = state.continuation(self.policy.uses_operator_pool())?;
        if self.continuations.contains(&continuation) {
            return Ok(());
        }
        if self.continuations.len() < MAX_CONTINUATIONS {
            self.continuations.insert(continuation);
        }
        for cell in choices {
            let phases =
                self.local_orders[cell].next(state.done[cell], state.last[cell], counts[cell]);
            for phase in phases {
                for operator in 0..self.operators.len() {
                    if !self.local_orders[cell].eligible(operator, &phase) {
                        continue;
                    }
                    if !self.tick() {
                        break;
                    }
                    let Some(dispatch) = self.dispatch(state, operator, cell, phase.clone())?
                    else {
                        continue;
                    };
                    let old_ready = state.ready[cell];
                    let old_operator = state.operators[operator].clone();
                    let old_floor = state.start_floor;
                    let old_done = state.done[cell];
                    let old_last = state.last[cell];
                    let old_workholding = state.shared_workholding.clone();
                    self.push(state, dispatch)?;
                    self.interleave(state, counts)?;
                    state.steps.pop();
                    state.positions[cell] -= 1;
                    state.ready[cell] = old_ready;
                    state.operators[operator] = old_operator;
                    state.start_floor = old_floor;
                    state.done[cell] = old_done;
                    state.last[cell] = old_last;
                    state.shared_workholding = old_workholding;
                    if self.stopped() || self.proved() {
                        break;
                    }
                }
                if self.stopped() || self.proved() {
                    break;
                }
            }
            if self.stopped() || self.proved() {
                break;
            }
        }
        Ok(())
    }

    fn allocate(
        &mut self,
        counts: &mut [usize],
        cell: usize,
        remaining: usize,
        partial_feed: u64,
    ) -> Result<(), Refusal> {
        if self.stopped() || self.proved() {
            return Ok(());
        }
        if cell == counts.len() {
            if remaining == 0 {
                // Counts fix recipe demand, source operation indices and every local graph.
                // Cached prefixes never cross allocations or renew any of the work allowances.
                self.continuations.clear();
                self.interleave(&mut self.initial(), counts)?;
            }
            return Ok(());
        }
        let first = if cell + 1 == counts.len() {
            remaining
        } else {
            0
        };
        for count in first..=remaining {
            if !self.allocation_tick() {
                break;
            }
            let Some(feed) = partial_feed
                .checked_add(
                    count
                        .checked_sub(1)
                        .map_or(0, |index| self.trials[cell][index].feed_milliseconds),
                )
                .filter(|&value| value <= MAX_EXACT_MILLISECONDS)
            else {
                continue;
            };
            if self.feed_lower.is_some() && self.best.as_ref().is_some_and(|best| feed > best.feed)
            {
                continue;
            }
            if count > 0 {
                let trial = &self.trials[cell][count - 1];
                // A retained serial incumbent is an upper bound, so it cannot exclude another
                // local order. Only the independent valid work bound may prune a count here.
                let finish = trial.lower;
                if self.cells[cell]
                    .available_until_milliseconds
                    .is_some_and(|end| finish > end)
                    || self.deadline.is_some_and(|end| finish > end)
                    || self.cost.is_none()
                        && self.feed_lower.is_none()
                        && self
                            .best
                            .as_ref()
                            .is_some_and(|best| finish >= best.makespan)
                {
                    continue;
                }
            }
            counts[cell] = count;
            self.allocate(counts, cell + 1, remaining - count, feed)?;
            if self.stopped() || self.proved() {
                break;
            }
        }
        counts[cell] = 0;
        Ok(())
    }
}

struct State {
    positions: Vec<usize>,
    done: Vec<ordering::OperationSet>,
    last: Vec<Option<usize>>,
    ready: Vec<u64>,
    operators: Vec<OperatorClock>,
    // Chronological fixture acquisition floor. Legacy one-person dispatch already has a stronger
    // monotone free clock, so its floor stays zero to preserve the original continuation reduction.
    start_floor: u64,
    steps: Vec<Dispatch>,
    shared_workholding: Option<shared_workholding::State>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct OperatorClock {
    previous: Option<usize>,
    free: u64,
}

// Every future phase is determined by this state and the fixed count allocation. Historical
// dispatches are retained on the first representative, but do not change subsequent eligibility,
// setup/handling, fixture availability, feed, calendar admission or complete thread-order demand.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Continuation {
    positions: Vec<usize>,
    done: Vec<ordering::OperationSet>,
    last: Vec<Option<usize>>,
    ready: Vec<u64>,
    operators: Vec<OperatorClock>,
    start_floor: u64,
    shared_workholding: Option<shared_workholding::State>,
}

impl State {
    fn continuation(&self, pooled: bool) -> Result<Continuation, Refusal> {
        let floor = if pooled {
            self.start_floor
        } else {
            self.operators[0].free
        };
        Ok(Continuation {
            positions: self.positions.clone(),
            done: self.done.clone(),
            last: self.last.clone(),
            // Pool clocks and locations remain distinct. Only the chronological start floor,
            // never the latest worker release, may normalize earlier machine availability.
            ready: self.ready.iter().map(|&ready| ready.max(floor)).collect(),
            operators: self.operators.clone(),
            start_floor: self.start_floor,
            shared_workholding: self
                .shared_workholding
                .as_ref()
                .map(|state| state.continuation(floor))
                .transpose()?,
        })
    }

    fn push(&mut self, dispatch: Dispatch, pooled: bool) {
        self.positions[dispatch.cell] += 1;
        self.ready[dispatch.cell] = dispatch.finish;
        self.operators[dispatch.operator].free = dispatch.release;
        self.operators[dispatch.operator].previous = Some(dispatch.cell);
        if pooled {
            self.start_floor = dispatch.start;
        }
        self.steps.push(dispatch);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate(
    plan: &SewPlan,
    cell_plans: &[super::CellPlan],
    parallel: &super::Policy,
    cells: &[&Cell],
    trials: &[Vec<Trial>],
    local_orders: &[LocalOrder],
    copies: usize,
    independent_counts: &[usize],
    independent_lower: u64,
) -> Result<Outcome, Refusal> {
    let policy = parallel
        .shared_operator
        .as_ref()
        .expect("qualified shared operator");
    let (attended, mut bound_work) = attended_bound(cells, trials, copies);
    if attended == u64::MAX {
        return Err(bad(
            "qualified cell windows exclude every shared-operator lower-bound allocation",
        ));
    }
    let operators = policy.operators(cells);
    let arrivals: Vec<Vec<_>> = operators
        .iter()
        .map(|operator| {
            cells
                .iter()
                .map(|cell| {
                    operator
                        .initial_arrival_milliseconds
                        .get(&cell.id)
                        .map(|&arrival| u64::from(arrival))
                })
                .collect()
        })
        .collect();
    let first_arrival = operators
        .iter()
        .zip(&arrivals)
        .flat_map(|(operator, arrivals)| {
            arrivals
                .iter()
                .flatten()
                .map(move |&arrival| u64::from(operator.available_at_milliseconds) + arrival)
        })
        .min()
        .expect("nonempty qualified operator domains");
    let work_lower = sum_time(first_arrival, attended.div_ceil(operators.len() as u64))?;
    let lower = independent_lower.max(work_lower);
    if !policy.uses_operator_pool()
        && policy
            .available_until_milliseconds
            .is_some_and(|end| lower > end)
    {
        return Err(bad(
            "qualified shared-operator shift cannot accommodate the required work: a complete allocation over independent cell-finish and attended-work lower bounds exceeds its end",
        ));
    }
    let deadline = parallel.completion_deadline();
    if deadline.is_some_and(|end| lower > end) {
        return Err(bad(
            "shared-operator completion lower bound exceeds the requested complete-job deadline",
        ));
    }
    let (feed_lower, feed_counts) = if let Some(feed) = &parallel.feed_time_search {
        // Independent counts supply only a candidate seed and a relaxed global feed bound. The
        // shared dispatcher must still admit every phase, including calendar/pool waits and unloads.
        let (candidate, candidate_work) = super::allocate(trials, cells, copies, false, Some(feed));
        let (bound, lower_work) = super::allocate(trials, cells, copies, true, Some(feed));
        bound_work += candidate_work + lower_work;
        let (lower_feed, _) = bound.ok_or_else(|| {
            budget("shared-operator feed sums exceed the exact native/browser millisecond clock")
        })?;
        (Some(lower_feed), candidate.map(|(_, counts)| counts))
    } else {
        (None, None)
    };
    let mut transfers = vec![vec![vec![0; cells.len()]; cells.len()]; operators.len()];
    for (index, operator) in operators.iter().enumerate() {
        for transfer in &operator.transfers {
            let from = cells
                .iter()
                .position(|cell| cell.id == transfer.from)
                .expect("qualified origin");
            let to = cells
                .iter()
                .position(|cell| cell.id == transfer.to)
                .expect("qualified destination");
            transfers[index][from][to] = u64::from(transfer.milliseconds);
        }
    }
    let mut search = Search {
        policy,
        cells,
        trials,
        local_orders,
        operators,
        arrivals,
        transfers,
        nodes: 0,
        exhausted: false,
        best: None,
        lower,
        feed_lower,
        deadline,
        cost: parallel.thread_order_search.as_ref().map(|policy| {
            super::CostSearch::new(plan, cell_plans, cells, trials, policy, (0, &[]))
        }),
        shared_workholding: parallel.shared_workholding.as_ref(),
        continuations: BTreeSet::new(),
    };
    let mut baseline_counts = vec![0; cells.len()];
    baseline_counts[0] = copies;
    let baseline = search.seed(&baseline_counts)?;
    if !search.proved() && independent_counts != baseline_counts {
        search.seed(independent_counts)?;
    }
    if !search.proved()
        && let Some(counts) = &feed_counts
        && counts != &baseline_counts
        && counts.as_slice() != independent_counts
    {
        search.seed(counts)?;
    }
    if !search.proved() {
        search.allocate(&mut vec![0; cells.len()], 0, copies, 0)?;
    }
    let proved = search.proved();
    let selected = search.best.ok_or_else(|| Refusal::new(RefusalCode::NotConverged,
        if deadline.is_some() {
            "no complete shared-operator assignment was found inside the qualified windows and complete-job deadline; the bounded joint operation-order and dispatch search has no usable incumbent"
        } else {
            "no complete shared-operator assignment was found inside the qualified cell/operator windows; the bounded joint operation-order and dispatch search has no usable incumbent"
        })
        .repair("increase the bounded serial and shared-operator search allowances")
        .repair("supply qualified longer availability or a different operator/cell protocol"))?;
    let baseline_replaced = baseline.is_none();
    let cost_stopped = search
        .cost
        .as_ref()
        .is_some_and(|cost| cost.assignment_exhausted || cost.order_exhausted);
    let complete = !cost_stopped && (!search.exhausted || proved);
    let unresolved_cell_counts = if complete {
        0
    } else {
        super::unresolved_cell_counts(cells, trials, deadline)
    };
    let feed_time_search = parallel.feed_time_search.as_ref().map(|feed| {
        let lower_feed = feed_lower.expect("requested feed bound");
        super::FeedTimeReport {
            search_scope: "shared_operator_bounded_joint_operation_order_search/1",
            completion_deadline_milliseconds: feed.completion_deadline_milliseconds,
            selected_feed_milliseconds: selected.feed,
            lower_bound_feed_milliseconds: lower_feed,
            lower_bound_attained: selected.feed == lower_feed,
            optimality_proven: selected.feed == lower_feed,
            unresolved_cell_counts,
            baseline_replaced,
        }
    });
    let thread_order_search = search.cost.as_ref().map(|cost| {
        let complete = !search.exhausted && !cost.assignment_exhausted && !cost.order_exhausted;
        super::ThreadOrderReport {
            currency: cost.currency.clone(),
            search_scope: "shared_operator_bounded_joint_operation_order_search/1",
            completion_deadline_milliseconds: deadline,
            selected_order_cost: selected.order_cost,
            search_nodes: cost.nodes,
            search_complete: complete,
            order_evaluations: cost.prices.len(),
            unresolved_assignments: cost.unresolved,
            unresolved_cell_counts,
            baseline_replaced,
            assignment_budget_exhausted: cost.assignment_exhausted,
            order_budget_exhausted: cost.order_exhausted,
            // Every admitted local order and dispatch is now in scope. Price refusals and either
            // work cap still prevent a minimum claim, even when a complete schedule survives.
            optimality_proven: complete && selected.order_cost.is_some() && cost.unresolved == 0,
            retained_order_optimality_proven: None,
        }
    });
    Ok(Outcome {
        baseline: baseline.unwrap_or_else(|| selected.clone()),
        selected,
        baseline_replaced,
        lower,
        nodes: search.nodes,
        bound_work,
        complete,
        exhausted: search.exhausted && !proved,
        feed_time_search,
        thread_order_search,
    })
}

impl Candidate {
    fn apply(
        &self,
        plan: &SewPlan,
        cell_plans: &[super::CellPlan],
        cells: &[&Cell],
        assignment: &mut Assignment,
        trials: &[Vec<Trial>],
    ) -> Result<Timeline, Refusal> {
        let parallel = plan
            .options
            .production
            .as_ref()
            .expect("production caller")
            .parallel
            .as_ref()
            .expect("parallel caller");
        let policy = parallel
            .shared_operator
            .as_ref()
            .expect("shared operator caller");
        let operators = policy.operators(cells);
        let pooled = policy.uses_operator_pool();
        let mut replayed_phases = Vec::with_capacity(cells.len());
        assignment.setup_milliseconds = 0;
        assignment.handling_milliseconds = 0;
        for (index, cell) in cells.iter().enumerate() {
            let Some(schedule) = assignment.cells[index].schedule.as_mut() else {
                replayed_phases.push(Vec::new());
                continue;
            };
            let source = cell_plans
                .iter()
                .find(|source| source.cell == cell.id)
                .map_or(plan, |source| source.plan.as_ref());
            let order: Vec<_> = self
                .steps
                .iter()
                .filter(|step| step.cell == index)
                .filter_map(|step| step.source.operation)
                .map(|operation| schedule.operations[operation].id.clone())
                .collect();
            if order != schedule.ordering.selected_order {
                super::super::replay_order(source, cell, schedule, &order)?;
            }
            replayed_phases.push(phases(
                source,
                cell,
                schedule,
                trials[index][self.counts[index] - 1].feed_milliseconds,
                parallel.shared_workholding.as_ref(),
            )?);
            assignment.setup_milliseconds = sum_time(
                assignment.setup_milliseconds,
                schedule
                    .ordering
                    .timing
                    .as_ref()
                    .expect("setup replay")
                    .selected_setup_milliseconds,
            )?;
            assignment.handling_milliseconds = sum_time(
                assignment.handling_milliseconds,
                schedule
                    .handling
                    .as_ref()
                    .expect("handling replay")
                    .selected
                    .total_milliseconds,
            )?;
        }
        let mut timeline = Timeline {
            steps: Vec::with_capacity(self.steps.len()),
            transfer_milliseconds: 0,
            waiting_milliseconds: 0,
            busy_milliseconds: 0,
            calendar_delay_milliseconds: policy.availability_calendars.as_ref().map(|_| 0),
            operator_usage: if pooled {
                operators
                    .iter()
                    .map(|operator| OperatorUsage {
                        operator: operator.operator.clone(),
                        transfer_milliseconds: 0,
                        waiting_milliseconds: 0,
                        busy_milliseconds: 0,
                        calendar_delay_milliseconds: policy
                            .availability_calendars
                            .as_ref()
                            .map(|_| 0),
                        finish_milliseconds: None,
                    })
                    .collect()
            } else {
                Vec::new()
            },
        };
        let mut free: Vec<_> = operators
            .iter()
            .map(|operator| u64::from(operator.available_at_milliseconds))
            .collect();
        let mut previous: Vec<Option<usize>> = vec![None; operators.len()];
        let mut start_floor = 0;
        let mut ready: Vec<_> = assignment
            .cells
            .iter()
            .map(|cell| u64::from(cell.available_at_milliseconds))
            .collect();
        let mut positions = vec![0; assignment.cells.len()];
        for dispatch in &self.steps {
            let operator = operators
                .get(dispatch.operator)
                .ok_or_else(|| bad("operator replay names an undeclared person"))?;
            let cell = &assignment.cells[dispatch.cell];
            let phase = &dispatch.source;
            let schedule = cell
                .schedule
                .as_ref()
                .expect("replayed active operator cell");
            let operation = phase.operation.map(|index| &schedule.operations[index]);
            let handling = &schedule
                .handling
                .as_ref()
                .expect("replayed handling")
                .selected
                .steps[dispatch.phase];
            let initial = operator
                .initial_arrival_milliseconds
                .get(&cell.cell)
                .ok_or_else(|| bad("operator replay attends an unqualified physical cell"))?;
            let travel = match previous[dispatch.operator] {
                None => u64::from(*initial),
                Some(from) if from == dispatch.cell => 0,
                Some(from) => u64::from(
                    operator
                        .transfers
                        .iter()
                        .find(|transfer| {
                            transfer.from == assignment.cells[from].cell && transfer.to == cell.cell
                        })
                        .ok_or_else(|| bad("operator replay omits directed travel evidence"))?
                        .milliseconds,
                ),
            };
            if !admits_attendance(
                operator.attendance_by_cell.as_ref(),
                &cell.cell,
                operation.map(|operation| operation.operation_id.as_str()),
            ) || replayed_phases[dispatch.cell].get(dispatch.phase) != Some(phase)
                || dispatch.previous != previous[dispatch.operator]
                || dispatch.phase != positions[dispatch.cell]
                || dispatch.departure < free[dispatch.operator]
                || policy.availability_calendars.is_none()
                    && dispatch.departure != free[dispatch.operator]
                || dispatch.arrival != sum_time(dispatch.departure, travel)?
                || dispatch.start < dispatch.arrival.max(ready[dispatch.cell]).max(start_floor)
                || dispatch.release != sum_time(dispatch.start, phase.attended()?)?
                || dispatch.finish != sum_time(dispatch.release, phase.feed)?
                || operator
                    .available_until_milliseconds
                    .is_some_and(|end| dispatch.release > end)
                || cell
                    .available_until_milliseconds
                    .is_some_and(|end| dispatch.finish > end)
            {
                return Err(bad(
                    "shared-operator replay violates source phases, exclusive occupancy or availability",
                ));
            }
            if let Some(calendars) = &policy.availability_calendars {
                for (id, start, finish) in [
                    (
                        operator.operator.as_str(),
                        dispatch.departure,
                        dispatch.release,
                    ),
                    (cell.cell.as_str(), dispatch.start, dispatch.finish),
                ] {
                    if calendars.windows(id).is_some_and(|windows| {
                        !windows.iter().any(|window| {
                            start >= window.start_milliseconds && finish <= window.end_milliseconds
                        })
                    }) {
                        return Err(bad(
                            "shared-operator replay crosses a qualified resource calendar gap",
                        ));
                    }
                }
                let delay = timeline
                    .calendar_delay_milliseconds
                    .as_mut()
                    .expect("calendar receipt");
                *delay = sum_time(*delay, dispatch.departure - free[dispatch.operator])?;
            }
            if pooled {
                let usage = &mut timeline.operator_usage[dispatch.operator];
                usage.transfer_milliseconds = sum_time(usage.transfer_milliseconds, travel)?;
                usage.waiting_milliseconds = sum_time(
                    usage.waiting_milliseconds,
                    dispatch.start - dispatch.arrival,
                )?;
                usage.busy_milliseconds = sum_time(
                    usage.busy_milliseconds,
                    sum_time(travel, phase.attended()?)?,
                )?;
                if let Some(delay) = &mut usage.calendar_delay_milliseconds {
                    *delay = sum_time(*delay, dispatch.departure - free[dispatch.operator])?;
                }
                usage.finish_milliseconds = Some(dispatch.release);
                start_floor = dispatch.start;
            }
            free[dispatch.operator] = dispatch.release;
            previous[dispatch.operator] = Some(dispatch.cell);
            ready[dispatch.cell] = dispatch.finish;
            positions[dispatch.cell] += 1;
            timeline.transfer_milliseconds = sum_time(
                timeline.transfer_milliseconds,
                dispatch.arrival - dispatch.departure,
            )?;
            timeline.waiting_milliseconds = sum_time(
                timeline.waiting_milliseconds,
                dispatch.start - dispatch.arrival,
            )?;
            timeline.steps.push(Step {
                operator: pooled.then(|| operator.operator.clone()),
                cell: cell.cell.clone(),
                from_cell: dispatch
                    .previous
                    .map(|index| assignment.cells[index].cell.clone()),
                operation: operation.map(|operation| operation.id.clone()),
                copy: operation.map(|operation| cell.copies[operation.copy]),
                handling_from: handling.from.clone(),
                handling_to: handling.to.clone(),
                departure_milliseconds: dispatch.departure,
                arrival_milliseconds: dispatch.arrival,
                handling_start_milliseconds: dispatch.start,
                setup_start_milliseconds: sum_time(dispatch.start, phase.handling)?,
                operator_release_milliseconds: dispatch.release,
                feed_finish_milliseconds: dispatch.finish,
            });
        }
        timeline.busy_milliseconds = sum_time(
            timeline.transfer_milliseconds,
            sum_time(
                assignment.setup_milliseconds,
                assignment.handling_milliseconds,
            )?,
        )?;
        for (cell, &count) in self.counts.iter().enumerate() {
            let expected = if count == 0 {
                0
            } else {
                trials[cell][count - 1].phases.len()
            };
            if positions[cell] != expected
                || self.finishes[cell] != (count > 0).then_some(ready[cell])
            {
                return Err(bad(
                    "shared-operator replay omits a complete cell phase or final unloading",
                ));
            }
        }
        if self.makespan != self.finishes.iter().flatten().copied().max().unwrap_or(0)
            || self.feed != assignment.scheduled_feed_milliseconds
        {
            return Err(bad(
                "shared-operator replay changes complete allocation finish or feed",
            ));
        }
        for (cell, finish) in assignment.cells.iter_mut().zip(&self.finishes) {
            cell.finish_milliseconds = *finish;
        }
        assignment.makespan_milliseconds = self.makespan;
        Ok(timeline)
    }
}

impl Outcome {
    pub(super) fn report(
        &self,
        plan: &SewPlan,
        cell_plans: &[super::CellPlan],
        cells: &[&Cell],
        baseline: &mut Assignment,
        selected: &mut Assignment,
        trials: &[Vec<Trial>],
    ) -> Result<Report, Refusal> {
        let policy = plan
            .options
            .production
            .as_ref()
            .expect("production caller")
            .parallel
            .as_ref()
            .expect("parallel caller")
            .shared_operator
            .as_ref()
            .expect("shared operator caller");
        Ok(Report {
            schema: if policy.uses_operator_pool() {
                "ftx-sewing-shared-operator/4"
            } else {
                "ftx-sewing-shared-operator/3"
            },
            operator: policy.operator.clone(),
            operators: if policy.uses_operator_pool() {
                policy
                    .operators(cells)
                    .into_iter()
                    .map(|operator| operator.operator)
                    .collect()
            } else {
                Vec::new()
            },
            availability_calendars: policy.availability_calendars.clone(),
            baseline: self
                .baseline
                .apply(plan, cell_plans, cells, baseline, trials)?,
            selected: self
                .selected
                .apply(plan, cell_plans, cells, selected, trials)?,
            baseline_replaced: self.baseline_replaced,
            serial_order_scope: "bounded_joint_operation_order_search/1",
            search_nodes: self.nodes,
            search_complete: self.complete,
            budget_exhausted: self.exhausted,
            physical_timing_validated: false,
        })
    }
}
