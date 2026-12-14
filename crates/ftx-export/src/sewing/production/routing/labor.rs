//! Explicit workers attend complete routed operations. Their travel, waiting, loading, setup,
//! feed and unloading never overlap on the same person, including explicitly owned garment handoffs.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::Refusal;
use ftx_pattern::materials::{Evidence, Source};
use serde::{Deserialize, Serialize};

use super::{
    MAX_EXACT_MILLISECONDS, Policy as RoutePolicy, Task, Timeline as RouteTimeline, TransferPolicy,
    add, calendars, source_valid, window_valid,
};
use crate::sewing::{bad, production::parallel::operator::Transfer, qualified_text};

const MAX_WORKERS: usize = 8;

/// A source-qualified assignment of complete attended operations to explicit physical workers.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// `exclusive_full_operation_attendance/1`, or `eligible_full_operation_attendance/1` for
    /// explicitly interchangeable qualified workers. Feed occupies the worker through unloading.
    pub model: String,
    /// Full effective cell/recipe/timing locks, including every eligible but unused alternative.
    pub cells: BTreeMap<String, String>,
    /// One to eight physical workers. Machine domains are nonempty and disjoint in the exclusive
    /// model; eligible attendance also admits overlapping domains and explicit carrier-only people.
    pub workers: Vec<Worker>,
    /// Evidence for the complete worker assignment, availability and travel protocol.
    pub source: Source,
    /// Complete phase definition, including any explicit ownership of the garment handoff resource.
    pub method: String,
    /// Source applicability conditions, without inferred live worker availability.
    #[serde(default)]
    pub conditions: BTreeMap<String, String>,
    /// Evidence class independent of machine, process, handling and fixture evidence.
    pub evidence: Evidence,
    /// Separate explicit consent for estimated labor and travel observations.
    #[serde(default)]
    pub allow_estimates: bool,
}

/// One person whose complete attended operations and travel are mutually exclusive.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Worker {
    /// Stable physical identity, distinct from cells, other workers and the garment handoff resource.
    pub id: String,
    /// Exactly the configured cells this person may attend. Exclusive mode assigns each cell to
    /// one worker; eligible mode selects one qualified worker for every complete operation.
    /// An eligible carrier owner may list no machines when they own a qualified handoff edge.
    pub cells: Vec<String>,
    /// Optional exact original-operation/cell qualification domain for eligible attendance.
    /// Omission qualifies every admitted operation at the listed cells. Explicit maps cover every
    /// listed cell but may restrict which operations this person can perform there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_cells: Option<BTreeMap<String, Vec<String>>>,
    /// Availability from the common job origin, at most one day.
    pub available_at_milliseconds: u32,
    /// Optional inclusive end, covering travel, waiting, owned handoffs and complete machine attendance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_until_milliseconds: Option<u64>,
    /// Exact travel domain. Carrier owners must include their attended cells and every endpoint
    /// of their owned carriers; additional configured cells need complete qualified travel too.
    /// Non-carriers name exactly their attended cells.
    pub initial_arrival_milliseconds: BTreeMap<String, u32>,
    /// Every directed pair in that travel domain; remaining at a cell requires no travel.
    pub transfers: Vec<Transfer>,
}

/// One exact exclusive worker interval, tied to the canonical routed operation phase boundaries.
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    /// Physical attending worker.
    pub worker: String,
    /// Actual eligible cell selected for this operation.
    pub cell: String,
    /// Previous worker location after an attended operation or an explicitly owned handoff.
    /// Absent for travel from the qualified initial location.
    pub from_cell: Option<String>,
    /// Exact global copy/operation identity from the routed timeline.
    pub operation: String,
    /// Physical garment copy.
    pub copy: usize,
    /// Departure after the previous complete operation/handoff or worker availability start.
    pub departure_milliseconds: u64,
    /// Arrival after explicitly supplied initial or directed travel.
    pub arrival_milliseconds: u64,
    /// Loading starts after worker, garment, machine and fixture availability; waiting holds labor.
    pub loading_start_milliseconds: u64,
    /// Loading completes and setup begins.
    pub setup_start_milliseconds: u64,
    /// Setup completes and fully attended feed begins.
    pub feed_start_milliseconds: u64,
    /// Feed completes and fully attended unloading begins.
    pub feed_finish_milliseconds: u64,
    /// Full unloading completes and this worker may travel to the next cell.
    pub finish_milliseconds: u64,
}

/// One worker's empty approach, waiting and complete source-to-destination garment handoff.
#[derive(Clone, Debug, Serialize)]
pub struct TransferStep {
    /// Explicitly assigned attending worker and separately identified handoff resource.
    pub worker: String,
    /// Exact qualified resource identity from the retained transfer policy.
    pub resource: String,
    /// Physical garment copy and its exact global operation identities.
    pub copy: usize,
    /// Completed global copy/operation at the source.
    pub from_operation: String,
    /// Next global copy/operation at the destination.
    pub to_operation: String,
    /// Previous worker location, absent for travel from the qualified initial location.
    pub from_cell: Option<String>,
    /// Cell where the unloaded garment is collected.
    pub source_cell: String,
    /// Worker and garment both finish at this destination after deposit.
    pub destination_cell: String,
    /// Beginning of exclusive empty approach after the worker's prior activity or shift start.
    pub departure_milliseconds: u64,
    /// Arrival at the source after separately qualified empty travel.
    pub arrival_milliseconds: u64,
    /// Pickup starts after arrival, source unloading and handoff-resource availability.
    pub start_milliseconds: u64,
    /// Complete deposit; no return or second source-to-destination travel is added.
    pub finish_milliseconds: u64,
}

/// Complete exclusive labor use, in the existing routed dispatch order.
#[derive(Clone, Debug, Serialize)]
pub struct Timeline {
    /// Every actual operation once; different workers may overlap in physical time.
    pub steps: Vec<Step>,
    /// Actual worker-owned handoffs in their dispatch order; absent for an independent resource.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfers: Option<Vec<TransferStep>>,
    /// Sum of source-qualified initial and directed worker travel, distinct from garment handoffs.
    pub travel_milliseconds: u64,
    /// Sum of waiting after arrival and before loading or pickup; the person remains occupied.
    pub waiting_milliseconds: u64,
    /// Sum of complete loading, setup, feed and unloading occupancy, excluding travel and waiting.
    pub attended_milliseconds: u64,
    /// Complete pickup/carry/deposit occupancy, excluding the separately counted empty approach.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer_milliseconds: Option<u64>,
    /// Per-person use in authored order, including idle alternatives; eligible or qualified-pool mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_usage: Option<Vec<Usage>>,
}

/// Source-replayed use of one eligible person, separate from aggregate cell work and completion.
#[derive(Clone, Debug, Serialize)]
pub struct Usage {
    /// Exact qualified worker identity.
    pub worker: String,
    /// Complete machine operations assigned to this person.
    pub operations: usize,
    /// Explicitly owned garment handoffs, including supplied zero-duration carrying work.
    pub handoffs: usize,
    /// Initial and directed empty travel, including approach for explicitly owned handoffs.
    pub travel_milliseconds: u64,
    /// Occupied waiting before machine loading or owned pickup.
    pub waiting_milliseconds: u64,
    /// Complete loading, setup, feed and unloading work.
    pub attended_milliseconds: u64,
    /// Explicitly owned pickup/carry/deposit work; zero for an independent handoff resource.
    pub transfer_milliseconds: u64,
    /// First occupied departure, absent only when this person performs no activity.
    pub first_departure_milliseconds: Option<u64>,
    /// Latest complete unloading or deposit, absent only for an idle person.
    pub last_finish_milliseconds: Option<u64>,
}

/// Exact source policy and complete retained baseline/selected worker replay.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// `/1` independent handoffs; `/2` one worker-owned carrier; `/3` eligible attending workers;
    /// `/4` explicitly qualified carrier choices sharing attending-worker identities;
    /// `/5` explicit operation/cell qualifications within eligible worker domains.
    pub schema: &'static str,
    /// Complete admitted worker identities, cell locks, travel evidence and availability windows.
    pub policy: Policy,
    /// Exact source-qualified ownership, phase law, directed durations and resource windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer: Option<TransferPolicy>,
    /// Every explicitly owned carrier in a qualified pool, including unused alternatives.
    /// Each retains its own pickup/deposit law while sharing the named worker's clock and location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owned_transfers: Option<Vec<TransferPolicy>>,
    /// Labor occupancy for the complete baseline, including a searched replacement when necessary.
    pub baseline: Timeline,
    /// Labor occupancy for the selected complete routed execution.
    pub selected: Timeline,
    /// Declared software timing does not establish measured factory labor performance.
    pub physical_labor_validated: bool,
}

#[derive(Clone)]
pub(super) struct State {
    ready: [u64; MAX_WORKERS],
    last: [Option<usize>; MAX_WORKERS],
}

#[derive(Clone, Copy)]
pub(super) struct Arrival {
    worker: usize,
    from: Option<usize>,
    departure: u64,
    pub(super) time: u64,
}

pub(super) struct Compiled {
    policy: Policy,
    cell_ids: Vec<String>,
    /// Original operation identities, independent of copy-scoped execution IDs.
    operation_indices: BTreeMap<String, usize>,
    /// Authored workers for each exact route-operation/cell pair, including unused alternatives.
    operation_workers: Vec<Vec<Vec<usize>>>,
    carrier_ids: Vec<String>,
    transfers: Vec<Option<OwnedTransfer>>,
    pooled: bool,
    qualified_pool: bool,
    initial: Vec<Vec<Option<u64>>>,
    travel: Vec<Vec<Vec<Option<u64>>>>,
    calendars: Vec<Option<Vec<calendars::Window>>>,
}

struct OwnedTransfer {
    policy: TransferPolicy,
    worker: usize,
}

impl Policy {
    pub(super) fn eligible(&self) -> bool {
        self.model == "eligible_full_operation_attendance/1"
    }

    pub(super) fn operation_qualified(&self) -> bool {
        self.workers
            .iter()
            .any(|worker| worker.operation_cells.is_some())
    }
}

impl Usage {
    fn record(
        &mut self,
        arrival: Arrival,
        start: u64,
        finish: u64,
        handoff: bool,
    ) -> Result<(), Refusal> {
        self.travel_milliseconds = add(self.travel_milliseconds, arrival.time - arrival.departure)?;
        self.waiting_milliseconds = add(self.waiting_milliseconds, start - arrival.time)?;
        if handoff {
            self.handoffs += 1;
            self.transfer_milliseconds = add(self.transfer_milliseconds, finish - start)?;
        } else {
            self.operations += 1;
            self.attended_milliseconds = add(self.attended_milliseconds, finish - start)?;
        }
        self.first_departure_milliseconds = Some(
            self.first_departure_milliseconds
                .map_or(arrival.departure, |first| first.min(arrival.departure)),
        );
        self.last_finish_milliseconds = Some(
            self.last_finish_milliseconds
                .map_or(finish, |last| last.max(finish)),
        );
        Ok(())
    }
}

impl Compiled {
    pub(super) fn compile(route: &RoutePolicy) -> Result<Option<Self>, Refusal> {
        let Some(policy) = &route.attending_labor else {
            if route
                .transfer_resources()
                .any(|carrier| carrier.attending_worker.is_some())
            {
                return Err(bad("handoff ownership requires explicit attending labor"));
            }
            return Ok(None);
        };
        if !(policy.model == "exclusive_full_operation_attendance/1" || policy.eligible())
            || policy.workers.is_empty()
            || policy.workers.len() > MAX_WORKERS
            || (!policy.eligible() && policy.workers.len() > route.cells.len())
            || policy.cells != route.cell_locks
            || !source_valid(&policy.source, &policy.method, &policy.conditions)
        {
            return Err(bad(
                "routed attending labor needs a qualified full-operation protocol, exact cell locks and one to eight workers",
            ));
        }
        if policy.evidence == Evidence::Estimate && !policy.allow_estimates {
            return Err(bad(
                "estimated routed attending labor needs its own explicit consent",
            ));
        }
        let cells: BTreeMap<_, _> = route
            .cells
            .iter()
            .enumerate()
            .map(|(index, cell)| (cell.id.as_str(), index))
            .collect();
        let mut assigned = BTreeSet::new();
        let mut workers = BTreeSet::new();
        let transfers = route
            .transfer_resources()
            .map(|carrier| {
                carrier
                    .attending_worker
                    .as_ref()
                    .map(|id| {
                        let worker = policy
                            .workers
                            .iter()
                            .position(|worker| worker.id == *id)
                            .ok_or_else(|| {
                                bad("handoff ownership names an unknown attending worker")
                            })?;
                        Ok(OwnedTransfer {
                            policy: carrier.clone(),
                            worker,
                        })
                    })
                    .transpose()
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        let mut compiled = Self {
            policy: policy.clone(),
            cell_ids: route.cells.iter().map(|cell| cell.id.clone()).collect(),
            operation_indices: route
                .route
                .iter()
                .enumerate()
                .map(|(index, step)| (step.operation.clone(), index))
                .collect(),
            operation_workers: vec![vec![Vec::new(); cells.len()]; route.route.len()],
            carrier_ids: route
                .transfer_resources()
                .map(|carrier| carrier.id.clone())
                .collect(),
            transfers,
            pooled: route.transfer_pool.is_some(),
            qualified_pool: route.qualified_transfer_pool(),
            initial: vec![vec![None; cells.len()]; policy.workers.len()],
            travel: vec![vec![vec![None; cells.len()]; cells.len()]; policy.workers.len()],
            calendars: policy
                .workers
                .iter()
                .map(|worker| {
                    route
                        .availability_calendars
                        .as_ref()
                        .and_then(|calendars| calendars.windows(&worker.id))
                        .map(<[_]>::to_vec)
                })
                .collect(),
        };
        for (index, worker) in policy.workers.iter().enumerate() {
            let owned: BTreeSet<_> = worker.cells.iter().map(String::as_str).collect();
            let visited = if compiled.owns_transfer(index) {
                worker
                    .initial_arrival_milliseconds
                    .keys()
                    .map(String::as_str)
                    .collect::<BTreeSet<_>>()
            } else {
                owned.clone()
            };
            let mut required = owned.clone();
            for carrier in route
                .transfer_resources()
                .filter(|carrier| carrier.attending_worker.as_deref() == Some(worker.id.as_str()))
            {
                for transfer in &carrier.transfers {
                    required.insert(transfer.from.as_str());
                    required.insert(transfer.to.as_str());
                }
            }
            if !qualified_text(&worker.id)
                || !workers.insert(worker.id.as_str())
                || cells.contains_key(worker.id.as_str())
                || route
                    .transfer_resources()
                    .any(|carrier| worker.id == carrier.id)
                || !window_valid(
                    worker.available_at_milliseconds,
                    worker.available_until_milliseconds,
                )
                || (owned.is_empty() && (!policy.eligible() || required.is_empty()))
                || owned.len() != worker.cells.len()
                || owned.len() > cells.len()
                || !required.is_subset(&visited)
                || visited.iter().any(|id| !cells.contains_key(id))
                || worker.initial_arrival_milliseconds.len() != visited.len()
                || worker.transfers.len() != visited.len() * visited.len().saturating_sub(1)
            {
                return Err(bad(
                    "invalid routed worker identity, ownership, availability or complete travel domain",
                ));
            }
            for &id in &owned {
                if !assigned.insert(id) && !policy.eligible() {
                    return Err(bad("routed cells need exactly one attending worker"));
                }
            }
            if let Some(operations) = &worker.operation_cells {
                if !policy.eligible()
                    || operations.is_empty()
                    || operations.len() > route.route.len()
                {
                    return Err(bad(
                        "operation-qualified attendance needs an eligible worker and a nonempty original-operation domain",
                    ));
                }
                let mut qualified_cells = BTreeSet::new();
                for (id, domain) in operations {
                    let Some(&operation) = compiled.operation_indices.get(id) else {
                        return Err(bad("routed worker qualifies an unknown original operation"));
                    };
                    let mut seen = BTreeSet::new();
                    if domain.is_empty() || domain.len() > owned.len() {
                        return Err(bad(
                            "worker operation qualifications need a nonempty cell domain",
                        ));
                    }
                    for cell in domain {
                        if !owned.contains(cell.as_str())
                            || !seen.insert(cell.as_str())
                            || !route.route[operation].cells().any(|id| id == cell)
                        {
                            return Err(bad(
                                "worker operation qualifications must name unique admitted operation/cell pairs within their cell domain",
                            ));
                        }
                        qualified_cells.insert(cell.as_str());
                        compiled.operation_workers[operation][cells[cell.as_str()]].push(index);
                    }
                }
                if qualified_cells != owned {
                    return Err(bad(
                        "worker operation qualifications must cover every declared worker cell",
                    ));
                }
            } else {
                for (operation, step) in route.route.iter().enumerate() {
                    for cell in step.cells().filter(|cell| owned.contains(cell)) {
                        compiled.operation_workers[operation][cells[cell]].push(index);
                    }
                }
            }
            for &id in &visited {
                let Some(&arrival) = worker.initial_arrival_milliseconds.get(id) else {
                    return Err(bad("routed worker omits an explicit initial cell arrival"));
                };
                if arrival > 86_400_000 {
                    return Err(bad("routed initial worker travel exceeds one day"));
                }
                let cell = cells[id];
                compiled.initial[index][cell] = Some(u64::from(arrival));
                compiled.travel[index][cell][cell] = Some(0);
            }
            let mut seen = BTreeSet::new();
            for transfer in &worker.transfers {
                if transfer.from == transfer.to
                    || !visited.contains(transfer.from.as_str())
                    || !visited.contains(transfer.to.as_str())
                    || transfer.milliseconds > 86_400_000
                    || !seen.insert((&transfer.from, &transfer.to))
                {
                    return Err(bad(
                        "routed labor needs every bounded directed travel in its worker's complete visit domain",
                    ));
                }
                compiled.travel[index][cells[transfer.from.as_str()]]
                    [cells[transfer.to.as_str()]] = Some(u64::from(transfer.milliseconds));
            }
        }
        if assigned.len() != cells.len() {
            return Err(bad(
                "routed attending labor must cover every configured cell",
            ));
        }
        for (operation, step) in route.route.iter().enumerate() {
            if step
                .cells()
                .any(|cell| compiled.operation_workers[operation][cells[cell]].is_empty())
            {
                return Err(bad(
                    "routed attending labor must qualify every admitted operation/cell pair",
                ));
            }
        }
        Ok(Some(compiled))
    }

    pub(super) fn initial(&self) -> State {
        State {
            ready: std::array::from_fn(|index| {
                self.policy
                    .workers
                    .get(index)
                    .map_or(0, |worker| u64::from(worker.available_at_milliseconds))
            }),
            last: [None; MAX_WORKERS],
        }
    }

    pub(super) fn workers_for(&self, operation: usize, cell: usize) -> &[usize] {
        &self.operation_workers[operation][cell]
    }

    pub(super) fn worker_id(&self, worker: usize) -> &str {
        &self.policy.workers[worker].id
    }

    fn owns_transfer(&self, worker: usize) -> bool {
        self.transfers
            .iter()
            .flatten()
            .any(|owner| owner.worker == worker)
    }

    pub(super) fn arrival(
        &self,
        state: &State,
        operation: usize,
        cell: usize,
        worker: usize,
    ) -> Result<Option<Arrival>, Refusal> {
        if !self.workers_for(operation, cell).contains(&worker) {
            return Err(bad(
                "routed operation selects an unqualified attending worker",
            ));
        }
        self.worker_arrival(state, worker, cell)
    }

    pub(super) fn transfer_arrival(
        &self,
        state: &State,
        source: usize,
        carrier: usize,
    ) -> Result<Option<Arrival>, Refusal> {
        self.transfers
            .get(carrier)
            .ok_or_else(|| bad("routed labor names an undeclared carrier"))?
            .as_ref()
            .map(|owner| self.worker_arrival(state, owner.worker, source))
            .transpose()
            .map(Option::flatten)
    }

    fn worker_arrival(
        &self,
        state: &State,
        worker: usize,
        cell: usize,
    ) -> Result<Option<Arrival>, Refusal> {
        let from = state.last[worker];
        let departure = state.ready[worker];
        let duration = from
            .map_or(self.initial[worker][cell], |from| {
                self.travel[worker][from][cell]
            })
            .ok_or_else(|| bad("routed worker visit lacks qualified initial or directed travel"))?;
        if duration > MAX_EXACT_MILLISECONDS - departure {
            return Ok(None);
        }
        Ok(Some(Arrival {
            worker,
            from,
            departure,
            time: add(departure, duration)?,
        }))
    }

    pub(super) fn available(&self, arrival: Arrival, finish: u64) -> bool {
        self.policy.workers[arrival.worker]
            .available_until_milliseconds
            .is_none_or(|end| finish <= end)
            && self.calendars[arrival.worker]
                .as_ref()
                .is_none_or(|windows| {
                    windows.iter().any(|window| {
                        arrival.departure >= window.start_milliseconds
                            && finish <= window.end_milliseconds
                    })
                })
    }

    pub(super) fn fit_arrival(
        &self,
        arrival: Arrival,
        earliest: u64,
        duration: u64,
    ) -> Result<Option<(Arrival, u64)>, Refusal> {
        let Some([departure, time, start]) = calendars::fit_departure(
            self.calendars[arrival.worker].as_deref(),
            arrival.departure,
            arrival.time - arrival.departure,
            earliest,
            duration,
        )?
        else {
            return Ok(None);
        };
        let adjusted = Arrival {
            departure,
            time,
            ..arrival
        };
        Ok(self
            .available(adjusted, add(start, duration)?)
            .then_some((adjusted, start)))
    }

    pub(super) fn finish(&self, state: &mut State, arrival: Arrival, cell: usize, finish: u64) {
        state.ready[arrival.worker] = finish;
        state.last[arrival.worker] = Some(cell);
    }

    fn first_arrival(&self, worker: usize) -> Result<u64, Refusal> {
        // A transfer owner may first visit an unowned source. Other workers may first visit any
        // qualified cell, including an unused alternative; this is only a relaxed work bound.
        let travel = self.initial[worker]
            .iter()
            .flatten()
            .copied()
            .min()
            .expect("nonempty worker visit domain");
        add(
            u64::from(self.policy.workers[worker].available_at_milliseconds),
            travel,
        )
    }

    pub(super) fn lower_bound(
        &self,
        tasks: &[Task],
        choices: &[Vec<usize>],
        handoffs: &[Vec<Option<u64>>],
        copies: usize,
    ) -> Result<u64, Refusal> {
        let mut forced = vec![0; self.policy.workers.len()];
        let mut total = 0;
        for domain in choices {
            let minimum = domain
                .iter()
                .map(|&task| {
                    let task = &tasks[task];
                    add(add(task.load, task.feed)?, task.unload)
                })
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .min()
                .expect("nonempty admitted eligible domain")
                * copies as u64;
            if self.policy.eligible() {
                total = add(total, minimum)?;
            }
            let first = &tasks[domain[0]];
            let worker = self.workers_for(first.route, first.cell)[0];
            if domain.iter().all(|&task| {
                let task = &tasks[task];
                let workers = self.workers_for(task.route, task.cell);
                workers.len() == 1 && workers[0] == worker
            }) {
                forced[worker] = add(forced[worker], minimum)?;
            }
        }
        // With carrier alternatives, carrying need not occupy the primary owner at all. Relax
        // their worker contribution to zero; the separate carrier/path bounds still apply.
        if !self.pooled
            && let Some(owner) = self.transfers[0].as_ref()
        {
            let worker = owner.worker;
            for pair in choices.windows(2) {
                // Independent adjacent minima may not form a feasible route. They only relax
                // mandatory carrying work; same-cell alternatives contribute zero.
                let minimum = pair[0]
                    .iter()
                    .flat_map(|&from| {
                        pair[1]
                            .iter()
                            .map(move |&to| handoffs[tasks[from].cell][tasks[to].cell].unwrap_or(0))
                    })
                    .min()
                    .expect("nonempty adjacent route domains");
                forced[worker] = add(forced[worker], minimum * copies as u64)?;
            }
        }
        // Alternative workers need not be used. Relax every domain to the complete pool and
        // every opening to the earliest possible arrival; an idle late worker cannot raise it.
        let mut lower = if self.policy.eligible() && total > 0 {
            let first = (0..self.policy.workers.len())
                .map(|worker| self.first_arrival(worker))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .min()
                .expect("admitted attending workers");
            add(first, total.div_ceil(self.policy.workers.len() as u64))?
        } else {
            0
        };
        for (index, work) in forced.into_iter().enumerate().filter(|&(_, work)| work > 0) {
            lower = lower.max(add(self.first_arrival(index)?, work)?);
        }
        Ok(lower)
    }

    fn timeline(&self, route: &RouteTimeline) -> Result<Timeline, Refusal> {
        let mut state = self.initial();
        let owned = self.transfers.iter().any(Option::is_some);
        let mut out = Timeline {
            steps: Vec::with_capacity(route.operations.len()),
            transfers: owned.then(Vec::new),
            travel_milliseconds: 0,
            waiting_milliseconds: 0,
            attended_milliseconds: 0,
            transfer_milliseconds: owned.then_some(0),
            worker_usage: (self.policy.eligible() || self.qualified_pool).then(|| {
                self.policy
                    .workers
                    .iter()
                    .map(|worker| Usage {
                        worker: worker.id.clone(),
                        operations: 0,
                        handoffs: 0,
                        travel_milliseconds: 0,
                        waiting_milliseconds: 0,
                        attended_milliseconds: 0,
                        transfer_milliseconds: 0,
                        first_departure_milliseconds: None,
                        last_finish_milliseconds: None,
                    })
                    .collect()
            }),
        };
        let mut transfers = route.transfers.iter().peekable();
        let mut transfer_ready: Vec<_> = self
            .transfers
            .iter()
            .map(|owner| {
                owner
                    .as_ref()
                    .map_or(0, |owner| u64::from(owner.policy.available_at_milliseconds))
            })
            .collect();
        for operation in &route.operations {
            let route_index = *self
                .operation_indices
                .get(&operation.operation_id)
                .ok_or_else(|| bad("routed labor replay names an unknown original operation"))?;
            let cell = self
                .cell_ids
                .iter()
                .position(|id| *id == operation.cell)
                .ok_or_else(|| bad("routed labor replay names an unknown cell"))?;
            let transfer = if transfers.peek().is_some_and(|transfer| {
                transfer.copy == operation.copy && transfer.to_operation == operation.operation_id
            }) {
                transfers.next()
            } else {
                None
            };
            if let Some(transfer) = transfer {
                let carrier = if self.pooled {
                    self.carrier_ids
                        .iter()
                        .position(|id| transfer.resource.as_deref() == Some(id.as_str()))
                        .ok_or_else(|| bad("routed labor replay changes its selected carrier"))?
                } else {
                    if transfer.resource.is_some() {
                        return Err(bad("single-carrier labor replay adds a pooled identity"));
                    }
                    0
                };
                if let Some(owner) = &self.transfers[carrier] {
                    let policy = &owner.policy;
                    let source = self
                        .cell_ids
                        .iter()
                        .position(|id| *id == transfer.from)
                        .ok_or_else(|| bad("worker handoff names an unknown source cell"))?;
                    let previous = route
                        .operations
                        .iter()
                        .find(|previous| {
                            previous.copy == operation.copy
                                && previous.operation_id == transfer.from_operation
                        })
                        .ok_or_else(|| {
                            bad("worker handoff omits its completed source operation")
                        })?;
                    let duration = policy
                        .transfers
                        .iter()
                        .find(|row| row.from == transfer.from && row.to == transfer.to)
                        .ok_or_else(|| {
                            bad("worker handoff omits its qualified carrying duration")
                        })?;
                    let initial_arrival = self
                        .transfer_arrival(&state, source, carrier)?
                        .ok_or_else(|| bad("retained handoff has no available worker approach"))?;
                    let Some((arrival, start)) = self.fit_arrival(
                        initial_arrival,
                        transfer.start_milliseconds,
                        u64::from(duration.milliseconds),
                    )?
                    else {
                        return Err(bad(
                            "worker handoff cannot fit its retained availability calendar",
                        ));
                    };
                    if transfer.from != previous.cell
                        || transfer.to != operation.cell
                        || transfer.start_milliseconds
                            < arrival
                                .time
                                .max(previous.finish_milliseconds)
                                .max(transfer_ready[carrier])
                        || transfer.finish_milliseconds
                            != add(
                                transfer.start_milliseconds,
                                u64::from(duration.milliseconds),
                            )?
                        || operation.loading_start_milliseconds < transfer.finish_milliseconds
                        || start != transfer.start_milliseconds
                        || !self.available(arrival, transfer.finish_milliseconds)
                        || policy
                            .available_until_milliseconds
                            .is_some_and(|end| transfer.finish_milliseconds > end)
                    {
                        return Err(bad(
                            "worker handoff violates source, exclusive occupancy or availability",
                        ));
                    }
                    out.travel_milliseconds =
                        add(out.travel_milliseconds, arrival.time - arrival.departure)?;
                    out.waiting_milliseconds = add(
                        out.waiting_milliseconds,
                        transfer.start_milliseconds - arrival.time,
                    )?;
                    let total = out
                        .transfer_milliseconds
                        .as_mut()
                        .expect("owned transfer total");
                    *total = add(
                        *total,
                        transfer.finish_milliseconds - transfer.start_milliseconds,
                    )?;
                    out.transfers
                        .as_mut()
                        .expect("owned transfer replay")
                        .push(TransferStep {
                            worker: self.policy.workers[arrival.worker].id.clone(),
                            resource: policy.id.clone(),
                            copy: operation.copy,
                            from_operation: previous.id.clone(),
                            to_operation: operation.id.clone(),
                            from_cell: arrival.from.map(|cell| self.cell_ids[cell].clone()),
                            source_cell: transfer.from.clone(),
                            destination_cell: transfer.to.clone(),
                            departure_milliseconds: arrival.departure,
                            arrival_milliseconds: arrival.time,
                            start_milliseconds: transfer.start_milliseconds,
                            finish_milliseconds: transfer.finish_milliseconds,
                        });
                    if let Some(usage) = &mut out.worker_usage {
                        usage[arrival.worker].record(
                            arrival,
                            transfer.start_milliseconds,
                            transfer.finish_milliseconds,
                            true,
                        )?;
                    }
                    self.finish(&mut state, arrival, cell, transfer.finish_milliseconds);
                    transfer_ready[carrier] = transfer.finish_milliseconds;
                }
            }
            let worker = if self.policy.eligible() {
                self.workers_for(route_index, cell)
                    .iter()
                    .copied()
                    .find(|&worker| {
                        operation.attending_worker.as_deref() == Some(self.worker_id(worker))
                    })
                    .ok_or_else(|| {
                        bad("routed labor replay omits or changes its qualified chosen worker")
                    })?
            } else {
                if operation.attending_worker.is_some() {
                    return Err(bad(
                        "exclusive routed labor cannot change its cell ownership",
                    ));
                }
                self.workers_for(route_index, cell)[0]
            };
            let initial_arrival = self
                .arrival(&state, route_index, cell, worker)?
                .ok_or_else(|| bad("retained routed operation has no available worker approach"))?;
            let duration = operation
                .finish_milliseconds
                .checked_sub(operation.loading_start_milliseconds)
                .ok_or_else(|| bad("routed operation has reversed occupancy"))?;
            let Some((arrival, start)) = self.fit_arrival(
                initial_arrival,
                operation.loading_start_milliseconds,
                duration,
            )?
            else {
                return Err(bad(
                    "routed operation cannot fit its retained worker calendar",
                ));
            };
            let phases = [
                arrival.time,
                operation.loading_start_milliseconds,
                operation.setup_start_milliseconds,
                operation.feed_start_milliseconds,
                operation.feed_finish_milliseconds,
                operation.finish_milliseconds,
            ];
            if phases.windows(2).any(|pair| pair[0] > pair[1])
                || start != operation.loading_start_milliseconds
                || !self.available(arrival, operation.finish_milliseconds)
            {
                return Err(bad(
                    "routed operation violates exclusive worker occupancy or availability",
                ));
            }
            out.travel_milliseconds =
                add(out.travel_milliseconds, arrival.time - arrival.departure)?;
            out.waiting_milliseconds = add(
                out.waiting_milliseconds,
                operation.loading_start_milliseconds - arrival.time,
            )?;
            out.attended_milliseconds = add(
                out.attended_milliseconds,
                operation.finish_milliseconds - operation.loading_start_milliseconds,
            )?;
            out.steps.push(Step {
                worker: self.policy.workers[arrival.worker].id.clone(),
                cell: operation.cell.clone(),
                from_cell: arrival.from.map(|cell| self.cell_ids[cell].clone()),
                operation: operation.id.clone(),
                copy: operation.copy,
                departure_milliseconds: arrival.departure,
                arrival_milliseconds: arrival.time,
                loading_start_milliseconds: operation.loading_start_milliseconds,
                setup_start_milliseconds: operation.setup_start_milliseconds,
                feed_start_milliseconds: operation.feed_start_milliseconds,
                feed_finish_milliseconds: operation.feed_finish_milliseconds,
                finish_milliseconds: operation.finish_milliseconds,
            });
            if let Some(usage) = &mut out.worker_usage {
                usage[arrival.worker].record(
                    arrival,
                    operation.loading_start_milliseconds,
                    operation.finish_milliseconds,
                    false,
                )?;
            }
            self.finish(&mut state, arrival, cell, operation.finish_milliseconds);
        }
        if transfers.next().is_some() {
            return Err(bad("routed labor replay left an unmatched garment handoff"));
        }
        Ok(out)
    }

    pub(super) fn report(
        &self,
        baseline: &RouteTimeline,
        selected: &RouteTimeline,
    ) -> Result<Report, Refusal> {
        Ok(Report {
            schema: if self.policy.operation_qualified() {
                "ftx-sewing-attending-labor/5"
            } else if self.qualified_pool {
                "ftx-sewing-attending-labor/4"
            } else if self.policy.eligible() {
                "ftx-sewing-attending-labor/3"
            } else if self.transfers[0].is_some() {
                "ftx-sewing-attending-labor/2"
            } else {
                "ftx-sewing-attending-labor/1"
            },
            policy: self.policy.clone(),
            transfer: self.transfers[0].as_ref().map(|owner| owner.policy.clone()),
            owned_transfers: self.qualified_pool.then(|| {
                self.transfers
                    .iter()
                    .flatten()
                    .map(|owner| owner.policy.clone())
                    .collect()
            }),
            baseline: self.timeline(baseline)?,
            selected: self.timeline(selected)?,
            physical_labor_validated: false,
        })
    }
}
