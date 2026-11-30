//! Synthetic specialist cells exercise actual operation routing, not physical factory qualification.

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode, receipt::sha256_hex};
use ftx_export::sewing::{
    SewOptions, SewPlan, SewingMachine, SewingQualification,
    production::{parallel::operator, workholding},
    program::SewProgram,
};
use ftx_pattern::Pattern;
use ftx_pattern::material_catalog::Selection;
use ftx_pattern::materials::Catalog;
use serde_json::{Value, json};

#[path = "sewing_routing/bounded_staging.rs"]
mod bounded_staging;
#[path = "sewing_routing/eligible_labor.rs"]
mod eligible_labor;
#[path = "sewing_routing/selection_cost.rs"]
mod selection_cost;
#[path = "sewing_routing/transfer_pool.rs"]
mod transfer_pool;

fn source(id: &str) -> Value {
    json!({"reference":format!("test:routing-{id}"),"accessed_on":"2026-10-27",
        "note":"Invented software inputs; no measured process, factory timing or seam-quality claim"})
}

fn refresh_locks(options: &mut Value) {
    for cell in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        let machine: SewingMachine =
            serde_json::from_value(cell["configuration"]["machine"].clone()).unwrap();
        let hash = workholding::machine_sha256(&machine).unwrap();
        let qualifications: Vec<SewingQualification> =
            serde_json::from_value(cell["configuration"]["qualifications"].clone()).unwrap();
        let refs: BTreeMap<_, _> = cell["configuration"]["recipes"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, recipe)| {
                let qualification = qualifications
                    .iter()
                    .find(|q| recipe["needle"] == q.needle && recipe["thread"] == q.thread)
                    .unwrap();
                (
                    id.clone(),
                    json!([{"id":qualification.id,
                        "sha256":workholding::qualification_sha256(qualification).unwrap()}]),
                )
            })
            .collect();
        cell["configuration"]["machine_sha256"] = json!(hash);
        cell["configuration"]["qualification_refs"] = json!(refs);
        cell["handling"]["machine_sha256"] = json!(hash);
        cell["handling"]["qualifications"] = json!(refs);
        if let Some(holding) = cell.get_mut("workholding") {
            holding["machine_sha256"] = json!(hash);
            holding["qualifications"] = json!(refs);
        }
    }
    refresh_cell_locks(options);
}

fn refresh_cell_locks(options: &mut Value) {
    let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
    let locks: BTreeMap<_, _> = typed
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap()
        .cells
        .iter()
        .map(|cell| {
            (
                cell.id.clone(),
                operator::cell_sha256(cell, &typed).unwrap(),
            )
        })
        .collect();
    options["production"]["routing"]["cell_locks"] = json!(locks);
}

fn fixture(copies: usize) -> (Pattern, Value) {
    let pattern = Pattern::new(
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-sewing-pattern.json"
        ))
        .unwrap(),
    );
    let mut options: Value = serde_json::from_str(include_str!(
        "../../../examples/sewing-handling-options.json"
    ))
    .unwrap();
    let mut cells = Vec::new();
    for (index, operation) in ["join", "reinforce"].into_iter().enumerate() {
        let id = ["cell-a", "cell-b"][index];
        let machine_id = format!("synthetic-specialist-{id}");
        let needle = format!("needle-{id}");
        let thread = format!("thread-{id}");
        let pitch = [2.5, 5.0][index];
        let mut machine = options["machine"].clone();
        machine["id"] = json!(machine_id);
        machine["stitch_mm"] = json!([[2.0, 3.0], [4.0, 6.0]][index]);
        let mut qualification = options["qualifications"][index].clone();
        qualification["id"] = json!(format!("qualified-{operation}"));
        qualification["machine"] = json!(machine_id);
        qualification["needle"] = json!(needle);
        qualification["thread"] = json!(thread);
        qualification["stitch_mm"] = machine["stitch_mm"].clone();
        cells.push(json!({
            "id":id,"available_at_milliseconds":0,
            "configuration":{"machine":machine,"machine_sha256":"",
                "qualifications":[qualification],"qualification_refs":{},
                "recipes":{operation:{"id":format!("recipe-{operation}"),"needle":needle,
                    "thread":thread,"max_stitch_mm":pitch,"stitches_per_minute":600.0}}},
            "ordering":{"objective":"minimize_production_time","max_search_nodes":100,
                "initial_setup":{"needle":needle,"thread":"idle"},
                "setup_times":{"machine":machine_id,"source":source(id),
                    "method":"Synthetic setup changes, separate from loading, unloading and feed",
                    "conditions":{},"evidence":"estimate","allow_estimates":true,
                    "transitions":[{"from":{"needle":needle,"thread":"idle"},
                        "to":{"needle":needle,"thread":thread},"milliseconds":([1000,500][index])}]}},
            "handling":{"model":"serial_operation_transitions/1","machine_sha256":"",
                "qualifications":{},"initial_milliseconds":{operation:100},
                "final_milliseconds":{operation:200},"transitions":[],"source":source(id),
                "method":"Full loading and unloading around each separate routed operation",
                "conditions":{},"evidence":"estimate","allow_estimates":true}
        }));
    }
    // This header is a source template, not an all-capable qualified production machine.
    options["qualifications"] = json!([]);
    options["production"] = json!({"production_copies":copies,
        "ordering":{"objective":"minimize_setup_changes","max_search_nodes":1},
        "routing":{"model":"fixed_operation_route/1","objective":"minimize_makespan",
            "time_basis":"ceil_operation_feed_milliseconds/1","protocol":"unloaded_between_operations/1",
            "independence":"independent_attended_cells_and_transfer_resource/1",
            "max_search_nodes":10000,"staging_capacity":copies,"cells":cells,"cell_locks":{},
            "route":[{"operation":"join","cell":"cell-a"},{"operation":"reinforce","cell":"cell-b"}],
            "transfer":{"id":"handoff-worker","model":"serialized_unloaded_handoffs/1",
                "available_at_milliseconds":0,
                "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":700}],
                "source":source("handoff"),"method":"One exclusive handoff worker; every row includes positioning, pickup, movement and deposit, outside cell loading and unloading",
                "conditions":{},"evidence":"estimate","allow_estimates":true},
            "source":source("complete-route"),
            "method":"Independent machine and dedicated attending worker per cell, complete unloaded staging slots and one separate shared handoff worker",
            "conditions":{},"evidence":"estimate","allow_estimates":true}
    });
    refresh_locks(&mut options);
    (pattern, options)
}

fn build(pattern: &Pattern, options: Value) -> Result<SewPlan, Refusal> {
    SewPlan::build(pattern, &serde_json::from_value(options).unwrap())
}

fn availability_calendars(mut options: Value, resources: Value) -> Value {
    options["production"]["routing"]["availability_calendars"] = json!({
        "model":"nonpreemptive_resource_windows/1", "resources":resources,
        "source":source("availability-calendars"),
        "method":"Invented finite resource windows containing complete nonpreemptive occupancy; setup and location persist across inactive gaps",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
    options
}

fn copy_windows(mut options: Value, copies: Value) -> Value {
    options["production"]["routing"]["copy_windows"] = json!({
        "model":"explicit_copy_release_and_completion/1", "copies":copies,
        "source":source("copy-arrivals-and-waiting"),
        "method":"Invented unloaded kit availability and waiting at every eligible first cell before route entry; deadlines are authored order requirements",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
    options
}

#[test]
fn routed_copy_windows_preserve_omitted_bytes_and_unconstrained_execution() {
    let (pattern, raw) = fixture(2);
    let old = SewProgram::build(&pattern, &serde_json::from_value(raw.clone()).unwrap()).unwrap();
    let original = serde_json::to_string(&old).unwrap();
    assert!(
        old.plan
            .options
            .production
            .as_ref()
            .unwrap()
            .routing
            .as_ref()
            .unwrap()
            .copy_windows
            .is_none()
    );
    let mut omitted = raw.clone();
    omitted["production"]["routing"]["copy_windows"] = Value::Null;
    assert_eq!(
        original,
        serde_json::to_string(
            &SewProgram::build(&pattern, &serde_json::from_value(omitted).unwrap()).unwrap()
        )
        .unwrap()
    );
    let options = copy_windows(
        raw,
        json!([
            {"copy":1,"available_at_milliseconds":0},
            {"copy":0,"available_at_milliseconds":0}
        ]),
    );
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(options.clone()).unwrap()).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    let old_route = old
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(program.plan.schema, "ftx-sewing-plan/31");
    assert_eq!(production.schema, "ftx-sewing-production/19");
    assert_eq!(route.schema, "ftx-sewing-routing/14");
    assert_eq!(
        serde_json::to_value(&route.selected).unwrap(),
        serde_json::to_value(&old_route.selected).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&old_route.baseline).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&program.stitches).unwrap(),
        serde_json::to_value(&old.stitches).unwrap()
    );
    let windows = route.copy_windows.as_ref().unwrap();
    assert_eq!(windows.schema, "ftx-sewing-copy-windows/1");
    assert_eq!(
        serde_json::to_value(&windows.policy).unwrap(),
        options["production"]["routing"]["copy_windows"]
    );
    assert_eq!(windows.policy.copies[0].copy, 1);
    assert_eq!(
        windows
            .selected
            .iter()
            .map(|row| row.copy)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    for row in &windows.selected {
        assert_eq!(row.first_cell, "cell-a");
        assert_eq!(row.available_at_milliseconds, 0);
        assert_eq!(row.waiting_milliseconds, row.loading_start_milliseconds);
        let value = serde_json::to_value(row).unwrap();
        assert!(value.get("complete_by_milliseconds").is_none());
        assert!(value.get("deadline_slack_milliseconds").is_none());
    }
    assert_eq!(
        serde_json::to_string(&program).unwrap(),
        serde_json::to_string(&SewProgram::build(&pattern, &program.plan.options).unwrap())
            .unwrap()
    );
}

#[test]
fn routed_copy_windows_reorder_staggered_arrivals_and_urgent_garments() {
    let (pattern, raw) = fixture(2);
    let original = build(&pattern, raw.clone()).unwrap();
    let old_route = original
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(old_route.selected.operations[0].copy, 0);
    let options = copy_windows(
        raw,
        json!([
            {"copy":1,"available_at_milliseconds":0,"complete_by_milliseconds":8800},
            {"copy":0,"available_at_milliseconds":6000,"complete_by_milliseconds":20000}
        ]),
    );
    let program = SewProgram::build(&pattern, &serde_json::from_value(options).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(route.baseline_replaced && route.search_complete);
    assert_eq!(route.selected.operations[0].copy, 1);
    assert_eq!(route.selected.makespan_milliseconds, 13300);
    assert_eq!(program.stitches.len(), 120);
    assert_eq!(route.selected.scheduled_feed_milliseconds, 12000);
    let windows = route.copy_windows.as_ref().unwrap();
    let late = &windows.selected[0];
    let urgent = &windows.selected[1];
    assert_eq!(
        (late.loading_start_milliseconds, late.finish_milliseconds),
        (6000, 13300)
    );
    assert_eq!(late.deadline_slack_milliseconds, Some(6700));
    assert_eq!(
        (
            urgent.loading_start_milliseconds,
            urgent.finish_milliseconds
        ),
        (0, 8800)
    );
    assert_eq!(urgent.deadline_slack_milliseconds, Some(0));
    assert_eq!(
        serde_json::to_value(&windows.baseline).unwrap(),
        serde_json::to_value(&windows.selected).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
    assert!(!program.plan.hardware_execution_authorized && !route.physical_routing_validated);
}

#[test]
fn routed_copy_deadlines_include_final_unloading_and_keep_exact_large_clocks() {
    let (pattern, raw) = fixture(1);
    const MAX: u64 = 9_007_199_254_740_991;
    for release in [0, 6000, MAX - 8800] {
        let finish = release + 8800;
        let options = copy_windows(
            raw.clone(),
            json!([
                {"copy":0,"available_at_milliseconds":release,"complete_by_milliseconds":finish}
            ]),
        );
        let plan = build(&pattern, options.clone()).unwrap();
        let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
        let row = &route.copy_windows.as_ref().unwrap().selected[0];
        assert_eq!(row.loading_start_milliseconds, release);
        assert_eq!(row.finish_milliseconds, finish);
        assert_eq!(row.deadline_slack_milliseconds, Some(0));
        assert_eq!(
            route
                .selected
                .operations
                .last()
                .unwrap()
                .feed_finish_milliseconds,
            finish - 200
        );
        let mut missed = options;
        missed["production"]["routing"]["copy_windows"]["copies"][0]["complete_by_milliseconds"] =
            json!(finish - 1);
        assert_eq!(
            build(&pattern, missed).unwrap_err().code,
            RefusalCode::NotConverged
        );
    }
}

#[test]
fn routed_copy_deadlines_preserve_complete_capped_schedules_and_unresolved_search() {
    let (pattern, raw) = fixture(2);
    let mut urgent = copy_windows(
        raw.clone(),
        json!([
            {"copy":0,"available_at_milliseconds":0},
            {"copy":1,"available_at_milliseconds":0,"complete_by_milliseconds":8800}
        ]),
    );
    urgent["production"]["routing"]["max_search_nodes"] = json!(4);
    let error = build(&pattern, urgent.clone()).unwrap_err();
    assert_eq!(error.code, RefusalCode::NotConverged);
    assert!(
        error
            .message
            .contains("does not establish unrestricted production infeasibility")
    );
    urgent["production"]["routing"]["max_search_nodes"] = json!(10000);
    let plan = build(&pattern, urgent).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced);
    assert_eq!(
        route.copy_windows.as_ref().unwrap().selected[1].finish_milliseconds,
        8800
    );

    let mut feasible = copy_windows(
        raw,
        json!([
            {"copy":0,"available_at_milliseconds":0,"complete_by_milliseconds":8800},
            {"copy":1,"available_at_milliseconds":0}
        ]),
    );
    feasible["production"]["routing"]["max_search_nodes"] = json!(4);
    let plan = build(&pattern, feasible).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.budget_exhausted && !route.search_complete && !route.optimality_proven);
    assert!(!route.baseline_replaced);
    assert_eq!(
        (route.search_nodes, route.replay_operations, route.work_used),
        (4, 8, 12)
    );
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(route.selected.makespan_milliseconds, 12600);
    assert_eq!(route.copy_windows.as_ref().unwrap().selected.len(), 2);

    let (pattern, raw) = fixture(1);
    let impossible = copy_windows(
        raw,
        json!([
            {"copy":0,"available_at_milliseconds":100,"complete_by_milliseconds":6699}
        ]),
    );
    let error = build(&pattern, impossible).unwrap_err();
    assert_eq!(error.code, RefusalCode::NotConverged);
    assert!(
        error
            .message
            .contains("mandatory loading, feed and unloading")
    );
}

#[test]
fn routed_deadline_search_recovers_an_urgent_last_garment_with_one_alternative_path() {
    let (pattern, raw) = fixture(6);
    let windows: Vec<_> = (0..6)
        .rev()
        .map(|copy| {
            json!({"copy":copy,"available_at_milliseconds":0,
                "complete_by_milliseconds":(copy == 5).then_some(8800)})
        })
        .collect();
    let mut options = copy_windows(raw, json!(windows));
    // Five two-stage jobs plus the first missed loading use eleven copy-major seed attempts.
    // Only twelve further attempts remain, exactly enough for one complete six-garment dispatch.
    options["production"]["routing"]["max_search_nodes"] = json!(23);
    let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(route.baseline_replaced && route.budget_exhausted);
    assert!(!route.search_complete && !route.optimality_proven);
    assert_eq!(route.search_nodes, 23);
    assert_eq!(route.selected.operations.len(), 12);
    assert_eq!(route.selected.operations[0].copy, 5);
    assert_eq!(
        route.copy_windows.as_ref().unwrap().selected[5].deadline_slack_milliseconds,
        Some(0)
    );
    assert_eq!(program.stitches.len(), 360);

    options["production"]["routing"]["max_search_nodes"] = json!(22);
    assert_eq!(
        build(&pattern, options).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn soft_delivery_targets_recover_a_late_order_and_preserve_the_capped_incumbent() {
    let (pattern, raw) = fixture(2);
    let mut options = copy_windows(
        raw,
        json!([
            {"copy":1,"available_at_milliseconds":0,"due_at_milliseconds":8000},
            {"copy":0,"available_at_milliseconds":0}
        ]),
    );
    options["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let score = route.maximum_tardiness.as_ref().unwrap();
    assert_eq!(
        (score.baseline_milliseconds, score.selected_milliseconds),
        (4600, 800)
    );
    assert!(score.optimality_proven && !score.lower_bound_attained);
    let rows = &route.copy_windows.as_ref().unwrap().selected;
    assert_eq!(rows[0].tardiness_milliseconds, None);
    assert_eq!(rows[1].tardiness_milliseconds, Some(800));
    assert_eq!(rows[1].finish_milliseconds, 8800);
    assert_eq!(route.selected.operations[0].copy, 1);
    assert_eq!(program.stitches.len(), 120);
    let replay = SewProgram::build(&pattern, &program.plan.options).unwrap();
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(replay).unwrap()
    );

    options["production"]["routing"]["max_search_nodes"] = json!(4);
    let capped = build(&pattern, options.clone()).unwrap();
    let route = capped
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(route.budget_exhausted);
    let score = route.maximum_tardiness.as_ref().unwrap();
    assert_eq!(score.selected_milliseconds, 4600);
    assert!(!score.optimality_proven);

    options["production"]["routing"]["max_search_nodes"] = json!(10000);
    options["production"]["routing"]["copy_windows"]["copies"][1]["complete_by_milliseconds"] =
        json!(8800);
    let constrained = build(&pattern, options.clone()).unwrap();
    let route = constrained
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(
        route
            .maximum_tardiness
            .as_ref()
            .unwrap()
            .selected_milliseconds,
        4600
    );
    assert_eq!(
        route.copy_windows.as_ref().unwrap().selected[0].deadline_slack_milliseconds,
        Some(0)
    );
    options["production"]["routing"]["objective"] = json!("minimize_makespan");
    assert!(
        build(&pattern, options.clone())
            .unwrap_err()
            .message
            .contains("due times")
    );
    options["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    let target = &mut options["production"]["routing"]["copy_windows"]["copies"][0];
    target["available_at_milliseconds"] = json!(500);
    target["due_at_milliseconds"] = json!(0);
    let past_due = build(&pattern, options.clone()).unwrap();
    let route = past_due
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let late = &route.copy_windows.as_ref().unwrap().selected[1];
    assert_eq!(late.tardiness_milliseconds, Some(late.finish_milliseconds));
    assert!(late.loading_start_milliseconds >= 500);

    options["production"]["routing"]["copy_windows"]["copies"][0]["due_at_milliseconds"] =
        json!(9_007_199_254_740_992_u64);
    assert!(build(&pattern, options.clone()).is_err());
    options["production"]["routing"]["copy_windows"]["copies"][0]["due_at_milliseconds"] =
        Value::Null;
    assert!(
        build(&pattern, options)
            .unwrap_err()
            .message
            .contains("due times")
    );
}

#[test]
fn eligible_delivery_tardiness_agrees_with_independent_deadline_enumeration() {
    let (pattern, raw) = eligible_fixture(2);
    for due in [[0_u64, 6000], [9000, 5000], [9300, 7000], [50000, 50000]] {
        // A worst delay of T is achievable precisely when every final unload can meet due + T.
        // The independent enumerator visits every cell assignment and legal copy interleaving.
        let mut lo = 0;
        let mut hi = 20000;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if independently_enumerated_window_finish([0, 0], due.map(|t| Some(t + mid))).is_some()
            {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let mut input = copy_windows(
            raw.clone(),
            json!([
                {"copy":0,"available_at_milliseconds":0,"due_at_milliseconds":due[0]},
                {"copy":1,"available_at_milliseconds":0,"due_at_milliseconds":due[1]}
            ]),
        );
        input["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
        let result = build(&pattern, input).unwrap();
        let route = result
            .production
            .as_ref()
            .unwrap()
            .routing
            .as_ref()
            .unwrap();
        let result = route.maximum_tardiness.as_ref().unwrap();
        assert_eq!(result.selected_milliseconds, lo);
        assert!(result.lower_bound_milliseconds <= lo && result.optimality_proven);
        assert_eq!(
            result.lower_bound_attained,
            result.lower_bound_milliseconds == lo
        );
        assert!(route.search_complete);
    }
}

fn delivery_selection() -> (Pattern, Value) {
    let (pattern, mut request) = route_selection();
    let options = copy_windows(
        request["options"].clone(),
        json!([
            {"copy":1,"available_at_milliseconds":0,"due_at_milliseconds":8000},
            {"copy":0,"available_at_milliseconds":0}
        ]),
    );
    request["options"] = options;
    let windows = request["options"]["production"]["routing"]["copy_windows"].clone();
    request["options"]["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    let candidate = &mut request["route_candidates"][0]["routing"];
    candidate["objective"] = json!("minimize_maximum_tardiness");
    candidate["copy_windows"] = windows;
    request["objective"] = json!("minimize_maximum_tardiness_milliseconds");
    (pattern, request)
}

#[test]
fn delivery_selection_chooses_actual_delay_and_replays_the_winning_complete_route() {
    use ftx_export::sewing_selection::{Request, select_json};

    let (pattern, raw) = delivery_selection();
    let request: Request = serde_json::from_value(raw.clone()).unwrap();
    let original = serde_json::to_value(&request).unwrap();
    let report = request.select(&pattern).unwrap();
    assert_eq!(report.schema, "ftx-sewing-selection-report/10");
    assert_eq!(
        report.selected_route.as_deref(),
        Some("available-specialists")
    );
    assert_eq!(report.trials[0].maximum_tardiness_milliseconds, Some(12800));
    assert_eq!(report.trials[1].maximum_tardiness_milliseconds, Some(1300));
    assert_eq!(report.selected_maximum_tardiness_milliseconds, Some(1300));
    assert!(report.selected_objective_seconds.is_none());
    assert!(report.selected_scheduled_feed_milliseconds.is_none());
    assert!(report.selected_thread_order_cost.is_none());
    assert!(report.search_complete && report.optimality_proven);
    for trial in &report.trials {
        assert_eq!(trial.tardiness_optimality_proven, Some(true));
        assert!(trial.ordering_optimality_proven.is_none());
        assert!(trial.feed_optimality_proven.is_none());
    }
    let plan = report.selected_plan.as_ref().unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 13100);
    assert_eq!(
        route.copy_windows.as_ref().unwrap().selected[1].finish_milliseconds,
        9300
    );
    let replay = SewProgram::build(&pattern, &plan.options).unwrap();
    assert_eq!(replay.stitches.len(), 130);
    assert_eq!(
        serde_json::to_value(&replay.plan).unwrap(),
        serde_json::to_value(plan).unwrap()
    );
    let portable: Value =
        serde_json::from_str(&select_json(&pattern.raw().to_string(), &raw.to_string()).unwrap())
            .unwrap();
    assert_eq!(portable["report"], serde_json::to_value(report).unwrap());
    let options: SewOptions =
        serde_json::from_str(portable["selected_options_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(SewProgram::build(&pattern, &options).unwrap()).unwrap(),
        serde_json::to_value(replay).unwrap()
    );
    assert_eq!(serde_json::to_value(request).unwrap(), original);
}

#[test]
fn delivery_selection_preserves_promises_source_policy_and_canonical_copy_identity() {
    use ftx_export::sewing_selection::Request;

    let (pattern, original) = delivery_selection();
    let mut reordered = original.clone();
    reordered["route_candidates"][0]["routing"]["copy_windows"]["copies"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let report = serde_json::from_value::<Request>(reordered)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(report.selected_maximum_tardiness_milliseconds, Some(1300));
    for (pointer, replacement) in [
        ("/copies/0/due_at_milliseconds", json!(9000)),
        ("/copies/0/available_at_milliseconds", json!(1)),
        ("/copies/0/complete_by_milliseconds", json!(15000)),
        ("/source/note", json!("Changed waiting qualification")),
        ("/method", json!("Different unloaded waiting protocol")),
        ("/allow_estimates", json!(false)),
    ] {
        let mut changed = original.clone();
        let windows = &mut changed["route_candidates"][0]["routing"]["copy_windows"];
        if pointer == "/copies/0/complete_by_milliseconds" {
            windows["copies"][0]["complete_by_milliseconds"] = replacement;
        } else {
            *windows.pointer_mut(pointer).unwrap() = replacement;
        }
        let refusal = serde_json::from_value::<Request>(changed)
            .unwrap()
            .select(&pattern)
            .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::InvalidDocument);
        assert!(
            refusal.message.contains("same source-qualified copy"),
            "{pointer}: {}",
            refusal.message
        );
    }
    for (schema, objective) in [
        ("ftx-sewing-selection/6", "minimize_parallel_makespan"),
        (
            "ftx-sewing-selection/6",
            "minimize_routed_feed_milliseconds",
        ),
        (
            "ftx-sewing-selection/10",
            "minimize_maximum_tardiness_milliseconds",
        ),
    ] {
        let mut changed = original.clone();
        changed["schema"] = json!(schema);
        changed["objective"] = json!(objective);
        assert!(
            serde_json::from_value::<Request>(changed)
                .unwrap()
                .select(&pattern)
                .is_err()
        );
    }
    let mut changed = original;
    changed["route_candidates"][0]["routing"]["objective"] = json!("minimize_makespan");
    assert!(
        serde_json::from_value::<Request>(changed)
            .unwrap()
            .select(&pattern)
            .is_err()
    );
}

#[test]
fn delivery_selection_keeps_bounded_incumbents_and_independent_source_refusals() {
    use ftx_export::sewing_selection::Request;

    let (pattern, mut raw) = delivery_selection();
    raw["options"]["production"]["routing"]["max_search_nodes"] = json!(4);
    raw["route_candidates"][0]["routing"]["max_search_nodes"] = json!(4);
    let report = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(report.selected_plan.is_some() && report.search_complete);
    assert_eq!(report.unresolved_trials, 2);
    assert!(!report.optimality_proven && !report.no_feasible_listed_recipe);
    assert!(
        report
            .trials
            .iter()
            .all(|trial| trial.tardiness_optimality_proven == Some(false))
    );
    raw["max_plan_evaluations"] = json!(1);
    let report = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(report.budget_exhausted && !report.search_complete && report.selected_plan.is_some());
    assert!(!report.optimality_proven && !report.no_feasible_listed_recipe);

    raw["max_plan_evaluations"] = json!(2);
    raw["route_candidates"][0]["routing"]["cells"][1]["configuration"]["recipes"]["reinforce"]["max_stitch_mm"] =
        json!(4.5);
    let report = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(report.selected_plan.is_some());
    assert_eq!(
        report.trials[1].refusal.as_ref().unwrap().code,
        RefusalCode::InvalidDocument
    );
    assert!(report.trials[1].maximum_tardiness_milliseconds.is_none());
    assert!(report.trials[1].tardiness_optimality_proven.is_none());
}

#[test]
fn delivery_recipe_deadlines_enter_search_and_exact_selected_options_without_changing_requests() {
    use ftx_export::sewing_selection::{Request, deadline::Status};

    let (pattern, options) = fixture(2);
    let mut options = copy_windows(
        options,
        json!([
            {"copy":0,"available_at_milliseconds":0,"complete_by_milliseconds":8800},
            {"copy":1,"available_at_milliseconds":0,"due_at_milliseconds":8000}
        ]),
    );
    options["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    let pass = options["passes"][0].clone();
    let raw = json!({"schema":"ftx-sewing-selection/10","options":options,
        "objective":"minimize_maximum_tardiness_milliseconds","max_plan_evaluations":2,
        "completion_deadline_milliseconds":13000,
        "alternatives":[{"operation":"join","recipes":[{"id":"same-recipe",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let request: Request = serde_json::from_value(raw).unwrap();
    let original = serde_json::to_value(&request).unwrap();
    let report = request.select(&pattern).unwrap();
    assert_eq!(report.schema, "ftx-sewing-selection-report/10");
    assert_eq!(report.selected_maximum_tardiness_milliseconds, Some(4600));
    assert!(report.optimality_proven);
    assert_eq!(
        report.selected_choices.as_ref().unwrap()["join"],
        "template"
    );
    assert!(report.selected_route.is_none());
    assert!(
        report
            .trials
            .iter()
            .all(|trial| trial.completion_deadline.as_ref().unwrap().status == Status::Feasible)
    );
    let plan = report.selected_plan.as_ref().unwrap();
    let mut direct_options = request.options.clone();
    let copies = &mut direct_options
        .production
        .as_mut()
        .unwrap()
        .routing
        .as_mut()
        .unwrap()
        .copy_windows
        .as_mut()
        .unwrap()
        .copies;
    assert_eq!(copies[0].complete_by_milliseconds, Some(8800));
    assert_eq!(copies[1].complete_by_milliseconds, None);
    copies[1].complete_by_milliseconds = Some(13000);
    let direct = SewProgram::build(&pattern, &direct_options).unwrap();
    assert_eq!(
        serde_json::to_value(&direct.plan).unwrap(),
        serde_json::to_value(plan).unwrap()
    );
    assert_eq!(serde_json::to_value(&request).unwrap(), original);

    let mut invalid = request.clone();
    invalid
        .options
        .production
        .as_mut()
        .unwrap()
        .routing
        .as_mut()
        .unwrap()
        .copy_windows
        .as_mut()
        .unwrap()
        .copies[1]
        .complete_by_milliseconds = Some(9_007_199_254_740_992);
    let refusal = invalid.select(&pattern).unwrap_err();
    assert!(refusal.message.contains("authored copy completion limit"));

    let mut capped = request;
    capped.completion_deadline_milliseconds = Some(12000);
    let report = capped.select(&pattern).unwrap();
    assert!(report.selected_plan.is_none());
    assert!(report.trials.iter().all(|trial| trial.refusal.is_some()));
    assert!(!report.optimality_proven);
}

#[test]
fn delivery_selection_keeps_large_exact_integer_clocks_and_omits_fields_in_legacy_modes() {
    use ftx_export::sewing_selection::Request;

    let (pattern, options) = fixture(1);
    let arrival = 9_007_199_254_720_991_u64;
    let mut options = copy_windows(
        options,
        json!([
            {"copy":0,"available_at_milliseconds":arrival,"due_at_milliseconds":0}
        ]),
    );
    options["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    let pass = options["passes"][0].clone();
    let raw = json!({"schema":"ftx-sewing-selection/10","options":options,
        "objective":"minimize_maximum_tardiness_milliseconds","max_plan_evaluations":2,
        "alternatives":[{"operation":"join","recipes":[{"id":"same-recipe",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let report = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(
        report.selected_maximum_tardiness_milliseconds,
        Some(arrival + 8800)
    );
    assert_eq!(
        report.selected_choices.as_ref().unwrap()["join"],
        "template"
    );
    let encoded = serde_json::to_value(report).unwrap();
    assert_eq!(
        encoded["selected_maximum_tardiness_milliseconds"].as_u64(),
        Some(arrival + 8800)
    );

    let (pattern, legacy) = route_selection();
    let report = serde_json::from_value::<Request>(legacy)
        .unwrap()
        .select(&pattern)
        .unwrap();
    let encoded = serde_json::to_value(report).unwrap();
    assert!(
        encoded
            .get("selected_maximum_tardiness_milliseconds")
            .is_none()
    );
    assert!(encoded["trials"].as_array().unwrap().iter().all(|trial| {
        trial.get("maximum_tardiness_milliseconds").is_none()
            && trial.get("tardiness_optimality_proven").is_none()
    }));
}

#[test]
fn delivery_tardiness_study_metric_ranks_constrains_and_locks_copy_window_protocol() {
    use ftx_export::material_study::Request;

    let (pattern, raw) = fixture(1);
    let mut options = copy_windows(
        raw,
        json!([
            {"copy":0,"available_at_milliseconds":0,"due_at_milliseconds":4200}
        ]),
    );
    options["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    let pass = options["passes"][0].clone();
    let evaluate = |input: Value| {
        let request: Request = serde_json::from_value(input).unwrap();
        serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap()
    };

    for selected in [false, true] {
        let mut input = json!({
            "schema": "ftx-material-study/1",
            "variants": [{"key": "delayed", "changes": {
                "schema": "ftx-material-bindings/1",
                "default": pattern.raw()["fabric"]["material"]
            }}],
            "comparison": {
                "basis": "nominal",
                "objectives": [{"metric": "sewing_maximum_tardiness_milliseconds", "direction": "minimize"}]
            }
        });
        if selected {
            input["sewing_selection"] = json!({
                "schema": "ftx-sewing-selection/10",
                "options": options,
                "objective": "minimize_maximum_tardiness_milliseconds",
                "max_plan_evaluations": 2,
                "alternatives": [{"operation": "join", "recipes": [{
                    "id": "same-recipe",
                    "needle": pass["needle"],
                    "thread": pass["thread"],
                    "max_stitch_mm": pass["max_stitch_mm"],
                    "stitches_per_minute": pass["stitches_per_minute"]
                }]}]
            });
        } else {
            input["sewing"] = options.clone();
        }
        let report = evaluate(input.clone());
        assert_eq!(report["comparison"]["frontier"], json!(["delayed"]));
        let row = &report["alternatives"][0];
        let actual = row["sewing"]["result"]["production"]["routing"]["maximum_tardiness"]
            ["selected_milliseconds"]
            .as_u64()
            .unwrap();
        assert_eq!(actual, 4600);
        assert_eq!(
            row["metrics"]["sewing_maximum_tardiness_milliseconds"],
            actual
        );
        let reading = &report["comparison"]["alternatives"][0]["readings"]["sewing_maximum_tardiness_milliseconds"];
        assert_eq!(reading["value"], 4600.0);
        assert_eq!(reading["unit"], "ms");
        assert_eq!(reading["consumer"], "sewing");
        assert!(reading.get("reported_bounds").is_none());
        assert!(
            report["comparison"]["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|note| note
                    .as_str()
                    .is_some_and(|text| text.contains("Maximum sewing delivery tardiness")))
        );
        if selected {
            assert_eq!(
                row["sewing_selection"]["result"]["selected_maximum_tardiness_milliseconds"],
                actual
            );
        }

        // Inclusive maximum constraint admits == actual and excludes actual - 1.
        for (maximum, eligible) in [(actual - 1, false), (actual, true)] {
            let mut limited = input.clone();
            limited["comparison"]["constraints"] = json!([{
                "metric": "sewing_maximum_tardiness_milliseconds",
                "maximum": maximum
            }]);
            let limited = evaluate(limited);
            assert_eq!(
                limited["comparison"]["alternatives"][0]["eligible"],
                eligible
            );
        }

        // Reported-bounds basis is not supported for nominal exact-integer tardiness.
        let mut bounded = input.clone();
        bounded["comparison"]["basis"] = json!("reported_bounds");
        assert!(
            serde_json::from_value::<Request>(bounded)
                .unwrap()
                .evaluate(&pattern)
                .is_err()
        );

        // Changing a due time must alter input_protocol_sha256 even when both plans finish on time.
        let mut slack_a = input.clone();
        let mut slack_b = input;
        for (req, due) in [(&mut slack_a, 20_000_u64), (&mut slack_b, 25_000_u64)] {
            let routing = if selected {
                &mut req["sewing_selection"]["options"]["production"]["routing"]
            } else {
                &mut req["sewing"]["production"]["routing"]
            };
            routing["copy_windows"]["copies"][0]["due_at_milliseconds"] = json!(due);
        }
        let report_a = evaluate(slack_a);
        let report_b = evaluate(slack_b);
        assert_eq!(
            report_a["alternatives"][0]["metrics"]["sewing_maximum_tardiness_milliseconds"],
            0
        );
        assert_eq!(
            report_b["alternatives"][0]["metrics"]["sewing_maximum_tardiness_milliseconds"],
            0
        );
        assert_ne!(
            report_a["comparison"]["alternatives"][0]["input_protocol_sha256"],
            report_b["comparison"]["alternatives"][0]["input_protocol_sha256"]
        );
    }

    // A makespan-directed routed schedule supplies no delivery tardiness value.
    let mut makespan = options;
    makespan["production"]["routing"]["objective"] = json!("minimize_makespan");
    let non_tardiness = evaluate(json!({
        "schema": "ftx-material-study/1",
        "sewing": makespan,
        "variants": [{"key": "makespan", "changes": {
            "schema": "ftx-material-bindings/1",
            "default": pattern.raw()["fabric"]["material"]
        }}],
        "comparison": {
            "basis": "nominal",
            "objectives": [{"metric": "sewing_maximum_tardiness_milliseconds", "direction": "minimize"}]
        }
    }));
    assert!(
        non_tardiness["alternatives"][0]["metrics"]
            .get("sewing_maximum_tardiness_milliseconds")
            .is_none()
    );
    assert_eq!(non_tardiness["comparison"]["frontier"], json!([]));
    assert!(
        non_tardiness["comparison"]["alternatives"][0]["readings"]
            .get("sewing_maximum_tardiness_milliseconds")
            .is_none()
    );
}

#[test]
fn routed_copy_windows_require_complete_identities_and_explicit_waiting_evidence() {
    let (pattern, raw) = fixture(2);
    let options = copy_windows(
        raw,
        json!([
            {"copy":0,"available_at_milliseconds":0},
            {"copy":1,"available_at_milliseconds":0}
        ]),
    );
    for (field, value) in [
        ("model", json!("implicit_arrivals/1")),
        ("method", json!("")),
        ("allow_estimates", json!(false)),
        ("copies", json!([])),
        ("copies", json!([{"copy":0,"available_at_milliseconds":0}])),
        (
            "copies",
            json!([{"copy":0,"available_at_milliseconds":0},{"copy":0,"available_at_milliseconds":0}]),
        ),
        (
            "copies",
            json!([{"copy":0,"available_at_milliseconds":0},{"copy":2,"available_at_milliseconds":0}]),
        ),
    ] {
        let mut changed = options.clone();
        changed["production"]["routing"]["copy_windows"][field] = value;
        assert!(
            build(&pattern, changed).is_err(),
            "admitted invalid {field}"
        );
    }
    for (field, value) in [
        (
            "available_at_milliseconds",
            json!(9_007_199_254_740_992_u64),
        ),
        ("complete_by_milliseconds", json!(9_007_199_254_740_992_u64)),
    ] {
        let mut changed = options.clone();
        changed["production"]["routing"]["copy_windows"]["copies"][0][field] = value;
        assert!(build(&pattern, changed).is_err());
    }
    let mut reversed = options.clone();
    reversed["production"]["routing"]["copy_windows"]["copies"][0]["available_at_milliseconds"] =
        json!(2);
    reversed["production"]["routing"]["copy_windows"]["copies"][0]["complete_by_milliseconds"] =
        json!(1);
    assert!(build(&pattern, reversed).is_err());
    let mut source_missing = options.clone();
    source_missing["production"]["routing"]["copy_windows"]["source"]["reference"] = json!("");
    assert!(build(&pattern, source_missing).is_err());
    let mut wrong_count = options;
    wrong_count["production"]["production_copies"] = json!(1);
    assert!(build(&pattern, wrong_count).is_err());
}

#[test]
fn routed_copy_windows_compose_with_worker_calendars_fixtures_and_finite_buffers() {
    let (pattern, raw) = fixture(2);
    let mut options = availability_calendars(
        attending_labor(shared_fixtures(raw, 1), &[&["cell-a", "cell-b"]], 500),
        json!({"worker-0":[
            {"start_milliseconds":0,"end_milliseconds":8800},
            {"start_milliseconds":10000,"end_milliseconds":30000}
        ]}),
    );
    options["production"]["routing"]["staging_capacity"] = json!(1);
    options["production"]["routing"]["bounded_staging"] = json!({
        "model":"finite_unloaded_cell_buffers/1","source":source("copy-window-slots"),
        "method":"Synthetic first-loading entry and final-unloading exit with independent handoffs reserving both cells through transfer",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    let options = copy_windows(
        options,
        json!([
            {"copy":0,"available_at_milliseconds":6000,"complete_by_milliseconds":17800},
            {"copy":1,"available_at_milliseconds":0,"complete_by_milliseconds":8800}
        ]),
    );
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(options.clone()).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let windows = route.copy_windows.as_ref().unwrap();
    assert!(route.baseline_replaced);
    assert_eq!(route.selected.makespan_milliseconds, 17800);
    assert_eq!(windows.selected[1].finish_milliseconds, 8800);
    assert_eq!(
        (
            windows.selected[0].loading_start_milliseconds,
            windows.selected[0].waiting_milliseconds
        ),
        (10500, 4500)
    );
    assert_eq!(windows.selected[0].deadline_slack_milliseconds, Some(0));
    let slots = route.bounded_staging.as_ref().unwrap();
    assert_eq!(
        slots.entry_exit_protocol,
        "first_loading_entry_final_unloading_exit/1"
    );
    for cell in ["cell-a", "cell-b"] {
        assert_eq!(slots.selected.peak_reserved_slots[cell], 1);
        assert_eq!(slots.selected.final_reserved_slots[cell], 0);
    }
    assert_eq!(
        route
            .workholding
            .as_ref()
            .unwrap()
            .selected
            .shared_peak_occupancy["common-jigs"],
        1
    );
    assert_eq!(program.stitches.len(), 120);
    let mut missed = options;
    missed["production"]["routing"]["copy_windows"]["copies"][0]["complete_by_milliseconds"] =
        json!(17799);
    assert_eq!(
        build(&pattern, missed).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn eligible_copy_windows_match_independent_complete_assignment_enumeration() {
    let (pattern, raw) = eligible_fixture(2);
    for (release, deadlines) in [
        ([0, 0], [None, None]),
        ([0, 0], [Some(7000), Some(9300)]),
        ([0, 0], [Some(6999), None]),
        ([1, 0], [Some(7000), None]),
    ] {
        let options = copy_windows(
            raw.clone(),
            json!([
                {"copy":0,"available_at_milliseconds":release[0],"complete_by_milliseconds":deadlines[0]},
                {"copy":1,"available_at_milliseconds":release[1],"complete_by_milliseconds":deadlines[1]}
            ]),
        );
        let expected = independently_enumerated_window_finish(release, deadlines);
        let actual = build(&pattern, options);
        if let Some(finish) = expected {
            let plan = actual.unwrap();
            let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
            assert_eq!(route.selected.makespan_milliseconds, finish);
            assert!(route.search_complete);
            let rows = &route.copy_windows.as_ref().unwrap().selected;
            for (row, deadline) in rows.iter().zip(deadlines) {
                assert!(deadline.is_none_or(|limit| row.finish_milliseconds <= limit));
                assert!(row.loading_start_milliseconds >= release[row.copy]);
            }
            if deadlines[0] == Some(7000) {
                assert_eq!(rows[0].first_cell, "cell-c");
                assert_eq!(rows[0].finish_milliseconds, 7000);
                assert_eq!(rows[1].first_cell, "cell-a");
                assert_eq!(rows[1].finish_milliseconds, 9300);
            }
        } else {
            assert_eq!(actual.unwrap_err().code, RefusalCode::NotConverged);
        }
    }
}

#[test]
fn routed_calendars_delay_whole_operations_and_handoffs_with_inclusive_finishes() {
    let (pattern, raw) = fixture(1);
    let old = serde_json::to_value(build(&pattern, raw.clone()).unwrap()).unwrap();
    assert!(
        old["production"]["routing"]
            .get("availability_calendars")
            .is_none()
    );
    let mut omitted = raw.clone();
    omitted["production"]["routing"]["availability_calendars"] = Value::Null;
    assert_eq!(
        old,
        serde_json::to_value(build(&pattern, omitted).unwrap()).unwrap()
    );
    let options: SewOptions = serde_json::from_value(availability_calendars(
        raw,
        json!({
            "cell-a":[{"start_milliseconds":0,"end_milliseconds":5299},
                      {"start_milliseconds":6000,"end_milliseconds":11300}],
            "handoff-worker":[{"start_milliseconds":0,"end_milliseconds":6000},
                              {"start_milliseconds":12000,"end_milliseconds":12700}],
            "cell-b":[{"start_milliseconds":0,"end_milliseconds":8800},
                      {"start_milliseconds":13000,"end_milliseconds":15800}]
        }),
    ))
    .unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    assert_eq!(program.plan.schema, "ftx-sewing-plan/23");
    assert_eq!(production.schema, "ftx-sewing-production/11");
    assert_eq!(route.schema, "ftx-sewing-routing/6");
    let first = &route.selected.operations[0];
    assert_eq!(
        (first.loading_start_milliseconds, first.finish_milliseconds),
        (6000, 11300)
    );
    let handoff = &route.selected.transfers[0];
    assert_eq!(
        (handoff.start_milliseconds, handoff.finish_milliseconds),
        (12000, 12700)
    );
    let last = &route.selected.operations[1];
    assert_eq!(
        (last.loading_start_milliseconds, last.finish_milliseconds),
        (13000, 15800)
    );
    assert_eq!(route.selected.makespan_milliseconds, 15800);
    assert_eq!(route.selected.setup_milliseconds, 1500);
    assert_eq!(program.stitches.len(), 60);
    assert_eq!(
        serde_json::to_value(route.availability_calendars.as_ref().unwrap()).unwrap(),
        serde_json::to_value(
            options
                .production
                .as_ref()
                .unwrap()
                .routing
                .as_ref()
                .unwrap()
                .availability_calendars
                .as_ref()
                .unwrap()
        )
        .unwrap()
    );
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn worker_calendar_contains_travel_waiting_and_full_attendance_without_preemption() {
    let (pattern, raw) = fixture(1);
    let mut options = attending_labor(raw, &[&["cell-a", "cell-b"]], 500);
    options["production"]["routing"]["attending_labor"]["workers"][0]["initial_arrival_milliseconds"]
        ["cell-a"] = json!(1000);
    let options = availability_calendars(
        options,
        json!({
            "worker-0":[{"start_milliseconds":0,"end_milliseconds":6299},
                        {"start_milliseconds":7000,"end_milliseconds":13300},
                        {"start_milliseconds":14000,"end_milliseconds":18000}]
        }),
    );
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = &route.attending_labor.as_ref().unwrap().selected;
    let first = &labor.steps[0];
    assert_eq!(
        (
            first.departure_milliseconds,
            first.arrival_milliseconds,
            first.loading_start_milliseconds,
            first.finish_milliseconds
        ),
        (7000, 8000, 8000, 13300)
    );
    let second = &labor.steps[1];
    assert_eq!(
        (
            second.departure_milliseconds,
            second.arrival_milliseconds,
            second.loading_start_milliseconds,
            second.finish_milliseconds
        ),
        (14000, 14500, 14500, 17300)
    );
    assert_eq!(second.from_cell.as_deref(), Some("cell-a"));
    assert_eq!(labor.travel_milliseconds, 1500);
    assert_eq!(labor.waiting_milliseconds, 0);
    assert_eq!(labor.attended_milliseconds, 8100);
    assert_eq!(route.selected.makespan_milliseconds, 17300);
}

#[test]
fn worker_owned_handoffs_find_common_calendars_and_preserve_destination_location() {
    let (pattern, raw) = fixture(1);
    let options =
        worker_owned_transfer(attending_labor(raw, &[&["cell-a", "cell-b"]], 500), 0, 500);
    let options = availability_calendars(
        options,
        json!({
            "worker-0":[{"start_milliseconds":0,"end_milliseconds":5300},
                        {"start_milliseconds":6000,"end_milliseconds":6700},
                        {"start_milliseconds":8000,"end_milliseconds":10800},
                        {"start_milliseconds":12000,"end_milliseconds":14800}],
            "handoff-worker":[{"start_milliseconds":0,"end_milliseconds":6000},
                              {"start_milliseconds":6400,"end_milliseconds":7100},
                              {"start_milliseconds":9000,"end_milliseconds":9700}]
        }),
    );
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = &route.attending_labor.as_ref().unwrap().selected;
    let handoff = &labor.transfers.as_ref().unwrap()[0];
    assert_eq!(
        (
            handoff.departure_milliseconds,
            handoff.arrival_milliseconds,
            handoff.start_milliseconds,
            handoff.finish_milliseconds
        ),
        (8000, 8000, 9000, 9700)
    );
    assert_eq!(handoff.from_cell.as_deref(), Some("cell-a"));
    let last = &labor.steps[1];
    assert_eq!(last.from_cell.as_deref(), Some("cell-b"));
    assert_eq!(
        (
            last.departure_milliseconds,
            last.arrival_milliseconds,
            last.loading_start_milliseconds,
            last.finish_milliseconds
        ),
        (12000, 12000, 12000, 14800)
    );
    assert_eq!(labor.travel_milliseconds, 0);
    assert_eq!(labor.waiting_milliseconds, 1000);
    assert_eq!(labor.transfer_milliseconds, Some(700));
    assert_eq!(route.selected.makespan_milliseconds, 14800);
}

#[test]
fn fixture_delays_recheck_cell_and_worker_calendars_before_retaining_a_bounded_schedule() {
    let (pattern, raw) = fixture(2);
    let mut options = attending_labor(shared_fixtures(raw, 1), &[&["cell-a"], &["cell-b"]], 0);
    options["production"]["routing"]["max_search_nodes"] = json!(4);
    let options = availability_calendars(
        options,
        json!({
            "cell-a":[{"start_milliseconds":0,"end_milliseconds":10000},
                      {"start_milliseconds":12000,"end_milliseconds":16300}],
            "worker-0":[{"start_milliseconds":0,"end_milliseconds":10000},
                        {"start_milliseconds":12000,"end_milliseconds":16300}]
        }),
    );
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    // The retained copy-major order reserves B0 at [6000,8800). A1 initially fits its
    // machine window at 5300, but the fixture delay to 8800 crosses the 10000ms closure.
    let a1 = route
        .selected
        .operations
        .iter()
        .find(|op| op.id == "1/join")
        .unwrap();
    assert_eq!(
        (a1.loading_start_milliseconds, a1.finish_milliseconds),
        (12000, 16300)
    );
    assert_eq!(route.selected.makespan_milliseconds, 19300);
    let labor = route.attending_labor.as_ref().unwrap();
    let step = labor
        .selected
        .steps
        .iter()
        .find(|step| step.operation == "1/join")
        .unwrap();
    assert_eq!(step.departure_milliseconds, 12000);
    assert_eq!(step.from_cell.as_deref(), Some("cell-a"));
    assert_eq!(route.selected.setup_milliseconds, 1500);
    assert_eq!((route.search_nodes, route.work_used), (4, 12));
    assert!(route.budget_exhausted && !route.optimality_proven);
    assert_eq!(route.selected.operations.len(), 4);
    let holding = route.workholding.as_ref().unwrap();
    assert_eq!(holding.selected.shared_final_occupancy["common-jigs"], 0);
    let mut intervals: Vec<_> = holding
        .selected
        .holds
        .iter()
        .map(|hold| (hold.acquired_at_milliseconds, hold.released_at_milliseconds))
        .collect();
    intervals.sort_unstable();
    assert!(intervals.windows(2).all(|pair| pair[0].1 <= pair[1].0));
}

#[test]
fn eligible_calendars_change_actual_machine_choices_and_reject_incomplete_jobs() {
    let (pattern, raw) = eligible_fixture(1);
    let original = build(&pattern, raw.clone()).unwrap();
    assert_eq!(
        original
            .production
            .as_ref()
            .unwrap()
            .routing
            .as_ref()
            .unwrap()
            .selected
            .operations[0]
            .cell,
        "cell-c"
    );
    let mut options = availability_calendars(
        raw,
        json!({
            "cell-c":[{"start_milliseconds":0,"end_milliseconds":3299}]
        }),
    );
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.operations[0].cell, "cell-a");
    assert_eq!(route.selected.makespan_milliseconds, 8800);
    assert_eq!(plan.total_stitch_intervals(), 60);
    assert!(route.lower_bound_makespan_milliseconds <= 8800);
    options["production"]["routing"]["availability_calendars"]["resources"]["cell-a"] =
        json!([{"start_milliseconds":0,"end_milliseconds":5299}]);
    assert_eq!(
        build(&pattern, options).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn late_calendar_branches_do_not_abort_feasible_eligible_routes_on_clock_exhaustion() {
    const LAST: u64 = 9_007_199_254_740_991;
    let (pattern, mut raw) = eligible_fixture(1);
    raw["production"]["routing"]["cells"][0]["available_until_milliseconds"] = json!(LAST);
    refresh_locks(&mut raw);
    let raw = availability_calendars(
        raw,
        json!({
            "cell-a":[{"start_milliseconds":LAST-5300,"end_milliseconds":LAST}]
        }),
    );
    for with_worker in [false, true] {
        let mut options = raw.clone();
        if with_worker {
            // A zero-duration handoff can finish at LAST, but the next 500ms worker approach
            // cannot. This branch is unavailable; the independently eligible cell-c still works.
            options["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(0);
            options = attending_labor(options, &[&["cell-a", "cell-b", "cell-c"]], 500);
        }
        let plan = build(&pattern, options).unwrap();
        let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
        assert!(route.baseline_replaced);
        assert_eq!(route.selected.operations[0].cell, "cell-c");
        assert_eq!(route.selected.makespan_milliseconds, 7000);
        assert_eq!(route.selected.operations.len(), 2);
        assert_eq!(plan.total_stitch_intervals(), 40);
    }
}

#[test]
fn routed_calendars_require_bounded_exact_resource_domains_and_independent_evidence() {
    let (pattern, raw) = fixture(1);
    let valid = availability_calendars(
        raw,
        json!({
            "cell-a":[{"start_milliseconds":0,"end_milliseconds":10000}]
        }),
    );
    let prefix = "/production/routing/availability_calendars";
    for (field, value) in [
        ("model", json!("preemptive/1")),
        ("resources", json!({})),
        (
            "resources",
            json!({"unknown":[{"start_milliseconds":0,"end_milliseconds":10000}]}),
        ),
        (
            "resources",
            json!({"worker-0":[{"start_milliseconds":0,"end_milliseconds":10000}]}),
        ),
        ("resources", json!({"cell-a":[]})),
        (
            "resources",
            json!({"cell-a":[{"start_milliseconds":100,"end_milliseconds":99}]}),
        ),
        (
            "resources",
            json!({"cell-a":[{"start_milliseconds":10,"end_milliseconds":20},
                                      {"start_milliseconds":0,"end_milliseconds":5}]}),
        ),
        (
            "resources",
            json!({"cell-a":[{"start_milliseconds":0,"end_milliseconds":10},
                                      {"start_milliseconds":10,"end_milliseconds":20}]}),
        ),
        (
            "resources",
            json!({"cell-a":[{"start_milliseconds":0,"end_milliseconds":9007199254740992u64}]}),
        ),
        (
            "resources",
            json!({"cell-a":(0..17).map(|n|json!({"start_milliseconds":n*10000,
                                                   "end_milliseconds":n*10000+9000})).collect::<Vec<_>>()}),
        ),
        ("allow_estimates", json!(false)),
        ("source/reference", json!("")),
        ("method", json!("")),
    ] {
        let mut options = valid.clone();
        *options.pointer_mut(&format!("{prefix}/{field}")).unwrap() = value;
        assert_eq!(
            build(&pattern, options).unwrap_err().code,
            RefusalCode::InvalidDocument,
            "{field}"
        );
    }
    for (field, value) in [
        ("available_at_milliseconds", 100u64),
        ("available_until_milliseconds", 9999),
    ] {
        let mut options = valid.clone();
        options["production"]["routing"]["cells"][0][field] = json!(value);
        refresh_cell_locks(&mut options);
        assert_eq!(
            build(&pattern, options).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
}

fn attending_labor(mut options: Value, groups: &[&[&str]], travel: u32) -> Value {
    let workers: Vec<_> = groups
        .iter()
        .enumerate()
        .map(|(index, cells)| {
            let initial: BTreeMap<_, _> = cells.iter().map(|&cell| (cell, 0)).collect();
            let transfers: Vec<_> = cells
                .iter()
                .flat_map(|&from| {
                    cells
                        .iter()
                        .filter(move |&&to| to != from)
                        .map(move |&to| json!({"from":from,"to":to,"milliseconds":travel}))
                })
                .collect();
            json!({"id":format!("worker-{index}"),"cells":cells,
                "available_at_milliseconds":0,"initial_arrival_milliseconds":initial,
                "transfers":transfers})
        })
        .collect();
    let route = &mut options["production"]["routing"];
    route["independence"] = json!(if route.get("shared_workholding").is_some() {
        "shared_attending_workers_workholding_and_transfer_resource/1"
    } else {
        "shared_attending_workers_and_transfer_resource/1"
    });
    route["attending_labor"] = json!({
        "model":"exclusive_full_operation_attendance/1","cells":route["cell_locks"],
        "workers":workers,"source":source("attending-workers"),
        "method":"Invented workers attend all loading, setup, feed and unloading; separate initial and directed travel; the unloaded garment handoff worker remains independent",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    options
}

fn worker_owned_transfer(mut options: Value, owner: usize, travel: u32) -> Value {
    let route = &mut options["production"]["routing"];
    let cells: Vec<_> = route["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cell| cell["id"].as_str().unwrap().to_string())
        .collect();
    let initial: BTreeMap<_, _> = cells.iter().map(|cell| (cell, 0)).collect();
    let transfers: Vec<_> = cells
        .iter()
        .flat_map(|from| {
            cells
                .iter()
                .filter(move |&to| to != from)
                .map(move |to| json!({"from":from,"to":to,"milliseconds":travel}))
        })
        .collect();
    let worker = &mut route["attending_labor"]["workers"][owner];
    worker["initial_arrival_milliseconds"] = json!(initial);
    worker["transfers"] = json!(transfers);
    let owner = worker["id"].clone();
    route["transfer"]["attending_worker"] = owner;
    route["transfer"]["model"] = json!("attended_source_to_destination_handoffs/1");
    route["transfer"]["source"] = source("worker-owned-handoffs");
    route["transfer"]["method"] = json!(
        "Synthetic pickup at the source, carrying and deposit at the destination; empty worker approach is separate and no return is included"
    );
    route["independence"] = json!(if route.get("shared_workholding").is_some() {
        "shared_attending_workers_workholding_and_worker_owned_transfer_resource/1"
    } else {
        "shared_attending_workers_and_worker_owned_transfer_resource/1"
    });
    route["source"] = source("worker-owned-route");
    route["method"] = json!(
        "Synthetic complete staging, fully attended operations and explicit shared ownership of the garment handoff resource"
    );
    route["attending_labor"]["source"] = source("worker-owned-labor");
    route["attending_labor"]["method"] = json!(
        "Synthetic exclusive machine attendance and garment handoffs on the same person; complete initial and directed empty travel across every visited cell"
    );
    options
}

fn shared_fixtures(mut options: Value, capacity: u32) -> Value {
    for cell in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        let holds: Vec<_> = cell["configuration"]["recipes"]
            .as_object()
            .unwrap()
            .keys()
            .map(|operation| {
                json!({"id":format!("jig-{operation}"),"resource":"jig","units":1,
                "acquire":operation,"release":operation})
            })
            .collect();
        cell["workholding"] = json!({
            "machine_sha256":"","qualifications":{},
            "resources":[{"id":"jig","capacity":1}],"holds":holds,
            "source":source("fixture-local"),
            "method":"Synthetic local fixture applies through complete loading, setup, feed and unloading",
            "conditions":{},"evidence":"estimate","allow_estimates":true
        });
    }
    refresh_locks(&mut options);
    let route = &mut options["production"]["routing"];
    let bindings: Vec<_> = route["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cell| json!({"cell":cell["id"],"resource":"jig","pool":"common-jigs"}))
        .collect();
    route["independence"] =
        json!("independent_attended_cells_shared_workholding_and_transfer_resource/1");
    route["shared_workholding"] = json!({
        "model":"shared_workholding_pools/1",
        "release_protocol":"available_after_unload_with_access_in_cell_handling/1",
        "cells":route["cell_locks"],"resources":[{"id":"common-jigs","capacity":capacity}],
        "bindings":bindings,"source":source("fixture-pool"),
        "method":"Synthetic interchangeable pool: acquisition/access is included in qualified loading and complete return/release in unloading, independent of unloaded garment handoffs",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    options
}

fn refresh_pool_locks(options: &mut Value) {
    refresh_locks(options);
    let route = &mut options["production"]["routing"];
    route["shared_workholding"]["cells"] = route["cell_locks"].clone();
}

fn retained_fixtures(local_capacity: u32, shared_capacity: Option<u32>) -> (Pattern, Value) {
    let (pattern, raw) = reentrant();
    let mut options = shared_fixtures(raw, shared_capacity.unwrap_or(1));
    let route = &mut options["production"]["routing"];
    route["protocol"] = json!("unloaded_operations_with_cell_retained_fixtures/1");
    route["method"] = json!(
        "Synthetic fixture remains reserved at its owning cell while the unloaded garment leaves and returns; every operation retains its complete loading and unloading"
    );
    let holding = &mut route["cells"][0]["workholding"];
    holding["resources"][0]["capacity"] = json!(local_capacity);
    holding["holds"] = json!([{
        "id":"retained-jig","resource":"jig","units":1,
        "acquire":"join","release":"finish"
    }]);
    holding["method"] = json!(
        "Synthetic cell-owned jig reservation from join loading through finish unloading; the fixture stays at cell A while the unloaded garment visits B"
    );
    if shared_capacity.is_some() {
        route["shared_workholding"]["release_protocol"] =
            json!("available_after_declared_release_unload_at_owning_cell/1");
        route["shared_workholding"]["method"] = json!(
            "Synthetic shared inventory stays reserved at its owning cell until the declared release operation finishes unloading; access and return remain inside qualified handling"
        );
        refresh_pool_locks(&mut options);
    } else {
        route.as_object_mut().unwrap().remove("shared_workholding");
        route["independence"] = json!("independent_attended_cells_and_transfer_resource/1");
        refresh_locks(&mut options);
    }
    (pattern, options)
}

fn capture_routed_fixture(name: &str, value: &impl serde::Serialize) {
    let Some(directory) = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY") else {
        return;
    };
    use std::io::Write;
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(name))
        .unwrap();
    file.write_all(&serde_json::to_vec(value).unwrap()).unwrap();
}

#[test]
fn specialist_cells_jointly_sew_copies_with_exact_geometry_and_independent_timing() {
    let (pattern, raw) = fixture(2);
    let options: SewOptions = serde_json::from_value(raw).unwrap();
    assert!(options.qualifications.is_empty() && options.require_qualification);
    for cell in &options
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap()
        .cells
    {
        let whole_garment = cell.configured_options(&options).unwrap().unwrap();
        assert!(SewPlan::build(&pattern, &whole_garment).is_err());
    }
    let program = SewProgram::build(&pattern, &options).unwrap();
    let plan = &program.plan;
    let routed = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(routed.workholding.is_none());
    assert!(routed.attending_labor.is_none());
    assert!(
        serde_json::to_value(routed)
            .unwrap()
            .get("attending_labor")
            .is_none()
    );
    assert!(
        serde_json::to_value(routed)
            .unwrap()
            .get("workholding")
            .is_none()
    );
    assert_eq!(routed.cell_plans.len(), 2);
    assert_eq!(
        plan.pattern_sha256,
        sha256_hex(&serde_json::to_vec(pattern.raw()).unwrap())
    );
    assert_eq!(plan.total_stitch_intervals(), 120);
    assert_eq!(program.stitches.len(), 120);
    assert!((plan.total_feed_seconds() - 12.0).abs() < 1e-12);
    assert_eq!(routed.selected.makespan_milliseconds, 12600);
    assert_eq!(routed.selected.scheduled_feed_milliseconds, 12000);
    assert_eq!(routed.selected.setup_milliseconds, 1500);
    assert_eq!(routed.selected.handling_milliseconds, 1200);
    assert_eq!(routed.selected.transfer_milliseconds, 1400);
    assert!(!plan.hardware_execution_authorized && !plan.physical_seam_quality_validated);
    let mut counts = BTreeMap::new();
    for step in &program.stitches {
        let cell = step.cell.as_deref().unwrap();
        let source = &routed
            .cell_plans
            .iter()
            .find(|p| p.cell == cell)
            .unwrap()
            .plan;
        assert_eq!(source.pattern_sha256, plan.pattern_sha256);
        assert_eq!(source.seams.len(), 1);
        assert!(source.production.is_none() && source.consumables.is_none());
        let seam = &source.seams[step.operation];
        assert_eq!(step.a_mm, seam.stations.a[step.to_station]);
        assert_eq!(step.b_mm, seam.stations.b[step.to_station]);
        assert_eq!(step.feed_seconds, 0.1);
        *counts.entry((cell, step.copy.unwrap())).or_insert(0usize) += 1;
    }
    assert_eq!(
        counts,
        BTreeMap::from([
            (("cell-a", 0), 40),
            (("cell-a", 1), 40),
            (("cell-b", 0), 20),
            (("cell-b", 1), 20),
        ])
    );
    let rows: BTreeMap<_, _> = routed
        .selected
        .operations
        .iter()
        .map(|row| ((row.copy, row.operation_id.as_str()), row))
        .collect();
    for (copy, join_start, join_finish, finish_start, finish_end) in
        [(0, 0, 5300, 6000, 8800), (1, 5300, 9600, 10300, 12600)]
    {
        let join = rows[&(copy, "join")];
        let finish = rows[&(copy, "reinforce")];
        assert_eq!(join.loading_start_milliseconds, join_start);
        assert_eq!(join.finish_milliseconds, join_finish);
        assert_eq!(finish.loading_start_milliseconds, finish_start);
        assert_eq!(finish.finish_milliseconds, finish_end);
        assert_eq!(finish.cell, "cell-b");
        let transfer = &routed.selected.transfers[copy];
        assert_eq!(transfer.copy, copy);
        assert_eq!(transfer.start_milliseconds, join_finish);
        assert_eq!(transfer.finish_milliseconds, finish_start);
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &plan.options).unwrap()).unwrap()
    );
    if let Some(directory) = std::env::var_os("FTX_ROUTING_REPLAY") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        for (name, value) in [
            ("pattern.json", pattern.raw().clone()),
            ("options.json", serde_json::to_value(&plan.options).unwrap()),
            ("program.json", serde_json::to_value(&program).unwrap()),
        ] {
            let mut bytes = serde_json::to_vec_pretty(&value).unwrap();
            bytes.push(b'\n');
            std::fs::write(directory.join(name), bytes).unwrap();
        }
    }
}

#[test]
fn routed_256_operation_batch_preserves_complete_handoffs_and_bounded_stitch_replay() {
    let (pattern, mut options) = fixture(128);
    options["production"]["routing"]["max_search_nodes"] = json!(256);
    let options: SewOptions = serde_json::from_value(options).unwrap();
    assert_eq!(options.scheduling_work_bound().unwrap(), 768);
    let program = SewProgram::build(&pattern, &options).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    assert_eq!(production.operations.len(), 256);
    assert_eq!(route.selected.operations.len(), 256);
    assert_eq!(route.selected.transfers.len(), 128);
    assert_eq!(route.search_nodes, 256);
    assert_eq!(route.replay_operations, 512);
    assert_eq!(route.work_used, 768);
    assert!(route.budget_exhausted && !route.search_complete && !route.optimality_proven);
    assert_eq!(program.stitches.len(), 128 * 60);
    let rows: BTreeMap<_, _> = route
        .selected
        .operations
        .iter()
        .map(|row| ((row.copy, row.operation_id.as_str()), row))
        .collect();
    let transfers: BTreeMap<_, _> = route
        .selected
        .transfers
        .iter()
        .map(|transfer| (transfer.copy, transfer))
        .collect();
    assert_eq!(rows.len(), 256);
    assert_eq!(transfers.len(), 128);
    for copy in 0..128 {
        let join = rows[&(copy, "join")];
        let finish = rows[&(copy, "reinforce")];
        let transfer = transfers[&copy];
        assert_eq!(join.cell, "cell-a");
        assert_eq!(finish.cell, "cell-b");
        assert!(join.finish_milliseconds <= transfer.start_milliseconds);
        assert_eq!(
            transfer.finish_milliseconds - transfer.start_milliseconds,
            700
        );
        assert!(transfer.finish_milliseconds <= finish.loading_start_milliseconds);
    }
    let mut counts = BTreeMap::new();
    for step in &program.stitches {
        let cell = step.cell.as_deref().unwrap();
        let source = &route
            .cell_plans
            .iter()
            .find(|source| source.cell == cell)
            .unwrap()
            .plan;
        assert_eq!(
            step.a_mm,
            source.seams[step.operation].stations.a[step.to_station]
        );
        assert_eq!(
            step.b_mm,
            source.seams[step.operation].stations.b[step.to_station]
        );
        *counts.entry((step.copy.unwrap(), cell)).or_insert(0usize) += 1;
    }
    assert_eq!(
        counts,
        (0..128)
            .flat_map(|copy| [((copy, "cell-a"), 40), ((copy, "cell-b"), 20)])
            .collect()
    );
}

#[test]
fn worker_owned_handoffs_share_attendance_without_double_counting_carriage() {
    let (pattern, raw) = fixture(2);
    let independent = attending_labor(raw, &[&["cell-a", "cell-b"]], 500);
    let old = build(&pattern, independent.clone()).unwrap();
    let old_json = serde_json::to_value(&old).unwrap();
    let old_labor = &old_json["production"]["routing"]["attending_labor"];
    assert_eq!(old.schema, "ftx-sewing-plan/21");
    assert!(old_labor.get("transfer").is_none());
    assert!(old_labor["selected"].get("transfers").is_none());
    assert!(old_labor["selected"].get("transfer_milliseconds").is_none());
    assert!(
        old_json["options"]["production"]["routing"]["transfer"]
            .get("attending_worker")
            .is_none()
    );
    let mut explicit_null = independent.clone();
    explicit_null["production"]["routing"]["transfer"]["attending_worker"] = Value::Null;
    assert_eq!(
        old_json,
        serde_json::to_value(build(&pattern, explicit_null).unwrap()).unwrap()
    );

    let mut raw = worker_owned_transfer(independent, 0, 500);
    // This empty A-to-B trip is never taken: the qualified carrying interval already ends at B.
    raw["production"]["routing"]["attending_labor"]["workers"][0]["transfers"][0]["milliseconds"] =
        json!(9000);
    let options: SewOptions = serde_json::from_value(raw.clone()).unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(program.plan.schema, "ftx-sewing-plan/22");
    assert_eq!(production.schema, "ftx-sewing-production/10");
    assert_eq!(route.schema, "ftx-sewing-routing/5");
    assert_eq!(labor.schema, "ftx-sewing-attending-labor/2");
    assert_eq!(
        serde_json::to_value(labor.transfer.as_ref().unwrap()).unwrap(),
        raw["production"]["routing"]["transfer"]
    );
    assert_eq!(route.baseline.makespan_milliseconds, 16600);
    assert_eq!(route.selected.makespan_milliseconds, 16600);
    assert_eq!(labor.selected.travel_milliseconds, 500);
    assert_eq!(labor.selected.waiting_milliseconds, 0);
    assert_eq!(labor.selected.attended_milliseconds, 14700);
    assert_eq!(labor.selected.transfer_milliseconds, Some(1400));
    let transfers = labor.selected.transfers.as_ref().unwrap();
    assert_eq!(transfers.len(), 2);
    assert_eq!(transfers[0].from_operation, "0/join");
    assert_eq!(transfers[0].to_operation, "0/reinforce");
    assert_eq!(transfers[0].start_milliseconds, 5300);
    assert_eq!(transfers[0].finish_milliseconds, 6000);
    let destination = &labor.selected.steps[1];
    assert_eq!(destination.from_cell.as_deref(), Some("cell-b"));
    assert_eq!(destination.departure_milliseconds, 6000);
    assert_eq!(destination.arrival_milliseconds, 6000);
    assert_eq!(labor.selected.steps[2].arrival_milliseconds, 9300);
    assert_eq!(program.stitches.len(), 120);
    assert!(route.lower_bound_makespan_milliseconds <= 16600);
    for stitch in &program.stitches {
        let source = program
            .plan
            .parallel_cell_plan(stitch.cell.as_deref().unwrap())
            .unwrap();
        let seam = &source.seams[stitch.operation];
        assert_eq!(stitch.a_mm, seam.stations.a[stitch.to_station]);
        assert_eq!(stitch.b_mm, seam.stations.b[stitch.to_station]);
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &options).unwrap()).unwrap()
    );
}

#[test]
fn worker_owned_transfer_visits_unowned_cells_and_releases_other_attendants() {
    let (pattern, raw) = fixture(2);
    let mut options =
        worker_owned_transfer(attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0), 0, 500);
    options["production"]["routing"]["attending_labor"]["workers"][0]["available_until_milliseconds"] =
        json!(11500);
    options["production"]["routing"]["transfer"]["available_until_milliseconds"] = json!(11500);
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 13800);
    assert_eq!(labor.policy.workers[0].cells, ["cell-a"]);
    let second_a = labor
        .selected
        .steps
        .iter()
        .find(|step| step.operation == "1/join")
        .unwrap();
    let first_b = labor
        .selected
        .steps
        .iter()
        .find(|step| step.operation == "0/reinforce")
        .unwrap();
    assert_eq!(second_a.worker, "worker-0");
    assert_eq!(second_a.from_cell.as_deref(), Some("cell-b"));
    assert_eq!(second_a.departure_milliseconds, 6000);
    assert_eq!(second_a.arrival_milliseconds, 6500);
    assert_eq!(first_b.worker, "worker-1");
    assert!(second_a.loading_start_milliseconds < first_b.finish_milliseconds);
    assert_eq!(
        labor.selected.transfers.as_ref().unwrap()[1].finish_milliseconds,
        11500
    );
    // The owner's shift can end while the other person completes the destination operation.
    for path in [
        "/production/routing/attending_labor/workers/0/available_until_milliseconds",
        "/production/routing/transfer/available_until_milliseconds",
    ] {
        let mut short = options.clone();
        *short.pointer_mut(path).unwrap() = json!(11499);
        assert_eq!(
            build(&pattern, short).unwrap_err().code,
            RefusalCode::NotConverged
        );
    }
}

#[test]
fn owned_handoff_approach_and_waiting_precede_pickup_inside_inclusive_windows() {
    let (pattern, raw) = fixture(1);
    let mut options =
        worker_owned_transfer(attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0), 1, 500);
    let worker = &mut options["production"]["routing"]["attending_labor"]["workers"][1];
    worker["available_at_milliseconds"] = json!(1000);
    worker["available_until_milliseconds"] = json!(11500);
    worker["initial_arrival_milliseconds"]["cell-a"] = json!(300);
    options["production"]["routing"]["transfer"]["available_at_milliseconds"] = json!(8000);
    options["production"]["routing"]["transfer"]["available_until_milliseconds"] = json!(8700);
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = &route.attending_labor.as_ref().unwrap().selected;
    let transfer = &labor.transfers.as_ref().unwrap()[0];
    assert_eq!(route.selected.makespan_milliseconds, 11500);
    assert_eq!(transfer.worker, "worker-1");
    assert_eq!(transfer.from_cell, None);
    assert_eq!(transfer.source_cell, "cell-a");
    assert_eq!(transfer.destination_cell, "cell-b");
    assert_eq!(
        (
            transfer.departure_milliseconds,
            transfer.arrival_milliseconds
        ),
        (1000, 1300)
    );
    assert_eq!(
        (transfer.start_milliseconds, transfer.finish_milliseconds),
        (8000, 8700)
    );
    assert_eq!(labor.travel_milliseconds, 300);
    assert_eq!(labor.waiting_milliseconds, 6700);
    assert_eq!(labor.transfer_milliseconds, Some(700));
    assert_eq!(labor.steps[1].departure_milliseconds, 8700);
    for (path, end) in [
        (
            "/production/routing/transfer/available_until_milliseconds",
            8699,
        ),
        (
            "/production/routing/attending_labor/workers/1/available_until_milliseconds",
            11499,
        ),
    ] {
        let mut short = options.clone();
        *short.pointer_mut(path).unwrap() = json!(end);
        assert_eq!(
            build(&pattern, short).unwrap_err().code,
            RefusalCode::NotConverged
        );
    }
}

#[test]
fn worker_owned_transfer_and_fixtures_recover_a_complete_window_feasible_seed() {
    let (pattern, raw) = fixture(2);
    let mut options = worker_owned_transfer(
        attending_labor(shared_fixtures(raw, 1), &[&["cell-a"], &["cell-b"]], 0),
        0,
        500,
    );
    options["production"]["routing"]["attending_labor"]["workers"][0]["available_until_milliseconds"] =
        json!(11500);
    options["production"]["routing"]["transfer"]["available_until_milliseconds"] = json!(11500);
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let holding = route.workholding.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert!(route.baseline_replaced && route.search_complete && !route.optimality_proven);
    assert_eq!(route.selected.makespan_milliseconds, 15400);
    assert_eq!(holding.selected.shared_peak_occupancy["common-jigs"], 1);
    assert_eq!(holding.selected.shared_final_occupancy["common-jigs"], 0);
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
    for transfer in labor.selected.transfers.as_ref().unwrap() {
        let before = holding
            .selected
            .holds
            .iter()
            .find(|hold| hold.operation == transfer.from_operation)
            .unwrap();
        let after = holding
            .selected
            .holds
            .iter()
            .find(|hold| hold.operation == transfer.to_operation)
            .unwrap();
        assert!(before.released_at_milliseconds <= transfer.start_milliseconds);
        assert!(after.acquired_at_milliseconds >= transfer.finish_milliseconds);
    }
    let first_b = labor
        .selected
        .steps
        .iter()
        .find(|step| step.operation == "0/reinforce")
        .unwrap();
    let second_transfer = &labor.selected.transfers.as_ref().unwrap()[1];
    assert!(second_transfer.start_milliseconds >= first_b.loading_start_milliseconds);
    assert!(second_transfer.finish_milliseconds < first_b.finish_milliseconds);
    assert_eq!(plan.total_stitch_intervals(), 120);
    options["production"]["routing"]["max_search_nodes"] = json!(4);
    assert_eq!(
        build(&pattern, options).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn eligible_worker_owned_handoffs_retain_actual_stitches_and_relax_optional_labor() {
    let (pattern, raw) = eligible_fixture(2);
    let options = worker_owned_transfer(
        attending_labor(
            shared_fixtures(raw, 2),
            &[&["cell-a", "cell-b"], &["cell-c"]],
            500,
        ),
        0,
        500,
    );
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(options.clone()).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(route.baseline_replaced);
    assert_eq!(route.selected.makespan_milliseconds, 12500);
    assert_eq!(program.stitches.len(), 100);
    assert_eq!(route.selected.transfer_milliseconds, 1600);
    assert_eq!(
        route
            .attending_labor
            .as_ref()
            .unwrap()
            .selected
            .transfer_milliseconds,
        Some(1600)
    );
    assert!(route.lower_bound_makespan_milliseconds <= 12500);
    for stitch in &program.stitches {
        let source = program
            .plan
            .parallel_cell_plan(stitch.cell.as_deref().unwrap())
            .unwrap();
        let seam = &source.seams[stitch.operation];
        assert_eq!(stitch.a_mm, seam.stations.a[stitch.to_station]);
        assert_eq!(stitch.b_mm, seam.stations.b[stitch.to_station]);
    }
    let mut insufficient = options;
    insufficient["production"]["routing"]["shared_workholding"]["resources"][0]["capacity"] =
        json!(1);
    assert_eq!(
        build(&pattern, insufficient).unwrap_err().code,
        RefusalCode::NotConverged
    );

    // The mover can begin at unowned C, then carry to its owned B. A lower bound based only on
    // initial arrivals at owned machines would falsely add one million milliseconds.
    let (pattern, raw) = eligible_fixture(1);
    let mut options = worker_owned_transfer(
        attending_labor(raw, &[&["cell-a", "cell-b"], &["cell-c"]], 500),
        0,
        500,
    );
    let arrival = &mut options["production"]["routing"]["attending_labor"]["workers"][0]["initial_arrival_milliseconds"];
    arrival["cell-a"] = json!(1_000_000);
    arrival["cell-b"] = json!(1_000_000);
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 7000);
    assert!(route.lower_bound_makespan_milliseconds <= 7000);

    // Both operations may stay at C, avoiding the late transfer owner altogether. Optional
    // carrying work and unused attending cells cannot raise the mandatory-work lower bound.
    let (pattern, mut raw) = eligible_fixture(1);
    let c = &mut raw["production"]["routing"]["cells"][2];
    c["available_until_milliseconds"] = json!(5600);
    let mut recipe = c["configuration"]["recipes"]["join"].clone();
    recipe["id"] = json!("same-cell-reinforcement");
    c["configuration"]["recipes"]["reinforce"] = recipe;
    c["handling"]["initial_milliseconds"]["reinforce"] = json!(100);
    c["handling"]["final_milliseconds"]["reinforce"] = json!(200);
    raw["production"]["routing"]["route"][1]["eligible_cells"] = json!(["cell-b", "cell-c"]);
    raw["production"]["routing"]["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"cell-a","to":"cell-c","milliseconds":600}));
    refresh_locks(&mut raw);
    let mut options = worker_owned_transfer(
        attending_labor(raw, &[&["cell-a", "cell-b"], &["cell-c"]], 500),
        0,
        500,
    );
    options["production"]["routing"]["attending_labor"]["workers"][0]["available_at_milliseconds"] =
        json!(1_000_000);
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 5600);
    assert!(route.lower_bound_makespan_milliseconds <= 5600);
    assert!(
        route
            .selected
            .operations
            .iter()
            .all(|operation| operation.cell == "cell-c")
    );
    assert!(route.selected.transfers.is_empty());
    let labor = &route.attending_labor.as_ref().unwrap().selected;
    assert!(labor.transfers.as_ref().unwrap().is_empty());
    assert_eq!(labor.transfer_milliseconds, Some(0));
    assert!(labor.steps.iter().all(|step| step.worker == "worker-1"));
    assert_eq!(plan.total_stitch_intervals(), 40);
}

#[test]
fn bounded_worker_owned_transfer_search_retains_complete_worker_and_stitch_histories() {
    let (pattern, raw) = fixture(2);
    let mut options =
        worker_owned_transfer(attending_labor(raw, &[&["cell-a", "cell-b"]], 500), 0, 500);
    options["production"]["routing"]["max_search_nodes"] = json!(4);
    let program = SewProgram::build(&pattern, &serde_json::from_value(options).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(route.budget_exhausted && !route.search_complete && !route.optimality_proven);
    assert_eq!(route.selected.makespan_milliseconds, 16600);
    assert_eq!((route.search_nodes, route.work_used), (4, 12));
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(
        route
            .attending_labor
            .as_ref()
            .unwrap()
            .selected
            .transfers
            .as_ref()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(program.stitches.len(), 120);
}

#[test]
fn worker_owned_transfer_requires_explicit_qualified_ownership_and_complete_travel() {
    let (pattern, raw) = fixture(1);
    let options =
        worker_owned_transfer(attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0), 0, 500);
    let mut invalid = Vec::new();
    for (path, value) in [
        (
            "/production/routing/transfer/model",
            json!("serialized_unloaded_handoffs/1"),
        ),
        (
            "/production/routing/transfer/attending_worker",
            json!("unknown-worker"),
        ),
        ("/production/routing/transfer/attending_worker", Value::Null),
        ("/production/routing/transfer/source/reference", json!("")),
        ("/production/routing/transfer/method", json!("")),
        ("/production/routing/transfer/allow_estimates", json!(false)),
        (
            "/production/routing/attending_labor/allow_estimates",
            json!(false),
        ),
        ("/production/routing/attending_labor", Value::Null),
        (
            "/production/routing/attending_labor/workers/0/id",
            json!("handoff-worker"),
        ),
        (
            "/production/routing/attending_labor/workers/0/initial_arrival_milliseconds",
            json!({"cell-a":0}),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers",
            json!([]),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers/0/to",
            json!("unknown-cell"),
        ),
        (
            "/production/routing/attending_labor/cells/cell-a",
            json!("0".repeat(64)),
        ),
        (
            "/production/routing/independence",
            json!("shared_attending_workers_and_transfer_resource/1"),
        ),
    ] {
        let mut changed = options.clone();
        *changed.pointer_mut(path).unwrap() = value;
        invalid.push(changed);
    }
    // Equal identity strings without an explicit ownership reference still refuse.
    let (_, raw) = fixture(1);
    let mut matching_name = attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0);
    matching_name["production"]["routing"]["transfer"]["id"] = json!("worker-0");
    invalid.push(matching_name);
    for (index, changed) in invalid.into_iter().enumerate() {
        assert!(
            build(&pattern, changed).is_err(),
            "invalid owned transfer case {index}"
        );
    }
}

#[test]
fn shared_attending_worker_serializes_full_feed_and_changes_actual_dispatch() {
    let (pattern, raw) = fixture(2);
    let options: SewOptions =
        serde_json::from_value(attending_labor(raw, &[&["cell-a", "cell-b"]], 500)).unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(program.plan.schema, "ftx-sewing-plan/21");
    assert_eq!(production.schema, "ftx-sewing-production/9");
    assert_eq!(route.schema, "ftx-sewing-routing/4");
    assert_eq!(route.baseline.makespan_milliseconds, 16600);
    assert_eq!(route.selected.makespan_milliseconds, 15200);
    assert_eq!(labor.selected.travel_milliseconds, 500);
    assert_eq!(labor.selected.waiting_milliseconds, 0);
    assert_eq!(labor.selected.attended_milliseconds, 14700);
    assert_eq!(labor.baseline.travel_milliseconds, 1500);
    assert_eq!(labor.baseline.waiting_milliseconds, 400);
    assert_eq!(program.stitches.len(), 120);
    assert!((program.plan.total_feed_seconds() - 12.0).abs() < 1e-12);
    assert!(!labor.physical_labor_validated);
    assert_eq!(
        route
            .selected
            .operations
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["0/join", "1/join", "0/reinforce", "1/reinforce"]
    );
    assert!(route.lower_bound_makespan_milliseconds <= 15200);
    for (operation, step) in route.selected.operations.iter().zip(&labor.selected.steps) {
        assert_eq!(step.operation, operation.id);
        assert_eq!(step.copy, operation.copy);
        assert_eq!(step.cell, operation.cell);
        assert_eq!(step.worker, "worker-0");
        assert!(step.arrival_milliseconds <= step.loading_start_milliseconds);
        assert_eq!(
            step.feed_finish_milliseconds,
            operation.feed_finish_milliseconds
        );
        assert_eq!(step.finish_milliseconds, operation.finish_milliseconds);
    }
    for pair in labor.selected.steps.windows(2) {
        assert_eq!(pair[1].departure_milliseconds, pair[0].finish_milliseconds);
        assert!(pair[1].loading_start_milliseconds >= pair[0].finish_milliseconds);
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn separate_attending_workers_reproduce_independent_cell_timing() {
    let (pattern, raw) = fixture(2);
    let old = build(&pattern, raw.clone()).unwrap();
    let new = build(
        &pattern,
        attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0),
    )
    .unwrap();
    let old = old.production.as_ref().unwrap().routing.as_ref().unwrap();
    let new = new.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(&old.baseline).unwrap(),
        serde_json::to_value(&new.baseline).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&old.selected).unwrap(),
        serde_json::to_value(&new.selected).unwrap()
    );
    assert_eq!(old.search_nodes, new.search_nodes);
    assert_eq!(new.selected.makespan_milliseconds, 12600);
    let steps = &new.attending_labor.as_ref().unwrap().selected.steps;
    let a_second = steps
        .iter()
        .find(|step| step.operation == "1/join")
        .unwrap();
    let b_first = steps
        .iter()
        .find(|step| step.operation == "0/reinforce")
        .unwrap();
    assert!(a_second.loading_start_milliseconds < b_first.finish_milliseconds);
    assert!(b_first.loading_start_milliseconds < a_second.finish_milliseconds);
    assert_ne!(a_second.worker, b_first.worker);
}

#[test]
fn worker_shift_is_inclusive_and_search_replaces_an_unavailable_copy_major_seed() {
    let (pattern, raw) = fixture(2);
    let mut options = attending_labor(raw, &[&["cell-a", "cell-b"]], 500);
    options["production"]["routing"]["attending_labor"]["workers"][0]["available_until_milliseconds"] =
        json!(15200);
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced);
    assert_eq!(route.selected.makespan_milliseconds, 15200);
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
    let mut short = options.clone();
    short["production"]["routing"]["attending_labor"]["workers"][0]["available_until_milliseconds"] =
        json!(15199);
    assert_eq!(
        build(&pattern, short).unwrap_err().code,
        RefusalCode::NotConverged
    );
    options["production"]["routing"]["max_search_nodes"] = json!(4);
    assert_eq!(
        build(&pattern, options).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn bounded_labor_search_retains_a_complete_feasible_execution() {
    let (pattern, raw) = fixture(2);
    let mut options = attending_labor(raw, &[&["cell-a", "cell-b"]], 500);
    options["production"]["routing"]["max_search_nodes"] = json!(4);
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.budget_exhausted && !route.search_complete && !route.optimality_proven);
    assert_eq!(route.selected.makespan_milliseconds, 16600);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(
        route.attending_labor.as_ref().unwrap().selected.steps.len(),
        4
    );
    assert_eq!((route.search_nodes, route.work_used), (4, 12));
}

#[test]
fn eligible_assignment_uses_actual_workers_and_relaxes_unused_late_labor() {
    let (pattern, raw) = eligible_fixture(2);
    let options: SewOptions = serde_json::from_value(attending_labor(
        raw,
        &[&["cell-a", "cell-b"], &["cell-c"]],
        500,
    ))
    .unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 10900);
    assert_eq!(program.stitches.len(), 100);
    assert!((program.plan.total_feed_seconds() - 10.0).abs() < 1e-12);
    assert!(route.lower_bound_makespan_milliseconds <= 10900);
    let labor = &route.attending_labor.as_ref().unwrap().selected;
    assert_eq!(
        labor
            .steps
            .iter()
            .filter(|step| step.worker == "worker-0")
            .count(),
        3
    );
    assert_eq!(
        labor
            .steps
            .iter()
            .filter(|step| step.worker == "worker-1")
            .count(),
        1
    );
    let (pattern, mut raw) = eligible_fixture(1);
    raw["production"]["routing"]["cells"][0]["available_at_milliseconds"] = json!(1_000_000);
    raw["production"]["routing"]["cells"][0]["available_until_milliseconds"] = json!(1_005_300);
    refresh_locks(&mut raw);
    let mut raw = attending_labor(raw, &[&["cell-a"], &["cell-b", "cell-c"]], 500);
    raw["production"]["routing"]["attending_labor"]["workers"][0]["available_at_milliseconds"] =
        json!(1_000_000);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 7000);
    assert!(route.lower_bound_makespan_milliseconds <= 7000);
    assert!(
        route
            .attending_labor
            .as_ref()
            .unwrap()
            .selected
            .steps
            .iter()
            .all(|step| step.worker == "worker-1")
    );
}

#[test]
fn worker_arrival_travel_waiting_and_full_unloading_compose_with_fixtures() {
    let (pattern, raw) = fixture(2);
    let mut options = attending_labor(shared_fixtures(raw, 1), &[&["cell-a"], &["cell-b"]], 0);
    let b = &mut options["production"]["routing"]["attending_labor"]["workers"][1];
    b["available_at_milliseconds"] = json!(2000);
    b["initial_arrival_milliseconds"]["cell-b"] = json!(1000);
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    let holding = route.workholding.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 14700);
    assert_eq!(holding.selected.shared_peak_occupancy["common-jigs"], 1);
    let first_b = labor
        .selected
        .steps
        .iter()
        .find(|row| row.cell == "cell-b")
        .unwrap();
    assert_eq!(first_b.departure_milliseconds, 2000);
    assert_eq!(first_b.arrival_milliseconds, 3000);
    assert!(first_b.loading_start_milliseconds > first_b.arrival_milliseconds);
    assert_eq!(labor.selected.travel_milliseconds, 1000);
    for hold in &holding.selected.holds {
        let step = labor
            .selected
            .steps
            .iter()
            .find(|step| step.operation == hold.operation)
            .unwrap();
        assert_eq!(
            hold.acquired_at_milliseconds,
            step.loading_start_milliseconds
        );
        assert_eq!(hold.released_at_milliseconds, step.finish_milliseconds);
    }
}

#[test]
fn routed_labor_requires_complete_unique_qualified_ownership_and_exact_sources() {
    let (pattern, raw) = fixture(2);
    let raw = attending_labor(raw, &[&["cell-a", "cell-b"]], 500);
    let mut mutations: Vec<Value> = Vec::new();
    for (path, value) in [
        (
            "/production/routing/attending_labor/model",
            json!("autonomous_feed"),
        ),
        (
            "/production/routing/attending_labor/allow_estimates",
            json!(false),
        ),
        ("/production/routing/attending_labor/method", json!("")),
        (
            "/production/routing/attending_labor/cells/cell-a",
            json!("0".repeat(64)),
        ),
        (
            "/production/routing/attending_labor/workers/0/id",
            json!("handoff-worker"),
        ),
        (
            "/production/routing/attending_labor/workers/0/cells",
            json!(["cell-a"]),
        ),
        (
            "/production/routing/attending_labor/workers/0/cells",
            json!(["cell-a", "cell-a"]),
        ),
        (
            "/production/routing/attending_labor/workers/0/initial_arrival_milliseconds",
            json!({"cell-a":0}),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers",
            json!([]),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers/0/to",
            json!("cell-a"),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers/0/milliseconds",
            json!(86_400_001),
        ),
        (
            "/production/routing/attending_labor/workers/0/available_at_milliseconds",
            json!(86_400_001),
        ),
        (
            "/production/routing/independence",
            json!("independent_attended_cells_and_transfer_resource/1"),
        ),
    ] {
        let mut changed = raw.clone();
        *changed.pointer_mut(path).unwrap() = value;
        mutations.push(changed);
    }
    let mut duplicate = attending_labor(raw.clone(), &[&["cell-a"], &["cell-b"]], 0);
    duplicate["production"]["routing"]["attending_labor"]["workers"][1]["id"] = json!("worker-0");
    mutations.push(duplicate);
    let mut expired = raw.clone();
    expired["production"]["routing"]["attending_labor"]["workers"][0]["available_at_milliseconds"] =
        json!(20);
    expired["production"]["routing"]["attending_labor"]["workers"][0]["available_until_milliseconds"] =
        json!(19);
    mutations.push(expired);
    let mut stale = raw;
    stale["production"]["routing"]["cells"][0]["handling"]["initial_milliseconds"]["join"] =
        json!(101);
    refresh_cell_locks(&mut stale);
    mutations.push(stale);
    for (index, invalid) in mutations.into_iter().enumerate() {
        assert!(
            build(&pattern, invalid).is_err(),
            "mutation {index} must refuse"
        );
    }
}

#[test]
fn one_transfer_resource_serializes_loaded_handoffs_without_blocking_finished_cells() {
    let (pattern, mut raw) = fixture(3);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let plan = build(&pattern, raw).unwrap();
    let routed = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(routed.selected.makespan_milliseconds, 37600);
    assert_eq!(routed.selected.transfer_milliseconds, 30000);
    assert_eq!(routed.selected.transfers.len(), 3);
    for (index, transfer) in routed.selected.transfers.iter().enumerate() {
        assert_eq!(transfer.start_milliseconds, 5300 + index as u64 * 10000);
        assert_eq!(transfer.finish_milliseconds, 15300 + index as u64 * 10000);
    }
    let a_last = routed
        .selected
        .operations
        .iter()
        .filter(|row| row.cell == "cell-a")
        .map(|row| row.finish_milliseconds)
        .max()
        .unwrap();
    assert_eq!(a_last, 13900);
    // The two other completed garments wait in their independently admitted staging slots.
    assert!(a_last < routed.selected.transfers[0].finish_milliseconds);
}

#[test]
fn routed_preview_uses_the_requested_specialist_and_refuses_wrong_cell_operations() {
    let (pattern, raw) = fixture(2);
    let options: SewOptions = serde_json::from_value(raw).unwrap();
    let a = ftx_export::sewing::preview::svg_cell(&pattern, &options, "cell-a", "join").unwrap();
    let b =
        ftx_export::sewing::preview::svg_cell(&pattern, &options, "cell-b", "reinforce").unwrap();
    assert_eq!(a.matches("<circle class=\"needle\"").count(), 82);
    assert_eq!(b.matches("<circle class=\"needle\"").count(), 42);
    assert!(ftx_export::sewing::preview::svg_cell(&pattern, &options, "cell-b", "join").is_err());
    assert!(ftx_export::sewing::preview::svg(&pattern, &options, "join").is_err());
}

fn reentrant() -> (Pattern, Value) {
    let (pattern, mut raw) = fixture(2);
    let mut pass = raw["passes"][0].clone();
    pass["id"] = json!("finish");
    pass["thread"] = json!("finish-thread");
    pass["after"] = json!(["reinforce"]);
    raw["passes"].as_array_mut().unwrap().push(pass);
    let a = &mut raw["production"]["routing"]["cells"][0];
    let mut q = a["configuration"]["qualifications"][0].clone();
    q["id"] = json!("qualified-finish");
    q["thread"] = json!("finish-thread");
    a["configuration"]["qualifications"]
        .as_array_mut()
        .unwrap()
        .push(q);
    let mut recipe = a["configuration"]["recipes"]["join"].clone();
    recipe["id"] = json!("recipe-finish");
    recipe["thread"] = json!("finish-thread");
    a["configuration"]["recipes"]["finish"] = recipe;
    a["handling"]["initial_milliseconds"]["finish"] = json!(100);
    a["handling"]["final_milliseconds"]["finish"] = json!(200);
    let times = a["ordering"]["setup_times"]["transitions"]
        .as_array_mut()
        .unwrap();
    for (from, to, milliseconds) in [
        ("idle", "finish-thread", 1000),
        ("thread-cell-a", "finish-thread", 5000),
        ("finish-thread", "thread-cell-a", 5000),
    ] {
        times.push(json!({"from":{"needle":"needle-cell-a","thread":from},
            "to":{"needle":"needle-cell-a","thread":to},"milliseconds":milliseconds}));
    }
    raw["production"]["routing"]["route"]
        .as_array_mut()
        .unwrap()
        .push(json!({"operation":"finish","cell":"cell-a"}));
    raw["production"]["routing"]["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"cell-b","to":"cell-a","milliseconds":700}));
    refresh_locks(&mut raw);
    (pattern, raw)
}

#[test]
fn reentrant_route_batches_machine_setups_and_retains_a_complete_bounded_incumbent() {
    let (pattern, raw) = reentrant();
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    // Cell A alone needs 16 s feed, 1.2 s loading/unloading, its 1 s initial setup and one 5 s change.
    // A feasible pipeline reaches that independent machine-work lower bound exactly.
    assert_eq!(route.selected.makespan_milliseconds, 23200);
    assert_eq!(route.baseline.makespan_milliseconds, 41100);
    assert_eq!(route.selected.operations.len(), 6);
    assert_eq!(route.selected.transfers.len(), 4);
    assert_eq!(plan.total_stitch_intervals(), 200);
    let mut capped = raw;
    capped["production"]["routing"]["max_search_nodes"] = json!(6);
    let capped = build(&pattern, capped).unwrap();
    let retained = capped
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(retained.selected.operations.len(), 6);
    assert_eq!(retained.selected.makespan_milliseconds, 41100);
    assert!(retained.search_nodes <= 6);
    assert!(retained.budget_exhausted && !retained.search_complete && !retained.optimality_proven);
}

#[test]
fn split_seam_coverage_is_admitted_across_specialists_and_checked_on_the_unchanged_pattern() {
    let (pattern, mut raw) = fixture(2);
    raw["passes"][0]["source_range"] = json!([0.0, 0.5]);
    raw["passes"][1]["source_range"] = json!([0.5, 1.0]);
    refresh_locks(&mut raw);
    let plan = build(&pattern, raw.clone()).unwrap();
    assert_eq!(plan.total_stitch_intervals(), 60);
    assert!((plan.total_feed_seconds() - 6.0).abs() < 1e-12);
    raw["passes"][1]["source_range"] = json!([0.6, 1.0]);
    refresh_locks(&mut raw);
    assert!(build(&pattern, raw).is_err());
}

#[test]
fn search_replaces_an_out_of_window_baseline_with_a_complete_feasible_route() {
    let (pattern, mut raw) = reentrant();
    raw["production"]["routing"]["cells"][0]["available_until_milliseconds"] = json!(23200);
    refresh_locks(&mut raw);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced && route.optimality_proven);
    assert_eq!(route.selected.makespan_milliseconds, 23200);
    assert_eq!(route.selected.operations.len(), 6);
    assert_eq!(route.selected.transfers.len(), 4);
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
}

#[test]
fn inclusive_cell_and_transfer_windows_cover_unloading_and_complete_handoffs() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["cells"][0]["available_until_milliseconds"] = json!(9600);
    raw["production"]["routing"]["cells"][1]["available_until_milliseconds"] = json!(12600);
    raw["production"]["routing"]["transfer"]["available_until_milliseconds"] = json!(10300);
    refresh_locks(&mut raw);
    assert!(build(&pattern, raw.clone()).is_ok());
    for (kind, index, end) in [
        ("cell", 0, 9599),
        ("cell", 1, 12599),
        ("transfer", 0, 10299),
    ] {
        let mut refused = raw.clone();
        if kind == "cell" {
            refused["production"]["routing"]["cells"][index]["available_until_milliseconds"] =
                json!(end);
            refresh_locks(&mut refused);
        } else {
            refused["production"]["routing"]["transfer"]["available_until_milliseconds"] =
                json!(end);
        }
        let error = build(&pattern, refused).unwrap_err();
        assert_eq!(
            error.code,
            RefusalCode::NotConverged,
            "{kind} {index}: {error:?}"
        );
    }
}

#[test]
fn routing_refuses_stale_sources_missing_semantics_and_unqualified_machine_substitution() {
    let (pattern, raw) = fixture(2);
    let mut cases = Vec::new();
    let mut bad = raw.clone();
    bad["production"]["routing"]["cell_locks"]["cell-a"] = json!("00".repeat(32));
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["cells"][1]["configuration"]["qualifications"][0]["source"]["note"] =
        json!("Changed source under the same ID");
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["allow_estimates"] = json!(false);
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["transfer"]["allow_estimates"] = json!(false);
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["staging_capacity"] = json!(1);
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["route"]
        .as_array_mut()
        .unwrap()
        .pop();
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["route"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["transfer"]["transfers"] = json!([]);
    cases.push(bad);
    let mut bad = raw.clone();
    bad["production"]["routing"]["cells"][1]["configuration"]["recipes"]["reinforce"]["max_stitch_mm"] =
        json!(2.5);
    refresh_locks(&mut bad);
    cases.push(bad);
    let mut bad = raw;
    bad["passes"][0]["after"] = json!(["reinforce"]);
    refresh_locks(&mut bad);
    cases.push(bad);
    for (index, bad) in cases.into_iter().enumerate() {
        assert!(
            build(&pattern, bad).is_err(),
            "invalid route case {index} admitted"
        );
    }
}

#[test]
fn routed_operations_contribute_only_actual_specialist_yarn_before_a_shared_purchase() {
    let (pattern, mut raw) = fixture(2);
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for (index, cell) in raw["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        cell["configuration"]["qualifications"][0]["thread_consumption"] = json!({
            "channels_complete":true,"evidence":"estimate","allow_estimates":true,
            "source":source("thread"),"method":"Synthetic complete channel consumption with per-operation allowances",
            "channels":[{"id":"all-required-thread","material":yarn,
                "metres_per_traversal":([0.01,0.02][index]),"start_allowance_m":([0.1,0.05][index]),
                "end_allowance_m":([0.2,0.05][index])}]
        });
    }
    raw["consumables"] = json!({"purchasing":{
        "quote_book":{"schema":"ftx-textile-quotes/1","quotes":[{
            "offer_id":"routed-yarn-offer","material_id":yarn.id,"material_sha256":yarn.expected_sha256,
            "supplier":"synthetic-supplier","sku":"shared-yarn","price":10.0,"quantity":2.0,"unit":"linear_meter",
            "minimum_quantity":2.0,"order_increment":2.0,"price_breaks":[{"minimum_quantity":4.0,"price":7.0}],
            "currency":"USD","region":"test","quality":"new","terms":"synthetic merchandise only",
            "observed_on":"2026-10-27","available":true,"available_quantity":4.0,"maximum_continuous_quantity":2.0,
            "source":"test:shared-routed-yarn-offer","source_sha256":"ab".repeat(32)
        }]},
        "market":{"currency":"USD","region":"test","quality":"new","terms":"synthetic merchandise only",
            "as_of":"2026-10-27","max_age_days":2,"require_observed_quantity":true,"require_observed_continuous_length":true}
    }});
    refresh_locks(&mut raw);
    let plan = build(&pattern, raw).unwrap();
    let report = plan.consumables.as_ref().unwrap();
    assert!(report.complete_consumption_coverage && report.complete_mass_coverage);
    assert_eq!(report.operation_channels.len(), 2);
    assert_eq!(report.material_requirements.len(), 1);
    assert!((report.total_required_length_m.unwrap() - 2.4).abs() < 1e-12);
    let contribution: BTreeMap<_, _> = report
        .operation_channels
        .iter()
        .map(|row| (row.cell.as_deref().unwrap(), row))
        .collect();
    assert_eq!(contribution["cell-a"].stitch_intervals, 80);
    assert_eq!(contribution["cell-b"].stitch_intervals, 40);
    assert!((contribution["cell-a"].required_length_m - 1.4).abs() < 1e-12);
    assert!((contribution["cell-b"].required_length_m - 1.0).abs() < 1e-12);
    let orders = report.purchasing.as_ref().unwrap();
    assert_eq!(orders.material_orders.len(), 1);
    assert_eq!(orders.least_observed_independent_order_total, Some(14.0));
    assert_eq!(
        orders.material_orders[0]
            .least_observed_order
            .as_ref()
            .unwrap()
            .order_quantity,
        4.0
    );
}

#[test]
fn routed_recipe_selection_uses_only_each_specialists_setup_domain() {
    use ftx_export::sewing_selection::Request;

    let (pattern, options) = fixture(2);
    let authored = options["passes"][1].clone();
    // The listed choice retains the authored pass. The specialist's fixed override remains the
    // actual process, so its setup must never be demanded from the other cell.
    let mut request = json!({"schema":"ftx-sewing-selection/5","options":options,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "alternatives":[{"operation":"reinforce","recipes":[{"id":"same-authored-pass",
            "needle":authored["needle"],"thread":authored["thread"],
            "max_stitch_mm":authored["max_stitch_mm"],
            "stitches_per_minute":authored["stitches_per_minute"]}]}]});
    let result = serde_json::from_value::<Request>(request.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(result.trials.len(), 2);
    assert!(result.trials.iter().all(|trial| trial.refusal.is_none()));
    assert_eq!(result.selected_objective_seconds, Some(12.6));
    assert_eq!(
        result.selected_choices.as_ref().unwrap()["reinforce"],
        "template"
    );
    let plan = result.selected_plan.as_ref().unwrap();
    assert_eq!(plan.total_stitch_intervals(), 120);
    assert!(plan.ordering_report().is_none());
    assert_eq!(
        serde_json::to_value(plan).unwrap(),
        serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap()
    );
    request["schema"] = json!("ftx-sewing-selection/1");
    request["objective"] = json!("minimize_feed_seconds");
    let feed = serde_json::from_value::<Request>(request.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(feed.trials[0].feed_seconds, Some(12.0));
    assert_eq!(feed.selected_plan.unwrap().total_stitch_intervals(), 120);
    for (schema, objective) in [
        ("ftx-sewing-selection/2", "minimize_feed_and_setup_seconds"),
        (
            "ftx-sewing-selection/4",
            "minimize_modeled_production_seconds",
        ),
    ] {
        request["schema"] = json!(schema);
        request["objective"] = json!(objective);
        let refusal = serde_json::from_value::<Request>(request.clone())
            .unwrap()
            .select(&pattern)
            .unwrap_err();
        assert!(
            refusal.message.contains("serial time objectives"),
            "{refusal}"
        );
    }
}

fn route_selection() -> (Pattern, Value) {
    let (pattern, mut original) = fixture(2);
    original["production"]["routing"]["cells"][1]["available_at_milliseconds"] = json!(18000);
    refresh_locks(&mut original);
    let mut alternative = original.clone();
    let route = &mut alternative["production"]["routing"];
    route["cells"][1]["id"] = json!("cell-c");
    route["cells"][1]["available_at_milliseconds"] = json!(0);
    route["cells"][1]["configuration"]["recipes"]["reinforce"]["max_stitch_mm"] = json!(4.0);
    route["route"][1]["cell"] = json!("cell-c");
    route["transfer"]["transfers"][0]["to"] = json!("cell-c");
    route["source"] = source("available-specialists");
    refresh_locks(&mut alternative);
    let request = json!({"schema":"ftx-sewing-selection/6","options":original,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "route_candidates":[{"id":"available-specialists","routing":alternative["production"]["routing"]}]});
    (pattern, request)
}

#[test]
fn route_selection_compares_actual_complete_schedules_and_replays_winning_geometry() {
    use ftx_export::sewing_selection::Request;

    let (pattern, raw) = route_selection();
    let request: Request = serde_json::from_value(raw).unwrap();
    let original = serde_json::to_value(&request).unwrap();
    let result = request.select(&pattern).unwrap();
    assert_eq!(result.schema, "ftx-sewing-selection-report/6");
    assert_eq!(result.candidate_combinations, 2);
    assert_eq!(result.trials[0].route_choice.as_deref(), Some("template"));
    assert_eq!(result.trials[0].objective_seconds, Some(23.1));
    assert_eq!(result.trials[0].feed_seconds, Some(12.0));
    assert_eq!(result.trials[1].objective_seconds, Some(13.1));
    assert_eq!(result.trials[1].feed_seconds, Some(13.0));
    assert_eq!(
        result.selected_route.as_deref(),
        Some("available-specialists")
    );
    assert!(result.search_complete && !result.budget_exhausted);
    assert_eq!(result.optimality_proven, result.unresolved_trials == 0);
    let plan = result.selected_plan.as_ref().unwrap();
    assert_eq!(plan.total_stitch_intervals(), 130);
    assert_eq!(plan.options.passes.len(), 2);
    assert_eq!(
        plan.options.production.as_ref().unwrap().production_copies,
        Some(2)
    );
    assert_eq!(
        serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap(),
        serde_json::to_value(plan).unwrap()
    );
    let stitches = SewProgram::build(&pattern, &plan.options).unwrap();
    assert_eq!(stitches.stitches.len(), 130);
    assert!(
        stitches
            .stitches
            .iter()
            .all(|stitch| { matches!(stitch.cell.as_deref(), Some("cell-a" | "cell-c")) })
    );
    assert!(!plan.hardware_execution_authorized && !plan.physical_seam_quality_validated);
    assert_eq!(serde_json::to_value(&request).unwrap(), original);
}

#[test]
fn completion_deadline_filters_authored_routes_and_preserves_original_makespan_scores() {
    use ftx_export::sewing_selection::{
        Request,
        deadline::{Basis, Status},
    };

    let (pattern, mut raw) = route_selection();
    raw["completion_deadline_milliseconds"] = json!(13100);
    let result = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(result.schema, "ftx-sewing-selection-report/7");
    assert_eq!(
        result.selected_route.as_deref(),
        Some("available-specialists")
    );
    assert_eq!(result.trials[0].objective_seconds, Some(23.1));
    assert_eq!(result.trials[1].objective_seconds, Some(13.1));
    let excluded = result.trials[0].completion_deadline.as_ref().unwrap();
    assert_eq!(excluded.status, Status::Excluded);
    assert!(excluded.lower_bound_makespan_milliseconds.unwrap() > 13100);
    let feasible = result.trials[1].completion_deadline.as_ref().unwrap();
    assert_eq!(feasible.status, Status::Feasible);
    assert_eq!(feasible.basis, Some(Basis::RoutedMakespan));
    assert_eq!(feasible.selected_makespan_milliseconds, Some(13100));
    assert_eq!(result.selected_objective_seconds, Some(13.1));
}

#[test]
fn eligible_route_deadline_does_not_turn_an_unproved_miss_into_infeasibility() {
    use ftx_export::sewing_selection::{Request, deadline::Status};

    let (pattern, options) = eligible_fixture(2);
    let pass = &options["passes"][1];
    let mut raw = json!({"schema":"ftx-sewing-selection/5","options":options,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "completion_deadline_milliseconds":9299,
        "alternatives":[{"operation":"reinforce","recipes":[{"id":"same-authored-pass",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let missed = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(missed.selected_plan.is_none() && !missed.no_feasible_listed_recipe);
    assert!(missed.search_complete && !missed.optimality_proven);
    assert_eq!(missed.unresolved_trials, 2);
    for trial in &missed.trials {
        assert_eq!(trial.objective_seconds, Some(9.3));
        let receipt = trial.completion_deadline.as_ref().unwrap();
        assert_eq!(receipt.status, Status::Unresolved);
        assert_eq!(receipt.selected_makespan_milliseconds, Some(9300));
        assert!(receipt.lower_bound_makespan_milliseconds.unwrap() <= 9299);
        assert_eq!(receipt.timing_optimality_proven, Some(false));
    }
    raw["completion_deadline_milliseconds"] = json!(9300);
    let feasible = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(feasible.selected_objective_seconds, Some(9.3));
    assert!(!feasible.optimality_proven && feasible.unresolved_trials == 2);
    assert_eq!(
        feasible.trials[0]
            .completion_deadline
            .as_ref()
            .unwrap()
            .status,
        Status::Feasible
    );
    raw["completion_deadline_milliseconds"] = json!(0);
    let excluded = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(excluded.no_feasible_listed_recipe && excluded.unresolved_trials == 0);
}

#[test]
fn routed_calendar_deadline_uses_exact_milliseconds_when_float_seconds_coincide() {
    use ftx_export::sewing_selection::{Request, deadline::Status};

    const FINISH: u64 = 9_007_199_254_740_991;
    let (pattern, options) = fixture(1);
    let options = availability_calendars(
        options,
        json!({"cell-b":[{
        "start_milliseconds":FINISH - 2800,"end_milliseconds":FINISH}]}),
    );
    let pass = &options["passes"][1];
    let mut request: Request = serde_json::from_value(json!({
        "schema":"ftx-sewing-selection/5","options":options,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "completion_deadline_milliseconds":FINISH - 1,
        "alternatives":[{"operation":"reinforce","recipes":[{"id":"same-authored-pass",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]}))
    .unwrap();
    assert_eq!(FINISH as f64 / 1000.0, (FINISH - 1) as f64 / 1000.0);
    let missed = request.select(&pattern).unwrap();
    assert!(missed.selected_plan.is_none() && !missed.no_feasible_listed_recipe);
    let receipt = missed.trials[0].completion_deadline.as_ref().unwrap();
    assert_eq!(receipt.selected_makespan_milliseconds, Some(FINISH));
    assert_eq!(receipt.status, Status::Unresolved);
    request.completion_deadline_milliseconds = Some(FINISH);
    let exact = request.select(&pattern).unwrap();
    assert!(exact.selected_plan.is_some());
    assert_eq!(
        exact.trials[0].completion_deadline.as_ref().unwrap().status,
        Status::Feasible
    );
}

#[test]
fn route_and_recipe_search_share_one_cap_and_preserve_complete_incumbents() {
    use ftx_export::sewing_selection::Request;

    let (pattern, mut raw) = route_selection();
    raw["max_plan_evaluations"] = json!(1);
    let bounded = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(bounded.selected_route.as_deref(), Some("template"));
    assert_eq!(bounded.selected_objective_seconds, Some(23.1));
    assert!(bounded.budget_exhausted && !bounded.optimality_proven);
    let pass = raw["options"]["passes"][1].clone();
    raw["alternatives"] = json!([{"operation":"reinforce","recipes":[{
        "id":"authored-again","needle":pass["needle"],"thread":pass["thread"],
        "max_stitch_mm":pass["max_stitch_mm"],"stitches_per_minute":pass["stitches_per_minute"]}]}]);
    raw["max_plan_evaluations"] = json!(3);
    let bounded = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(bounded.candidate_combinations, 4);
    assert_eq!(bounded.trials.len(), 3);
    assert_eq!(bounded.trials[0].route_choice.as_deref(), Some("template"));
    assert_eq!(bounded.trials[1].route_choice.as_deref(), Some("template"));
    assert_eq!(bounded.trials[1].choices["reinforce"], "authored-again");
    assert_eq!(
        bounded.trials[2].route_choice.as_deref(),
        Some("available-specialists")
    );
    assert_eq!(
        bounded.selected_route.as_deref(),
        Some("available-specialists")
    );
    assert_eq!(
        bounded.selected_choices.as_ref().unwrap()["reinforce"],
        "template"
    );
    assert!(bounded.budget_exhausted && !bounded.search_complete && !bounded.optimality_proven);
    raw["max_plan_evaluations"] = json!(4);
    let complete = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(complete.search_complete && !complete.budget_exhausted);
    assert_eq!(complete.selected_route, bounded.selected_route);
    assert_eq!(
        serde_json::to_value(complete.selected_plan).unwrap(),
        serde_json::to_value(bounded.selected_plan).unwrap()
    );
}

#[test]
fn route_selection_retains_stale_unresolved_and_equal_candidates_in_canonical_order() {
    use ftx_export::sewing_selection::Request;

    let (pattern, mut raw) = route_selection();
    let mut equal = raw["route_candidates"][0].clone();
    equal["id"] = json!("z-equal");
    let mut stale = equal.clone();
    stale["id"] = json!("stale-lock");
    stale["routing"]["cell_locks"]["cell-c"] = json!("00".repeat(32));
    let mut unresolved = equal.clone();
    unresolved["id"] = json!("unresolved-window");
    unresolved["routing"]["transfer"]["available_until_milliseconds"] = json!(0);
    raw["route_candidates"]
        .as_array_mut()
        .unwrap()
        .extend([equal, unresolved, stale]);
    raw["max_plan_evaluations"] = json!(5);
    let result = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    let ids: Vec<_> = result
        .trials
        .iter()
        .map(|trial| trial.route_choice.as_deref().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "template",
            "available-specialists",
            "stale-lock",
            "unresolved-window",
            "z-equal"
        ]
    );
    assert!(
        result.trials[2]
            .refusal
            .as_ref()
            .unwrap()
            .message
            .contains("lock")
    );
    assert_eq!(
        result.trials[3].refusal.as_ref().unwrap().code,
        RefusalCode::NotConverged
    );
    assert_eq!(
        result.selected_route.as_deref(),
        Some("available-specialists")
    );
    assert!(result.unresolved_trials > 0 && !result.optimality_proven && result.search_complete);
    raw["route_candidates"].as_array_mut().unwrap().reverse();
    let reordered = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(
        serde_json::to_value(result.trials).unwrap(),
        serde_json::to_value(reordered.trials).unwrap()
    );
    assert_eq!(result.selected_route, reordered.selected_route);
}

#[test]
fn unavailable_route_evidence_retains_other_routes_without_claiming_an_optimum() {
    use ftx_export::sewing_selection::Request;

    let (pattern, mut raw) = route_selection();
    raw["route_candidates"][0]["routing"]["cells"][1]["ordering"]["setup_times"]["transitions"] =
        json!([]);
    let result = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(result.selected_route.as_deref(), Some("template"));
    assert_eq!(result.trials.len(), 2);
    assert!(result.trials[1].refusal.is_some());
    assert!(result.trials[1].objective_unavailable.is_some());
    assert!(result.trials[1].objective_seconds.is_none());
    assert!(result.search_complete && !result.optimality_proven && result.unresolved_trials > 0);

    let (pattern, mut raw) = route_selection();
    raw["options"]["production"]["routing"]["cells"][1]["ordering"]["setup_times"] = Value::Null;
    let result = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(
        result.selected_route.as_deref(),
        Some("available-specialists")
    );
    assert!(result.trials[0].objective_unavailable.is_some());
    assert!(!result.optimality_proven);

    let (pattern, mut raw) = route_selection();
    let mut unqualified = raw["options"].clone();
    unqualified["production"]["routing"] = raw["route_candidates"][0]["routing"].clone();
    unqualified["production"]["routing"]["cells"][1]["configuration"]["qualifications"][0]["materials"]
        [0] = json!("00".repeat(32));
    refresh_locks(&mut unqualified);
    raw["route_candidates"][0]["routing"] = unqualified["production"]["routing"].clone();
    let result = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(result.selected_route.as_deref(), Some("template"));
    assert!(
        result.trials[1]
            .refusal
            .as_ref()
            .unwrap()
            .message
            .contains("exact stack")
    );
}

#[test]
fn route_selection_requires_opt_in_source_identity_and_reserves_the_largest_candidate() {
    use ftx_export::sewing_selection::Request;

    let (pattern, raw) = route_selection();
    let mut wrong_schema = raw.clone();
    wrong_schema["schema"] = json!("ftx-sewing-selection/5");
    assert!(
        serde_json::from_value::<Request>(wrong_schema)
            .unwrap()
            .select(&pattern)
            .is_err()
    );
    for id in ["", "template"] {
        let mut invalid = raw.clone();
        invalid["route_candidates"][0]["id"] = json!(id);
        assert!(
            serde_json::from_value::<Request>(invalid)
                .unwrap()
                .select(&pattern)
                .is_err()
        );
    }
    let mut duplicate = raw.clone();
    let candidate = duplicate["route_candidates"][0].clone();
    duplicate["route_candidates"]
        .as_array_mut()
        .unwrap()
        .push(candidate);
    assert!(
        serde_json::from_value::<Request>(duplicate)
            .unwrap()
            .select(&pattern)
            .is_err()
    );
    let mut expensive = raw.clone();
    expensive["route_candidates"][0]["routing"]["max_search_nodes"] = json!(100000);
    let request: Request = serde_json::from_value(expensive).unwrap();
    assert_eq!(
        request.select(&pattern).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    let mut study_candidate = raw.clone();
    study_candidate["route_candidates"][0]["routing"]["max_search_nodes"] = json!(80000);
    assert!(
        serde_json::from_value::<Request>(study_candidate.clone())
            .unwrap()
            .scheduling_work_bound()
            .is_ok()
    );
    let binding =
        json!({"schema":"ftx-material-bindings/1","default":pattern.raw()["fabric"]["material"]});
    let study: ftx_export::material_study::Request = serde_json::from_value(json!({
        "schema":"ftx-material-study/1",
        "variants":[{"key":"first","changes":binding},{"key":"second","changes":binding}],
        "sewing_selection":study_candidate
    }))
    .unwrap();
    assert_eq!(
        study.evaluate(&pattern).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    let request: Request = serde_json::from_value(raw).unwrap();
    let mut changed = pattern.raw().clone();
    changed["fabric"]["material"]["record"]["name"] = json!("Different exact specimen");
    let result = request.select(&Pattern::new(changed)).unwrap();
    assert!(result.selected_plan.is_none() && result.selected_route.is_none());
    assert!(result.trials.iter().all(|trial| trial.refusal.is_some()));
    assert!(!result.optimality_proven);
}

#[test]
fn route_selection_study_reserves_complete_replays_for_inherited_cutting_quantity() {
    use ftx_export::sewing_selection::Request;

    let (pattern, mut selection) = route_selection();
    selection["options"]["production"]["production_copies"] = Value::Null;
    selection["options"]["production"]["routing"]["staging_capacity"] = json!(4);
    selection["route_candidates"][0]["routing"]["staging_capacity"] = json!(4);
    selection["route_candidates"][0]["routing"]["max_search_nodes"] = json!(49_990);
    // At one copy the two-route bound fits twice; four copies add replay work to every plan.
    assert_eq!(
        serde_json::from_value::<Request>(selection.clone())
            .unwrap()
            .scheduling_work_bound()
            .unwrap(),
        99_988
    );
    let binding =
        json!({"schema":"ftx-material-bindings/1","default":pattern.raw()["fabric"]["material"]});
    for production_copies in [Value::Null, json!(4)] {
        selection["options"]["production"]["production_copies"] = production_copies;
        let study: ftx_export::material_study::Request = serde_json::from_value(json!({
            "schema":"ftx-material-study/1",
            "variants":[{"key":"first","changes":binding},{"key":"second","changes":binding}],
            "cutting":{"copies":4,"gap_mm":2.0,"edge_margin_mm":0.0,"end_margin_mm":0.0},
            "sewing_selection":selection
        }))
        .unwrap();
        let refusal = study.evaluate(&pattern).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
        assert!(refusal.message.contains("aggregate recipe/ordering"));
    }
}

#[test]
fn routed_study_compares_actual_specialist_sources_and_preserves_independent_refusals() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = fixture(2);
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for cell in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["configuration"]["qualifications"][0]["thread_consumption"] = json!({
            "channels_complete":true,"evidence":"estimate","allow_estimates":true,
            "source":source("study-thread"),"method":"Synthetic total thread per actual specialist stitch",
            "channels":[{"id":"complete-thread","material":yarn,"metres_per_traversal":0.01,
                "start_allowance_m":0.0,"end_allowance_m":0.0}]
        });
    }
    options["consumables"] = json!({});
    refresh_locks(&mut options);
    let mut input = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"routed","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern.raw()["fabric"]["material"]}}],"sewing":options,
        "assembly_mass":{"schema":"ftx-assembly-mass/1","inventory_complete":true,"extras":[]},
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"},
                {"metric":"thread_required_length_m","direction":"minimize"}]}});
    let result = serde_json::to_value(
        serde_json::from_value::<Request>(input.clone())
            .unwrap()
            .evaluate(&pattern)
            .unwrap(),
    )
    .unwrap();
    let row = &result["alternatives"][0];
    assert_eq!(row["sewing"]["status"], "available");
    assert_eq!(row["metrics"]["stitch_intervals"], 120);
    assert_eq!(row["metrics"]["sewing_parallel_makespan_seconds"], 12.6);
    assert!((row["metrics"]["thread_required_length_m"].as_f64().unwrap() - 1.2).abs() < 1e-12);
    assert!(row["metrics"]["sewing_setup_seconds"].is_null());
    assert!(row["metrics"]["sewing_modeled_production_seconds"].is_null());
    assert_eq!(result["comparison"]["frontier"], json!(["routed"]));
    let bound =
        Pattern::from_json(row["binding"]["result"]["pattern_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        row["sewing"]["result"],
        serde_json::to_value(build(&bound, input["sewing"].clone()).unwrap()).unwrap()
    );
    input["sewing"]["production"]["routing"]["transfer"]["available_until_milliseconds"] = json!(0);
    let refused = serde_json::to_value(
        serde_json::from_value::<Request>(input)
            .unwrap()
            .evaluate(&pattern)
            .unwrap(),
    )
    .unwrap();
    let failed = &refused["alternatives"][0];
    assert_eq!(failed["sewing"]["status"], "refused");
    assert_eq!(failed["assembly_mass"]["status"], "available");
    assert!(failed["metrics"]["sewing_parallel_makespan_seconds"].is_null());
    assert_eq!(refused["comparison"]["frontier"], json!([]));
}

#[test]
fn shared_fixture_capacity_controls_routed_completion_and_exact_stitches() {
    let (pattern, raw) = fixture(2);
    for (capacity, finish, peak) in [(1, 14700, 1), (2, 12600, 2)] {
        let options: SewOptions =
            serde_json::from_value(shared_fixtures(raw.clone(), capacity)).unwrap();
        let program = SewProgram::build(&pattern, &options).unwrap();
        let production = program.plan.production.as_ref().unwrap();
        let route = production.routing.as_ref().unwrap();
        let holding = route.workholding.as_ref().unwrap();
        assert_eq!(program.plan.schema, "ftx-sewing-plan/20");
        assert_eq!(production.schema, "ftx-sewing-production/8");
        assert_eq!(route.schema, "ftx-sewing-routing/3");
        assert_eq!(route.selected.makespan_milliseconds, finish);
        assert_eq!(program.stitches.len(), 120);
        assert_eq!(program.plan.total_feed_seconds(), 12.0);
        assert_eq!(holding.selected.holds.len(), 4);
        assert_eq!(holding.selected.shared_peak_occupancy["common-jigs"], peak);
        assert_eq!(holding.selected.shared_final_occupancy["common-jigs"], 0);
        assert!(
            !holding.physical_pool_access_validated
                && !holding.fixture_geometry_and_access_validated
        );
        for cell in ["cell-a", "cell-b"] {
            assert_eq!(holding.selected.local_peak_occupancy[cell]["jig"], 1);
            assert_eq!(holding.selected.local_final_occupancy[cell]["jig"], 0);
        }
        for hold in &holding.selected.holds {
            let operation = route
                .selected
                .operations
                .iter()
                .find(|operation| operation.id == hold.operation)
                .unwrap();
            assert_eq!(
                hold.acquired_at_milliseconds,
                operation.loading_start_milliseconds
            );
            assert_eq!(hold.released_at_milliseconds, operation.finish_milliseconds);
            assert_eq!(hold.copy, operation.copy);
            assert_eq!(hold.cell, operation.cell);
        }
        if capacity == 1 {
            // Independent capacity-one verification, not the scheduler's reservation sweep.
            let mut intervals: Vec<_> = holding
                .selected
                .holds
                .iter()
                .map(|hold| (hold.acquired_at_milliseconds, hold.released_at_milliseconds))
                .collect();
            intervals.sort_unstable();
            assert!(intervals.windows(2).all(|pair| pair[0].1 <= pair[1].0));
            assert_eq!(route.baseline.makespan_milliseconds, 16100);
            assert!(route.search_complete && !route.optimality_proven);
        }
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
        if capacity == 1 {
            capture_routed_fixture("sewing-pattern.json", pattern.raw());
            capture_routed_fixture("sewing-options.json", &options);
            capture_routed_fixture("sewing-program.json", &program);
        }
    }
}

#[test]
fn routed_fixtures_cover_future_reservations_and_complete_unloading() {
    let (pattern, raw) = fixture(2);
    let mut options = shared_fixtures(raw, 1);
    options["production"]["routing"]["max_search_nodes"] = json!(4);
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let rows: BTreeMap<_, _> = route
        .selected
        .operations
        .iter()
        .map(|row| (row.id.as_str(), row))
        .collect();
    // Dispatch constructs B0 before A1 even though A1's unpooled earliest start is only 5300ms.
    // The future B0 reservation [6000,8800) excludes that full 4300ms A1 interval.
    assert_eq!(rows["0/reinforce"].loading_start_milliseconds, 6000);
    assert_eq!(rows["0/reinforce"].feed_finish_milliseconds, 8600);
    assert_eq!(rows["0/reinforce"].finish_milliseconds, 8800);
    assert_eq!(rows["1/join"].loading_start_milliseconds, 8800);
    assert_eq!(rows["1/join"].finish_milliseconds, 13100);
    assert_eq!(route.selected.makespan_milliseconds, 16100);
    assert!(route.budget_exhausted && !route.optimality_proven);
    assert_eq!(route.search_nodes, 4);
    assert_eq!(route.work_used, 12);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(route.workholding.as_ref().unwrap().selected.holds.len(), 4);
}

#[test]
fn routed_local_resource_names_do_not_create_shared_inventory() {
    let (pattern, raw) = fixture(2);
    let mut options = shared_fixtures(raw, 1);
    let route = &mut options["production"]["routing"];
    route.as_object_mut().unwrap().remove("shared_workholding");
    route["independence"] = json!("independent_attended_cells_and_transfer_resource/1");
    let plan = build(&pattern, options.clone()).unwrap();
    let routed = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let holding = routed.workholding.as_ref().unwrap();
    assert_eq!(routed.selected.makespan_milliseconds, 12600);
    assert!(holding.shared_workholding.is_none());
    assert!(holding.selected.shared_peak_occupancy.is_empty());
    assert!(
        holding
            .selected
            .holds
            .iter()
            .all(|hold| hold.pool.is_none())
    );
    options["production"]["routing"]["cells"][0]["workholding"]["holds"][0]["units"] = json!(2);
    refresh_locks(&mut options);
    let error = build(&pattern, options).unwrap_err();
    assert_eq!(error.code, RefusalCode::InvalidDocument);
    assert!(error.message.contains("exceeds local resource"));
}

#[test]
fn routed_pool_demands_sum_all_bound_resources_and_require_every_pool() {
    let (pattern, raw) = fixture(2);
    let mut options = shared_fixtures(raw, 2);
    for cell in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["workholding"]["resources"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"guide","capacity":1}));
        let mut guide = cell["workholding"]["holds"][0].clone();
        guide["id"] = json!("guide-hold");
        guide["resource"] = json!("guide");
        cell["workholding"]["holds"]
            .as_array_mut()
            .unwrap()
            .push(guide);
    }
    for cell in ["cell-a", "cell-b"] {
        options["production"]["routing"]["shared_workholding"]["bindings"]
            .as_array_mut()
            .unwrap()
            .push(json!({"cell":cell,"resource":"guide","pool":"common-jigs"}));
    }
    refresh_pool_locks(&mut options);
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 14700);
    assert_eq!(
        route
            .workholding
            .as_ref()
            .unwrap()
            .selected
            .shared_peak_occupancy["common-jigs"],
        2
    );
    options["production"]["routing"]["shared_workholding"]["resources"][0]["capacity"] = json!(1);
    let error = build(&pattern, options.clone()).unwrap_err();
    assert_eq!(error.code, RefusalCode::InvalidDocument);
    assert!(error.message.contains("exceeds shared pool"));
    // Two separately qualified pools must be available together, even when one has spare units.
    options["production"]["routing"]["shared_workholding"]["resources"] = json!([
        {"id":"common-jigs","capacity":2},{"id":"common-guides","capacity":1}]);
    for binding in options["production"]["routing"]["shared_workholding"]["bindings"]
        .as_array_mut()
        .unwrap()
    {
        if binding["resource"] == "guide" {
            binding["pool"] = json!("common-guides");
        }
    }
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 14700);
    let peaks = &route
        .workholding
        .as_ref()
        .unwrap()
        .selected
        .shared_peak_occupancy;
    assert_eq!(peaks["common-jigs"], 1);
    assert_eq!(peaks["common-guides"], 1);
}

#[test]
fn routed_fixture_protocol_sources_and_retained_lifecycles_are_independently_admitted() {
    let (pattern, raw) = fixture(2);
    let options = shared_fixtures(raw, 1);
    let mut cases = Vec::new();
    let mut bad = options.clone();
    bad["production"]["routing"]["shared_workholding"]["allow_estimates"] = json!(false);
    cases.push(bad);
    let mut bad = options.clone();
    bad["production"]["routing"]["shared_workholding"]["release_protocol"] =
        json!("available_at_feed_completion_with_access_in_cell_handling/1");
    cases.push(bad);
    let mut bad = options.clone();
    bad["production"]["routing"]["independence"] =
        json!("independent_attended_cells_and_transfer_resource/1");
    cases.push(bad);
    let mut bad = options.clone();
    bad["production"]["routing"]["shared_workholding"]["bindings"][0]["resource"] =
        json!("undeclared");
    cases.push(bad);
    let mut bad = options.clone();
    bad["production"]["routing"]["cells"][0]["handling"]["initial_milliseconds"]["join"] =
        json!(101);
    refresh_locks(&mut bad); // Re-admitting the cell does not silently re-admit old shared-pool access.
    cases.push(bad);
    let mut bad = options.clone();
    bad["production"]["routing"]["cells"][0]["workholding"]["allow_estimates"] = json!(false);
    refresh_pool_locks(&mut bad);
    cases.push(bad);
    let mut bad = options;
    bad["production"]["routing"]["cells"][0]["workholding"]["qualifications"]["join"][0]["sha256"] =
        json!("00".repeat(32));
    refresh_cell_locks(&mut bad);
    bad["production"]["routing"]["shared_workholding"]["cells"] =
        bad["production"]["routing"]["cell_locks"].clone();
    cases.push(bad);
    for (index, options) in cases.into_iter().enumerate() {
        assert!(
            build(&pattern, options).is_err(),
            "invalid routed fixture source case {index}"
        );
    }
    let (pattern, options) = reentrant();
    let mut options = shared_fixtures(options, 1);
    options["production"]["routing"]["cells"][0]["workholding"]["holds"][0]["acquire"] =
        json!("join");
    options["production"]["routing"]["cells"][0]["workholding"]["holds"][0]["release"] =
        json!("finish");
    refresh_pool_locks(&mut options);
    let error = build(&pattern, options).unwrap_err();
    assert!(
        error
            .message
            .contains("retained or transported occupied fixtures")
    );
}

#[test]
fn retained_routed_local_fixtures_control_reentrant_capacity_and_exact_stitches() {
    for (capacity, finish) in [(1, 41100), (2, 23200)] {
        let (pattern, raw) = retained_fixtures(capacity, None);
        let options: SewOptions = serde_json::from_value(raw).unwrap();
        let program = SewProgram::build(&pattern, &options).unwrap();
        let production = program.plan.production.as_ref().unwrap();
        let route = production.routing.as_ref().unwrap();
        let holding = route.workholding.as_ref().unwrap();
        assert_eq!(program.plan.schema, "ftx-sewing-plan/25");
        assert_eq!(production.schema, "ftx-sewing-production/13");
        assert_eq!(route.schema, "ftx-sewing-routing/8");
        assert_eq!(
            route.search_scope,
            "coupled_cell_retained_fixture_append_dispatch/1"
        );
        assert_eq!(holding.schema, "ftx-sewing-routed-workholding/2");
        assert_eq!(route.selected.makespan_milliseconds, finish);
        assert_eq!(
            holding.selected.local_peak_occupancy["cell-a"]["jig"],
            capacity
        );
        assert_eq!(holding.selected.local_final_occupancy["cell-a"]["jig"], 0);
        assert_eq!(holding.selected.local_final_occupancy["cell-b"]["jig"], 0);
        assert!(holding.selected.shared_peak_occupancy.is_empty());
        assert_eq!(program.stitches.len(), 200);
        assert_eq!(program.plan.total_stitch_intervals(), 200);
        assert_eq!(route.selected.transfers.len(), 4);
        // A has 17.2 seconds of mandatory feed/handling, one 1-second initial setup and
        // one 5-second setup change. Two jigs recover that independently known 23.2-second
        // machine-work bound; one jig forces both complete garment routes to run serially.
        assert_eq!(route.optimality_proven, capacity == 2);
        for (timeline, operations) in [
            (&holding.baseline, &route.baseline.operations),
            (&holding.selected, &route.selected.operations),
        ] {
            assert_eq!(timeline.holds.len(), 4);
            for hold in &timeline.holds {
                let acquire = operations
                    .iter()
                    .find(|op| op.id == hold.operation)
                    .unwrap();
                let release_id = hold.release_operation.as_deref().unwrap_or(&hold.operation);
                let release = operations.iter().find(|op| op.id == release_id).unwrap();
                assert_eq!(hold.cell, acquire.cell);
                assert_eq!(hold.cell, release.cell);
                assert_eq!(hold.copy, acquire.copy);
                assert_eq!(hold.copy, release.copy);
                assert_eq!(
                    hold.acquired_at_milliseconds,
                    acquire.loading_start_milliseconds
                );
                assert_eq!(hold.released_at_milliseconds, release.finish_milliseconds);
                if hold.cell == "cell-a" {
                    assert_eq!(acquire.operation_id, "join");
                    assert_eq!(release.operation_id, "finish");
                    assert!(hold.release_operation.is_some());
                    let middle = operations
                        .iter()
                        .find(|op| op.copy == hold.copy && op.operation_id == "reinforce")
                        .unwrap();
                    assert!(acquire.finish_milliseconds < middle.loading_start_milliseconds);
                    assert!(middle.finish_milliseconds < release.loading_start_milliseconds);
                } else {
                    assert!(hold.release_operation.is_none());
                }
            }
            if capacity == 1 {
                let mut local: Vec<_> = timeline
                    .holds
                    .iter()
                    .filter(|hold| hold.cell == "cell-a")
                    .map(|hold| (hold.acquired_at_milliseconds, hold.released_at_milliseconds))
                    .collect();
                local.sort_unstable();
                assert!(local.windows(2).all(|pair| pair[0].1 <= pair[1].0));
            }
        }
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
        if capacity == 1 {
            capture_routed_fixture("retained-sewing-pattern.json", pattern.raw());
            capture_routed_fixture("retained-sewing-options.json", &options);
            capture_routed_fixture("retained-sewing-program.json", &program);
        }
    }
}

#[test]
fn retained_routed_shared_fixtures_wait_for_real_releases_and_refuse_self_blocking_routes() {
    let (pattern, raw) = retained_fixtures(1, Some(1));
    // B cannot borrow the only pooled jig: A retains it until finish, which follows B.
    // Waiting without dispatching that release cannot manufacture another inventory unit.
    let refusal = build(&pattern, raw).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NotConverged);
    let (pattern, raw) = retained_fixtures(1, Some(2));
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let holding = route.workholding.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 41100);
    assert_eq!(holding.selected.shared_peak_occupancy["common-jigs"], 2);
    assert_eq!(holding.selected.shared_final_occupancy["common-jigs"], 0);
    assert_eq!(
        holding.release_protocol,
        "available_after_declared_release_unload_at_owning_cell/1"
    );
    for copy in 0..2 {
        let held = holding
            .selected
            .holds
            .iter()
            .find(|hold| hold.copy == copy && hold.cell == "cell-a")
            .unwrap();
        let borrowed = holding
            .selected
            .holds
            .iter()
            .find(|hold| hold.copy == copy && hold.cell == "cell-b")
            .unwrap();
        assert!(held.acquired_at_milliseconds < borrowed.acquired_at_milliseconds);
        assert!(borrowed.released_at_milliseconds < held.released_at_milliseconds);
    }
}

#[test]
fn retained_routed_fixtures_span_passive_calendar_gaps_and_release_after_full_unloading() {
    let (pattern, mut raw) = retained_fixtures(1, None);
    raw["production"]["routing"]["cells"][0]["handling"]["final_milliseconds"]["finish"] =
        json!(2200);
    refresh_locks(&mut raw);
    let raw = availability_calendars(
        raw,
        json!({
            "cell-a":[{"start_milliseconds":0,"end_milliseconds":5300},
                      {"start_milliseconds":20000,"end_milliseconds":100000}]
        }),
    );
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let rows: BTreeMap<_, _> = route
        .selected
        .operations
        .iter()
        .map(|op| (op.id.as_str(), op))
        .collect();
    assert_eq!(rows["0/join"].loading_start_milliseconds, 0);
    assert_eq!(rows["0/join"].finish_milliseconds, 5300);
    assert_eq!(rows["0/finish"].loading_start_milliseconds, 20000);
    assert_eq!(rows["0/finish"].feed_finish_milliseconds, 29100);
    assert_eq!(rows["0/finish"].finish_milliseconds, 31300);
    assert_eq!(rows["1/join"].loading_start_milliseconds, 31300);
    let holding = route.workholding.as_ref().unwrap();
    let held = holding
        .selected
        .holds
        .iter()
        .find(|hold| hold.copy == 0 && hold.cell == "cell-a")
        .unwrap();
    assert_eq!(
        (held.acquired_at_milliseconds, held.released_at_milliseconds),
        (0, 31300)
    );
    assert_eq!(holding.selected.local_peak_occupancy["cell-a"]["jig"], 1);
    assert_eq!(holding.selected.local_final_occupancy["cell-a"]["jig"], 0);
    assert_eq!(route.selected.makespan_milliseconds, 55600);
}

#[test]
fn retained_routed_fixture_protocols_and_source_consent_are_independently_admitted() {
    let (pattern, raw) = retained_fixtures(1, Some(2));
    let mut cases = Vec::new();
    let mut old_route = raw.clone();
    old_route["production"]["routing"]["protocol"] = json!("unloaded_between_operations/1");
    old_route["production"]["routing"]["shared_workholding"]["release_protocol"] =
        json!("available_after_unload_with_access_in_cell_handling/1");
    cases.push(old_route);
    let mut old_pool = raw.clone();
    old_pool["production"]["routing"]["shared_workholding"]["release_protocol"] =
        json!("available_after_unload_with_access_in_cell_handling/1");
    cases.push(old_pool);
    let mut unqualified = raw.clone();
    unqualified["production"]["routing"]["cells"][0]["workholding"]["allow_estimates"] =
        json!(false);
    refresh_pool_locks(&mut unqualified);
    cases.push(unqualified);
    let mut reversed = raw.clone();
    reversed["production"]["routing"]["cells"][0]["workholding"]["holds"][0]["acquire"] =
        json!("finish");
    reversed["production"]["routing"]["cells"][0]["workholding"]["holds"][0]["release"] =
        json!("join");
    refresh_pool_locks(&mut reversed);
    cases.push(reversed);
    let mut stale_pool = raw;
    stale_pool["production"]["routing"]["cells"][0]["handling"]["final_milliseconds"]["finish"] =
        json!(201);
    refresh_locks(&mut stale_pool);
    cases.push(stale_pool);
    for (index, options) in cases.into_iter().enumerate() {
        let refusal = build(&pattern, options).unwrap_err();
        assert_eq!(
            refusal.code,
            RefusalCode::InvalidDocument,
            "retained fixture source case {index}"
        );
    }
}

#[test]
fn retained_routed_eligible_choices_pair_acquisition_and_release_at_the_actual_cell() {
    for (blocked, complete) in [("cell-a", "cell-c"), ("cell-c", "cell-a")] {
        let (pattern, mut raw) = retained_fixtures(1, None);
        raw["production"]["production_copies"] = json!(1);
        let route = &mut raw["production"]["routing"];
        let mut alternate = route["cells"][0].clone();
        alternate["id"] = json!("cell-c");
        alternate["configuration"]["machine"]["id"] = json!("synthetic-retained-alternate-c");
        for qualification in alternate["configuration"]["qualifications"]
            .as_array_mut()
            .unwrap()
        {
            qualification["machine"] = json!("synthetic-retained-alternate-c");
        }
        alternate["ordering"]["setup_times"]["machine"] = json!("synthetic-retained-alternate-c");
        alternate["workholding"]["method"] = json!(
            "Synthetic stationary cell C jig reservation across unloaded join and finish operations"
        );
        route["cells"].as_array_mut().unwrap().push(alternate);
        for cell in route["cells"].as_array_mut().unwrap() {
            if cell["id"] == blocked {
                cell["available_until_milliseconds"] = json!(5300);
            }
        }
        route["model"] = json!("eligible_operation_route/1");
        route["route"][0]["cell"] = json!(blocked);
        route["route"][0]["eligible_cells"] = json!([blocked, complete]);
        route["route"][1]["eligible_cells"] = json!(["cell-b"]);
        route["route"][2]["cell"] = json!(complete);
        route["route"][2]["eligible_cells"] = json!([complete, blocked]);
        route["transfer"]["transfers"]
            .as_array_mut()
            .unwrap()
            .extend([
                json!({"from":"cell-c","to":"cell-b","milliseconds":700}),
                json!({"from":"cell-b","to":"cell-c","milliseconds":700}),
            ]);
        refresh_locks(&mut raw);
        let plan = build(&pattern, raw).unwrap();
        let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
        assert!(route.baseline_replaced);
        assert_eq!(route.selected.makespan_milliseconds, 18800);
        for operation in route
            .selected
            .operations
            .iter()
            .filter(|op| op.operation_id != "reinforce")
        {
            assert_eq!(operation.cell, complete);
        }
        let holding = route.workholding.as_ref().unwrap();
        assert_eq!(holding.cells.len(), 3);
        assert_eq!(holding.selected.holds.len(), 2);
        assert!(
            holding
                .selected
                .holds
                .iter()
                .all(|hold| hold.cell != blocked)
        );
        assert_eq!(holding.selected.local_peak_occupancy[blocked]["jig"], 0);
        assert_eq!(holding.selected.local_final_occupancy[blocked]["jig"], 0);
        assert_eq!(holding.selected.local_peak_occupancy[complete]["jig"], 1);
        let hold = holding
            .selected
            .holds
            .iter()
            .find(|hold| hold.cell == complete)
            .unwrap();
        assert_eq!(hold.operation, "0/join");
        assert_eq!(hold.release_operation.as_deref(), Some("0/finish"));
    }
}

#[test]
fn routed_fixture_windows_recover_complete_seeds_and_keep_unknown_search_unresolved() {
    let (pattern, raw) = fixture(2);
    let mut options = shared_fixtures(raw, 1);
    options["production"]["routing"]["cells"][1]["available_until_milliseconds"] = json!(14700);
    refresh_pool_locks(&mut options);
    let mut capped = options.clone();
    capped["production"]["routing"]["max_search_nodes"] = json!(4);
    assert_eq!(
        build(&pattern, capped).unwrap_err().code,
        RefusalCode::NotConverged
    );
    let plan = build(&pattern, options.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced && route.search_complete);
    assert!(!route.optimality_proven);
    assert_eq!(route.selected.makespan_milliseconds, 14700);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(route.workholding.as_ref().unwrap().baseline.holds.len(), 4);
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
    options["production"]["routing"]["cells"][1]["available_until_milliseconds"] = json!(14699);
    refresh_pool_locks(&mut options);
    let error = build(&pattern, options).unwrap_err();
    assert_eq!(error.code, RefusalCode::NotConverged);
    assert!(
        error
            .message
            .contains("does not establish unrestricted production infeasibility")
    );
}

#[test]
fn routed_fixture_completion_reaches_material_studies_and_changed_materials_refuse() {
    use ftx_export::material_study::Request;

    let (pattern, raw) = fixture(2);
    let options = shared_fixtures(raw, 1);
    let material = pattern.raw()["fabric"]["material"].clone();
    let mut changed = material.clone();
    changed["record"]["properties"]["thickness"]["value"] = json!(0.45);
    let request: Request = serde_json::from_value(json!({
        "schema":"ftx-material-study/1",
        "variants":[
            {"key":"qualified","changes":{"schema":"ftx-material-bindings/1","default":material}},
            {"key":"changed-stack","changes":{"schema":"ftx-material-bindings/1","default":changed}}],
        "sewing":options,
        "assembly_mass":{"schema":"ftx-assembly-mass/1","inventory_complete":true,"extras":[]},
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}
    })).unwrap();
    let report = request.evaluate(&pattern).unwrap();
    capture_routed_fixture("study-pattern.json", pattern.raw());
    capture_routed_fixture("study-request.json", &request);
    capture_routed_fixture("study-report.json", &report);
    let result = serde_json::to_value(report).unwrap();
    let alternatives = result["alternatives"].as_array().unwrap();
    let qualified = alternatives
        .iter()
        .find(|row| row["key"] == "qualified")
        .unwrap();
    assert_eq!(qualified["sewing"]["status"], "available");
    assert_eq!(
        qualified["metrics"]["sewing_parallel_makespan_seconds"],
        14.7
    );
    assert_eq!(qualified["metrics"]["stitch_intervals"], 120);
    assert_eq!(
        qualified["sewing"]["result"]["production"]["routing"]["workholding"]["selected"]["shared_peak_occupancy"]
            ["common-jigs"],
        1
    );
    let refused = alternatives
        .iter()
        .find(|row| row["key"] == "changed-stack")
        .unwrap();
    assert_eq!(refused["sewing"]["status"], "refused");
    assert!(refused["metrics"]["sewing_parallel_makespan_seconds"].is_null());
    assert_eq!(refused["assembly_mass"]["status"], "available");
    assert_eq!(result["comparison"]["frontier"], json!(["qualified"]));
}

fn eligible_fixture(copies: usize) -> (Pattern, Value) {
    let (pattern, mut raw) = fixture(copies);
    let mut alternate = raw["production"]["routing"]["cells"][0].clone();
    alternate["id"] = json!("cell-c");
    alternate["available_until_milliseconds"] = json!(3300);
    alternate["configuration"]["machine"]["id"] = json!("synthetic-alternate-c");
    alternate["configuration"]["machine"]["stitch_mm"] = json!([4, 6]);
    let q = &mut alternate["configuration"]["qualifications"][0];
    q["id"] = json!("qualified-alternate-join");
    q["machine"] = json!("synthetic-alternate-c");
    q["needle"] = json!("needle-c");
    q["thread"] = json!("thread-c");
    q["stitch_mm"] = json!([4, 6]);
    let recipe = &mut alternate["configuration"]["recipes"]["join"];
    recipe["id"] = json!("alternate-join");
    recipe["needle"] = json!("needle-c");
    recipe["thread"] = json!("thread-c");
    recipe["max_stitch_mm"] = json!(5);
    alternate["ordering"]["initial_setup"]["needle"] = json!("needle-c");
    alternate["ordering"]["setup_times"]["machine"] = json!("synthetic-alternate-c");
    let change = &mut alternate["ordering"]["setup_times"]["transitions"][0];
    change["from"]["needle"] = json!("needle-c");
    change["to"] = json!({"needle":"needle-c","thread":"thread-c"});
    let routing = &mut raw["production"]["routing"];
    routing["model"] = json!("eligible_operation_route/1");
    routing["cells"][0]["available_until_milliseconds"] = json!(5300);
    routing["cells"].as_array_mut().unwrap().push(alternate);
    routing["route"][0]["eligible_cells"] = json!(["cell-a", "cell-c"]);
    routing["route"][1]["eligible_cells"] = json!(["cell-b"]);
    routing["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"cell-c","to":"cell-b","milliseconds":900}));
    refresh_locks(&mut raw);
    (pattern, raw)
}

/// Exhaust all four first-stage assignments and all six precedence-respecting dispatch orders.
/// This small integer oracle uses the independent synthetic phase inputs, no planner or receipt.
fn independently_enumerated_finish() -> u64 {
    independently_enumerated_window_finish([0, 0], [None, None]).unwrap()
}

fn independently_enumerated_window_finish(
    releases: [u64; 2],
    deadlines: [Option<u64>; 2],
) -> Option<u64> {
    let orders = [
        [0, 0, 1, 1],
        [0, 1, 0, 1],
        [0, 1, 1, 0],
        [1, 0, 0, 1],
        [1, 0, 1, 0],
        [1, 1, 0, 0],
    ];
    let mut best = u64::MAX;
    for assignment in [[0, 0], [0, 2], [2, 0], [2, 2]] {
        for order in orders {
            let mut stage = [0; 2];
            let mut garment = [0u64; 2];
            let mut machines = [0u64; 3];
            let mut set_up = [false; 3];
            let mut mover = 0;
            let mut feasible = true;
            for copy in order {
                let cell = if stage[copy] == 0 {
                    assignment[copy]
                } else {
                    1
                };
                let arrived = if stage[copy] == 0 {
                    releases[copy]
                } else {
                    mover =
                        mover.max(garment[copy]) + if assignment[copy] == 0 { 700 } else { 900 };
                    mover
                };
                let setup = if set_up[cell] {
                    0
                } else {
                    [1000, 500, 1000][cell]
                };
                let finish =
                    machines[cell].max(arrived) + 100 + setup + [4000, 2000, 2000][cell] + 200;
                if finish > [5300, u64::MAX, 3300][cell]
                    || (stage[copy] == 1 && deadlines[copy].is_some_and(|limit| finish > limit))
                {
                    feasible = false;
                    break;
                }
                machines[cell] = finish;
                garment[copy] = finish;
                set_up[cell] = true;
                stage[copy] += 1;
            }
            if feasible {
                best = best.min(*garment.iter().max().unwrap());
            }
        }
    }
    (best != u64::MAX).then_some(best)
}

#[test]
fn eligible_fixture_demand_follows_selected_cells_and_only_executed_holds() {
    let (pattern, raw) = eligible_fixture(2);
    let refusal = build(&pattern, shared_fixtures(raw.clone(), 1)).unwrap_err();
    // Both first-stage windows require the two machines to run concurrently; one common jig
    // cannot support that assignment, even though every cell has its own declared capacity.
    assert_eq!(refusal.code, RefusalCode::NotConverged);

    let options: SewOptions = serde_json::from_value(shared_fixtures(raw, 2)).unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(
        route.selected.makespan_milliseconds,
        independently_enumerated_finish()
    );
    assert_eq!(program.stitches.len(), 100);
    assert_eq!(program.plan.total_feed_seconds(), 10.0);
    assert_eq!(route.schema, "ftx-sewing-routing/3");
    assert_eq!(route.reference_scope, Some("seed_route_one_garment/1"));
    let fixtures = route.workholding.as_ref().unwrap();
    assert_eq!(fixtures.cells.len(), 3); // All eligible source qualifications are retained.
    for timeline in [&fixtures.baseline, &fixtures.selected] {
        assert_eq!(timeline.holds.len(), 4); // No duplicate hold from the unchosen join cell.
        assert_eq!(timeline.shared_peak_occupancy["common-jigs"], 2);
        assert_eq!(timeline.shared_final_occupancy["common-jigs"], 0);
        let mut counts = BTreeMap::new();
        for hold in &timeline.holds {
            *counts.entry(hold.cell.as_str()).or_insert(0) += 1;
        }
        assert_eq!(
            counts,
            BTreeMap::from([("cell-a", 1), ("cell-b", 2), ("cell-c", 1)])
        );
    }
    for operation in &route.selected.operations {
        let hold = fixtures
            .selected
            .holds
            .iter()
            .find(|hold| hold.operation == operation.id)
            .unwrap();
        assert_eq!(hold.cell, operation.cell);
        assert_eq!(
            hold.acquired_at_milliseconds,
            operation.loading_start_milliseconds
        );
        assert_eq!(hold.released_at_milliseconds, operation.finish_milliseconds);
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &options).unwrap()).unwrap()
    );
}

#[test]
fn eligible_unpooled_local_fixture_remains_independent_and_stale_source_refuses() {
    let (pattern, raw) = eligible_fixture(2);
    let mut raw = shared_fixtures(raw, 1);
    raw["production"]["routing"]["shared_workholding"]["bindings"]
        .as_array_mut()
        .unwrap()
        .retain(|binding| binding["cell"] != "cell-c");
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    // The unpooled alternate finishes at3300. Shared cell-a holds until5300, so cell-b's
    // 2800ms first operation starts at5300 and its2300ms second finishes at10400.
    assert_eq!(route.selected.makespan_milliseconds, 10400);
    let fixtures = route.workholding.as_ref().unwrap();
    assert_eq!(fixtures.selected.holds.len(), 4);
    assert_eq!(fixtures.selected.shared_peak_occupancy["common-jigs"], 1);
    assert_eq!(fixtures.selected.local_peak_occupancy["cell-c"]["jig"], 1);
    assert!(
        fixtures
            .selected
            .holds
            .iter()
            .filter(|hold| hold.cell == "cell-c")
            .all(|hold| hold.pool.is_none())
    );

    // Exact complete cell/pool locks cannot turn a stale local material/process qualification
    // into source evidence, including for an alternate eligible machine.
    raw["production"]["routing"]["cells"][2]["workholding"]["qualifications"]["join"][0]["sha256"] =
        json!("00".repeat(32));
    refresh_cell_locks(&mut raw);
    raw["production"]["routing"]["shared_workholding"]["cells"] =
        raw["production"]["routing"]["cell_locks"].clone();
    let refusal = build(&pattern, raw).unwrap_err();
    assert!(refusal.message.contains("qualification"), "{refusal}");
}

#[test]
fn eligible_cells_find_a_mixed_complete_batch_and_replay_actual_recipe_geometry() {
    let (pattern, raw) = eligible_fixture(2);
    let options: SewOptions = serde_json::from_value(raw).unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    let plan = &program.plan;
    let production = plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    assert_eq!(independently_enumerated_finish(), 9300);
    assert_eq!(
        route.selected.makespan_milliseconds,
        independently_enumerated_finish()
    );
    assert!(route.baseline_replaced && route.search_complete && !route.budget_exhausted);
    assert!(route.lower_bound_makespan_milliseconds <= route.selected.makespan_milliseconds);
    assert!(!route.optimality_proven); // Exhaustive append dispatch is not unrestricted timing proof.
    assert_eq!(route.schema, "ftx-sewing-routing/2");
    assert_eq!(route.reference_scope, Some("seed_route_one_garment/1"));
    assert_eq!(plan.schema, "ftx-sewing-plan/19");
    assert_eq!(production.schema, "ftx-sewing-production/7");
    assert_eq!((plan.stitch_intervals, plan.feed_seconds), (60, 6.0));
    assert_eq!(
        (plan.total_stitch_intervals(), plan.total_feed_seconds()),
        (100, 10.0)
    );
    assert_eq!(program.stitches.len(), 100);
    assert_eq!(route.selected.transfer_milliseconds, 1600);
    let mut counts = BTreeMap::new();
    for operation in &production.operations {
        let cell = operation.cell.as_deref().unwrap();
        let source = plan.parallel_cell_plan(cell).unwrap();
        let seam = &source.seams[operation.seam_index];
        assert_eq!(seam.pass.operation_id(), operation.operation_id);
        assert_eq!(seam.qualification_id, operation.qualification_id);
        assert_eq!(seam.stitch_intervals, operation.stitch_intervals);
        assert_eq!(seam.feed_seconds, operation.feed_seconds);
        *counts.entry(cell).or_insert(0) += operation.stitch_intervals;
    }
    assert_eq!(
        counts,
        BTreeMap::from([("cell-a", 40), ("cell-b", 40), ("cell-c", 20)])
    );
    for stitch in &program.stitches {
        let cell = stitch.cell.as_deref().unwrap();
        let seam = &plan.parallel_cell_plan(cell).unwrap().seams[stitch.operation];
        assert_eq!(stitch.a_mm, seam.stations.a[stitch.to_station]);
        assert_eq!(stitch.b_mm, seam.stations.b[stitch.to_station]);
    }
    for transfer in &route.selected.transfers {
        let before = route
            .selected
            .operations
            .iter()
            .find(|row| row.copy == transfer.copy && row.operation_id == transfer.from_operation)
            .unwrap();
        let after = route
            .selected
            .operations
            .iter()
            .find(|row| row.copy == transfer.copy && row.operation_id == transfer.to_operation)
            .unwrap();
        assert_eq!(transfer.from, before.cell);
        assert_eq!(transfer.to, after.cell);
        assert!(transfer.start_milliseconds >= before.finish_milliseconds);
        assert!(after.loading_start_milliseconds >= transfer.finish_milliseconds);
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &plan.options).unwrap()).unwrap()
    );
}

#[test]
fn eligible_search_bounds_keep_only_complete_incumbents_and_ignore_unused_late_cells() {
    let (pattern, mut raw) = eligible_fixture(2);
    raw["production"]["routing"]["max_search_nodes"] = json!(4);
    assert_eq!(
        build(&pattern, raw.clone()).unwrap_err().code,
        RefusalCode::NotConverged
    );
    raw["production"]["routing"]["cells"][0]
        .as_object_mut()
        .unwrap()
        .remove("available_until_milliseconds");
    refresh_locks(&mut raw);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(!route.baseline_replaced && route.budget_exhausted && !route.optimality_proven);
    assert_eq!((route.search_nodes, route.work_used), (4, 12));
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(plan.total_stitch_intervals(), 120);
    let (pattern, mut raw) = eligible_fixture(1);
    raw["production"]["routing"]["cells"][0]["available_at_milliseconds"] = json!(1_000_000);
    raw["production"]["routing"]["cells"][0]["available_until_milliseconds"] = json!(1_005_300);
    refresh_locks(&mut raw);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 7000);
    assert!(
        route
            .selected
            .operations
            .iter()
            .all(|row| row.cell != "cell-a")
    );
    assert!(route.lower_bound_makespan_milliseconds <= 7000);
}

#[test]
fn eligible_domains_require_every_declared_alternative_and_directed_handoff() {
    let (pattern, raw) = eligible_fixture(2);
    let mut cases = Vec::new();
    for (field, value) in [
        ("model", json!("fixed_operation_route/1")),
        ("max_search_nodes", json!(3)),
    ] {
        let mut bad = raw.clone();
        bad["production"]["routing"][field] = value;
        cases.push(bad);
    }
    for cells in [
        json!([]),
        json!(["cell-a", "cell-a"]),
        json!(["cell-c"]),
        json!(["cell-a", "absent"]),
    ] {
        let mut bad = raw.clone();
        bad["production"]["routing"]["route"][0]["eligible_cells"] = cells;
        cases.push(bad);
    }
    let mut bad = raw.clone();
    bad["production"]["routing"]["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .pop();
    cases.push(bad);
    let mut bad = raw;
    bad["production"]["routing"]["cells"][2]["configuration"]["recipes"]["join"]["max_stitch_mm"] =
        json!(2.5);
    refresh_locks(&mut bad);
    cases.push(bad);
    for (index, bad) in cases.into_iter().enumerate() {
        assert!(
            build(&pattern, bad).is_err(),
            "invalid eligible domain {index} admitted"
        );
    }
}

#[test]
fn eligible_yarn_and_study_protocols_include_only_selected_operations_even_on_used_cells() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = eligible_fixture(2);
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for (index, cell) in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        cell["configuration"]["qualifications"][0]["thread_consumption"] = json!({
            "channels_complete":true,"evidence":"estimate","allow_estimates":true,
            "source":source("eligible-thread"),"method":"Synthetic complete consumption per actual operation",
            "channels":[{"id":"complete","material":yarn,
                "metres_per_traversal":([0.01,0.02,0.03][index]),
                "start_allowance_m":([0.1,0.05,0.2][index]),
                "end_allowance_m":([0.2,0.05,0.1][index])}]});
    }
    // C is used for one join. It also qualifies reinforcement, but its closed window makes that
    // alternative unused. That unexecuted operation deliberately has no consumption evidence.
    let c = &mut options["production"]["routing"]["cells"][2];
    let mut q = c["configuration"]["qualifications"][0].clone();
    q["id"] = json!("unused-c-reinforcement");
    q["thread"] = json!("unused-thread");
    q.as_object_mut().unwrap().remove("thread_consumption");
    c["configuration"]["qualifications"]
        .as_array_mut()
        .unwrap()
        .push(q);
    let mut recipe = c["configuration"]["recipes"]["join"].clone();
    recipe["id"] = json!("unused-reinforcement");
    recipe["thread"] = json!("unused-thread");
    c["configuration"]["recipes"]["reinforce"] = recipe;
    c["handling"]["initial_milliseconds"]["reinforce"] = json!(100);
    c["handling"]["final_milliseconds"]["reinforce"] = json!(200);
    for (from, to) in [
        ("idle", "unused-thread"),
        ("thread-c", "unused-thread"),
        ("unused-thread", "thread-c"),
    ] {
        c["ordering"]["setup_times"]["transitions"]
            .as_array_mut()
            .unwrap()
            .push(json!({
            "from":{"needle":"needle-c","thread":from},
            "to":{"needle":"needle-c","thread":to},"milliseconds":1000}));
    }
    options["production"]["routing"]["route"][1]["eligible_cells"] = json!(["cell-b", "cell-c"]);
    options["production"]["routing"]["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"cell-a","to":"cell-c","milliseconds":600}));
    options["consumables"] = json!({});
    refresh_locks(&mut options);
    let plan = build(&pattern, options.clone()).unwrap();
    assert_eq!(plan.parallel_cell_plan("cell-c").unwrap().seams.len(), 2);
    let consumption = plan.consumables.as_ref().unwrap();
    assert!(consumption.complete_consumption_coverage && consumption.complete_mass_coverage);
    assert!(consumption.missing_operations.is_empty());
    assert_eq!(consumption.operation_channels.len(), 3);
    assert!((consumption.total_required_length_m.unwrap() - 2.6).abs() < 1e-12);
    let counts: BTreeMap<_, _> = consumption
        .operation_channels
        .iter()
        .map(|row| {
            (
                (row.cell.as_deref().unwrap(), row.operation_id.as_str()),
                row.stitch_intervals,
            )
        })
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([
            (("cell-a", "join"), 40),
            (("cell-b", "reinforce"), 40),
            (("cell-c", "join"), 20)
        ])
    );
    let request: Request = serde_json::from_value(json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"eligible","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern.raw()["fabric"]["material"]}}],"sewing":options,
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"},
                {"metric":"thread_required_length_m","direction":"minimize"}]}}))
    .unwrap();
    let report = serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap();
    assert_eq!(report["comparison"]["frontier"], json!(["eligible"]));
    assert_eq!(
        report["alternatives"][0]["metrics"]["stitch_intervals"],
        100
    );
    assert!(
        (report["alternatives"][0]["metrics"]["thread_required_length_m"]
            .as_f64()
            .unwrap()
            - 2.6)
            .abs()
            < 1e-12
    );
}

#[test]
fn eligible_recipe_selection_scores_makespan_and_refuses_unoptimized_feed_or_cost_claims() {
    use ftx_export::sewing_selection::Request;

    let (pattern, options) = eligible_fixture(2);
    let authored = &options["passes"][1];
    let mut request = json!({"schema":"ftx-sewing-selection/5","options":options,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "alternatives":[{"operation":"reinforce","recipes":[{"id":"same-authored-pass",
            "needle":authored["needle"],"thread":authored["thread"],
            "max_stitch_mm":authored["max_stitch_mm"],
            "stitches_per_minute":authored["stitches_per_minute"]}]}]});
    let selected = serde_json::from_value::<Request>(request.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(selected.selected_objective_seconds, Some(9.3));
    assert_eq!(
        selected
            .selected_plan
            .as_ref()
            .unwrap()
            .total_stitch_intervals(),
        100
    );
    assert!(!selected.optimality_proven);
    for (schema, objective) in [
        ("ftx-sewing-selection/1", "minimize_feed_seconds"),
        (
            "ftx-sewing-selection/3",
            "minimize_thread_observed_order_cost",
        ),
    ] {
        request["schema"] = json!(schema);
        request["objective"] = json!(objective);
        let error = serde_json::from_value::<Request>(request.clone())
            .unwrap()
            .select(&pattern)
            .unwrap_err();
        assert!(
            error.message.contains("cannot claim their own minimum"),
            "{error}"
        );
    }
}

fn feed_fixture() -> (Pattern, Value) {
    let (pattern, mut options) = eligible_fixture(1);
    let route = &mut options["production"]["routing"];
    route["objective"] = json!("minimize_feed_milliseconds");
    route["feed_time_search"] = json!({});
    // The lower-feed path is available later. Minimizing occupied feed must not silently
    // become the existing elapsed-completion objective or prune a later but cheaper assignment.
    route["cells"][2]["available_at_milliseconds"] = json!(5000);
    route["cells"][2]["available_until_milliseconds"] = json!(20000);
    refresh_locks(&mut options);
    (pattern, options)
}

fn feed_selection(options: &Value) -> Value {
    json!({"schema":"ftx-sewing-selection/6","options":options,
        "objective":"minimize_routed_feed_milliseconds","max_plan_evaluations":2,
        "route_candidates":[{"id":"same-qualified-route","routing":options["production"]["routing"]}]})
}

#[test]
fn material_studies_use_selected_routed_feed_milliseconds_without_rounding_raw_seconds() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = feed_fixture();
    for (cell, operation) in [(1, "reinforce"), (2, "join")] {
        options["production"]["routing"]["cells"][cell]["configuration"]["recipes"][operation]["stitches_per_minute"] =
            json!(603.0);
    }
    refresh_locks(&mut options);
    let evaluate = |input: Value| {
        let request: Request = serde_json::from_value(input).unwrap();
        serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap()
    };
    for selected in [false, true] {
        let mut input = json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"scheduled","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern.raw()["fabric"]["material"]}}],
            "comparison":{"basis":"nominal","objectives":[{
                "metric":"sewing_scheduled_feed_milliseconds","direction":"minimize"}]}});
        if selected {
            input["sewing_selection"] = feed_selection(&options);
        } else {
            input["sewing"] = options.clone();
        }
        let report = evaluate(input.clone());
        assert_eq!(report["comparison"]["frontier"], json!(["scheduled"]));
        let row = &report["alternatives"][0];
        let plan = &row["sewing"]["result"];
        let actual = plan["production"]["routing"]["selected"]["scheduled_feed_milliseconds"]
            .as_u64()
            .unwrap();
        assert_eq!(actual, 3982);
        assert_eq!(row["metrics"]["sewing_scheduled_feed_milliseconds"], actual);
        let reading = &report["comparison"]["alternatives"][0]["readings"]["sewing_scheduled_feed_milliseconds"];
        assert_eq!(reading["value"], 3982.0);
        assert_eq!(reading["unit"], "ms");
        assert_eq!(reading["consumer"], "sewing");
        assert!(reading.get("reported_bounds").is_none());
        assert_eq!(
            (row["metrics"]["feed_seconds"].as_f64().unwrap() * 1000.0).ceil() as u64,
            3981
        );
        if selected {
            assert_eq!(
                row["sewing_selection"]["result"]["selected_scheduled_feed_milliseconds"],
                actual
            );
        }
        let mut inherited = input.clone();
        let production = if selected {
            &mut inherited["sewing_selection"]["options"]["production"]
        } else {
            &mut inherited["sewing"]["production"]
        };
        production
            .as_object_mut()
            .unwrap()
            .remove("production_copies");
        let inherited = evaluate(inherited);
        assert_eq!(
            inherited["alternatives"][0]["metrics"]["sewing_scheduled_feed_milliseconds"],
            actual
        );
        assert_eq!(
            inherited["alternatives"][0]["sewing"]["result"]["options"]["production"]["production_copies"],
            1
        );
        assert_eq!(inherited["comparison"]["frontier"], json!(["scheduled"]));
        for (maximum, eligible) in [(3981, false), (3982, true)] {
            let mut limited = input.clone();
            limited["comparison"]["constraints"] = json!([{
                "metric":"sewing_scheduled_feed_milliseconds","maximum":maximum}]);
            let limited = evaluate(limited);
            assert_eq!(
                limited["comparison"]["alternatives"][0]["eligible"],
                eligible
            );
            assert_eq!(limited["alternatives"], report["alternatives"]);
        }
        let mut bounded = input;
        bounded["comparison"]["basis"] = json!("reported_bounds");
        assert!(
            serde_json::from_value::<Request>(bounded)
                .unwrap()
                .evaluate(&pattern)
                .is_err()
        );
    }
}

#[test]
fn scheduled_feed_comparison_retains_bounded_incumbents_and_route_qualification() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = feed_fixture();
    options["production"]["routing"]["max_search_nodes"] = json!(2);
    let study = |options: Value| {
        let request: Request = serde_json::from_value(json!({
            "schema":"ftx-material-study/1","sewing":options,
            "variants":[{"key":"bounded","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern.raw()["fabric"]["material"]}}],
            "comparison":{"basis":"nominal","objectives":[{
                "metric":"sewing_scheduled_feed_milliseconds","direction":"minimize"}]}
        }))
        .unwrap();
        serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap()
    };
    let original = study(options.clone());
    assert_eq!(original["comparison"]["frontier"], json!(["bounded"]));
    assert_eq!(
        original["comparison"]["alternatives"][0]["readings"]["sewing_scheduled_feed_milliseconds"]
            ["value"],
        6000.0
    );
    assert_eq!(
        original["alternatives"][0]["sewing"]["result"]["production"]["routing"]["feed_time_search"]
            ["optimality_proven"],
        false
    );
    // Equal selected feed cannot erase a changed source-qualified route protocol.
    let mut changed = options.clone();
    changed["production"]["routing"]["method"] =
        json!("A separately qualified synthetic route and staging protocol");
    let changed = study(changed);
    assert_eq!(
        original["comparison"]["alternatives"][0]["readings"],
        changed["comparison"]["alternatives"][0]["readings"]
    );
    assert_ne!(
        original["comparison"]["alternatives"][0]["input_protocol_sha256"],
        changed["comparison"]["alternatives"][0]["input_protocol_sha256"]
    );
    options["production"]["routing"]["cells"][2]["configuration"]["recipes"]["join"]["stitches_per_minute"] =
        json!(500.0);
    let stale = study(options);
    assert_eq!(stale["alternatives"][0]["sewing"]["status"], "refused");
    assert_eq!(stale["comparison"]["frontier"], json!([]));
    assert!(
        stale["alternatives"][0]["metrics"]
            .get("sewing_scheduled_feed_milliseconds")
            .is_none()
    );
}

#[test]
fn routed_feed_minimizes_actual_occupied_work_separately_from_completion() {
    let (pattern, options) = feed_fixture();
    let plan = build(&pattern, options.clone()).unwrap();
    let production = plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    let feed = route.feed_time_search.as_ref().unwrap();
    assert_eq!(
        (plan.schema, production.schema, route.schema),
        (
            "ftx-sewing-plan/34",
            "ftx-sewing-production/22",
            "ftx-sewing-routing/16"
        )
    );
    assert_eq!(route.baseline.scheduled_feed_milliseconds, 6000);
    assert_eq!(route.baseline.makespan_milliseconds, 8800);
    assert_eq!(route.selected.scheduled_feed_milliseconds, 4000);
    assert_eq!(route.selected.makespan_milliseconds, 12000);
    assert_eq!(feed.selected_feed_milliseconds, 4000);
    assert_eq!(feed.lower_bound_feed_milliseconds, 4000);
    assert!(feed.optimality_proven && feed.lower_bound_attained && route.search_complete);
    assert!(!route.optimality_proven);
    assert_eq!(plan.total_stitch_intervals(), 40);
    assert_eq!(plan.total_feed_seconds(), 4.0);
    let program = SewProgram::build(&pattern, &plan.options).unwrap();
    assert_eq!(program.stitches.len(), 40);
    assert!(
        program
            .stitches
            .iter()
            .all(|stitch| { matches!(stitch.cell.as_deref(), Some("cell-c" | "cell-b")) })
    );
    assert_eq!(
        serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap(),
        serde_json::to_value(&plan).unwrap()
    );

    let mut fastest = options;
    fastest["production"]["routing"]["objective"] = json!("minimize_makespan");
    fastest["production"]["routing"]
        .as_object_mut()
        .unwrap()
        .remove("feed_time_search");
    let fastest = build(&pattern, fastest).unwrap();
    assert_eq!(fastest.parallel_makespan_seconds(), Some(8.8));
    assert_eq!(fastest.total_feed_seconds(), 6.0);
    assert!(
        !serde_json::to_value(&fastest).unwrap()["production"]["routing"]
            .as_object()
            .unwrap()
            .contains_key("feed_time_search")
    );
}

#[test]
fn routed_feed_deadlines_and_budget_preserve_complete_resource_admission() {
    let (pattern, options) = feed_fixture();
    for (deadline, feed_ms, finish) in [
        (12000, 4000, 12000),
        (11999, 6000, 8800),
        (8800, 6000, 8800),
    ] {
        let mut request = options.clone();
        request["production"]["routing"]["feed_time_search"]["completion_deadline_milliseconds"] =
            json!(deadline);
        let plan = build(&pattern, request).unwrap();
        let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
        let feed = route.feed_time_search.as_ref().unwrap();
        assert_eq!(feed.selected_feed_milliseconds, feed_ms);
        assert_eq!(route.selected.makespan_milliseconds, finish);
        assert_eq!(feed.completion_deadline_milliseconds, Some(deadline));
        assert!(feed.optimality_proven);
        assert_eq!(feed.lower_bound_attained, feed_ms == 4000);
    }
    let mut impossible = options.clone();
    impossible["production"]["routing"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(8799);
    assert_eq!(
        build(&pattern, impossible).unwrap_err().code,
        RefusalCode::NotConverged
    );

    let mut limited = options;
    limited["production"]["routing"]["max_search_nodes"] = json!(2);
    let plan = build(&pattern, limited).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.operations.len(), 2);
    assert_eq!(route.selected.scheduled_feed_milliseconds, 6000);
    assert_eq!(route.search_nodes, 2);
    assert!(route.budget_exhausted && !route.search_complete);
    assert!(!route.feed_time_search.as_ref().unwrap().optimality_proven);
}

#[test]
fn routed_feed_relaxes_optional_cell_capacity_without_claiming_attained_bound() {
    let (pattern, mut options) = eligible_fixture(2);
    options["production"]["routing"]["objective"] = json!("minimize_feed_milliseconds");
    options["production"]["routing"]["feed_time_search"] = json!({});
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let feed = route.feed_time_search.as_ref().unwrap();
    // Each first-stage cell can finish only one garment within its source window. The only
    // complete assignment uses 40 + 20 first-stage stitches and 20 on each second stage.
    assert_eq!(feed.selected_feed_milliseconds, 10000);
    assert_eq!(feed.lower_bound_feed_milliseconds, 8000);
    assert!(feed.optimality_proven && !feed.lower_bound_attained);
    assert!(route.baseline_replaced && route.search_complete);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(plan.total_stitch_intervals(), 100);
    assert_eq!(
        route
            .selected
            .operations
            .iter()
            .filter(|operation| operation.cell == "cell-a")
            .count(),
        1
    );
    assert_eq!(
        route
            .selected
            .operations
            .iter()
            .filter(|operation| operation.cell == "cell-c")
            .count(),
        1
    );
}

#[test]
fn routed_feed_selection_replays_exact_per_operation_rounding_and_inherited_deadline() {
    use ftx_export::sewing_selection::{Request, select_json};

    let (pattern, mut options) = feed_fixture();
    for (cell, operation) in [(1, "reinforce"), (2, "join")] {
        let cell = &mut options["production"]["routing"]["cells"][cell];
        cell["configuration"]["recipes"][operation]["stitches_per_minute"] = json!(603.0);
    }
    refresh_locks(&mut options);
    let mut raw = feed_selection(&options);
    let selected = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(selected.schema, "ftx-sewing-selection-report/8");
    assert_eq!(selected.selected_route.as_deref(), Some("template"));
    assert_eq!(selected.selected_scheduled_feed_milliseconds, Some(3982));
    assert!(selected.selected_objective_seconds.is_none());
    assert!(selected.optimality_proven && selected.unresolved_trials == 0);
    let plan = selected.selected_plan.as_ref().unwrap();
    assert_eq!((plan.total_feed_seconds() * 1000.0).ceil() as u64, 3981);
    assert_eq!(selected.trials[0].scheduled_feed_milliseconds, Some(3982));
    assert_eq!(selected.trials[0].feed_optimality_proven, Some(true));
    assert!(selected.trials[0].ordering_optimality_proven.is_none());
    let portable: Value =
        serde_json::from_str(&select_json(&pattern.raw().to_string(), &raw.to_string()).unwrap())
            .unwrap();
    assert_eq!(portable["report"], serde_json::to_value(&selected).unwrap());
    let replay: SewOptions =
        serde_json::from_str(portable["selected_options_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(SewProgram::build(&pattern, &replay).unwrap()).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &plan.options).unwrap()).unwrap()
    );
    raw["completion_deadline_milliseconds"] = json!(8800);
    let constrained = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(constrained.selected_scheduled_feed_milliseconds, Some(5991));
    assert!(constrained.optimality_proven);
    let route = constrained
        .selected_plan
        .as_ref()
        .unwrap()
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(
        route
            .feed_time_search
            .as_ref()
            .unwrap()
            .completion_deadline_milliseconds,
        Some(8800)
    );
    assert_eq!(route.selected.makespan_milliseconds, 8791);
}

#[test]
fn routed_feed_selection_keeps_unproved_trials_and_original_source_refusals() {
    use ftx_export::sewing_selection::Request;

    let (pattern, mut options) = feed_fixture();
    options["production"]["routing"]["max_search_nodes"] = json!(2);
    let mut raw = feed_selection(&options);
    let bounded = serde_json::from_value::<Request>(raw.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(bounded.selected_scheduled_feed_milliseconds, Some(6000));
    assert_eq!(bounded.unresolved_trials, 2);
    assert!(bounded.search_complete && !bounded.optimality_proven);
    assert!(bounded.selected_plan.is_some());
    let alternate = &mut raw["route_candidates"][0]["routing"]["cells"][2];
    alternate["configuration"]["recipes"]["join"]["stitches_per_minute"] = json!(500.0);
    let stale = serde_json::from_value::<Request>(raw)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(stale.selected_plan.is_some());
    assert_eq!(
        stale.trials[1].refusal.as_ref().unwrap().code,
        RefusalCode::InvalidDocument
    );
    assert!(stale.trials[1].scheduled_feed_milliseconds.is_none());

    for (field, value) in [
        ("feed_time_search", Value::Null),
        ("thread_order_search", json!({"max_order_evaluations":1})),
    ] {
        let mut invalid = options.clone();
        invalid["production"]["routing"][field] = value;
        assert_eq!(
            build(&pattern, invalid).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
    let mut invalid = options;
    invalid["production"]["routing"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(9007199254740992u64);
    assert_eq!(
        build(&pattern, invalid).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
}

fn check_copy_window_protocol(outer: bool, recipe_only: bool) {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = fixture(1);
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for cell in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["configuration"]["qualifications"][0]["thread_consumption"] = json!({
            "channels_complete":true,"evidence":"estimate","allow_estimates":true,
            "source":source("copy-window-thread"),"method":"Synthetic complete thread per selected interval",
            "channels":[{"id":"complete","material":yarn,"metres_per_traversal":0.01,
                "start_allowance_m":0.0,"end_allowance_m":0.0}]});
    }
    options["consumables"] = json!({});
    refresh_locks(&mut options);
    let windowed = copy_windows(
        options.clone(),
        json!([
            {"copy":0,"available_at_milliseconds":0,"complete_by_milliseconds":30000}
        ]),
    );
    let study = |input: Value, metric: &str, outer: bool| {
        let mut request = json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"windowed","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern.raw()["fabric"]["material"]}}],
            "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}});
        request[if outer { "sewing_selection" } else { "sewing" }] = input;
        let request: Request = serde_json::from_value(request).unwrap();
        let result = serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap();
        assert_eq!(result["comparison"]["frontier"], json!(["windowed"]));
        result
    };
    let mut input = windowed.clone();
    if outer {
        let mut offered = windowed["production"]["routing"].clone();
        offered["transfer"]["available_at_milliseconds"] = json!(20000);
        input = json!({"schema":"ftx-sewing-selection/6","options":options,
                "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
                "route_candidates":[{"id":"windowed-alternative","routing":offered}],"alternatives":[]});
    } else if recipe_only {
        let mut recipe =
            options["production"]["routing"]["cells"][1]["configuration"]["recipes"]["reinforce"]
                .clone();
        recipe["id"] = json!("same-qualified-recipe");
        input = json!({"schema":"ftx-sewing-selection/5","options":windowed,
            "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
            "alternatives":[{"operation":"reinforce","recipes":[recipe]}]});
    }
    for metric in ["feed_seconds", "thread_required_length_m"] {
        let original = study(input.clone(), metric, outer || recipe_only);
        assert_eq!(original, study(input.clone(), metric, outer || recipe_only));
        if outer {
            assert_eq!(
                original["alternatives"][0]["sewing_selection"]["result"]["selected_route"],
                "template"
            );
        }
        for field in [
            "available_at_milliseconds",
            "complete_by_milliseconds",
            "method",
        ] {
            let mut changed = input.clone();
            let route = if outer {
                &mut changed["route_candidates"][0]["routing"]
            } else if recipe_only {
                &mut changed["options"]["production"]["routing"]
            } else {
                &mut changed["production"]["routing"]
            };
            if field == "method" {
                route["copy_windows"][field] =
                    json!("Different independently qualified unloaded waiting protocol");
            } else {
                route["copy_windows"]["copies"][0][field] =
                    json!(if field == "available_at_milliseconds" {
                        1
                    } else {
                        30001
                    });
            }
            let changed = study(changed, metric, outer || recipe_only);
            assert_eq!(
                original["comparison"]["alternatives"][0]["readings"],
                changed["comparison"]["alternatives"][0]["readings"]
            );
            if outer {
                assert_eq!(
                    original["alternatives"][0]["sewing"]["result"],
                    changed["alternatives"][0]["sewing"]["result"]
                );
            }
            let identity = &original["comparison"]["alternatives"][0]["input_protocol_sha256"];
            assert!(identity.is_string());
            assert_ne!(
                *identity, changed["comparison"]["alternatives"][0]["input_protocol_sha256"],
                "outer={outer}, recipe_only={recipe_only}, metric={metric}, field={field}"
            );
        }
        if outer || recipe_only {
            let mut capped = input.clone();
            capped["max_plan_evaluations"] = json!(3);
            let capped = study(capped, metric, true);
            assert_eq!(
                original["alternatives"][0]["sewing"]["result"],
                capped["alternatives"][0]["sewing"]["result"]
            );
            assert_ne!(
                original["comparison"]["alternatives"][0]["input_protocol_sha256"],
                capped["comparison"]["alternatives"][0]["input_protocol_sha256"]
            );
        }
    }
}

#[test]
fn fixed_route_copy_window_protocol_tracks_arrivals_deadlines_and_qualification() {
    check_copy_window_protocol(false, false);
}

#[test]
fn unselected_route_copy_window_protocol_tracks_the_authored_search_domain() {
    check_copy_window_protocol(true, false);
}

#[test]
fn recipe_selection_copy_window_protocol_tracks_the_authored_search_domain() {
    check_copy_window_protocol(false, true);
}

#[test]
fn feed_and_thread_only_comparisons_retain_the_entire_eligible_routing_protocol() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = eligible_fixture(1);
    options["production"]["routing"]["cells"][0]["available_at_milliseconds"] = json!(1_000_000);
    options["production"]["routing"]["cells"][0]["available_until_milliseconds"] = json!(1_005_300);
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for cell in options["production"]["routing"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["configuration"]["qualifications"][0]["thread_consumption"] = json!({
            "channels_complete":true,"evidence":"estimate","allow_estimates":true,
            "source":source("protocol-thread"),"method":"Synthetic complete thread per selected interval",
            "channels":[{"id":"complete","material":yarn,"metres_per_traversal":0.01,
                "start_allowance_m":0.0,"end_allowance_m":0.0}]});
    }
    options["consumables"] = json!({});
    refresh_locks(&mut options);
    let study = |options: Value, metric: &str| {
        let request: Request = serde_json::from_value(json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"eligible","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern.raw()["fabric"]["material"]}}],"sewing":options,
            "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}})).unwrap();
        serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap()
    };
    for metric in ["feed_seconds", "thread_required_length_m"] {
        let original = study(options.clone(), metric);
        assert_eq!(original, study(options.clone(), metric));
        assert_eq!(original["comparison"]["frontier"], json!(["eligible"]));
        let selected =
            &original["alternatives"][0]["sewing"]["result"]["production"]["routing"]["selected"];
        assert!(
            selected["operations"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["cell"] != "cell-a")
        );
        let mut changed = options.clone();
        changed["production"]["routing"]["cells"][0]["available_until_milliseconds"] =
            json!(1_005_301);
        // An idle alternative still needs its exact content lock before the job can be admitted.
        let stale = study(changed.clone(), metric);
        assert_eq!(stale["alternatives"][0]["sewing"]["status"], "refused");
        assert_eq!(stale["comparison"]["frontier"], json!([]));
        refresh_locks(&mut changed);
        let changed = study(changed, metric);
        assert_eq!(
            *selected,
            changed["alternatives"][0]["sewing"]["result"]["production"]["routing"]["selected"]
        );
        assert_eq!(
            original["comparison"]["alternatives"][0]["readings"],
            changed["comparison"]["alternatives"][0]["readings"]
        );
        let identity = &original["comparison"]["alternatives"][0]["input_protocol_sha256"];
        assert!(identity.is_string());
        assert_ne!(
            *identity,
            changed["comparison"]["alternatives"][0]["input_protocol_sha256"]
        );
    }
}

#[test]
fn authored_routes_and_eligible_assignments_share_exact_winners_and_full_search_identity() {
    use ftx_export::{material_study, sewing_selection};

    let (pattern, mut fixed) = fixture(2);
    let (_, mut eligible) = eligible_fixture(2);
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for options in [&mut fixed, &mut eligible] {
        for cell in options["production"]["routing"]["cells"]
            .as_array_mut()
            .unwrap()
        {
            cell["configuration"]["qualifications"][0]["thread_consumption"] = json!({
                "channels_complete":true,"evidence":"estimate","allow_estimates":true,
                "source":source("joint-route-thread"),"method":"Synthetic complete thread per actual interval",
                "channels":[{"id":"complete","material":yarn,"metres_per_traversal":0.01,
                    "start_allowance_m":0.0,"end_allowance_m":0.0}]});
        }
        options["consumables"] = json!({});
        refresh_locks(options);
    }
    let pass = fixed["passes"][1].clone();
    let mut input = json!({"schema":"ftx-sewing-selection/6","options":fixed,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":4,
        "route_candidates":[{"id":"eligible-specialists","routing":eligible["production"]["routing"]}],
        "alternatives":[{"operation":"reinforce","recipes":[{"id":"same-authored-pass",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let result = serde_json::from_value::<sewing_selection::Request>(input.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(result.candidate_combinations, 4);
    assert_eq!(
        result
            .trials
            .iter()
            .map(|row| row.route_choice.as_deref().unwrap())
            .collect::<Vec<_>>(),
        [
            "template",
            "template",
            "eligible-specialists",
            "eligible-specialists"
        ]
    );
    assert_eq!(
        result.selected_route.as_deref(),
        Some("eligible-specialists")
    );
    assert_eq!(result.selected_objective_seconds, Some(9.3));
    assert_eq!(
        result.selected_choices.as_ref().unwrap()["reinforce"],
        "template"
    );
    assert!(result.search_complete && !result.optimality_proven);
    let winner = result.selected_plan.as_ref().unwrap();
    assert_eq!(winner.total_stitch_intervals(), 100);
    assert_eq!(
        winner
            .options
            .production
            .as_ref()
            .unwrap()
            .routing
            .as_ref()
            .unwrap()
            .model,
        "eligible_operation_route/1"
    );
    let program = SewProgram::build(&pattern, &winner.options).unwrap();
    assert_eq!(program.stitches.len(), 100);
    assert_eq!(
        serde_json::to_value(&program.plan).unwrap(),
        serde_json::to_value(winner).unwrap()
    );
    let mut bounded = input.clone();
    bounded["max_plan_evaluations"] = json!(1);
    let bounded = serde_json::from_value::<sewing_selection::Request>(bounded)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert_eq!(bounded.selected_route.as_deref(), Some("template"));
    assert_eq!(bounded.selected_plan.unwrap().total_stitch_intervals(), 120);
    assert!(bounded.budget_exhausted && !bounded.optimality_proven);
    for (schema, objective) in [
        ("ftx-sewing-selection/1", "minimize_feed_seconds"),
        (
            "ftx-sewing-selection/3",
            "minimize_thread_observed_order_cost",
        ),
    ] {
        let mut invalid = input.clone();
        invalid["schema"] = json!(schema);
        invalid["objective"] = json!(objective);
        assert!(
            serde_json::from_value::<sewing_selection::Request>(invalid)
                .unwrap()
                .select(&pattern)
                .is_err()
        );
    }
    let mut excessive = input.clone();
    excessive["route_candidates"][0]["routing"]["max_search_nodes"] = json!(50_000);
    assert_eq!(
        serde_json::from_value::<sewing_selection::Request>(excessive)
            .unwrap()
            .scheduling_work_bound()
            .unwrap_err()
            .code,
        RefusalCode::BudgetExceeded
    );

    // With a late transfer resource the fixed template wins. An unselected eligible candidate
    // and the outer work allowance still define which other production routes were searched.
    input["route_candidates"][0]["routing"]["transfer"]["available_at_milliseconds"] =
        json!(20_000);
    let study = |selection: Value, metric: &str| {
        let request: material_study::Request = serde_json::from_value(json!({
            "schema":"ftx-material-study/1","sewing_selection":selection,
            "variants":[{"key":"joint","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern.raw()["fabric"]["material"]}}],
            "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}})).unwrap();
        serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap()
    };
    for metric in ["feed_seconds", "thread_required_length_m"] {
        let original = study(input.clone(), metric);
        assert_eq!(original, study(input.clone(), metric));
        assert_eq!(original["comparison"]["frontier"], json!(["joint"]));
        assert_eq!(
            original["alternatives"][0]["sewing_selection"]["result"]["selected_route"],
            "template"
        );
        let plan = &original["alternatives"][0]["sewing"]["result"];
        assert_eq!(
            plan["production"]["routing"]["schema"],
            "ftx-sewing-routing/1"
        );
        let mut other = input.clone();
        let mut offered = other["options"].clone();
        offered["production"]["routing"] = other["route_candidates"][0]["routing"].clone();
        offered["production"]["routing"]["cells"][2]["available_until_milliseconds"] = json!(3301);
        refresh_locks(&mut offered);
        other["route_candidates"][0]["routing"] = offered["production"]["routing"].clone();
        let mut capped = input.clone();
        capped["max_plan_evaluations"] = json!(3);
        for changed in [other, capped] {
            let changed = study(changed, metric);
            assert_eq!(*plan, changed["alternatives"][0]["sewing"]["result"]);
            assert_eq!(
                original["comparison"]["alternatives"][0]["readings"],
                changed["comparison"]["alternatives"][0]["readings"]
            );
            let protocol = &original["comparison"]["alternatives"][0]["input_protocol_sha256"];
            assert!(protocol.is_string());
            assert_ne!(
                *protocol,
                changed["comparison"]["alternatives"][0]["input_protocol_sha256"]
            );
        }
    }
}

#[test]
fn routed_untouched_copy_symmetry_proves_multi_copy_batches() {
    // Eight copies on a single cell-retained fixture have 8! = 40,320 untouched copy-start
    // permutations without symmetry breaking, exceeding a 500-node budget immediately.
    let (pattern, mut raw) = retained_fixtures(1, None);
    raw["production"]["production_copies"] = json!(8);
    raw["production"]["routing"]["staging_capacity"] = json!(8);
    raw["production"]["routing"]["max_search_nodes"] = json!(500);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.search_complete && !route.budget_exhausted);
    assert!(route.search_nodes < 100);
    assert_eq!(route.selected.operations.len(), 24);
    assert_eq!(route.selected.transfers.len(), 16);
    assert_eq!(
        route
            .workholding
            .as_ref()
            .unwrap()
            .selected
            .local_peak_occupancy["cell-a"]["jig"],
        1
    );
    let starts: Vec<usize> = route
        .selected
        .operations
        .iter()
        .filter(|op| op.route_index == 0)
        .map(|op| op.copy)
        .collect();
    assert_eq!(starts, (0..8).collect::<Vec<_>>());
}

#[test]
fn routed_copy_windows_group_only_identical_untouched_copies() {
    // Copies 0, 1 and 3 share identical (0, None) windows, while copy 2 carries an urgent
    // deadline. Symmetry pruning must collapse identical untouched copies without suppressing
    // the distinct-window copy 2 at a higher index.
    let (pattern, raw) = fixture(4);
    let options = copy_windows(
        raw,
        json!([
            {"copy":0,"available_at_milliseconds":0},
            {"copy":1,"available_at_milliseconds":0},
            {"copy":2,"available_at_milliseconds":0,"complete_by_milliseconds":8800},
            {"copy":3,"available_at_milliseconds":0}
        ]),
    );
    let plan = build(&pattern, options).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced && route.search_complete && !route.budget_exhausted);
    let windows = route.copy_windows.as_ref().unwrap();
    assert_eq!(windows.selected[2].finish_milliseconds, 8800);
    let unconstrained_starts: Vec<usize> = route
        .selected
        .operations
        .iter()
        .filter(|op| op.route_index == 0 && op.copy != 2)
        .map(|op| op.copy)
        .collect();
    assert_eq!(unconstrained_starts, vec![0, 1, 3]);

    // Non-contiguous identical windows: {0, 2} share (0, None) while {1, 3} share (0, Some(13100)).
    let (pattern, raw) = fixture(4);
    let non_contiguous = copy_windows(
        raw,
        json!([
            {"copy":0,"available_at_milliseconds":0},
            {"copy":1,"available_at_milliseconds":0,"complete_by_milliseconds":13100},
            {"copy":2,"available_at_milliseconds":0},
            {"copy":3,"available_at_milliseconds":0,"complete_by_milliseconds":13100}
        ]),
    );
    let plan = build(&pattern, non_contiguous).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced && route.search_complete && !route.budget_exhausted);
    let windows = route.copy_windows.as_ref().unwrap();
    assert!(windows.selected[1].finish_milliseconds <= 13100);
    assert!(windows.selected[3].finish_milliseconds <= 13100);
    let starts: Vec<usize> = route
        .selected
        .operations
        .iter()
        .filter(|op| op.route_index == 0)
        .map(|op| op.copy)
        .collect();
    let pos = |copy| starts.iter().position(|&c| c == copy).unwrap();
    assert!(pos(0) < pos(2));
    assert!(pos(1) < pos(3));
}
