//! Synthetic independent cells qualify scheduling arithmetic, never physical factory throughput.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode};
use ftx_export::sewing::{
    SewOptions, SewPlan, SewingMachine, SewingQualification,
    production::{parallel::operator, workholding},
    program::SewProgram,
};
use ftx_pattern::Pattern;
use ftx_pattern::material_catalog::Selection;
use ftx_pattern::materials::Catalog;
use serde_json::{Value, json};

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
    options["production"]["production_copies"] = json!(copies);
    let production = options["production"].clone();
    let cells: Vec<_> = ["cell-a", "cell-b"]
        .into_iter()
        .map(|id| {
            json!({
                "id":id, "available_at_milliseconds":0,
                "ordering":production["ordering"],
                "handling":production["handling"],
                "workholding":production["workholding"]
            })
        })
        .collect();
    options["production"]["parallel"] = json!({
        "model":"independent_whole_garment_cells/1", "objective":"minimize_makespan",
        "time_basis":"ceil_cell_feed_milliseconds/1",
        "independence":"independent_machines_fixtures_and_handling_labor/1",
        "max_search_nodes":10000,
        "machine_sha256":production["handling"]["machine_sha256"],
        "qualifications":production["handling"]["qualifications"],
        "cells":cells,
        "source":{"reference":"test:independent-sewing-cells","accessed_on":"2026-10-27",
            "note":"Invented software cells, each with separate machine, fixture inventory and worker"},
        "method":"Synthetic qualification of identical configuration on explicitly independent physical instances",
        "conditions":{"resources":"No machine, fixture unit or handling labor is shared between cells"},
        "evidence":"estimate","allow_estimates":true
    });
    (pattern, options)
}

fn build(pattern: &Pattern, options: Value) -> Result<SewPlan, Refusal> {
    SewPlan::build(pattern, &serde_json::from_value(options).unwrap())
}

fn refresh_operator_locks(options: &mut Value) {
    let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
    let parallel = typed
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let locks: BTreeMap<_, _> = parallel
        .cells
        .iter()
        .map(|cell| {
            (
                cell.id.clone(),
                operator::cell_sha256(cell, &typed).unwrap(),
            )
        })
        .collect();
    options["production"]["parallel"]["shared_operator"]["cells"] = json!(locks);
}

fn shared_operator(options: &mut Value, work: usize) {
    let parallel = &mut options["production"]["parallel"];
    parallel["time_basis"] = json!("ceil_operation_feed_milliseconds/1");
    parallel["independence"] = json!("independent_machines_and_fixtures_shared_operator/1");
    parallel["max_search_nodes"] = json!(60000);
    parallel["shared_operator"] = json!({
        "model":"exclusive_setup_handling_autonomous_feed/1", "operator":"synthetic-person",
        "available_at_milliseconds":0, "cells":{},
        "initial_arrival_milliseconds":{"cell-a":0,"cell-b":0},
        "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":0},
            {"from":"cell-b","to":"cell-a","milliseconds":0}],
        "max_search_nodes":work,
        "source":{"reference":"test:one-shared-operator","accessed_on":"2026-10-27",
            "note":"Invented one-person protocol; unattended feed, safe waiting and travel are explicitly synthetic"},
        "method":"One person travels, handles and sets up a cell, then releases it to unattended feed; travel excludes handling",
        "conditions":{"scope":"Independent physical machines and fixtures; one exclusive operator; no garment transfers"},
        "evidence":"estimate","allow_estimates":true
    });
    refresh_operator_locks(options);
}

fn operator_pool(options: &mut Value) {
    let policy = &mut options["production"]["parallel"]["shared_operator"];
    policy["model"] = json!("eligible_setup_handling_autonomous_feed/1");
    policy["additional_operators"] = json!([{
        "operator":"synthetic-second", "eligible_cells":["cell-a","cell-b"],
        "available_at_milliseconds":0,
        "initial_arrival_milliseconds":{"cell-a":0,"cell-b":0},
        "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":0},
            {"from":"cell-b","to":"cell-a","milliseconds":0}]
    }]);
    policy["source"]["note"] = json!(
        "Invented two-person eligibility, exclusive attendance and travel protocol with autonomous feed"
    );
}

fn operator_calendars(options: &mut Value, resources: Value) {
    options["production"]["parallel"]["shared_operator"]["availability_calendars"] = json!({
        "model":"nonpreemptive_resource_windows/1", "resources":resources,
        "source":{"reference":"test:operator-and-machine-calendars","accessed_on":"2026-11-08",
            "note":"Synthetic shifts and breaks; no measured factory availability"},
        "method":"Explicit complete operating intervals with qualified inactive garment and fixture retention",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
}

fn independent_calendars(options: &mut Value, resources: Value) {
    let parallel = &mut options["production"]["parallel"];
    parallel["time_basis"] = json!("ceil_operation_feed_milliseconds/1");
    parallel["availability_calendars"] = json!({
        "model":"nonpreemptive_resource_windows/1", "resources":resources,
        "source":{"reference":"test:independent-cell-calendars","accessed_on":"2026-11-24",
            "note":"Synthetic fully staffed cell openings, not measured factory availability"},
        "method":"Complete operating blocks with qualified inactive garment and fixture retention",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
}

fn windows(rows: &[[u64; 2]]) -> Value {
    json!(
        rows.iter()
            .map(|[start, end]| json!({
                "start_milliseconds":start, "end_milliseconds":end
            }))
            .collect::<Vec<_>>()
    )
}

fn shared_fixtures(options: &mut Value, capacity: u32) {
    let release = options["passes"].as_array().unwrap().last().unwrap()["id"].clone();
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        if cell["workholding"].is_null() {
            cell["workholding"] = json!({
                "machine_sha256":cell["handling"]["machine_sha256"],
                "qualifications":cell["handling"]["qualifications"],
                "resources":[{"id":"holding-jig","capacity":2}],
                "holds":[{"id":"garment-in-jig","resource":"holding-jig","units":1,
                    "acquire":"join","release":release}],
                "source":{"reference":"test:local-pooled-fixture-use","accessed_on":"2026-10-27",
                    "note":"Synthetic local fixture applicability, not physical workholding evidence"},
                "method":"Declared local acquisition and completion boundaries for pool admission",
                "evidence":"estimate","allow_estimates":true
            });
        }
    }
    shared_operator(options, 40000);
    let parallel = &mut options["production"]["parallel"];
    parallel["independence"] =
        json!("independent_machines_shared_operator_and_workholding_pools/1");
    parallel["shared_workholding"] = json!({
        "model":"shared_workholding_pools/1",
        "release_protocol":"available_at_feed_completion_with_access_in_cell_handling/1",
        "cells":parallel["shared_operator"]["cells"],
        "resources":[{"id":"common-jigs","capacity":capacity}],
        "bindings":[{"cell":"cell-a","resource":"holding-jig","pool":"common-jigs"},
            {"cell":"cell-b","resource":"holding-jig","pool":"common-jigs"}],
        "source":{"reference":"test:finite-shared-fixtures","accessed_on":"2026-10-27",
            "note":"Synthetic shared inventory and access timing, not measured production or fixture fit"},
        "method":"The declared pool is available after release-operation feed; all access is covered by qualified cell handling",
        "conditions":{"scope":"Whole garments stay in their physical cells; only explicitly bound fixture inventory is shared"},
        "evidence":"estimate","allow_estimates":true
    });
}

// One 40-interval, four-second operation per garment. Its attended phases are independently known:
// first loading/setup 1100 ms, each later garment handling 5000 ms, final unloading 200 ms.
fn one_operation(copies: usize) -> (Pattern, Value) {
    let (pattern, mut options) = fixture(copies);
    options["passes"].as_array_mut().unwrap().truncate(1);
    let production = &mut options["production"];
    production["workholding"] = Value::Null;
    for key in [
        "qualifications",
        "initial_milliseconds",
        "final_milliseconds",
    ] {
        production["handling"][key]
            .as_object_mut()
            .unwrap()
            .remove("reinforce");
    }
    production["handling"]["transitions"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["from"] == "join" && row["to"] == "join");
    let handling = production["handling"].clone();
    production["parallel"]["qualifications"] = handling["qualifications"].clone();
    for cell in production["parallel"]["cells"].as_array_mut().unwrap() {
        cell["handling"] = handling.clone();
        cell["workholding"] = Value::Null;
    }
    (pattern, options)
}

fn refresh_cell_locks(cell: &mut Value) {
    let machine: SewingMachine =
        serde_json::from_value(cell["configuration"]["machine"].clone()).unwrap();
    let machine_hash = workholding::machine_sha256(&machine).unwrap();
    let qualifications: Vec<SewingQualification> =
        serde_json::from_value(cell["configuration"]["qualifications"].clone()).unwrap();
    let refs: BTreeMap<_, _> = ["join", "reinforce"]
        .into_iter()
        .enumerate()
        .map(|(index, operation)| {
            let q = &qualifications[index.min(qualifications.len() - 1)];
            (
                operation,
                json!([{"id":q.id,"sha256":workholding::qualification_sha256(q).unwrap()}]),
            )
        })
        .collect();
    cell["configuration"]["machine_sha256"] = json!(machine_hash);
    cell["configuration"]["qualification_refs"] = json!(refs);
    cell["handling"]["machine_sha256"] = json!(machine_hash);
    cell["handling"]["qualifications"] = json!(refs);
    if !cell["workholding"].is_null() {
        cell["workholding"]["machine_sha256"] = json!(machine_hash);
        cell["workholding"]["qualifications"] = json!(refs);
    }
}

fn heterogeneous() -> (Pattern, Value) {
    let (pattern, mut options) = fixture(3);
    let machine = options["machine"].clone();
    let qualifications = options["qualifications"].clone();
    options["production"]["parallel"]["model"] = json!("independent_whole_garment_cells/2");
    options["production"]["parallel"]["method"] = json!(
        "Synthetic independent qualification of each exact machine configuration and its declared process recipes"
    );
    let cells = options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap();
    for cell in cells.iter_mut() {
        cell["configuration"] =
            json!({"machine":machine,"qualifications":qualifications,"recipes":{}});
    }
    let fast = &mut cells[1];
    fast["configuration"]["machine"]["id"] = json!("synthetic-higher-rate-configuration");
    fast["configuration"]["machine"]["max_stitches_per_minute"] = json!(1200.0);
    let mut q = qualifications[0].clone();
    q["id"] = json!("synthetic-fast-cell-qualification");
    q["machine"] = fast["configuration"]["machine"]["id"].clone();
    q["needle"] = json!("fast-needle");
    q["thread"] = json!("fast-thread");
    q["stitches_per_minute"] = json!([1.0, 1200.0]);
    fast["configuration"]["qualifications"] = json!([q]);
    for operation in ["join", "reinforce"] {
        fast["configuration"]["recipes"][operation] = json!({"id":format!("fast-{operation}"),
            "needle":"fast-needle","thread":"fast-thread","max_stitch_mm":5.0,"stitches_per_minute":900.0});
    }
    fast["ordering"]["initial_setup"] = json!({"needle":"fast-needle","thread":"idle"});
    fast["ordering"]["setup_times"]["machine"] = fast["configuration"]["machine"]["id"].clone();
    fast["ordering"]["setup_times"]["transitions"] = json!([{"from":{"needle":"fast-needle","thread":"idle"},
        "to":{"needle":"fast-needle","thread":"fast-thread"},"milliseconds":500}]);
    for row in fast["handling"]["transitions"].as_array_mut().unwrap() {
        if row["relation"] == "different_copy" {
            row["milliseconds"] = json!(1000);
        }
    }
    for cell in cells {
        refresh_cell_locks(cell);
    }
    (pattern, options)
}

fn thread_inventory(options: &mut Value) -> Selection {
    let yarn = Catalog::builtin()
        .unwrap()
        .resolve(&Selection {
            id: "coats/epic-2994120-2026".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection();
    for (index, cell) in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        for q in cell["configuration"]["qualifications"]
            .as_array_mut()
            .unwrap()
        {
            q["thread_consumption"] = json!({"channels_complete":true,"evidence":"estimate","allow_estimates":true,
                "source":{"reference":format!("test:cell-{index}-consumption"),"accessed_on":"2026-10-27",
                    "note":"Synthetic complete effective channel model, not physical thread-use evidence"},
                "method":"Independently declared per-traversal and per-operation allowances",
                "channels":[{"id":"all-required-thread","material":yarn,
                    "metres_per_traversal":if index==0 {0.01}else{0.015},
                    "start_allowance_m":if index==0 {0.1}else{0.05},
                    "end_allowance_m":if index==0 {0.2}else{0.05}}]});
        }
        refresh_cell_locks(cell);
    }
    options["consumables"] = json!({"purchasing":{
        "quote_book":{"schema":"ftx-textile-quotes/1","quotes":[{
            "offer_id":"synthetic-yarn-offer","material_id":yarn.id,"material_sha256":yarn.expected_sha256,
            "supplier":"synthetic-supplier","sku":"shared-yarn","price":10.0,"quantity":2.0,"unit":"linear_meter",
            "minimum_quantity":2.0,"order_increment":2.0,"price_breaks":[{"minimum_quantity":4.0,"price":7.0}],
            "currency":"USD","region":"test","quality":"new","terms":"synthetic merchandise only",
            "observed_on":"2026-10-27","available":true,"available_quantity":4.0,"maximum_continuous_quantity":2.0,
            "source":"test:shared-yarn-offer","source_sha256":"ab".repeat(32)
        }]},
        "market":{"currency":"USD","region":"test","quality":"new","terms":"synthetic merchandise only",
            "as_of":"2026-10-27","max_age_days":2,"require_observed_quantity":true,"require_observed_continuous_length":true}
    }});
    yarn
}

fn thread_cost_fixture() -> (Pattern, Value) {
    let (pattern, mut options) = heterogeneous();
    thread_inventory(&mut options);
    let slow = &mut options["production"]["parallel"]["cells"][0];
    for qualification in slow["configuration"]["qualifications"]
        .as_array_mut()
        .unwrap()
    {
        let channel = &mut qualification["thread_consumption"]["channels"][0];
        channel["metres_per_traversal"] = json!(0.00625);
        channel["start_allowance_m"] = json!(0.0);
        channel["end_allowance_m"] = json!(0.0);
    }
    refresh_cell_locks(slow);
    let parallel = &mut options["production"]["parallel"];
    parallel["objective"] = json!("minimize_thread_observed_order_cost");
    parallel["thread_order_search"] = json!({"max_search_nodes":1000,"max_order_evaluations":16});
    (pattern, options)
}

fn thread_cost_selection(options: Value) -> Value {
    let pass = &options["passes"][0];
    json!({"schema":"ftx-sewing-selection/3","objective":"minimize_thread_observed_order_cost",
        "max_plan_evaluations":2,"alternatives":[{"operation":"join","recipes":[{
            "id":"same-qualified-recipe","needle":pass["needle"],"thread":pass["thread"],
            "max_stitch_mm":pass["max_stitch_mm"],"stitches_per_minute":pass["stitches_per_minute"]}]}],
        "options":options})
}

#[test]
fn parallel_thread_cost_matches_independent_counts_prices_deadlines_and_complete_stitches() {
    // Each slow-cell garment consumes 0.5 m; each fast-cell garment consumes 0.8 m.
    // One 2 m order is USD 10; 4 m reaches the USD 7 / 2 m tier and costs USD 14.
    // The existing independent enumerator supplies A's serial optimum; B needs one setup,
    // 100 ms loading, 100 ms within each garment, 1000 ms between garments and 200 ms unloading.
    for deadline in [
        None,
        Some(41100),
        Some(25500),
        Some(25499),
        Some(11100),
        Some(9900),
        Some(9899),
    ] {
        let (pattern, mut options) = thread_cost_fixture();
        options["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
            json!(deadline);
        let expected: Vec<_> = (0..=3usize)
            .filter_map(|a| {
                let b = 3 - a;
                let fast = if b == 0 {
                    0
                } else {
                    (8000 * b as u64).div_ceil(3) + 1100 * b as u64 - 200
                };
                let finish = serial_cost(a, 2, 5000).max(fast);
                let demand = 0.5 * a as f64 + 0.8 * b as f64;
                let ordered = (demand / 2.0).ceil() * 2.0;
                let price = ordered / 2.0 * if ordered >= 4.0 { 7.0 } else { 10.0 };
                deadline
                    .is_none_or(|end| finish <= end)
                    .then_some((a, finish, price))
            })
            .collect();
        let program =
            SewProgram::build(&pattern, &serde_json::from_value(options.clone()).unwrap());
        if expected.is_empty() {
            let refusal = program.unwrap_err();
            assert_eq!(refusal.code, RefusalCode::InvalidDocument);
            assert!(refusal.message.contains("lower bound"));
            continue;
        }
        let program = program.unwrap();
        let plan = &program.plan;
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        let search = parallel.thread_order_search.as_ref().unwrap();
        let a = parallel.selected.cells[0].copies.len();
        let (_, finish, price) = expected.iter().find(|(count, _, _)| *count == a).unwrap();
        assert_eq!(search.selected_order_cost, Some(*price));
        assert_eq!(
            *price,
            expected
                .iter()
                .map(|row| row.2)
                .fold(f64::INFINITY, f64::min)
        );
        assert_eq!(parallel.selected.makespan_milliseconds, *finish);
        assert!(search.search_complete && search.optimality_proven);
        assert_eq!(search.unresolved_cell_counts, 0);
        assert_eq!(search.order_evaluations, expected.len());
        assert_eq!(
            search.baseline_replaced,
            deadline.is_some_and(|end| end < 41100)
        );
        assert!(deadline.is_none_or(|end| parallel.baseline.makespan_milliseconds <= end));
        assert_eq!(parallel.optimality_proven, *finish == 9900);
        assert_eq!(program.stitches.len(), 80 * a + 40 * (3 - a));
        let physical: BTreeSet<_> = program
            .stitches
            .iter()
            .map(|step| step.copy.unwrap())
            .collect();
        assert_eq!(physical, BTreeSet::from([0, 1, 2]));
        for step in &program.stitches {
            let assigned = parallel
                .selected
                .cells
                .iter()
                .find(|cell| cell.cell == *step.cell.as_ref().unwrap())
                .unwrap();
            assert!(assigned.copies.contains(&step.copy.unwrap()));
            let source = plan.parallel_cell_plan(&assigned.cell).unwrap();
            assert_eq!(
                step.a_mm,
                source.seams[step.operation].stations.a[step.to_station]
            );
        }
        assert_eq!(plan.schema, "ftx-sewing-plan/32");
        assert_eq!(
            plan.production.as_ref().unwrap().schema,
            "ftx-sewing-production/20"
        );
        assert_eq!(parallel.schema, "ftx-sewing-parallel/7");
        let replay = SewProgram::build(&pattern, &plan.options).unwrap();
        assert_eq!(
            serde_json::to_value(program).unwrap(),
            serde_json::to_value(replay).unwrap()
        );
    }
}

#[test]
fn parallel_thread_cost_aggregates_one_order_and_preserves_qualified_cell_windows() {
    let (pattern, options) = thread_cost_fixture();
    let plan = build(&pattern, options.clone()).unwrap();
    let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    assert_eq!(
        parallel
            .selected
            .cells
            .iter()
            .map(|cell| cell.copies.len())
            .collect::<Vec<_>>(),
        vec![2, 1]
    );
    assert_eq!(parallel.selected.makespan_milliseconds, 25500);
    assert!(!parallel.optimality_proven);
    let consumption = plan.consumables.as_ref().unwrap();
    assert!((consumption.total_required_length_m.unwrap() - 1.8).abs() < 1e-12);
    let purchasing = consumption.purchasing.as_ref().unwrap();
    assert_eq!(purchasing.material_orders.len(), 1);
    assert_eq!(purchasing.selected_total(), Some(10.0));
    assert_eq!(
        purchasing.material_orders[0]
            .least_observed_order
            .as_ref()
            .unwrap()
            .order_quantity,
        2.0
    );
    // Pricing the two used cells independently would buy two minimum orders for USD 20.
    let mut linear = options.clone();
    let quote = &mut linear["consumables"]["purchasing"]["quote_book"]["quotes"][0];
    quote["price"] = json!(2.0);
    quote["quantity"] = json!(1.0);
    quote["minimum_quantity"] = json!(0.1);
    quote["order_increment"] = json!(0.1);
    quote["price_breaks"] = json!([]);
    let plan = build(&pattern, linear).unwrap();
    let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    assert_eq!(parallel.selected.cells[0].copies, vec![0, 1, 2]);
    assert!(parallel.selected.cells[1].copies.is_empty());
    assert_eq!(parallel.selected.makespan_milliseconds, 41100);
    assert_eq!(
        parallel
            .thread_order_search
            .as_ref()
            .unwrap()
            .selected_order_cost,
        Some(3.0)
    );
    for deadline in [11100, 11099] {
        let mut windowed = options.clone();
        windowed["production"]["parallel"]["cells"][0]["available_until_milliseconds"] =
            json!(9899);
        windowed["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
            json!(deadline);
        let result = build(&pattern, windowed);
        if deadline == 11099 {
            assert_eq!(result.unwrap_err().code, RefusalCode::InvalidDocument);
        } else {
            let parallel = result.unwrap().production.unwrap().parallel.unwrap();
            assert!(parallel.selected.cells[0].copies.is_empty());
            assert_eq!(parallel.selected.makespan_milliseconds, 11100);
            assert!(parallel.thread_order_search.unwrap().baseline_replaced);
        }
    }
}

#[test]
fn parallel_thread_cost_caps_and_unavailable_orders_keep_complete_honest_incumbents() {
    let (pattern, options) = thread_cost_fixture();
    for field in ["max_search_nodes", "max_order_evaluations"] {
        let mut capped = options.clone();
        capped["production"]["parallel"]["thread_order_search"][field] = json!(1);
        let plan = build(&pattern, capped).unwrap();
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        let search = parallel.thread_order_search.as_ref().unwrap();
        assert_eq!(parallel.selected.makespan_milliseconds, 9900);
        assert_eq!(search.selected_order_cost, Some(14.0));
        assert!(!search.search_complete && !search.optimality_proven && parallel.optimality_proven);
        assert_eq!(search.order_evaluations, 1);
        assert_eq!(
            search.assignment_budget_exhausted,
            field == "max_search_nodes"
        );
        assert_eq!(
            search.order_budget_exhausted,
            field == "max_order_evaluations"
        );
        assert!(parallel.budget_exhausted && parallel.search_nodes <= 10000);
        assert_eq!(
            SewProgram::build(&pattern, &plan.options)
                .unwrap()
                .stitches
                .len(),
            160
        );
    }
    let mut missing = options.clone();
    let cell = &mut missing["production"]["parallel"]["cells"][0];
    for qualification in cell["configuration"]["qualifications"]
        .as_array_mut()
        .unwrap()
    {
        qualification["thread_consumption"] = Value::Null;
    }
    refresh_cell_locks(cell);
    let plan = build(&pattern, missing).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    let search = parallel.thread_order_search.unwrap();
    assert_eq!(search.selected_order_cost, Some(14.0));
    assert_eq!(search.unresolved_assignments, 3);
    assert!(!search.optimality_proven && search.search_complete);
    assert!(parallel.selected.cells[0].copies.is_empty());
    assert_eq!(parallel.selected.makespan_milliseconds, 11100);
    for available in [false, true] {
        let mut changed = options.clone();
        let quote = &mut changed["consumables"]["purchasing"]["quote_book"]["quotes"][0];
        quote["available"] = json!(available);
        // Every complete allocation buys the same qualified four-metre order, preserving the
        // fastest seed on a cost tie. Supplier prices remain strictly positive even when unavailable.
        quote["minimum_quantity"] = json!(4.0);
        quote["price"] = json!(7.0);
        quote["price_breaks"] = json!([]);
        let mut zero_price = changed.clone();
        zero_price["consumables"]["purchasing"]["quote_book"]["quotes"][0]["price"] = json!(0.0);
        let refusal = build(&pattern, zero_price).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::InvalidDocument);
        assert_eq!(refusal.message, "price must be finite and positive");
        let plan = build(&pattern, changed).unwrap();
        let parallel = plan.production.unwrap().parallel.unwrap();
        let search = parallel.thread_order_search.unwrap();
        assert_eq!(search.selected_order_cost, available.then_some(14.0));
        assert_eq!(search.optimality_proven, available);
        assert_eq!(search.unresolved_assignments, if available { 0 } else { 4 });
        assert_eq!(parallel.selected.makespan_milliseconds, 9900);
    }
    let mut split = options;
    split["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
        json!(9900);
    let mut small = split["consumables"]["purchasing"]["quote_book"]["quotes"][0].clone();
    small["available_quantity"] = json!(2.0);
    let mut large = small.clone();
    large["offer_id"] = json!("large-order");
    large["sku"] = json!("independent-large-stock");
    large["available_quantity"] = json!(20.0);
    large["price"] = json!(30.0);
    large["price_breaks"] = json!([]);
    split["consumables"]["purchasing"]["quote_book"]["quotes"] = json!([small, large]);
    split["consumables"]["purchasing"]["market"]["split_orders"] = json!({
        "schema":"ftx-thread-order-allocation/1","max_search_nodes":1});
    let plan = build(&pattern, split).unwrap();
    let purchasing = plan
        .consumables
        .as_ref()
        .unwrap()
        .purchasing
        .as_ref()
        .unwrap();
    assert_eq!(purchasing.order_allocation_optimality_proven, Some(false));
    let search = plan
        .production
        .unwrap()
        .parallel
        .unwrap()
        .thread_order_search
        .unwrap();
    assert_eq!(search.selected_order_cost, Some(60.0));
    assert!(search.search_complete && !search.optimality_proven);
    assert_eq!(search.unresolved_assignments, 1);
}

#[test]
fn parallel_thread_cost_does_not_prune_possible_cheaper_unfinished_serial_orders() {
    let (pattern, mut options) = thread_cost_fixture();
    let parallel = &mut options["production"]["parallel"];
    parallel["thread_order_search"]["max_search_nodes"] = json!(100);
    parallel["thread_order_search"]["completion_deadline_milliseconds"] = json!(17800);
    parallel["max_search_nodes"] = json!(149); // 40 DP nodes + 100 count nodes + nine one-node solves/replays.
    for row in parallel["cells"][0]["handling"]["transitions"]
        .as_array_mut()
        .unwrap()
    {
        if row["relation"] == "different_copy" {
            row["milliseconds"] = json!(0);
        }
    }
    let plan = build(&pattern, options.clone()).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    let search = parallel.thread_order_search.unwrap();
    assert!(search.search_complete && search.unresolved_cell_counts > 0);
    assert!(!search.optimality_proven);
    assert_eq!(search.selected_order_cost, Some(14.0));
    options["production"]["parallel"]["max_search_nodes"] = json!(10000);
    let plan = build(&pattern, options).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    let search = parallel.thread_order_search.unwrap();
    assert_eq!(parallel.selected.makespan_milliseconds, 17800);
    assert_eq!(search.selected_order_cost, Some(10.0));
    assert!(search.optimality_proven);
}

#[test]
fn parallel_thread_cost_validates_domains_and_reserves_all_candidate_purchasing() {
    use ftx_export::sewing::consumables::purchasing_work_bound;
    let (pattern, options) = thread_cost_fixture();
    let mut ordinary = options.clone();
    ordinary["production"]["parallel"]["objective"] = json!("minimize_makespan");
    ordinary["production"]["parallel"]["thread_order_search"] = Value::Null;
    let base = purchasing_work_bound(&serde_json::from_value(ordinary).unwrap()).unwrap();
    let configured =
        purchasing_work_bound(&serde_json::from_value(options.clone()).unwrap()).unwrap();
    assert_eq!(configured, 17 * base); // Sixteen candidate orders and one final exact replay.
    for (field, value) in [
        ("max_search_nodes", json!(0)),
        ("max_order_evaluations", json!(0)),
        ("max_order_evaluations", json!(65)),
        (
            "completion_deadline_milliseconds",
            json!(9007199254740992u64),
        ),
    ] {
        let mut invalid = options.clone();
        invalid["production"]["parallel"]["thread_order_search"][field] = value;
        assert_eq!(
            build(&pattern, invalid).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
    }
    let mut too_small = options.clone();
    too_small["production"]["parallel"]["max_search_nodes"] = json!(1000);
    assert_eq!(
        build(&pattern, too_small).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    let mut too_many_prices = options.clone();
    too_many_prices["production"]["parallel"]["thread_order_search"]["max_order_evaluations"] =
        json!(64);
    let quote = options["consumables"]["purchasing"]["quote_book"]["quotes"][0].clone();
    too_many_prices["consumables"]["purchasing"]["quote_book"]["quotes"] = json!(
        (0..1027)
            .map(|index| {
                let mut quote = quote.clone();
                quote["offer_id"] = json!(format!("offer-{index}"));
                quote
            })
            .collect::<Vec<_>>()
    );
    assert_eq!(
        build(&pattern, too_many_prices).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    for case in [
        "unconfigured",
        "operator_rounding",
        "missing_search",
        "wrong_objective",
        "missing_purchasing",
        "stale_source",
    ] {
        let mut invalid = options.clone();
        match case {
            "unconfigured" => {
                invalid["production"]["parallel"]["model"] =
                    json!("independent_whole_garment_cells/1")
            }
            "operator_rounding" => {
                shared_operator(&mut invalid, 40000);
                invalid["production"]["parallel"]["time_basis"] =
                    json!("ceil_cell_feed_milliseconds/1");
            }
            "missing_search" => {
                invalid["production"]["parallel"]["thread_order_search"] = Value::Null
            }
            "wrong_objective" => {
                invalid["production"]["parallel"]["objective"] = json!("minimize_makespan")
            }
            "missing_purchasing" => invalid["consumables"]["purchasing"] = Value::Null,
            "stale_source" => {
                invalid["production"]["parallel"]["cells"][0]["configuration"]["qualifications"]
                    [0]["source"]["note"] = json!("Changed unqualified observation")
            }
            _ => unreachable!(),
        }
        assert!(build(&pattern, invalid).is_err(), "{case}");
    }
}

#[test]
fn parallel_thread_cost_recipe_selection_inherits_deadlines_and_separates_inner_proofs() {
    use ftx_export::sewing_selection::Request;
    let (pattern, mut options) = thread_cost_fixture();
    options["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
        json!(41100);
    let mut request = thread_cost_selection(options);
    request["completion_deadline_milliseconds"] = json!(25499);
    let typed: Request = serde_json::from_value(request.clone()).unwrap();
    let result = typed.select(&pattern).unwrap();
    assert_eq!(result.selected_thread_order_cost, Some(14.0));
    assert!(result.search_complete && result.optimality_proven);
    let plan = result.selected_plan.unwrap();
    let search = plan
        .options
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap()
        .thread_order_search
        .as_ref()
        .unwrap();
    assert_eq!(search.completion_deadline_milliseconds, Some(25499));
    assert_eq!(
        typed
            .options
            .production
            .as_ref()
            .unwrap()
            .parallel
            .as_ref()
            .unwrap()
            .thread_order_search
            .as_ref()
            .unwrap()
            .completion_deadline_milliseconds,
        Some(41100)
    );
    assert_eq!(
        serde_json::to_value(&plan).unwrap(),
        serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap()
    );
    request["options"]["production"]["parallel"]["thread_order_search"]["max_order_evaluations"] =
        json!(1);
    let result = serde_json::from_value::<Request>(request.clone())
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(result.selected_plan.is_some() && result.search_complete && !result.optimality_proven);
    assert!(
        result
            .trials
            .iter()
            .all(|trial| trial.thread_order_optimality_proven == Some(false))
    );
    request["schema"] = json!("ftx-sewing-selection/5");
    request["objective"] = json!("minimize_parallel_makespan");
    assert!(
        serde_json::from_value::<Request>(request)
            .unwrap()
            .select(&pattern)
            .is_err()
    );
}

#[test]
fn parallel_thread_cost_protocol_covers_unused_cells_prices_and_outer_selection_for_every_reading()
{
    use ftx_export::material_study::Request;
    let (pattern, mut options) = thread_cost_fixture();
    options["production"]["parallel"]["cells"][1]["available_until_milliseconds"] = json!(0);
    options["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
        json!(50000);
    for selected in [false, true] {
        let input = if selected {
            thread_cost_selection(options.clone())
        } else {
            options.clone()
        };
        for metric in ["feed_seconds", "thread_required_length_m"] {
            let study = |input: Value| {
                let mut request = json!({"schema":"ftx-material-study/1",
                    "variants":[{"key":"cost","changes":{"schema":"ftx-material-bindings/1",
                        "default":pattern.raw()["fabric"]["material"]}}],
                    "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}});
                request[if selected {
                    "sewing_selection"
                } else {
                    "sewing"
                }] = input;
                let result = serde_json::to_value(
                    serde_json::from_value::<Request>(request)
                        .unwrap()
                        .evaluate(&pattern)
                        .unwrap(),
                )
                .unwrap();
                assert_eq!(result["comparison"]["frontier"], json!(["cost"]));
                assert_eq!(
                    result["alternatives"][0]["sewing"]["result"]["production"]["parallel"]["selected"]
                        ["cells"][1]["copies"],
                    json!([])
                );
                result
            };
            let original = study(input.clone());
            for field in ["unused_cell", "count_work", "deadline", "price"] {
                let mut changed = input.clone();
                let options = if selected {
                    &mut changed["options"]
                } else {
                    &mut changed
                };
                match field {
                    "unused_cell" => {
                        options["production"]["parallel"]["cells"][1]["available_until_milliseconds"] =
                            json!(1)
                    }
                    "count_work" => {
                        options["production"]["parallel"]["thread_order_search"]["max_search_nodes"] =
                            json!(1001)
                    }
                    "deadline" => {
                        options["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
                            json!(50001)
                    }
                    "price" => {
                        options["consumables"]["purchasing"]["quote_book"]["quotes"][0]["price"] =
                            json!(11.0)
                    }
                    _ => unreachable!(),
                }
                let changed = study(changed);
                let comparison = |report: &Value| report["comparison"]["alternatives"][0].clone();
                assert_eq!(
                    comparison(&original)["readings"],
                    comparison(&changed)["readings"]
                );
                assert_ne!(
                    comparison(&original)["input_protocol_sha256"],
                    comparison(&changed)["input_protocol_sha256"],
                    "selected={selected},metric={metric},field={field}"
                );
            }
            if selected {
                let mut changed = input.clone();
                changed["max_plan_evaluations"] = json!(3);
                let changed = study(changed);
                assert_eq!(
                    original["alternatives"][0]["sewing"]["result"],
                    changed["alternatives"][0]["sewing"]["result"]
                );
                assert_ne!(
                    original["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    changed["comparison"]["alternatives"][0]["input_protocol_sha256"]
                );
            }
        }
    }
}

#[test]
fn heterogeneous_cells_use_actual_machine_recipe_geometry_feed_and_global_copy_stitches() {
    let (pattern, options) = heterogeneous();
    let options: SewOptions = serde_json::from_value(options).unwrap();
    assert_eq!(options.source_plan_count(), 3);
    let program = SewProgram::build(&pattern, &options).unwrap();
    assert_eq!(program.plan.retained_source_station_count(), 206);
    assert_eq!(program.schema, "ftx-sewing-program/6");
    assert_eq!(program.plan.schema, "ftx-sewing-plan/17");
    assert_eq!(program.plan.parallel_makespan_seconds(), Some(9.9));
    assert_eq!(program.plan.parallel_optimality_proven(), Some(true));
    assert_eq!(program.plan.total_stitch_intervals(), 160);
    assert_eq!(program.stitches.len(), 160);
    assert!((program.plan.total_feed_seconds() - 40.0 / 3.0).abs() < 1e-12);
    let production = program.plan.production.as_ref().unwrap();
    assert_eq!(production.schema, "ftx-sewing-production/5");
    let parallel = production.parallel.as_ref().unwrap();
    assert_eq!(parallel.schema, "ftx-sewing-parallel/2");
    assert_eq!(parallel.cell_plans.len(), 2);
    assert_eq!(parallel.selected.cells[0].copies, vec![0]);
    assert_eq!(parallel.selected.cells[1].copies, vec![1, 2]);
    assert_eq!(parallel.selected.cells[1].finish_milliseconds, Some(7334));
    let mut counts = BTreeMap::new();
    let mut feed = 0.0;
    for stitch in &program.stitches {
        let cell = stitch.cell.as_ref().unwrap();
        let source = program.plan.parallel_cell_plan(cell).unwrap();
        let seam = &source.seams[stitch.operation];
        assert_eq!(stitch.a_mm, seam.stations.a[stitch.to_station]);
        assert_eq!(stitch.b_mm, seam.stations.b[stitch.to_station]);
        assert_eq!(stitch.feed_seconds, 60.0 / seam.pass.stitches_per_minute);
        *counts
            .entry((cell.clone(), stitch.copy.unwrap()))
            .or_insert(0usize) += 1;
        feed += stitch.feed_seconds;
    }
    assert_eq!(
        counts,
        BTreeMap::from([
            (("cell-a".into(), 0), 80),
            (("cell-b".into(), 1), 40),
            (("cell-b".into(), 2), 40)
        ])
    );
    assert!((feed - program.plan.total_feed_seconds()).abs() < 1e-12);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    assert!(
        parallel
            .cell_plans
            .iter()
            .all(|source| source.plan.production.is_none()
                && source.plan.options.production.is_none()
                && source.plan.consumables.is_none())
    );
}

#[test]
fn completion_deadline_uses_complete_parallel_allocation_for_both_source_models() {
    use ftx_export::sewing_selection::{
        Request,
        deadline::{Basis, Status},
    };

    for ((pattern, options), finish) in [(fixture(3), 25500), (heterogeneous(), 9900)] {
        let pass = &options["passes"][0];
        let mut request: Request = serde_json::from_value(json!({
            "schema":"ftx-sewing-selection/5","options":options,
            "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
            "completion_deadline_milliseconds":finish,
            "alternatives":[{"operation":"join","recipes":[{"id":"same-authored-pass",
                "needle":pass["needle"],"thread":pass["thread"],
                "max_stitch_mm":pass["max_stitch_mm"],
                "stitches_per_minute":pass["stitches_per_minute"]}]}]}))
        .unwrap();
        let exact = request.select(&pattern).unwrap();
        assert!(exact.optimality_proven && exact.unresolved_trials == 0);
        assert_eq!(
            exact.selected_objective_seconds,
            Some(f64::from(finish) / 1000.0)
        );
        let timing = exact.trials[0].completion_deadline.as_ref().unwrap();
        assert_eq!(timing.status, Status::Feasible);
        assert_eq!(timing.basis, Some(Basis::ParallelMakespan));
        assert_eq!(timing.selected_makespan_milliseconds, Some(finish as u64));
        assert_eq!(
            timing.lower_bound_makespan_milliseconds,
            Some(finish as u64)
        );
        assert_eq!(timing.timing_optimality_proven, Some(true));
        request.completion_deadline_milliseconds = Some(finish as u64 - 1);
        let excluded = request.select(&pattern).unwrap();
        assert!(excluded.selected_plan.is_none() && excluded.no_feasible_listed_recipe);
        assert_eq!(excluded.unresolved_trials, 0);
        assert_eq!(
            excluded.trials[0].objective_seconds,
            Some(f64::from(finish) / 1000.0)
        );
        assert_eq!(
            excluded.trials[0]
                .completion_deadline
                .as_ref()
                .unwrap()
                .status,
            Status::Excluded
        );
    }
}

#[test]
fn explicit_cell_preview_uses_actual_spacing_feed_and_full_job_source_admission() {
    let (pattern, raw) = heterogeneous();
    let options: SewOptions = serde_json::from_value(raw.clone()).unwrap();
    let preview = ftx_export::sewing::preview::svg_cell;
    let a = preview(&pattern, &options, "cell-a", "join").unwrap();
    let b = preview(&pattern, &options, "cell-b", "join").unwrap();
    // Both paired source-side frames are drawn: 40+1 versus 20+1 stations on each.
    assert_eq!(a.matches("<circle class=\"needle\"").count(), 82);
    assert_eq!(b.matches("<circle class=\"needle\"").count(), 42);
    assert!(a.contains("data-station=\"1\" cx=\"20\" cy=\"2.5\""));
    assert!(b.contains("data-station=\"1\" cx=\"20\" cy=\"5\""));
    assert!(b.contains("20 intervals | stack 0.8 mm | continuous feed 1.333333 s"));
    assert!(b.contains("feed rate 900 stitches/minute"));
    assert!(b.contains("ftx-sewing-preview/2"));
    assert!(b.contains("&quot;cell&quot;:&quot;cell-b&quot;"));
    assert!(b.contains("&quot;production_copy_ids&quot;:[1,2]"));
    assert!(b.contains("synthetic-higher-rate-configuration"));
    let configuration = &raw["production"]["parallel"]["cells"][1]["configuration"];
    assert!(b.contains(configuration["machine_sha256"].as_str().unwrap()));
    assert!(
        b.contains(
            configuration["qualification_refs"]["join"][0]["sha256"]
                .as_str()
                .unwrap()
        )
    );
    assert_eq!(b, preview(&pattern, &options, "cell-b", "join").unwrap());
    assert!(ftx_export::sewing::preview::svg(&pattern, &options, "join").is_err());
    assert!(preview(&pattern, &options, "unknown", "join").is_err());
    assert!(preview(&pattern, &options, "cell-b", "unknown").is_err());

    let mut invalid = raw.clone();
    invalid["production"]["parallel"]["cells"][0]["handling"]["machine_sha256"] =
        json!("00".repeat(32));
    assert!(
        preview(
            &pattern,
            &serde_json::from_value(invalid).unwrap(),
            "cell-b",
            "join"
        )
        .is_err()
    );

    let mut idle = raw.clone();
    idle["production"]["parallel"]["cells"][1]["available_at_milliseconds"] = json!(60000);
    let idle = preview(
        &pattern,
        &serde_json::from_value(idle).unwrap(),
        "cell-b",
        "join",
    )
    .unwrap();
    assert!(idle.contains("&quot;production_copy_ids&quot;:[]"));
    assert!(idle.contains("selected garment copies: 0"));
    assert_eq!(idle.matches("<circle class=\"needle\"").count(), 42);

    let mut renamed = raw;
    let label = "cell<&\"";
    renamed["production"]["parallel"]["cells"][1]["id"] = json!(label);
    let escaped = preview(
        &pattern,
        &serde_json::from_value(renamed.clone()).unwrap(),
        label,
        "join",
    )
    .unwrap();
    assert!(escaped.contains("Cell: cell&lt;&amp;&quot;"));
    renamed["production"]["parallel"]["cells"][1]["id"] = json!("cell\u{1}");
    assert!(
        preview(
            &pattern,
            &serde_json::from_value(renamed).unwrap(),
            "cell\u{1}",
            "join"
        )
        .is_err()
    );
}

#[test]
fn selected_cells_combine_actual_yarn_demands_before_one_complete_priced_order() {
    let (pattern, mut options) = heterogeneous();
    let yarn = thread_inventory(&mut options);
    let plan = build(&pattern, options).unwrap();
    let report = plan.consumables.as_ref().unwrap();
    assert_eq!(report.schema, "ftx-sewing-consumables/3");
    assert!(report.complete_consumption_coverage && report.complete_mass_coverage);
    assert_eq!(report.operation_channels.len(), 4);
    assert_eq!(report.material_requirements.len(), 1);
    assert!((report.total_required_length_m.unwrap() - 3.0).abs() < 1e-12);
    assert!((report.total_required_mass_kg.unwrap() - 72e-6).abs() < 1e-15);
    let requirement = &report.material_requirements[0];
    assert_eq!(requirement.material_sha256, yarn.expected_sha256.unwrap());
    assert!((requirement.required_continuous_length_m - 0.7).abs() < 1e-12);
    let purchasing = report.purchasing.as_ref().unwrap();
    assert_eq!(purchasing.material_orders.len(), 1);
    assert_eq!(
        purchasing.least_observed_independent_order_total,
        Some(14.0)
    );
    assert_eq!(
        purchasing.material_orders[0]
            .least_observed_order
            .as_ref()
            .unwrap()
            .order_quantity,
        4.0
    );
    let by_cell: BTreeMap<_, f64> =
        report
            .operation_channels
            .iter()
            .fold(BTreeMap::new(), |mut totals, row| {
                *totals.entry(row.cell.as_deref().unwrap()).or_default() += row.required_length_m;
                totals
            });
    assert!((by_cell["cell-a"] - 1.4).abs() < 1e-12);
    assert!((by_cell["cell-b"] - 1.6).abs() < 1e-12);
    assert!(purchasing.quote_observations_evaluated <= report.purchasing_work_bound);
}

#[test]
fn finite_cell_windows_reassign_actual_recipes_stitches_and_thread_inventory() {
    let (pattern, mut options) = heterogeneous();
    thread_inventory(&mut options);
    // A slow-cell garment needs 9900 ms including unloading. Its qualified window now ends
    // one millisecond too soon, so every complete garment must move to the faster configuration.
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(9899);
    options["production"]["parallel"]["cells"][1]["available_until_milliseconds"] = json!(11100);
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let parallel = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(parallel.schema, "ftx-sewing-parallel/3");
    assert_eq!(parallel.selected.makespan_milliseconds, 11100);
    assert_eq!(parallel.lower_bound_makespan_milliseconds, 11100);
    assert!(parallel.optimality_proven);
    assert!(parallel.selected.cells[0].copies.is_empty());
    assert_eq!(parallel.selected.cells[1].copies, vec![0, 1, 2]);
    assert_eq!(
        parallel.selected.cells[1].available_until_milliseconds,
        Some(11100)
    );
    let admission = parallel.availability.as_ref().unwrap();
    assert!(admission.baseline_replaced);
    assert!(
        admission.cells[0]
            .counts
            .iter()
            .all(|count| !count.feasible && count.infeasibility_proven)
    );
    assert!(admission.cells[1].counts[2].feasible);
    assert_eq!(
        serde_json::to_value(&parallel.baseline).unwrap(),
        serde_json::to_value(&parallel.selected).unwrap()
    );
    assert_eq!(program.stitches.len(), 120);
    assert!(
        program
            .stitches
            .iter()
            .all(|stitch| stitch.cell.as_deref() == Some("cell-b"))
    );
    let inventory = program.plan.consumables.as_ref().unwrap();
    assert!((inventory.total_required_length_m.unwrap() - 2.4).abs() < 1e-12);
    assert!((inventory.total_required_mass_kg.unwrap() - 57.6e-6).abs() < 1e-15);
    assert_eq!(
        inventory
            .purchasing
            .as_ref()
            .unwrap()
            .least_observed_independent_order_total,
        Some(14.0)
    );
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    assert!(
        parallel.search_nodes
            <= typed
                .production
                .as_ref()
                .unwrap()
                .parallel
                .as_ref()
                .unwrap()
                .max_search_nodes
    );
}

#[test]
fn cell_window_finish_is_inclusive_and_counts_availability_and_final_unloading() {
    let (pattern, mut options) = fixture(1);
    options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    options["production"]["parallel"]["cells"][0]["available_at_milliseconds"] = json!(1000);
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(10900);
    let plan = build(&pattern, options.clone()).unwrap();
    let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    assert_eq!(parallel.selected.cells[0].finish_milliseconds, Some(10900));
    assert!(!parallel.availability.as_ref().unwrap().baseline_replaced);
    for end in [10899, 10700] {
        // The second limit accommodates all sewing and setup but not the final 200 ms unload.
        options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(end);
        let refusal = build(&pattern, options.clone()).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::InvalidDocument);
        assert!(refusal.message.contains(
            "even the complete allocation over valid serial finish lower bounds is infeasible"
        ));
    }
}

#[test]
fn empty_cell_window_is_idle_but_malformed_or_inexact_windows_refuse() {
    let (pattern, mut options) = fixture(1);
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(0);
    let plan = build(&pattern, options.clone()).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    assert!(parallel.selected.cells[0].copies.is_empty());
    assert_eq!(parallel.selected.cells[0].finish_milliseconds, None);
    assert_eq!(parallel.selected.cells[1].copies, vec![0]);
    assert!(parallel.availability.unwrap().baseline_replaced);
    for (start, end) in [(1u32, 0u64), (0, 9_007_199_254_740_992)] {
        options["production"]["parallel"]["cells"][0]["available_at_milliseconds"] = json!(start);
        options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(end);
        assert_eq!(
            build(&pattern, options.clone()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
}

#[test]
fn unused_cell_thread_evidence_cannot_enter_the_selected_order_and_missing_used_coverage_stays_partial()
 {
    let (pattern, mut options) = heterogeneous();
    thread_inventory(&mut options);
    for recipe in options["production"]["parallel"]["cells"][1]["configuration"]["recipes"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        recipe["stitches_per_minute"] = json!(1200.0);
    }
    let plan = build(&pattern, options.clone()).unwrap();
    assert_eq!(plan.parallel_makespan_seconds(), Some(9.1));
    assert_eq!(plan.total_stitch_intervals(), 120);
    assert_eq!(plan.total_feed_seconds(), 6.0);
    let consumed = plan.consumables.unwrap();
    assert!(
        consumed
            .operation_channels
            .iter()
            .all(|row| row.cell.as_deref() == Some("cell-b"))
    );
    assert!((consumed.total_required_length_m.unwrap() - 2.4).abs() < 1e-12);
    options["production"]["parallel"]["cells"][1]["configuration"]["qualifications"][0]["thread_consumption"]
        ["channels_complete"] = json!(false);
    refresh_cell_locks(&mut options["production"]["parallel"]["cells"][1]);
    let partial = build(&pattern, options).unwrap().consumables.unwrap();
    assert!(!partial.complete_consumption_coverage);
    assert!(partial.total_required_length_m.is_none() && partial.material_requirements.is_empty());
    assert!(
        partial
            .purchasing
            .unwrap()
            .least_observed_independent_order_total
            .is_none()
    );
    assert!(
        partial
            .missing_operations
            .iter()
            .all(|row| row.cell.as_deref() == Some("cell-b"))
    );
}

#[test]
fn heterogeneous_configuration_and_every_admitted_machine_qualification_are_revalidated() {
    let (pattern, original) = heterogeneous();
    for mutation in 0..5 {
        let mut changed = original.clone();
        let fast = &mut changed["production"]["parallel"]["cells"][1];
        match mutation {
            0 => fast["configuration"]["machine"]["max_stack_mm"] = json!(4.0),
            1 => {
                fast["configuration"]["qualifications"][0]["source"]["note"] =
                    json!("Revised source must invalidate locks")
            }
            2 => {
                fast["configuration"]["recipes"]["join"]["stitches_per_minute"] = json!(1300.0);
            }
            3 => {
                fast["configuration"]["recipes"]["unknown-operation"] =
                    fast["configuration"]["recipes"]["join"].clone();
            }
            _ => {
                fast["configuration"]["machine"]["max_stack_mm"] = json!(0.05);
                refresh_cell_locks(fast);
            }
        }
        assert!(build(&pattern, changed).is_err(), "mutation {mutation}");
    }
    let mut wrong_mode = original;
    wrong_mode["production"]["parallel"]["model"] = json!("independent_whole_garment_cells/1");
    assert!(build(&pattern, wrong_mode).is_err());
}

// Independent exhaustive enumeration over each garment's join/reinforce state. This never uses
// optimizer transitions, lower bounds, scoped-ID expansion or its count-allocation algorithm.
fn serial_cost(copies: usize, capacity: usize, transfer: u64) -> u64 {
    if copies == 0 {
        return 0;
    }
    fn visit(
        states: &mut [u8],
        capacity: usize,
        transfer: u64,
        previous: Option<(usize, u8)>,
        cost: u64,
        best: &mut u64,
    ) {
        if states.iter().all(|&state| state == 2) {
            *best = (*best).min(cost + 200);
            return;
        }
        for copy in 0..states.len() {
            let phase = states[copy];
            if phase == 2
                || (phase == 0 && states.iter().filter(|&&state| state == 1).count() == capacity)
            {
                continue;
            }
            let setup = match (previous.map(|(_, phase)| phase), phase) {
                (None, 0) => 1000,
                (None, 1) => 3000,
                (Some(0), 1) => 500,
                (Some(1), 0) => 2000,
                _ => 0,
            };
            let handling = match previous {
                None => 100,
                Some((last, _)) if last == copy => 100,
                Some(_) => transfer,
            };
            states[copy] += 1;
            visit(
                states,
                capacity,
                transfer,
                Some((copy, phase)),
                cost + setup + handling,
                best,
            );
            states[copy] -= 1;
        }
    }
    let mut best = u64::MAX;
    visit(&mut vec![0; copies], capacity, transfer, None, 0, &mut best);
    copies as u64 * 8000 + best
}

#[test]
fn independent_cells_reduce_elapsed_span_without_losing_aggregate_work() {
    let (pattern, options) = fixture(3);
    let plan = build(&pattern, options.clone()).unwrap();
    assert_eq!(plan.options.source_plan_count(), 1);
    assert_eq!(plan.retained_source_station_count(), 82);
    assert_eq!(plan.schema, "ftx-sewing-plan/16");
    assert!(plan.ordering_report().is_none());
    assert!(plan.modeled_production_seconds().is_none());
    assert_eq!(plan.parallel_makespan_seconds(), Some(25.5));
    assert_eq!(plan.parallel_optimality_proven(), Some(true));
    let production = plan.production.as_ref().unwrap();
    assert_eq!(production.schema, "ftx-sewing-production/4");
    let parallel = production.parallel.as_ref().unwrap();
    assert_eq!(parallel.baseline.makespan_milliseconds, 41100);
    assert_eq!(parallel.selected.makespan_milliseconds, 25500);
    assert_eq!(parallel.lower_bound_makespan_milliseconds, 25500);
    assert_eq!(parallel.selected.feed_seconds, 24.0);
    assert_eq!(parallel.selected.scheduled_feed_milliseconds, 24000);
    assert_eq!(parallel.selected.setup_milliseconds, 5500);
    assert_eq!(parallel.selected.handling_milliseconds, 5900);
    assert!(parallel.search_complete);
    assert!(!parallel.budget_exhausted);
    assert!(!parallel.hardware_execution_authorized);
    assert_eq!(parallel.intercell_transfers, 0);
    let legacy_parallel = serde_json::to_value(parallel).unwrap();
    assert!(legacy_parallel.get("availability").is_none());
    assert!(
        legacy_parallel["selected"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .all(|cell| cell.get("available_until_milliseconds").is_none())
    );
    assert!(
        serde_json::to_value(&plan.options).unwrap()["production"]["parallel"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .all(|cell| cell.get("available_until_milliseconds").is_none())
    );
    assert_eq!(production.stitch_intervals, 240);
    assert_eq!(
        serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap(),
        serde_json::to_value(&plan).unwrap()
    );
    let mut legacy = options;
    legacy["production"]
        .as_object_mut()
        .unwrap()
        .remove("parallel");
    let legacy = build(&pattern, legacy).unwrap();
    assert_eq!(
        serde_json::to_value(&legacy.production.as_ref().unwrap().ordering).unwrap(),
        serde_json::to_value(&production.ordering).unwrap()
    );
    assert!(
        serde_json::to_value(legacy).unwrap()["production"]
            .get("parallel")
            .is_none()
    );
}

#[test]
fn parallel_256_copy_batch_keeps_global_inventory_stitches_and_reserved_work() {
    let (pattern, mut options) = one_operation(256);
    let initial_setup = json!({"needle":options["passes"][0]["needle"],
        "thread":options["passes"][0]["thread"]});
    options["production"]["ordering"]["initial_setup"] = initial_setup.clone();
    options["production"]["handling"]["initial_milliseconds"]["join"] = json!(5000);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["ordering"]["initial_setup"] = initial_setup.clone();
        cell["handling"]["initial_milliseconds"]["join"] = json!(5000);
    }
    options["production"]["ordering"]["max_search_nodes"] = json!(1);
    // The two complete count-allocation DPs exceed the old example's small budget. Their work
    // must still be reserved rather than admitting the larger batch under a fictitious cheap cap.
    assert_eq!(
        build(&pattern, options.clone()).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    options["production"]["parallel"]["max_search_nodes"] = json!(199000);
    let options: SewOptions = serde_json::from_value(options).unwrap();
    assert_eq!(options.scheduling_work_bound().unwrap(), 199001);
    let program = SewProgram::build(&pattern, &options).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let parallel = production.parallel.as_ref().unwrap();
    assert_eq!(production.operations.len(), 256);
    assert_eq!(production.ordering.selected_order.len(), 256);
    assert_eq!(program.stitches.len(), 256 * 40);
    assert!(parallel.search_nodes <= 199000);
    assert!(parallel.optimality_proven && parallel.search_complete && !parallel.budget_exhausted);
    // With the recipe already installed, each occupied cell takes 4000 ms feed and 5000 ms
    // loading/transition per garment, then 200 ms final unloading. Equal cells split 128/128.
    let expected = 128 * (4000 + 5000) + 200;
    assert_eq!(parallel.selected.makespan_milliseconds, expected);
    assert_eq!(parallel.lower_bound_makespan_milliseconds, expected);
    let copies: BTreeSet<_> = parallel
        .selected
        .cells
        .iter()
        .flat_map(|cell| {
            assert_eq!(cell.copies.len(), 128);
            let schedule = cell.schedule.as_ref().unwrap();
            assert_eq!(schedule.operations.len(), 128);
            assert_eq!(schedule.ordering.selected_order.len(), 128);
            cell.copies.iter().copied()
        })
        .collect();
    assert_eq!(copies, (0..256).collect());
    let mut stitches = BTreeMap::new();
    for step in &program.stitches {
        let copy = step.copy.unwrap();
        let cell = parallel
            .selected
            .cells
            .iter()
            .find(|cell| cell.copies.contains(&copy))
            .unwrap();
        assert_eq!(step.cell.as_deref(), Some(cell.cell.as_str()));
        assert_eq!(
            step.a_mm,
            program.plan.seams[step.operation].stations.a[step.to_station]
        );
        *stitches.entry(copy).or_insert(0usize) += 1;
    }
    assert_eq!(stitches, (0..256).map(|copy| (copy, 40)).collect());
}

#[test]
fn complete_published_example_replays_its_independent_inventory_and_stitch_streams() {
    let (pattern, _) = fixture(3);
    let options: SewOptions = serde_json::from_str(include_str!(
        "../../../examples/sewing-parallel-options.json"
    ))
    .unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    assert_eq!(program.plan.parallel_makespan_seconds(), Some(25.5));
    assert_eq!(program.plan.parallel_optimality_proven(), Some(true));
    assert_eq!(program.stitches.len(), 240);
    let selected = &program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap()
        .selected;
    let inventories: BTreeSet<_> = selected
        .cells
        .iter()
        .filter_map(|cell| cell.schedule.as_ref())
        .flat_map(|schedule| {
            schedule
                .workholding
                .as_ref()
                .unwrap()
                .resources
                .iter()
                .map(|resource| resource.id.as_str())
        })
        .collect();
    assert_eq!(inventories, BTreeSet::from(["jigs-a", "jigs-b"]));
}

#[test]
fn allocation_matches_independent_enumeration_with_availability_and_separate_fixture_capacity() {
    for (capacity_a, capacity_b, transfer_a, transfer_b, available_b) in [
        (1, 2, 2000, 5000, 0),
        (2, 1, 5000, 0, 4000),
        (1, 1, 5000, 5000, 50000),
        (3, 2, 0, 2000, 11000),
    ] {
        let (pattern, mut options) = fixture(3);
        for (cell, capacity, transfer) in [(0, capacity_a, transfer_a), (1, capacity_b, transfer_b)]
        {
            let input = &mut options["production"]["parallel"]["cells"][cell];
            input["workholding"]["resources"][0]["capacity"] = json!(capacity);
            for row in input["handling"]["transitions"].as_array_mut().unwrap() {
                if row["relation"] == "different_copy" {
                    row["milliseconds"] = json!(transfer);
                }
            }
        }
        options["production"]["parallel"]["cells"][1]["available_at_milliseconds"] =
            json!(available_b);
        let plan = build(&pattern, options).unwrap();
        let parallel = plan.production.unwrap().parallel.unwrap();
        let exact = (0..=3)
            .map(|first| {
                let second = 3 - first;
                let a = serial_cost(first, capacity_a, transfer_a);
                let b = if second == 0 {
                    0
                } else {
                    serial_cost(second, capacity_b, transfer_b) + available_b
                };
                a.max(b)
            })
            .min()
            .unwrap();
        assert_eq!(parallel.selected.makespan_milliseconds, exact);
        assert_eq!(parallel.lower_bound_makespan_milliseconds, exact);
        assert!(parallel.optimality_proven);
        for cell in &parallel.selected.cells {
            if let Some(schedule) = &cell.schedule {
                let resource = schedule.workholding.as_ref().unwrap();
                let capacity = resource.resources[0].capacity;
                assert!(
                    resource
                        .selected
                        .peak_occupancy
                        .values()
                        .all(|&used| used <= capacity)
                );
            } else {
                assert!(cell.copies.is_empty());
                assert_eq!(cell.finish_milliseconds, None);
                assert_eq!(cell.scheduled_feed_milliseconds, 0);
            }
        }
    }
}

#[test]
fn finite_windows_match_independent_exhaustive_feasible_and_infeasible_assignments() {
    for (end_a, end_b, available_b) in [
        (30_000, 30_000, 0),
        (9_899, 50_000, 1_000),
        (50_000, 0, 0),
        (25_500, 9_900, 0),
        (9_899, 25_499, 0),
        (40_000, 30_000, 10_000),
    ] {
        let (pattern, mut options) = fixture(3);
        for (cell, end) in [(0, end_a), (1, end_b)] {
            options["production"]["parallel"]["cells"][cell]["available_until_milliseconds"] =
                json!(end);
        }
        options["production"]["parallel"]["cells"][1]["available_at_milliseconds"] =
            json!(available_b);
        let exact = (0..=3)
            .filter_map(|a| {
                let b = 3 - a;
                let finish_a = serial_cost(a, 2, 5000);
                let finish_b = if b == 0 {
                    0
                } else {
                    serial_cost(b, 2, 5000) + available_b
                };
                ((a == 0 || finish_a <= end_a) && (b == 0 || finish_b <= end_b))
                    .then_some(finish_a.max(finish_b))
            })
            .min();
        match (exact, build(&pattern, options)) {
            (Some(exact), Ok(plan)) => {
                let parallel = plan.production.unwrap().parallel.unwrap();
                assert_eq!(parallel.selected.makespan_milliseconds, exact);
                assert_eq!(parallel.lower_bound_makespan_milliseconds, exact);
                assert!(parallel.optimality_proven);
                for assignment in [&parallel.baseline, &parallel.selected] {
                    for cell in &assignment.cells {
                        assert!(cell.finish_milliseconds.is_none_or(
                            |finish| finish <= cell.available_until_milliseconds.unwrap()
                        ));
                    }
                }
            }
            (None, Err(refusal)) => assert_eq!(refusal.code, RefusalCode::InvalidDocument),
            (expected, actual) => panic!("expected {expected:?}, got {actual:?}"),
        }
    }
}

#[test]
fn bounded_search_does_not_claim_cell_window_infeasibility_from_a_slow_incumbent() {
    let (pattern, mut options) = fixture(4);
    // Two trials with two garments would fit a 17800 ms window after complete optimization.
    // One node per inner search retains the slower serial-copy seed; lower bounds still permit it.
    options["production"]["parallel"]["max_search_nodes"] = json!(71);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["available_until_milliseconds"] = json!(17800);
        for transition in cell["handling"]["transitions"].as_array_mut().unwrap() {
            if transition["relation"] == "different_copy" {
                transition["milliseconds"] = json!(0);
            }
        }
    }
    let refusal = build(&pattern, options.clone()).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NotConverged);
    assert!(refusal.message.contains("infeasibility is not proved"));
    options["production"]["parallel"]["max_search_nodes"] = json!(10000);
    let parallel = build(&pattern, options)
        .unwrap()
        .production
        .unwrap()
        .parallel
        .unwrap();
    assert_eq!(parallel.selected.makespan_milliseconds, 17800);
    assert_eq!(
        parallel.selected.makespan_milliseconds,
        serial_cost(2, 2, 0)
    );
    assert!(parallel.optimality_proven);
}

#[test]
fn cell_stitch_streams_replay_every_physical_copy_with_local_history_mapping() {
    let (pattern, options) = fixture(3);
    let options: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &options).unwrap();
    assert_eq!(program.schema, "ftx-sewing-program/5");
    assert_eq!(program.stitches.len(), 240);
    let parallel = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let mut physical_copies = BTreeSet::new();
    let mut counts = BTreeMap::new();
    for cell in &parallel.selected.cells {
        for &copy in &cell.copies {
            assert!(physical_copies.insert(copy));
        }
        if let Some(schedule) = &cell.schedule {
            let ids: BTreeSet<_> = schedule
                .operations
                .iter()
                .map(|operation| operation.id.as_str())
                .collect();
            assert_eq!(schedule.production_copies, cell.copies.len());
            for operation in &schedule.operations {
                assert!(operation.copy < cell.copies.len());
                assert!(operation.after.iter().all(|id| ids.contains(id.as_str())));
                let global = cell.copies[operation.copy];
                counts.insert(
                    (cell.cell.clone(), global, operation.seam_index),
                    operation.stitch_intervals,
                );
            }
            let holding = schedule.workholding.as_ref().unwrap();
            assert!(
                holding
                    .holds
                    .iter()
                    .all(|hold| ids.contains(hold.acquire.as_str())
                        && ids.contains(hold.release.as_str())
                        && hold.copy < cell.copies.len())
            );
            assert!(
                schedule
                    .handling
                    .as_ref()
                    .unwrap()
                    .selected
                    .steps
                    .iter()
                    .all(|step| step
                        .from
                        .iter()
                        .chain(&step.to)
                        .all(|id| ids.contains(id.as_str())))
            );
        }
    }
    assert_eq!(physical_copies, BTreeSet::from([0, 1, 2]));
    for stitch in &program.stitches {
        let key = (
            stitch.cell.clone().unwrap(),
            stitch.copy.unwrap(),
            stitch.operation,
        );
        *counts.get_mut(&key).unwrap() -= 1;
        assert_eq!(
            stitch.a_mm,
            program.plan.seams[stitch.operation].stations.a[stitch.to_station]
        );
        assert_eq!(
            stitch.b_mm,
            program.plan.seams[stitch.operation].stations.b[stitch.to_station]
        );
    }
    assert!(counts.values().all(|&count| count == 0));
}

#[test]
fn one_global_work_budget_preserves_complete_incumbents_and_a_sound_lower_bound() {
    let (pattern, mut options) = fixture(4);
    // Two complete DPs need 60 transitions; eight trials and three reserved replays need one node each.
    options["production"]["parallel"]["max_search_nodes"] = json!(70);
    assert_eq!(
        build(&pattern, options.clone()).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    options["production"]["parallel"]["max_search_nodes"] = json!(71);
    let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
    assert_eq!(typed.scheduling_work_bound().unwrap(), 2071);
    let plan = build(&pattern, options).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    assert!(parallel.budget_exhausted);
    assert!(!parallel.optimality_proven);
    assert!(!parallel.search_complete);
    assert!(parallel.search_nodes <= 71);
    let exact = (0..=4)
        .map(|a| serial_cost(a, 2, 5000).max(serial_cost(4 - a, 2, 5000)))
        .min()
        .unwrap();
    assert!(parallel.lower_bound_makespan_milliseconds <= exact);
    assert!(parallel.selected.makespan_milliseconds >= exact);
    assert_eq!(
        parallel
            .selected
            .cells
            .iter()
            .map(|cell| cell.copies.len())
            .sum::<usize>(),
        4
    );
    assert!(
        parallel
            .selected
            .cells
            .iter()
            .filter_map(|cell| cell.schedule.as_ref())
            .all(|schedule| schedule.ordering.selected_order.len() == schedule.operations.len())
    );
}

#[test]
fn compact_count_receipts_replay_exact_schedules_and_charge_every_reconstruction() {
    let (pattern, options) = fixture(3);
    let plan = build(&pattern, options.clone()).unwrap();
    let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    let cells = options["production"]["parallel"]["cells"]
        .as_array()
        .unwrap();
    let copies = 3;
    let cap = options["production"]["parallel"]["max_search_nodes"]
        .as_u64()
        .unwrap() as usize;
    let allocation_work = cells.len() * (copies + 1) * (copies + 2);
    let replay_slots = 1 + cells.len().min(copies);
    let per_trial = (cap - allocation_work) / (cells.len() * copies + replay_slots);
    let serial = |cell: &Value, count: usize, node_limit: usize| {
        let mut input = options.clone();
        input["production"] = json!({
            "production_copies": count,
            "ordering": cell["ordering"],
            "handling": cell["handling"],
            "workholding": cell["workholding"]
        });
        input["production"]["ordering"]["max_search_nodes"] = json!(node_limit);
        build(&pattern, input).unwrap().production.unwrap()
    };
    let mut actual_work = allocation_work;
    for cell in cells {
        let declared = cell["ordering"]["max_search_nodes"].as_u64().unwrap() as usize;
        let node_limit = per_trial.min(declared);
        for count in 1..=copies {
            actual_work += serial(cell, count, node_limit).ordering.search_nodes;
        }
    }
    assert!(parallel.selected.makespan_milliseconds < parallel.baseline.makespan_milliseconds);
    for assignment in [&parallel.baseline, &parallel.selected] {
        for cell in &assignment.cells {
            if let Some(schedule) = &cell.schedule {
                let input = cells
                    .iter()
                    .find(|input| input["id"].as_str() == Some(cell.cell.as_str()))
                    .unwrap();
                let replay = serial(input, cell.copies.len(), cell.schedule_node_limit);
                actual_work += replay.ordering.search_nodes;
                assert_eq!(
                    serde_json::to_value(schedule).unwrap(),
                    serde_json::to_value(replay).unwrap()
                );
                assert!(cell.schedule_node_limit <= per_trial);
            }
        }
    }
    assert_eq!(parallel.search_nodes, actual_work);
    assert!(parallel.search_nodes <= cap);
    assert_eq!(parallel.selected.makespan_milliseconds, 25500);
    assert_eq!(parallel.lower_bound_makespan_milliseconds, 25500);
    assert!(parallel.optimality_proven);
    for cell in &plan
        .options
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap()
        .cells
    {
        let original = cells
            .iter()
            .find(|input| input["id"].as_str() == Some(cell.id.as_str()))
            .unwrap();
        assert_eq!(
            cell.ordering.max_search_nodes,
            original["ordering"]["max_search_nodes"].as_u64().unwrap() as usize
        );
    }
}

#[test]
fn parallel_plan_refuses_a_batch_that_the_ordinary_stitch_program_cannot_emit() {
    let (_, mut options) = fixture(31);
    let mut source: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-sewing-pattern.json"
    ))
    .unwrap();
    for piece in source["pieces"].as_array_mut().unwrap() {
        piece["vertices"]["c"][1] = json!(10100.0);
        piece["vertices"]["d"][1] = json!(10100.0);
    }
    let pattern = Pattern::new(source);
    options["production"]["ordering"]["max_search_nodes"] = json!(1);
    let mut serial = options.clone();
    serial["production"]
        .as_object_mut()
        .unwrap()
        .remove("parallel");
    let serial: SewOptions = serde_json::from_value(serial).unwrap();
    let ordinary = SewPlan::build(&pattern, &serial).unwrap();
    assert_eq!(ordinary.total_stitch_intervals(), 250480);
    assert_eq!(
        SewProgram::build(&pattern, &serial).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
    let refusal = build(&pattern, options).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
    assert!(refusal.message.contains("stitch-program"));
}

#[test]
fn configured_cell_stitch_bound_uses_its_actual_recipe_before_count_search() {
    let (_, mut options) = heterogeneous();
    let mut source: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-sewing-pattern.json"
    ))
    .unwrap();
    for piece in source["pieces"].as_array_mut().unwrap() {
        piece["vertices"]["c"][1] = json!(4100.0);
        piece["vertices"]["d"][1] = json!(4100.0);
    }
    let pattern = Pattern::new(source);
    options["production"]["production_copies"] = json!(31);
    options["production"]["ordering"]["max_search_nodes"] = json!(1);
    for recipe in options["production"]["parallel"]["cells"][1]["configuration"]["recipes"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        recipe["max_stitch_mm"] = json!(1.0);
    }
    let mut serial = options.clone();
    serial["production"]
        .as_object_mut()
        .unwrap()
        .remove("parallel");
    let reference = build(&pattern, serial).unwrap();
    assert_eq!(reference.total_stitch_intervals(), 101680);
    // The actual 1 mm cell recipe needs 2 * 4100 * 31 = 254200 intervals, although the
    // outer 2.5 mm reference fits. The bounded search can assign all copies to either cell.
    let refusal = build(&pattern, options).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
    assert!(refusal.message.contains("configured parallel cell"));
    assert!(refusal.message.contains("stitch-program"));
}

#[test]
fn material_studies_preserve_parallel_feed_ceilings_and_leave_serial_milliseconds_unavailable() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = fixture(3);
    for pass in options["passes"].as_array_mut().unwrap() {
        pass["stitches_per_minute"] = json!(613.0);
    }
    let expected = build(&pattern, options.clone()).unwrap();
    let schedule = &expected
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap()
        .selected;
    let milliseconds = schedule.scheduled_feed_milliseconds;
    assert_eq!(expected.scheduled_feed_milliseconds(), Some(milliseconds));
    assert_eq!(
        milliseconds,
        schedule
            .cells
            .iter()
            .map(|cell| cell.scheduled_feed_milliseconds)
            .sum::<u64>()
    );
    let study = |options: Value| {
        let request: Request = serde_json::from_value(json!({
            "schema":"ftx-material-study/1","sewing":options,
            "variants":[{"key":"cells","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern.raw()["fabric"]["material"]}}],
            "comparison":{"basis":"nominal","objectives":[{
                "metric":"sewing_scheduled_feed_milliseconds","direction":"minimize"}]}
        }))
        .unwrap();
        serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap()
    };
    let report = study(options.clone());
    assert_eq!(report["comparison"]["frontier"], json!(["cells"]));
    assert_eq!(
        report["alternatives"][0]["metrics"]["sewing_scheduled_feed_milliseconds"],
        milliseconds
    );
    assert_eq!(
        report["comparison"]["alternatives"][0]["readings"]["sewing_scheduled_feed_milliseconds"]["value"],
        milliseconds as f64
    );
    options["production"]
        .as_object_mut()
        .unwrap()
        .remove("parallel");
    let serial = build(&pattern, options.clone()).unwrap();
    assert!(serial.scheduled_feed_milliseconds().is_none());
    let report = study(options);
    assert_eq!(report["alternatives"][0]["sewing"]["status"], "available");
    assert!(
        report["alternatives"][0]["metrics"]["feed_seconds"]
            .as_f64()
            .is_some()
    );
    assert!(
        report["alternatives"][0]["metrics"]
            .get("sewing_scheduled_feed_milliseconds")
            .is_none()
    );
    assert_eq!(report["comparison"]["frontier"], json!([]));
}

#[test]
fn explicit_millisecond_feed_ceiling_is_once_per_used_cell_and_retains_raw_feed() {
    let (pattern, mut options) = fixture(3);
    for pass in options["passes"].as_array_mut().unwrap() {
        pass["stitches_per_minute"] = json!(613.0);
    }
    let plan = build(&pattern, options).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    assert_eq!(parallel.time_basis, "ceil_cell_feed_milliseconds/1");
    for cell in &parallel.selected.cells {
        if let Some(schedule) = &cell.schedule {
            let actual = cell.copies.len() as f64 * 80.0 * 60.0 / 613.0;
            assert!((schedule.feed_seconds - actual).abs() < 1e-12);
            assert_eq!(
                cell.scheduled_feed_milliseconds,
                (schedule.feed_seconds * 1000.0).ceil() as u64
            );
            assert!((0.0..0.001).contains(&cell.feed_padding_seconds));
        }
    }
}

#[test]
fn source_independence_identity_missing_time_and_bounds_fail_closed_even_for_unused_cells() {
    let (pattern, original) = fixture(3);
    let mut cases = Vec::new();
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["allow_estimates"] = json!(false);
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["independence"] = json!("one-shared-worker");
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["cells"][1]["id"] = json!("cell-a");
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["machine_sha256"] = json!("0".repeat(64));
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["qualifications"]["join"][0]["sha256"] = json!("0".repeat(64));
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["time_basis"] = json!("silent-rounded-feed");
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["max_search_nodes"] = json!(200000);
    cases.push(wrong);
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["max_search_nodes"] = json!(1);
    cases.push(wrong);
    for wrong in cases {
        assert!(build(&pattern, wrong).is_err());
    }
    let mut wrong = original;
    wrong["production"]["parallel"]["cells"][1]["available_at_milliseconds"] = json!(86400000);
    wrong["production"]["parallel"]["cells"][1]["handling"]["transitions"]
        .as_array_mut()
        .unwrap()
        .retain(|row| {
            !(row["from"] == "join"
                && row["to"] == "reinforce"
                && row["relation"] == "different_copy")
        });
    let refusal = build(&pattern, wrong).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NotConverged);
}

#[test]
fn shared_operator_overlaps_only_autonomous_feed_and_replays_every_attended_phase() {
    let (pattern, mut options) = one_operation(2);
    let independent = build(&pattern, options.clone()).unwrap();
    assert_eq!(independent.parallel_makespan_seconds(), Some(5.3));
    shared_operator(&mut options, 40000);
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(report.schema, "ftx-sewing-parallel/12");
    assert_eq!(report.time_basis, "ceil_operation_feed_milliseconds/1");
    assert_eq!(report.baseline.makespan_milliseconds, 14300);
    assert_eq!(report.selected.makespan_milliseconds, 6400);
    assert_eq!(report.lower_bound_makespan_milliseconds, 5300);
    assert!(!report.optimality_proven);
    let labor = report.shared_operator.as_ref().unwrap();
    assert!(labor.search_complete);
    assert!(!labor.budget_exhausted);
    assert_eq!(
        labor.serial_order_scope,
        "bounded_joint_operation_order_search/1"
    );
    assert_eq!(labor.selected.busy_milliseconds, 2600);
    assert_eq!(labor.selected.waiting_milliseconds, 3800);
    assert_eq!(labor.selected.steps.len(), 4);
    assert!(
        labor.selected.steps[1].operator_release_milliseconds
            < labor.selected.steps[0].feed_finish_milliseconds
    );
    let mut operator_free = 0;
    let mut cell_ready = BTreeMap::<String, u64>::new();
    let mut operation_copies = BTreeSet::new();
    for step in &labor.selected.steps {
        assert_eq!(step.departure_milliseconds, operator_free);
        assert!(step.arrival_milliseconds >= step.departure_milliseconds);
        assert!(step.handling_start_milliseconds >= step.arrival_milliseconds);
        assert!(step.handling_start_milliseconds >= *cell_ready.get(&step.cell).unwrap_or(&0));
        assert!(step.setup_start_milliseconds >= step.handling_start_milliseconds);
        assert!(step.operator_release_milliseconds >= step.setup_start_milliseconds);
        assert!(step.feed_finish_milliseconds >= step.operator_release_milliseconds);
        if let Some(copy) = step.copy {
            operation_copies.insert(copy);
        }
        operator_free = step.operator_release_milliseconds;
        cell_ready.insert(step.cell.clone(), step.feed_finish_milliseconds);
    }
    assert_eq!(operation_copies, BTreeSet::from([0, 1]));
    assert_eq!(operator_free, 6400);
    for cell in &report.selected.cells {
        assert_eq!(cell.copies.len(), 1);
        assert_eq!(
            cell.finish_milliseconds,
            cell_ready.get(&cell.cell).copied()
        );
    }
    assert_eq!(program.stitches.len(), 80);
    for step in &program.stitches {
        let cell = report
            .selected
            .cells
            .iter()
            .find(|cell| Some(&cell.cell) == step.cell.as_ref())
            .unwrap();
        assert!(cell.copies.contains(&step.copy.unwrap()));
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    assert!(
        report.search_nodes
            <= typed
                .production
                .as_ref()
                .unwrap()
                .parallel
                .as_ref()
                .unwrap()
                .max_search_nodes
    );
}

#[test]
fn independent_cell_calendars_keep_complete_phases_and_final_unloading_inside_openings() {
    for (first_end, finish, delay) in [(5300, 5300, 0), (5100, 6200, 900), (5099, 11300, 6000)] {
        let (pattern, mut options) = one_operation(2);
        independent_calendars(
            &mut options,
            json!({
                "cell-a":windows(&[[0,first_end],[6000,12000]]),
                "cell-b":windows(&[[0,first_end],[6000,12000]])
            }),
        );
        let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
        let program = SewProgram::build(&pattern, &typed).unwrap();
        let production = program.plan.production.as_ref().unwrap();
        let report = production.parallel.as_ref().unwrap();
        assert_eq!(program.plan.schema, "ftx-sewing-plan/37");
        assert_eq!(production.schema, "ftx-sewing-production/25");
        assert_eq!(report.schema, "ftx-sewing-parallel/10");
        assert_eq!(
            report.calendar_order_scope,
            Some("bounded_calendar_order_search/1")
        );
        assert_eq!(report.selected.makespan_milliseconds, finish);
        assert_eq!(report.selected.scheduled_feed_milliseconds, 8000);
        assert_eq!(report.lower_bound_makespan_milliseconds, finish);
        assert!(report.optimality_proven);
        assert!(report.availability.as_ref().unwrap().baseline_replaced);
        assert_eq!(program.stitches.len(), 80);
        assert!(!report.hardware_execution_authorized);
        for assignment in [&report.baseline, &report.selected] {
            for cell in &assignment.cells {
                assert_eq!(cell.copies.len(), 1);
                assert_eq!(cell.finish_milliseconds, Some(finish));
                let timeline = cell.calendar_timeline.as_ref().unwrap();
                assert_eq!(timeline.calendar_delay_milliseconds, delay);
                assert_eq!(timeline.steps.len(), 2);
                assert_eq!(timeline.steps[0].copy, Some(cell.copies[0]));
                assert!(timeline.steps[1].operation.is_none());
                assert_eq!(timeline.steps[1].finish_milliseconds, finish);
                assert_eq!(
                    timeline.steps[1].finish_milliseconds
                        - timeline.steps[1].handling_start_milliseconds,
                    200
                );
                for step in &timeline.steps {
                    assert!(
                        report.availability_calendars.as_ref().unwrap().resources[&cell.cell]
                            .iter()
                            .any(|window| window.start_milliseconds
                                <= step.handling_start_milliseconds
                                && step.finish_milliseconds <= window.end_milliseconds)
                    );
                }
            }
        }
        for cell in &report.availability.as_ref().unwrap().cells {
            assert_eq!(cell.counts[1].incumbent_finish_milliseconds, None);
            assert!(!cell.counts[1].feasible && cell.counts[1].infeasibility_proven);
        }
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
        assert_eq!(
            serde_json::to_value(report.availability_calendars.as_ref().unwrap()).unwrap(),
            options["production"]["parallel"]["availability_calendars"]
        );
    }
}

#[test]
fn independent_cell_calendars_preserve_idle_sources_and_refuse_unavailable_complete_orders() {
    let (pattern, mut options) = one_operation(2);
    independent_calendars(
        &mut options,
        json!({
            "cell-a":windows(&[[0,0]]), "cell-b":windows(&[[0,20000]])
        }),
    );
    let plan = build(&pattern, options.clone()).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    assert!(report.selected.cells[0].copies.is_empty());
    assert!(report.selected.cells[0].calendar_timeline.is_none());
    assert_eq!(report.selected.cells[0].finish_milliseconds, None);
    assert_eq!(report.selected.cells[0].scheduled_feed_milliseconds, 0);
    assert_eq!(report.selected.cells[1].copies.len(), 2);
    assert_eq!(report.selected.makespan_milliseconds, 14300);

    for field in [
        "source", "estimate", "unknown", "overlap", "outside", "rounding", "shared",
    ] {
        let mut wrong = options.clone();
        let parallel = &mut wrong["production"]["parallel"];
        match field {
            "source" => parallel["availability_calendars"]["method"] = json!(""),
            "estimate" => parallel["availability_calendars"]["allow_estimates"] = json!(false),
            "unknown" => {
                parallel["availability_calendars"]["resources"]["absent-cell"] = windows(&[[0, 10]])
            }
            "overlap" => {
                parallel["availability_calendars"]["resources"]["cell-a"] =
                    windows(&[[0, 0], [0, 10]])
            }
            "outside" => {
                parallel["cells"][0]["available_until_milliseconds"] = json!(0);
                parallel["availability_calendars"]["resources"]["cell-a"] = windows(&[[0, 1]]);
            }
            "rounding" => parallel["time_basis"] = json!("ceil_cell_feed_milliseconds/1"),
            "shared" => shared_operator(&mut wrong, 40000),
            _ => unreachable!(),
        }
        assert!(build(&pattern, wrong).is_err(), "{field}");
    }
    independent_calendars(
        &mut options,
        json!({
            "cell-a":windows(&[[0,5099]]), "cell-b":windows(&[[0,5099]])
        }),
    );
    assert_eq!(
        build(&pattern, options).unwrap_err().code,
        RefusalCode::InvalidDocument
    );
}

#[test]
fn independent_cell_calendars_charge_each_feed_and_preserve_legacy_rounding() {
    let (pattern, mut options) = heterogeneous();
    options["production"]["production_copies"] = json!(1);
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(0);
    let fast = &mut options["production"]["parallel"]["cells"][1];
    fast["configuration"]["machine"]["max_stitches_per_minute"] = json!(6_000_000.0);
    fast["configuration"]["qualifications"][0]["stitches_per_minute"] = json!([1.0, 6_000_000.0]);
    for operation in ["join", "reinforce"] {
        fast["configuration"]["recipes"][operation]["stitches_per_minute"] = json!(6_000_000.0);
    }
    refresh_cell_locks(fast);
    let legacy = build(&pattern, options.clone()).unwrap();
    let legacy = legacy.production.unwrap().parallel.unwrap();
    assert_eq!(legacy.selected.cells[1].scheduled_feed_milliseconds, 1);
    assert!(legacy.availability_calendars.is_none());
    assert!(legacy.selected.cells[1].calendar_timeline.is_none());
    independent_calendars(
        &mut options,
        json!({
            "cell-a":windows(&[[0,0]]), "cell-b":windows(&[[0,10000]])
        }),
    );
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    let fast = &report.selected.cells[1];
    assert_eq!(fast.scheduled_feed_milliseconds, 2);
    assert!((fast.feed_padding_seconds - 0.0016).abs() < 1e-12);
    assert_eq!(fast.finish_milliseconds, Some(902));
    let steps = &fast.calendar_timeline.as_ref().unwrap().steps;
    assert_eq!(steps.len(), 3);
    for step in &steps[..2] {
        assert_eq!(step.finish_milliseconds - step.feed_start_milliseconds, 1);
    }
}

fn calendar_order_fixture(last_end: u64) -> (Pattern, Value) {
    let (pattern, mut options) = fixture(1);
    options["passes"][0]["stitches_per_minute"] = json!(1000.0);
    options["passes"][1]["after"] = json!([]);
    options["production"]["workholding"] = Value::Null;
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["workholding"] = Value::Null;
        for transition in cell["ordering"]["setup_times"]["transitions"]
            .as_array_mut()
            .unwrap()
        {
            transition["milliseconds"] = json!(0);
        }
        for key in ["initial_milliseconds", "final_milliseconds"] {
            for duration in cell["handling"][key].as_object_mut().unwrap().values_mut() {
                *duration = json!(0);
            }
        }
        for transition in cell["handling"]["transitions"].as_array_mut().unwrap() {
            transition["milliseconds"] = json!(0);
        }
    }
    independent_calendars(
        &mut options,
        json!({
            "cell-a":windows(&[[0,4000],[10000,last_end]]), "cell-b":windows(&[[0,0]])
        }),
    );
    (pattern, options)
}

#[test]
fn independent_cell_calendars_search_alternative_orders_and_replay_actual_stitches() {
    let (pattern, options) = calendar_order_fixture(12400);
    // The tied uninterrupted incumbent is join (2400 ms), reinforce (4000 ms). Neither
    // opening can hold the second operation after that first choice, but reversing them fits.
    let mut bounded = options.clone();
    for cell in bounded["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["ordering"]["max_search_nodes"] = json!(1);
    }
    let refusal = build(&pattern, bounded).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NotConverged);
    assert!(refusal.message.contains("unfinished calendar searches"));

    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 12400);
    assert_eq!(report.lower_bound_makespan_milliseconds, 12400);
    assert!(report.optimality_proven);
    let schedule = report.selected.cells[0].schedule.as_ref().unwrap();
    assert_eq!(schedule.ordering.selected_order, ["0/reinforce", "0/join"]);
    let calendar = schedule.ordering.calendar_timing.as_ref().unwrap();
    assert_eq!(calendar.serial_incumbent_finish_milliseconds, None);
    assert_eq!(calendar.selected_finish_milliseconds, Some(12400));
    assert!(calendar.optimality_proven && calendar.search_complete);
    assert!(!calendar.budget_exhausted);
    assert!(
        schedule.ordering.search_nodes
            <= typed
                .production
                .as_ref()
                .unwrap()
                .parallel
                .as_ref()
                .unwrap()
                .cells[0]
                .ordering
                .max_search_nodes
    );
    assert_eq!(program.stitches.len(), 80);
    assert!(
        program.stitches[..40]
            .iter()
            .all(|step| step.operation == 1)
    );
    assert!(
        program.stitches[40..]
            .iter()
            .all(|step| step.operation == 0)
    );
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn independent_cell_calendars_separate_productive_work_and_complete_finish_proofs() {
    let (pattern, mut options) = calendar_order_fixture(20000);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        for transition in cell["handling"]["transitions"].as_array_mut().unwrap() {
            if transition["from"] == "reinforce" && transition["to"] == "join" {
                transition["milliseconds"] = json!(100);
            }
        }
    }
    // Both complete orders are independently enumerable: join/reinforce uses 6400 ms of
    // productive work but ends at 14000; reinforce/join uses 6500 and ends at 12500.
    let plan = build(&pattern, options.clone()).unwrap();
    let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 12500);
    assert!(report.optimality_proven);
    let ordering = &report.selected.cells[0].schedule.as_ref().unwrap().ordering;
    assert_eq!(ordering.selected_order, ["0/reinforce", "0/join"]);
    assert!(!ordering.optimality_proven);
    let handling = ordering.handling_timing.as_ref().unwrap();
    assert_eq!(handling.selected_handling_milliseconds, 100);
    assert_eq!(handling.lower_bound_setup_and_handling_milliseconds, 0);
    assert!((handling.selected_modeled_production_seconds - 6.5).abs() < 1e-12);
    let calendar = ordering.calendar_timing.as_ref().unwrap();
    assert_eq!(calendar.serial_incumbent_finish_milliseconds, Some(14000));
    assert_eq!(calendar.selected_finish_milliseconds, Some(12500));
    assert!(calendar.optimality_proven);

    options["production"]["parallel"]["cells"][0]["ordering"]["max_search_nodes"] = json!(1);
    let limited = build(&pattern, options).unwrap();
    let report = limited
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 14000);
    assert!(!report.optimality_proven);
    assert!(report.budget_exhausted);
    let calendar = report.selected.cells[0]
        .schedule
        .as_ref()
        .unwrap()
        .ordering
        .calendar_timing
        .as_ref()
        .unwrap();
    assert!(calendar.budget_exhausted && !calendar.optimality_proven);
    // Even divisible work needs the first 4000 ms opening plus 2400 ms after the break.
    assert_eq!(calendar.lower_bound_finish_milliseconds, 12400);
}

#[test]
fn independent_cell_calendars_prove_capacity_exclusions_inside_a_single_node_budget() {
    let (pattern, mut options) = calendar_order_fixture(12399);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["ordering"]["max_search_nodes"] = json!(1);
    }
    // A offers 6399 ms across two shifts for 6400 ms of feed alone. B cannot sew at all.
    // The previous uninterrupted bound needed more prefixes to distinguish this from a timeout.
    assert_eq!(
        build(&pattern, options.clone()).unwrap_err().code,
        RefusalCode::InvalidDocument
    );

    options["production"]["parallel"]["availability_calendars"]["resources"]["cell-b"] =
        windows(&[[1000, 7400]]);
    let program = SewProgram::build(&pattern, &serde_json::from_value(options).unwrap()).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let counts = &report.availability.as_ref().unwrap().cells;
    assert!(counts[0].counts[0].infeasibility_proven);
    assert_eq!(counts[0].counts[0].incumbent_finish_milliseconds, None);
    assert_eq!(report.selected.makespan_milliseconds, 7400);
    assert!(report.optimality_proven);
    let timing = report.selected.cells[1]
        .schedule
        .as_ref()
        .unwrap()
        .ordering
        .calendar_timing
        .as_ref()
        .unwrap();
    assert_eq!(timing.lower_bound_finish_milliseconds, 7400);
    assert_eq!(timing.search_nodes, 0);
    assert_eq!(program.stitches.len(), 80);
}

#[test]
fn independent_cell_calendars_preserve_workholding_dependencies_and_prove_exclusions() {
    let (pattern, mut options) = calendar_order_fixture(12400);
    let (_, original) = fixture(1);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["workholding"] = original["production"]["workholding"].clone();
    }
    // The release-after-acquire edge prevents the tempting calendar-feasible reversal.
    let refusal = build(&pattern, options.clone()).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::InvalidDocument);
    options["production"]["parallel"]["availability_calendars"]["resources"]["cell-b"] =
        windows(&[[0, 6400]]);
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    assert!(report.selected.cells[0].copies.is_empty());
    assert_eq!(report.selected.makespan_milliseconds, 6400);
    assert!(report.optimality_proven);
    let counts = &report.availability.as_ref().unwrap().cells[0].counts;
    assert!(counts[0].infeasibility_proven && !counts[0].feasible);
    assert_eq!(
        report.selected.cells[1]
            .schedule
            .as_ref()
            .unwrap()
            .ordering
            .selected_order,
        ["0/join", "0/reinforce"]
    );
}

#[test]
fn independent_cell_calendars_keep_local_fixture_ownership_across_inactive_gaps() {
    let (pattern, mut options) = fixture(1);
    independent_calendars(
        &mut options,
        json!({
            "cell-a":windows(&[[0,5100],[10000,15000]]), "cell-b":windows(&[[0,0]])
        }),
    );
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    let cell = &report.selected.cells[0];
    let timeline = cell.calendar_timeline.as_ref().unwrap();
    assert_eq!(timeline.steps[0].finish_milliseconds, 5100);
    assert_eq!(timeline.steps[1].handling_start_milliseconds, 10000);
    assert_eq!(timeline.calendar_delay_milliseconds, 4900);
    let held = cell
        .schedule
        .as_ref()
        .unwrap()
        .workholding
        .as_ref()
        .unwrap();
    assert_eq!(held.holds.len(), 1);
    assert_eq!(held.selected.peak_occupancy["holding-jig"], 1);
    assert_eq!(held.selected.operations[0].acquired.len(), 1);
    assert!(held.selected.operations[0].released.is_empty());
    assert_eq!(held.selected.operations[0].occupied_after["holding-jig"], 1);
    assert_eq!(
        held.selected.operations[1].occupied_before["holding-jig"],
        1
    );
    assert_eq!(held.selected.operations[1].released.len(), 1);
}

#[test]
fn independent_cell_calendars_bind_direct_selected_feed_and_thread_comparisons() {
    use ftx_export::material_study::Request;

    let (pattern, mut original) = parallel_feed_fixture();
    thread_inventory(&mut original);
    independent_calendars(
        &mut original,
        json!({
            "cell-a":windows(&[[0,0]]), "cell-b":windows(&[[20000,50000]])
        }),
    );
    for feed_directed in [false, true] {
        let mut options = original.clone();
        if !feed_directed {
            options["production"]["parallel"]["objective"] = json!("minimize_makespan");
            options["production"]["parallel"]["feed_time_search"] = Value::Null;
        } else {
            options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
                json!(31104);
        }
        for selected in [false, true] {
            let mut input = if selected {
                parallel_feed_selection(options.clone())
            } else {
                options.clone()
            };
            if selected && !feed_directed {
                input["schema"] = json!("ftx-sewing-selection/5");
                input["objective"] = json!("minimize_parallel_makespan");
            }
            for metric in [
                "feed_seconds",
                "thread_required_length_m",
                "sewing_scheduled_feed_milliseconds",
            ] {
                let study = |input: Value| {
                    let mut request = json!({"schema":"ftx-material-study/1",
                        "variants":[{"key":"calendar","changes":{"schema":"ftx-material-bindings/1",
                            "default":pattern.raw()["fabric"]["material"]}}],
                        "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}});
                    request[if selected {
                        "sewing_selection"
                    } else {
                        "sewing"
                    }] = input;
                    let result = serde_json::to_value(
                        serde_json::from_value::<Request>(request)
                            .unwrap()
                            .evaluate(&pattern)
                            .unwrap(),
                    )
                    .unwrap();
                    assert_eq!(result["comparison"]["frontier"], json!(["calendar"]));
                    let parallel =
                        &result["alternatives"][0]["sewing"]["result"]["production"]["parallel"];
                    assert_eq!(parallel["selected"]["cells"][0]["copies"], json!([]));
                    assert_eq!(parallel["selected"]["scheduled_feed_milliseconds"], 8004);
                    assert_eq!(parallel["selected"]["makespan_milliseconds"], 31104);
                    if metric == "sewing_scheduled_feed_milliseconds" {
                        assert_eq!(
                            result["comparison"]["alternatives"][0]["readings"][metric]["value"],
                            8004.0
                        );
                    }
                    result
                };
                let retained = study(input.clone());
                let mut changed = input.clone();
                let source = if selected {
                    &mut changed["options"]
                } else {
                    &mut changed
                };
                source["production"]["parallel"]["availability_calendars"]["resources"]["cell-a"]
                    [0]["end_milliseconds"] = json!(1);
                let changed = study(changed);
                assert_eq!(
                    retained["comparison"]["alternatives"][0]["readings"],
                    changed["comparison"]["alternatives"][0]["readings"]
                );
                assert_ne!(
                    retained["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    changed["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    "feed_directed={feed_directed},selected={selected},metric={metric}"
                );
            }
        }
    }
    original["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(31103);
    assert!(build(&pattern, original).is_err());
}

fn joint_operator_order_fixture(copies: usize, join_handling: u64) -> (Pattern, Value) {
    let (pattern, mut options) = calendar_order_fixture(12400);
    options["production"]["production_copies"] = json!(copies);
    options["production"]["parallel"]
        .as_object_mut()
        .unwrap()
        .remove("availability_calendars");
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["handling"]["initial_milliseconds"]["join"] = json!(join_handling);
        for transition in cell["handling"]["transitions"].as_array_mut().unwrap() {
            transition["milliseconds"] = json!(if transition["to"] == "join" {
                join_handling
            } else {
                0
            });
        }
    }
    shared_operator(&mut options, 40000);
    (pattern, options)
}

#[test]
fn shared_operator_searches_alternative_orders_inside_qualified_calendars() {
    let (pattern, mut options) = joint_operator_order_fixture(1, 0);
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,12400]]),
            "cell-a":windows(&[[0,4000],[10000,12400]]),
            "cell-b":windows(&[[0,0]])
        }),
    );
    // The uninterrupted tie selects join (2400 ms), then reinforce (4000 ms).
    // Only reversing those independent operations fits both qualified openings.
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 12400);
    let labor = report.shared_operator.as_ref().unwrap();
    assert_eq!(labor.schema, "ftx-sewing-shared-operator/3");
    assert_eq!(
        labor.serial_order_scope,
        "bounded_joint_operation_order_search/1"
    );
    assert!(labor.search_complete && !labor.budget_exhausted);
    assert_eq!(labor.selected.steps.len(), 3);
    assert_eq!(
        labor.selected.steps[0].operation.as_deref(),
        Some("0/reinforce")
    );
    assert_eq!(labor.selected.steps[0].handling_start_milliseconds, 0);
    assert_eq!(labor.selected.steps[0].feed_finish_milliseconds, 4000);
    assert_eq!(labor.selected.steps[1].operation.as_deref(), Some("0/join"));
    assert_eq!(labor.selected.steps[1].handling_start_milliseconds, 10000);
    assert_eq!(labor.selected.steps[1].feed_finish_milliseconds, 12400);
    assert!(labor.selected.steps[2].operation.is_none());
    assert_eq!(labor.selected.steps[2].feed_finish_milliseconds, 12400);
    let schedule = report.selected.cells[0].schedule.as_ref().unwrap();
    assert_eq!(schedule.ordering.selected_order, ["0/reinforce", "0/join"]);
    assert_eq!(program.stitches.len(), 80);
    assert!(
        program.stitches[..40]
            .iter()
            .all(|step| step.operation == 1)
    );
    assert!(
        program.stitches[40..]
            .iter()
            .all(|step| step.operation == 0)
    );
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn shared_operator_feed_objective_recovers_a_calendar_feasible_alternative_order() {
    let (pattern, mut options) = joint_operator_order_fixture(1, 0);
    let machine = options["machine"].clone();
    let qualifications = options["qualifications"].clone();
    options["production"]["parallel"]["model"] = json!("independent_whole_garment_cells/2");
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["configuration"] =
            json!({"machine":machine,"qualifications":qualifications,"recipes":{}});
        refresh_cell_locks(cell);
    }
    refresh_operator_locks(&mut options);
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,12400]]),
            "cell-a":windows(&[[0,4000],[10000,12400]]),
            "cell-b":windows(&[[0,0]])
        }),
    );
    options["production"]["parallel"]["objective"] = json!("minimize_feed_milliseconds");
    options["production"]["parallel"]["feed_time_search"] =
        json!({"completion_deadline_milliseconds":12400});
    let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let search = report.feed_time_search.as_ref().unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 12400);
    assert_eq!(report.selected.scheduled_feed_milliseconds, 6400);
    assert_eq!(search.selected_feed_milliseconds, 6400);
    assert_eq!(search.lower_bound_feed_milliseconds, 6400);
    assert_eq!(search.completion_deadline_milliseconds, Some(12400));
    assert!(search.optimality_proven && search.lower_bound_attained);
    assert!(search.baseline_replaced);
    assert_eq!(search.unresolved_cell_counts, 0);
    assert!(!report.optimality_proven);
    assert_eq!(
        report.selected.cells[0]
            .schedule
            .as_ref()
            .unwrap()
            .ordering
            .selected_order,
        ["0/reinforce", "0/join"]
    );
    let labor = report.shared_operator.as_ref().unwrap();
    assert!(labor.search_complete && !labor.budget_exhausted);
    assert!(labor.search_nodes <= 40000 && report.search_nodes <= 60000);
    assert_eq!(program.stitches.len(), 80);
    assert!(
        program.stitches[..40]
            .iter()
            .all(|step| step.operation == 1)
    );
    assert!(
        program.stitches[40..]
            .iter()
            .all(|step| step.operation == 0)
    );
    // The final zero-duration unloading still belongs to the complete inclusive deadline.
    options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(12399);
    let refusal = build(&pattern, options).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NotConverged);
    assert!(refusal.message.contains("complete-job deadline"));
}

#[test]
fn shared_operator_thread_cost_prices_the_complete_calendar_recovered_order() {
    let (pattern, mut options) = joint_operator_order_fixture(1, 0);
    let machine = options["machine"].clone();
    let qualifications = options["qualifications"].clone();
    options["production"]["parallel"]["model"] = json!("independent_whole_garment_cells/2");
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["configuration"] =
            json!({"machine":machine,"qualifications":qualifications,"recipes":{}});
    }
    let yarn = thread_inventory(&mut options);
    refresh_operator_locks(&mut options);
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,12400]]),
            "cell-a":windows(&[[0,4000],[10000,12400]]),
            "cell-b":windows(&[[0,0]])
        }),
    );
    options["production"]["parallel"]["objective"] = json!("minimize_thread_observed_order_cost");
    options["production"]["parallel"]["thread_order_search"] = json!({
        "max_search_nodes":1000,"max_order_evaluations":1,
        "completion_deadline_milliseconds":12400
    });
    // Each operation consumes 40 * 0.01 + 0.1 + 0.2 = 0.7 m. The complete
    // 1.4 m demand buys one observed 2 m order for USD 10. Only cell-a can
    // finish, so one complete-order evaluation is sufficient to prove the cost.
    for available in [true, false] {
        options["consumables"]["purchasing"]["quote_book"]["quotes"][0]["available"] =
            json!(available);
        let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
        let program = SewProgram::build(&pattern, &typed).unwrap();
        let plan = &program.plan;
        let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        let search = report.thread_order_search.as_ref().unwrap();
        assert_eq!(report.selected.makespan_milliseconds, 12400);
        assert_eq!(search.selected_order_cost, available.then_some(10.0));
        assert_eq!(search.optimality_proven, available);
        assert!(search.search_complete && search.baseline_replaced);
        assert_eq!(search.order_evaluations, 1);
        assert_eq!(search.unresolved_assignments, usize::from(!available));
        assert_eq!(search.unresolved_cell_counts, 0);
        assert_eq!(search.retained_order_optimality_proven, None);
        assert!(!search.assignment_budget_exhausted && !search.order_budget_exhausted);
        assert!(search.search_nodes <= 1000 && report.search_nodes <= 60000);
        assert_eq!(
            report.selected.cells[0]
                .schedule
                .as_ref()
                .unwrap()
                .ordering
                .selected_order,
            ["0/reinforce", "0/join"]
        );
        let consumption = plan.consumables.as_ref().unwrap();
        assert!(consumption.complete_consumption_coverage && consumption.complete_mass_coverage);
        assert_eq!(consumption.material_requirements.len(), 1);
        assert_eq!(
            consumption.material_requirements[0].material_sha256,
            yarn.expected_sha256.as_ref().unwrap().as_str()
        );
        assert!((consumption.total_required_length_m.unwrap() - 1.4).abs() < 1e-12);
        let purchasing = consumption.purchasing.as_ref().unwrap();
        assert_eq!(purchasing.selected_total(), available.then_some(10.0));
        if available {
            assert_eq!(
                purchasing.material_orders[0]
                    .least_observed_order
                    .as_ref()
                    .unwrap()
                    .order_quantity,
                2.0
            );
        }
        assert_eq!(program.stitches.len(), 80);
        assert!(
            program.stitches[..40]
                .iter()
                .all(|step| step.operation == 1)
        );
        assert!(
            program.stitches[40..]
                .iter()
                .all(|step| step.operation == 0)
        );
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &plan.options).unwrap()).unwrap()
        );
    }
}

#[test]
fn shared_operator_joint_orders_improve_actual_two_cell_overlap() {
    let (pattern, options) = joint_operator_order_fixture(2, 3000);
    // Each garment requires 3000 ms of attended join handling, 2400 ms of join
    // feed, and 4000 ms of unattended reinforcement. Either local order costs
    // 9400 ms, but using the serial join-first tie in both cells finishes no
    // earlier than 12400 ms. Opposite orders let one cell reinforce from 0 to
    // 4000 while the other joins from 0 to 5400; that cell then reinforces to
    // 9400 while the first joins from 5400 to 10800. Enumerating the four local
    // order pairs and their twenty dispatch interleavings gives 10800 ms;
    // putting both garments in one cell requires 18800 ms.
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 10800);
    let labor = report.shared_operator.as_ref().unwrap();
    assert!(labor.search_complete && !labor.budget_exhausted);
    assert_eq!(labor.selected.busy_milliseconds, 6000);
    let mut orders = BTreeSet::new();
    for cell in &report.selected.cells {
        assert_eq!(cell.copies.len(), 1);
        let schedule = cell.schedule.as_ref().unwrap();
        orders.insert(schedule.ordering.selected_order.clone());
        let steps: Vec<_> = program
            .stitches
            .iter()
            .filter(|step| step.cell.as_deref() == Some(cell.cell.as_str()))
            .collect();
        assert_eq!(steps.len(), 80);
        let first = usize::from(schedule.ordering.selected_order[0] == "0/reinforce");
        assert!(steps[..40].iter().all(|step| step.operation == first));
        assert!(steps[40..].iter().all(|step| step.operation == 1 - first));
        assert!(steps.iter().all(|step| step.copy == Some(cell.copies[0])));
    }
    assert_eq!(
        orders,
        BTreeSet::from([
            vec!["0/join".to_owned(), "0/reinforce".to_owned()],
            vec!["0/reinforce".to_owned(), "0/join".to_owned()],
        ])
    );
    assert_eq!(program.stitches.len(), 160);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn shared_operator_joint_order_cap_preserves_a_complete_feasible_seed() {
    let (pattern, mut options) = joint_operator_order_fixture(2, 3000);
    options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(5);
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let labor = report.shared_operator.as_ref().unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 18800);
    assert!(!report.optimality_proven);
    assert!(labor.budget_exhausted && !labor.search_complete);
    assert!(labor.search_nodes <= 5);
    assert_eq!(labor.selected.steps.len(), 5);
    assert!(labor.selected.steps.last().unwrap().operation.is_none());
    assert_eq!(program.stitches.len(), 160);
    let complete: BTreeSet<_> = program
        .stitches
        .iter()
        .map(|step| (step.copy.unwrap(), step.operation))
        .collect();
    assert_eq!(complete, BTreeSet::from([(0, 0), (0, 1), (1, 0), (1, 1)]));
}

// Enumerate every labeled copy/operation and dispatch, without symmetry pruning or production
// helpers. Zero capacity means independent operations without fixtures; positive capacity means
// each join acquires one fixture until that same copy's reinforcement has finished.
fn labeled_operator_oracle(
    copies: usize,
    capacity: usize,
    transfer: u64,
    travel: u64,
    worker_windows: &[[u64; 2]],
) -> u64 {
    #[derive(Clone)]
    struct State {
        done: [Vec<u8>; 2],
        last: [Option<(usize, usize)>; 2],
        ready: [u64; 2],
        free: u64,
        worker: Option<usize>,
        unloaded: [bool; 2],
    }
    fn visit(
        state: &State,
        capacity: usize,
        transfer: u64,
        travel: u64,
        worker_windows: &[[u64; 2]],
    ) -> u64 {
        if state.unloaded.into_iter().all(|done| done) {
            return state.ready.into_iter().max().unwrap();
        }
        let mut best = u64::MAX;
        for cell in 0..2 {
            if state.unloaded[cell] {
                continue;
            }
            let mut choices = Vec::new();
            if state.done[cell].iter().all(|&done| done == 3) {
                choices.push(None);
            } else {
                for (copy, &done) in state.done[cell].iter().enumerate() {
                    for operation in 0..2 {
                        if done & (1 << operation) != 0
                            || capacity > 0
                                && (operation == 1 && done & 1 == 0
                                    || operation == 0
                                        && state.done[cell].iter().filter(|&&s| s == 1).count()
                                            == capacity)
                        {
                            continue;
                        }
                        choices.push(Some((copy, operation)));
                    }
                }
            }
            for choice in choices {
                let (attended, feed) = choice.map_or((200, 0), |(copy, operation)| {
                    let setup = match (state.last[cell].map(|(_, op)| op), operation) {
                        (None, 0) => 1000,
                        (None, 1) => 3000,
                        (Some(0), 1) => 500,
                        (Some(1), 0) => 2000,
                        _ => 0,
                    };
                    let handling = match state.last[cell] {
                        None => 100,
                        Some((last, _)) if last == copy => 100,
                        Some(_) => transfer,
                    };
                    (setup + handling, 4000)
                });
                let journey = if state.worker.is_some_and(|from| from != cell) {
                    travel
                } else {
                    0
                };
                let release = if worker_windows.is_empty() {
                    (state.free + journey).max(state.ready[cell]) + attended
                } else if let Some(release) = worker_windows.iter().find_map(|&[start, end]| {
                    let arrival = state.free.max(start) + journey;
                    let release = arrival.max(state.ready[cell]) + attended;
                    (release <= end).then_some(release)
                }) {
                    release
                } else {
                    continue;
                };
                let mut next = state.clone();
                next.free = release;
                next.ready[cell] = next.free + feed;
                next.worker = Some(cell);
                if let Some((copy, operation)) = choice {
                    next.done[cell][copy] |= 1 << operation;
                    next.last[cell] = Some((copy, operation));
                } else {
                    next.unloaded[cell] = true;
                }
                best = best.min(visit(&next, capacity, transfer, travel, worker_windows));
            }
        }
        best
    }
    (0..=copies)
        .map(|a| {
            visit(
                &State {
                    done: [vec![0; a], vec![0; copies - a]],
                    last: [None; 2],
                    ready: [0; 2],
                    free: 0,
                    worker: None,
                    unloaded: [a == 0, a == copies],
                },
                capacity,
                transfer,
                travel,
                worker_windows,
            )
        })
        .min()
        .unwrap()
}

#[test]
fn shared_operator_copy_symmetry_preserves_labeled_optima_and_started_fixture_holds() {
    let mut saw_overlapping_copies = false;
    for copies in 1..=3 {
        for (capacity, transfer, travel) in [
            (0, 0, 0),
            (0, 5000, 350),
            (1, 0, 350),
            (2, 0, 350),
            (2, 5000, 0),
        ] {
            let (pattern, mut options) = fixture(copies);
            if capacity == 0 {
                options["passes"][1]["after"] = json!([]);
                options["production"]["workholding"] = Value::Null;
            }
            for cell in options["production"]["parallel"]["cells"]
                .as_array_mut()
                .unwrap()
            {
                if capacity == 0 {
                    cell["workholding"] = Value::Null;
                } else {
                    cell["workholding"]["resources"][0]["capacity"] = json!(capacity);
                }
                for row in cell["handling"]["transitions"].as_array_mut().unwrap() {
                    if row["relation"] == "different_copy" {
                        row["milliseconds"] = json!(transfer);
                    }
                }
            }
            shared_operator(&mut options, 40000);
            for row in options["production"]["parallel"]["shared_operator"]["transfers"]
                .as_array_mut()
                .unwrap()
            {
                row["milliseconds"] = json!(travel);
            }
            let expected = labeled_operator_oracle(copies, capacity, transfer, travel, &[]);
            let typed: SewOptions = serde_json::from_value(options).unwrap();
            let program = SewProgram::build(&pattern, &typed).unwrap();
            let report = program
                .plan
                .production
                .as_ref()
                .unwrap()
                .parallel
                .as_ref()
                .unwrap();
            assert_eq!(
                report.selected.makespan_milliseconds, expected,
                "copies={copies}, capacity={capacity}, transfer={transfer}, travel={travel}"
            );
            let labor = report.shared_operator.as_ref().unwrap();
            assert!(labor.search_complete && !labor.budget_exhausted);
            for cell in &report.selected.cells {
                if let Some(schedule) = &cell.schedule {
                    assert_eq!(
                        schedule.ordering.selected_order.len(),
                        2 * cell.copies.len()
                    );
                    if let Some(holding) = &schedule.workholding {
                        saw_overlapping_copies |=
                            holding.selected.peak_occupancy["holding-jig"] == 2;
                    }
                }
            }
            let actual: BTreeSet<_> = program
                .stitches
                .iter()
                .map(|step| (step.copy.unwrap(), step.operation))
                .collect();
            let expected: BTreeSet<_> = (0..copies)
                .flat_map(|copy| [(copy, 0), (copy, 1)])
                .collect();
            assert_eq!(actual, expected);
            assert_eq!(program.stitches.len(), copies * 80);
        }
    }
    // A representative rule must never force a started garment to finish before another starts.
    assert!(saw_overlapping_copies);
}

#[test]
fn shared_operator_copy_symmetry_completes_a_twelve_garment_search_inside_its_cap() {
    let (pattern, mut options) = one_operation(12);
    let setup = json!({"needle":options["passes"][0]["needle"],
        "thread":options["passes"][0]["thread"]});
    options["production"]["ordering"]["initial_setup"] = setup.clone();
    options["production"]["ordering"]["max_search_nodes"] = json!(1);
    options["production"]["handling"]["initial_milliseconds"]["join"] = json!(5000);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["ordering"]["initial_setup"] = setup.clone();
        cell["ordering"]["max_search_nodes"] = json!(1);
        cell["handling"]["initial_milliseconds"]["join"] = json!(5000);
    }
    shared_operator(&mut options, 40000);
    options["production"]["parallel"]["max_search_nodes"] = json!(100000);
    for row in options["production"]["parallel"]["shared_operator"]["transfers"]
        .as_array_mut()
        .unwrap()
    {
        row["milliseconds"] = json!(350);
    }
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let labor = report.shared_operator.as_ref().unwrap();
    // Twelve 5000 ms attended phases alternate across the two cells, with eleven 350 ms
    // approaches. The last 4000 ms feed then completes before its 200 ms final unloading.
    assert_eq!(report.selected.makespan_milliseconds, 68050);
    assert!(labor.search_complete && !labor.budget_exhausted);
    assert!(labor.search_nodes < 40000);
    assert_eq!(
        report
            .selected
            .cells
            .iter()
            .map(|cell| cell.copies.len())
            .collect::<Vec<_>>(),
        [6, 6]
    );
    assert_eq!(program.stitches.len(), 12 * 40);
    let actual: BTreeSet<_> = program
        .stitches
        .iter()
        .map(|step| step.copy.unwrap())
        .collect();
    assert_eq!(actual, (0..12).collect());
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn shared_operator_equivalent_prefixes_preserve_the_labeled_optimum_inside_a_small_cap() {
    let copies = 4;
    let (pattern, mut options) = fixture(copies);
    options["passes"][1]["after"] = json!([]);
    options["production"]["workholding"] = Value::Null;
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["workholding"] = Value::Null;
        for row in cell["handling"]["transitions"].as_array_mut().unwrap() {
            if row["relation"] == "different_copy" {
                row["milliseconds"] = json!(0);
            }
        }
    }
    shared_operator(&mut options, 600);
    let worker_windows = [[0, 1100], [6000, 100000]];
    operator_calendars(
        &mut options,
        json!({"synthetic-person":windows(&worker_windows)}),
    );
    let expected = labeled_operator_oracle(copies, 0, 0, 0, &worker_windows);
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let labor = report.shared_operator.as_ref().unwrap();
    assert_eq!(report.selected.makespan_milliseconds, expected);
    assert!(
        labor.search_complete && !labor.budget_exhausted,
        "{} nodes, selected {} ms, independent bound {} ms",
        labor.search_nodes,
        report.selected.makespan_milliseconds,
        report.lower_bound_makespan_milliseconds
    );
    let actual: BTreeSet<_> = program
        .stitches
        .iter()
        .map(|step| (step.copy.unwrap(), step.operation))
        .collect();
    let expected: BTreeSet<_> = (0..copies)
        .flat_map(|copy| [(copy, 0), (copy, 1)])
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(program.stitches.len(), copies * 80);
}

#[test]
fn shared_operator_calendars_allow_autonomous_feed_during_breaks_and_replay_stitches() {
    for (first_end, finish, delay) in [(1100, 11300, 4900), (1099, 12400, 6000)] {
        let (pattern, mut options) = one_operation(2);
        shared_operator(&mut options, 40000);
        operator_calendars(
            &mut options,
            json!({
                "synthetic-person":windows(&[[0,first_end],[6000,30000]]),
                "cell-a":windows(&[[0,30000]]), "cell-b":windows(&[[0,30000]])
            }),
        );
        let typed: SewOptions = serde_json::from_value(options.clone()).unwrap();
        let program = SewProgram::build(&pattern, &typed).unwrap();
        let report = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .parallel
            .as_ref()
            .unwrap();
        let labor = report.shared_operator.as_ref().unwrap();
        assert_eq!(report.schema, "ftx-sewing-parallel/12");
        assert_eq!(labor.schema, "ftx-sewing-shared-operator/3");
        assert_eq!(report.selected.makespan_milliseconds, finish);
        assert_eq!(labor.selected.calendar_delay_milliseconds, Some(delay));
        assert_eq!(labor.selected.busy_milliseconds, 2600);
        assert_eq!(program.stitches.len(), 80);
        assert!(labor.search_complete && !labor.budget_exhausted);
        for timeline in [&labor.baseline, &labor.selected] {
            let mut previous_release = 0;
            let mut unoccupied = 0;
            for step in &timeline.steps {
                unoccupied += step.departure_milliseconds - previous_release;
                previous_release = step.operator_release_milliseconds;
                for (id, start, end) in [
                    (
                        "synthetic-person",
                        step.departure_milliseconds,
                        step.operator_release_milliseconds,
                    ),
                    (
                        step.cell.as_str(),
                        step.handling_start_milliseconds,
                        step.feed_finish_milliseconds,
                    ),
                ] {
                    let policy = labor.availability_calendars.as_ref().unwrap();
                    assert!(
                        policy.resources[id]
                            .iter()
                            .any(|window| window.start_milliseconds <= start
                                && end <= window.end_milliseconds)
                    );
                }
            }
            assert_eq!(timeline.calendar_delay_milliseconds, Some(unoccupied));
        }
        if first_end == 1100 {
            let first = &labor.selected.steps[0];
            assert_eq!(first.operator_release_milliseconds, 1100);
            assert_eq!(first.feed_finish_milliseconds, 5100);
        }
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
        assert_eq!(
            serde_json::to_value(labor.availability_calendars.as_ref().unwrap()).unwrap(),
            options["production"]["parallel"]["shared_operator"]["availability_calendars"]
        );
    }
}

#[test]
fn shared_operator_calendars_keep_complete_feed_and_travel_inside_qualified_windows() {
    let (pattern, mut options) = one_operation(2);
    shared_operator(&mut options, 40000);
    let machine_windows = windows(&[[0, 5099], [10000, 18000]]);
    operator_calendars(
        &mut options,
        json!({"cell-a":machine_windows,"cell-b":machine_windows}),
    );
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    let labor = report.shared_operator.unwrap();
    assert!(labor.baseline_replaced);
    assert_eq!(report.selected.makespan_milliseconds, 16400);
    assert_eq!(labor.selected.calendar_delay_milliseconds, Some(0));
    assert_eq!(labor.selected.waiting_milliseconds, 13800);
    for step in &labor.selected.steps {
        assert!(step.handling_start_milliseconds >= 10000);
        assert!(step.feed_finish_milliseconds <= 18000);
    }

    let (pattern, mut options) = one_operation(1);
    shared_operator(&mut options, 40000);
    options["production"]["parallel"]["shared_operator"]["initial_arrival_milliseconds"] =
        json!({"cell-a":200,"cell-b":200});
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,1200],[6000,14000]]),
            "cell-a":windows(&[[0,12000]]), "cell-b":windows(&[[0,12000]])
        }),
    );
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    let labor = report.shared_operator.unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 11500);
    let first = &labor.selected.steps[0];
    assert_eq!(first.departure_milliseconds, 6000);
    assert_eq!(first.arrival_milliseconds, 6200);
    assert_eq!(first.operator_release_milliseconds, 7300);
    assert_eq!(labor.selected.transfer_milliseconds, 200);
    assert_eq!(labor.selected.calendar_delay_milliseconds, Some(6000));
}

#[test]
fn shared_operator_late_clock_branches_preserve_a_complete_qualified_alternative() {
    const LAST_MILLISECOND: u64 = 9_007_199_254_740_991;
    // The fast configuration needs two separately ceiled 1334 ms feeds, 500 ms setup,
    // 100 ms loading, 100 ms between passes and 200 ms final unloading: exactly 3568 ms.
    // The slow first-cell seed cannot fit. Both its first-feed overflow and its remaining-work
    // overflow are unavailable branches, not grounds to discard the complete fast-cell job.
    for remaining in [5000, 6000] {
        let (pattern, mut options) = heterogeneous();
        options["production"]["production_copies"] = json!(1);
        shared_operator(&mut options, 40000);
        let opening = LAST_MILLISECOND - remaining;
        operator_calendars(
            &mut options,
            json!({"synthetic-person":windows(&[[opening,LAST_MILLISECOND]])}),
        );
        let typed: SewOptions = serde_json::from_value(options).unwrap();
        let program = SewProgram::build(&pattern, &typed).unwrap();
        let report = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .parallel
            .as_ref()
            .unwrap();
        let labor = report.shared_operator.as_ref().unwrap();
        assert!(labor.baseline_replaced);
        assert!(labor.search_complete && !labor.budget_exhausted);
        assert_eq!(report.selected.makespan_milliseconds, opening + 3568);
        assert!(report.selected.cells[0].copies.is_empty());
        assert_eq!(report.selected.cells[1].copies, vec![0]);
        assert_eq!(labor.selected.busy_milliseconds, 900);
        assert_eq!(program.stitches.len(), 40);
        assert!(labor.selected.steps.iter().all(|step| {
            step.departure_milliseconds >= opening
                && step.feed_finish_milliseconds <= LAST_MILLISECOND
        }));
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &typed).unwrap()).unwrap()
        );
    }
}

#[test]
fn shared_operator_calendars_preserve_shared_fixture_holds_and_bounded_complete_seeds() {
    let (pattern, mut options) = fixture(2);
    shared_fixtures(&mut options, 1);
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,1100],[6000,50000]])
        }),
    );
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let report = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let holds = &report.shared_workholding.as_ref().unwrap().selected.holds;
    assert_eq!(holds.len(), 2);
    let first = holds
        .iter()
        .min_by_key(|hold| hold.acquired_at_milliseconds)
        .unwrap();
    assert_eq!(first.acquired_at_milliseconds, 0);
    assert!(first.released_at_milliseconds >= 10600);
    let mut intervals: Vec<_> = holds
        .iter()
        .map(|hold| (hold.acquired_at_milliseconds, hold.released_at_milliseconds))
        .collect();
    intervals.sort();
    assert!(intervals[0].1 <= intervals[1].0);
    assert_eq!(program.stitches.len(), 160);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );

    let (pattern, mut options) = one_operation(2);
    shared_operator(&mut options, 3);
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,1100],[6000,30000]])
        }),
    );
    let report = build(&pattern, options)
        .unwrap()
        .production
        .unwrap()
        .parallel
        .unwrap();
    let labor = report.shared_operator.unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 15200);
    assert_eq!(labor.search_nodes, 3);
    assert_eq!(labor.selected.steps.len(), 3);
    assert!(report.budget_exhausted && labor.budget_exhausted);
    assert!(!report.optimality_proven && !labor.search_complete);
}

#[test]
fn shared_operator_calendars_refuse_unknown_invalid_or_unqualified_domains() {
    let (pattern, mut original) = one_operation(2);
    shared_operator(&mut original, 40000);
    operator_calendars(
        &mut original,
        json!({"synthetic-person":windows(&[[0,30000]])}),
    );
    for (field, value) in [
        ("model", json!("inferred-shifts")),
        ("allow_estimates", json!(false)),
        ("method", json!("")),
        ("resources", json!({})),
        ("resources", json!({"unknown-person":windows(&[[0,30000]])})),
        (
            "resources",
            json!({"synthetic-person":windows(&[[0,1000],[1000,30000]])}),
        ),
        (
            "resources",
            json!({"synthetic-person":windows(&[[6000,30000],[0,1000]])}),
        ),
        (
            "resources",
            json!({"synthetic-person":windows(&[[30000,0]])}),
        ),
        (
            "resources",
            json!({"synthetic-person":windows(&[[0,9_007_199_254_740_992]])}),
        ),
        (
            "resources",
            json!({"synthetic-person":windows(&[[0,0];17])}),
        ),
    ] {
        let mut wrong = original.clone();
        wrong["production"]["parallel"]["shared_operator"]["availability_calendars"][field] = value;
        assert_eq!(
            build(&pattern, wrong).unwrap_err().code,
            RefusalCode::InvalidDocument,
            "{field}"
        );
    }
    let mut collision = original.clone();
    collision["production"]["parallel"]["shared_operator"]["operator"] = json!("cell-a");
    assert!(
        build(&pattern, collision)
            .unwrap_err()
            .message
            .contains("distinct")
    );
    let mut outside = original.clone();
    outside["production"]["parallel"]["shared_operator"]["available_until_milliseconds"] =
        json!(29999);
    assert!(
        build(&pattern, outside)
            .unwrap_err()
            .message
            .contains("outer availability")
    );
    operator_calendars(
        &mut original,
        json!({"synthetic-person":windows(&[[0,1099]])}),
    );
    let refusal = build(&pattern, original).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NotConverged);
    assert!(
        refusal
            .message
            .contains("joint operation-order and dispatch search")
    );
}

#[test]
fn shared_operator_calendars_qualify_direct_and_selected_feed_and_thread_comparisons() {
    use ftx_export::material_study::Request;

    let (pattern, mut options) = heterogeneous();
    thread_inventory(&mut options);
    shared_operator(&mut options, 40000);
    operator_calendars(
        &mut options,
        json!({
            "synthetic-person":windows(&[[0,50000]]),
            "cell-a":windows(&[[0,0]]), "cell-b":windows(&[[0,50000]])
        }),
    );
    for selected in [false, true] {
        let pass = &options["passes"][0];
        let input = if selected {
            json!({
                "schema":"ftx-sewing-selection/5", "options":options,
                "objective":"minimize_parallel_makespan", "max_plan_evaluations":2,
                "alternatives":[{"operation":"join", "recipes":[{"id":"same-qualified-recipe",
                    "needle":pass["needle"], "thread":pass["thread"],
                    "max_stitch_mm":pass["max_stitch_mm"],
                    "stitches_per_minute":pass["stitches_per_minute"]}]}]
            })
        } else {
            options.clone()
        };
        for metric in ["feed_seconds", "thread_required_length_m"] {
            let study = |input: Value| {
                let mut request = json!({"schema":"ftx-material-study/1",
                    "variants":[{"key":"calendar","changes":{"schema":"ftx-material-bindings/1",
                        "default":pattern.raw()["fabric"]["material"]}}],
                    "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}});
                request[if selected {
                    "sewing_selection"
                } else {
                    "sewing"
                }] = input;
                let request: Request = serde_json::from_value(request).unwrap();
                let result = serde_json::to_value(request.evaluate(&pattern).unwrap()).unwrap();
                assert_eq!(result["comparison"]["frontier"], json!(["calendar"]));
                result
            };
            let original = study(input.clone());
            assert_eq!(
                original["alternatives"][0]["sewing"]["result"]["production"]["parallel"]["selected"]
                    ["cells"][0]["copies"],
                json!([])
            );
            for field in ["method", "end_milliseconds", "unused_end"] {
                let mut changed = input.clone();
                let policy = if selected {
                    &mut changed["options"]
                } else {
                    &mut changed
                };
                let calendar = &mut policy["production"]["parallel"]["shared_operator"]["availability_calendars"];
                if field == "method" {
                    calendar[field] = json!(
                        "Different independently qualified operating and inactive retention protocol"
                    );
                } else if field == "unused_end" {
                    calendar["resources"]["cell-a"][0]["end_milliseconds"] = json!(1);
                } else {
                    calendar["resources"]["cell-b"][0][field] = json!(50001);
                }
                let changed = study(changed);
                assert_eq!(
                    original["comparison"]["alternatives"][0]["readings"],
                    changed["comparison"]["alternatives"][0]["readings"]
                );
                let identity = &original["comparison"]["alternatives"][0]["input_protocol_sha256"];
                assert!(identity.is_string());
                assert_ne!(
                    *identity, changed["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    "selected={selected},metric={metric},field={field}"
                );
            }
            if selected {
                let mut changed = input.clone();
                changed["max_plan_evaluations"] = json!(3);
                let changed = study(changed);
                assert_eq!(
                    original["alternatives"][0]["sewing"]["result"],
                    changed["alternatives"][0]["sewing"]["result"]
                );
                assert_ne!(
                    original["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    changed["comparison"]["alternatives"][0]["input_protocol_sha256"]
                );
            }
        }
    }
}

#[test]
fn shared_fixture_capacity_controls_actual_feed_overlap_and_replays_complete_stitches() {
    for (capacity, finish) in [(1, 10400), (2, 6400)] {
        let (pattern, mut options) = one_operation(2);
        shared_fixtures(&mut options, capacity);
        let typed: SewOptions = serde_json::from_value(options).unwrap();
        let program = SewProgram::build(&pattern, &typed).unwrap();
        let report = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .parallel
            .as_ref()
            .unwrap();
        assert_eq!(report.schema, "ftx-sewing-parallel/12");
        assert_eq!(report.selected.makespan_milliseconds, finish);
        assert!(report.lower_bound_makespan_milliseconds <= finish);
        let resources = report.shared_workholding.as_ref().unwrap();
        assert_eq!(resources.schema, "ftx-sewing-shared-workholding/1");
        assert!(!resources.physical_pool_access_validated);
        assert_eq!(resources.selected.holds.len(), 2);
        assert_eq!(resources.selected.peak_occupancy["common-jigs"], capacity);
        assert_eq!(resources.selected.final_occupancy["common-jigs"], 0);
        assert_eq!(resources.baseline.final_occupancy["common-jigs"], 0);
        let labor = report.shared_operator.as_ref().unwrap();
        let mut holds: Vec<_> = resources.selected.holds.iter().collect();
        holds.sort_by_key(|hold| hold.acquired_at_milliseconds);
        for hold in &holds {
            let step = labor
                .selected
                .steps
                .iter()
                .find(|step| {
                    step.cell == hold.cell && step.operation.as_ref() == Some(&hold.acquire)
                })
                .unwrap();
            assert_eq!(step.copy, Some(hold.copy));
            assert_eq!(
                step.handling_start_milliseconds,
                hold.acquired_at_milliseconds
            );
            assert_eq!(step.feed_finish_milliseconds, hold.released_at_milliseconds);
            assert_eq!(hold.acquire, hold.release);
            assert_eq!(hold.units, 1);
            assert!(hold.released_at_milliseconds > step.operator_release_milliseconds);
        }
        if capacity == 1 {
            // Reuse is legal exactly at feed completion, before the first cell's final unload.
            assert_eq!(holds[0].released_at_milliseconds, 5100);
            assert_eq!(
                holds[1].acquired_at_milliseconds,
                holds[0].released_at_milliseconds
            );
        } else {
            assert!(holds[1].acquired_at_milliseconds < holds[0].released_at_milliseconds);
        }
        assert_eq!(program.stitches.len(), 80);
        assert_eq!(
            program
                .stitches
                .iter()
                .map(|stitch| stitch.copy.unwrap())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([0, 1])
        );
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
    }
}

#[test]
fn shared_fixtures_stay_with_a_garment_until_its_declared_release_operation_finishes() {
    for (capacity, finish) in [(1, 19600), (2, 11000)] {
        let (pattern, mut options) = fixture(2);
        shared_fixtures(&mut options, capacity);
        let plan = build(&pattern, options.clone()).unwrap();
        let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        assert_eq!(report.selected.makespan_milliseconds, finish);
        let resources = report.shared_workholding.as_ref().unwrap();
        let labor = report.shared_operator.as_ref().unwrap();
        for hold in &resources.selected.holds {
            let acquisition = labor
                .selected
                .steps
                .iter()
                .find(|step| {
                    step.cell == hold.cell && step.operation.as_ref() == Some(&hold.acquire)
                })
                .unwrap();
            let release = labor
                .selected
                .steps
                .iter()
                .find(|step| {
                    step.cell == hold.cell && step.operation.as_ref() == Some(&hold.release)
                })
                .unwrap();
            assert!(hold.acquire.ends_with("/join"));
            assert!(hold.release.ends_with("/reinforce"));
            assert_eq!(
                hold.acquired_at_milliseconds,
                acquisition.handling_start_milliseconds
            );
            assert_eq!(
                hold.released_at_milliseconds,
                release.feed_finish_milliseconds
            );
            assert!(hold.released_at_milliseconds > acquisition.feed_finish_milliseconds);
        }
        if capacity == 1 {
            let mut holds: Vec<_> = resources.selected.holds.iter().collect();
            holds.sort_by_key(|hold| hold.acquired_at_milliseconds);
            assert_eq!(holds[0].released_at_milliseconds, 9700);
            assert_eq!(holds[1].acquired_at_milliseconds, 9700);
            // An identical local resource name does not share inventory without an explicit binding.
            options["production"]["parallel"]["shared_workholding"]["bindings"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
            let independent_b = build(&pattern, options).unwrap();
            let report = independent_b.production.unwrap().parallel.unwrap();
            assert_eq!(report.selected.makespan_milliseconds, 11000);
            assert_eq!(report.shared_workholding.unwrap().selected.holds.len(), 1);
        }
    }
}

#[test]
fn shared_pool_counts_units_across_different_local_resource_names() {
    for (capacity, finish) in [(2, 19600), (3, 11000)] {
        let (pattern, mut options) = fixture(2);
        let cells = options["production"]["parallel"]["cells"]
            .as_array_mut()
            .unwrap();
        cells[0]["workholding"]["holds"][0]["units"] = json!(2);
        cells[1]["workholding"]["resources"][0] = json!({"id":"other-local-jig","capacity":1});
        cells[1]["workholding"]["holds"][0]["resource"] = json!("other-local-jig");
        shared_fixtures(&mut options, capacity);
        options["production"]["parallel"]["shared_workholding"]["bindings"][1]["resource"] =
            json!("other-local-jig");
        let plan = build(&pattern, options).unwrap();
        let report = plan.production.unwrap().parallel.unwrap();
        assert_eq!(report.selected.makespan_milliseconds, finish);
        let resources = report.shared_workholding.unwrap();
        assert_eq!(resources.selected.peak_occupancy["common-jigs"], capacity);
        assert_eq!(resources.selected.final_occupancy["common-jigs"], 0);
        assert_eq!(
            resources
                .selected
                .holds
                .iter()
                .map(|hold| (hold.cell.as_str(), hold.units))
                .collect::<BTreeMap<_, _>>(),
            BTreeMap::from([("cell-a", 2), ("cell-b", 1)])
        );
    }
}

#[test]
fn shared_fixture_waiting_obeys_inclusive_cell_windows_and_final_unloading() {
    for (end, accepted) in [(10400, true), (10399, false)] {
        let (pattern, mut options) = one_operation(2);
        for cell in options["production"]["parallel"]["cells"]
            .as_array_mut()
            .unwrap()
        {
            cell["available_until_milliseconds"] = json!(end);
        }
        shared_fixtures(&mut options, 1);
        match build(&pattern, options) {
            Ok(plan) => {
                assert!(accepted);
                let report = plan.production.unwrap().parallel.unwrap();
                assert_eq!(report.selected.makespan_milliseconds, 10400);
                assert!(report.shared_operator.unwrap().baseline_replaced);
                assert!(
                    report
                        .selected
                        .cells
                        .iter()
                        .all(|cell| cell.finish_milliseconds.is_some_and(|finish| finish <= end))
                );
            }
            Err(refusal) => {
                assert!(!accepted);
                assert_eq!(refusal.code, RefusalCode::NotConverged);
                assert!(
                    refusal
                        .message
                        .contains("joint operation-order and dispatch search")
                );
            }
        }
    }
}

#[test]
fn shared_fixture_bounded_search_keeps_a_complete_resource_feasible_seed() {
    let (pattern, mut options) = one_operation(2);
    shared_fixtures(&mut options, 1);
    options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(3);
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 14300);
    assert!(report.budget_exhausted);
    assert!(!report.optimality_proven);
    let labor = report.shared_operator.unwrap();
    assert_eq!(labor.search_nodes, 3);
    assert!(!labor.search_complete);
    let resources = report.shared_workholding.unwrap();
    assert_eq!(resources.selected.holds.len(), 2);
    assert_eq!(resources.selected.peak_occupancy["common-jigs"], 1);
    assert_eq!(resources.selected.final_occupancy["common-jigs"], 0);
    assert!(
        resources
            .selected
            .holds
            .windows(2)
            .all(|holds| holds[0].released_at_milliseconds <= holds[1].acquired_at_milliseconds)
    );
}

#[test]
fn shared_pool_blocked_serial_seed_is_replaced_by_a_complete_feasible_allocation() {
    let (pattern, mut options) = fixture(2);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        for row in cell["handling"]["transitions"].as_array_mut().unwrap() {
            if row["relation"] == "different_copy" {
                row["milliseconds"] = json!(0);
            }
        }
    }
    // Local inventory admits a cheaper grouped-join incumbent. That order needs two pool units
    // simultaneously, so the one-unit pool must find and retain another complete allocation.
    shared_fixtures(&mut options, 1);
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 19600);
    assert!(
        report
            .selected
            .cells
            .iter()
            .all(|cell| cell.copies.len() == 1)
    );
    assert!(report.shared_operator.unwrap().baseline_replaced);
    let resources = report.shared_workholding.unwrap();
    assert_eq!(resources.baseline.holds.len(), 2);
    assert_eq!(resources.baseline.peak_occupancy["common-jigs"], 1);
    assert_eq!(resources.baseline.final_occupancy["common-jigs"], 0);
}

#[test]
fn shared_fixture_source_policy_refuses_unlocked_or_unqualified_inventory() {
    let (pattern, mut original) = one_operation(2);
    shared_fixtures(&mut original, 1);
    for (field, value) in [
        ("allow_estimates", json!(false)),
        ("model", json!("automatic-inventory")),
        ("release_protocol", json!("release-at-operator-departure")),
        ("cells", json!({})),
        ("resources", json!([{ "id":"common-jigs", "capacity":0 }])),
        (
            "resources",
            json!([{ "id":"common-jigs", "capacity":1 }, { "id":"common-jigs", "capacity":1 }]),
        ),
        (
            "bindings",
            json!([{ "cell":"cell-a", "resource":"unknown", "pool":"common-jigs" }]),
        ),
        (
            "bindings",
            json!([{ "cell":"unknown", "resource":"holding-jig", "pool":"common-jigs" }]),
        ),
        (
            "bindings",
            json!([{ "cell":"cell-a", "resource":"holding-jig", "pool":"unknown" }]),
        ),
        (
            "bindings",
            json!([{ "cell":"cell-a", "resource":"holding-jig", "pool":"common-jigs" },
            { "cell":"cell-a", "resource":"holding-jig", "pool":"common-jigs" }]),
        ),
    ] {
        let mut wrong = original.clone();
        wrong["production"]["parallel"]["shared_workholding"][field] = value;
        assert!(build(&pattern, wrong).is_err(), "{field}");
    }
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["shared_operator"] = Value::Null;
    assert!(build(&pattern, wrong).is_err());
    let mut wrong = original.clone();
    wrong["production"]["parallel"]["independence"] =
        json!("independent_machines_and_fixtures_shared_operator/1");
    assert!(build(&pattern, wrong).is_err());
    // Refreshing labor evidence cannot silently refresh independent fixture source qualification.
    let mut wrong = original;
    wrong["production"]["parallel"]["cells"][1]["available_at_milliseconds"] = json!(1);
    refresh_operator_locks(&mut wrong);
    assert!(
        build(&pattern, wrong)
            .unwrap_err()
            .message
            .contains("content lock mismatch")
    );
}

#[derive(Clone, Copy)]
struct OperatorCase {
    starts: [u64; 2],
    ends: [Option<u64>; 2],
    available: u64,
    until: Option<u64>,
    arrivals: [u64; 2],
    transfers: [[u64; 2]; 2],
}

// Exhaust all dispatch words for two fixed one-operation garment chains. This uses only independently
// specified durations, and neither production receipts nor the scheduler's bounds/pruning/heuristics.
fn operator_oracle(copies: usize, case: OperatorCase) -> Option<u64> {
    fn enumerate(
        case: OperatorCase,
        phases: &[Vec<(u64, u64)>; 2],
        positions: [usize; 2],
        ready: [u64; 2],
        previous: Option<usize>,
        free: u64,
    ) -> Option<u64> {
        if (0..2).all(|cell| positions[cell] == phases[cell].len()) {
            return Some(
                (0..2)
                    .filter(|&cell| !phases[cell].is_empty())
                    .map(|cell| ready[cell])
                    .max()
                    .unwrap(),
            );
        }
        (0..2)
            .filter_map(|cell| {
                let &(attended, feed) = phases[cell].get(positions[cell])?;
                let travel =
                    previous.map_or(case.arrivals[cell], |from| case.transfers[from][cell]);
                let release = (free + travel).max(ready[cell]) + attended;
                let finish = release + feed;
                if case.until.is_some_and(|end| release > end)
                    || case.ends[cell].is_some_and(|end| finish > end)
                {
                    return None;
                }
                let mut next = positions;
                next[cell] += 1;
                let mut completion = ready;
                completion[cell] = finish;
                enumerate(case, phases, next, completion, Some(cell), release)
            })
            .min()
    }
    (0..=copies)
        .filter_map(|a| {
            let phases = [a, copies - a].map(|count| {
                if count == 0 {
                    return Vec::new();
                }
                let mut phases: Vec<_> = (0..count)
                    .map(|index| (if index == 0 { 1100 } else { 5000 }, 4000))
                    .collect();
                phases.push((200, 0));
                phases
            });
            enumerate(case, &phases, [0, 0], case.starts, None, case.available)
        })
        .min()
}

#[test]
fn shared_operator_matches_exhaustive_allocations_travel_waits_and_inclusive_windows() {
    let base = OperatorCase {
        starts: [0, 0],
        ends: [None, None],
        available: 0,
        until: None,
        arrivals: [0, 0],
        transfers: [[0, 0], [0, 0]],
    };
    for (copies, case) in [
        (2, base),
        (3, base),
        (
            2,
            OperatorCase {
                arrivals: [700, 100],
                transfers: [[0, 900], [200, 0]],
                ..base
            },
        ),
        (
            3,
            OperatorCase {
                starts: [3000, 0],
                available: 500,
                transfers: [[0, 250], [600, 0]],
                ..base
            },
        ),
        (
            2,
            OperatorCase {
                ends: [Some(6400), Some(6400)],
                until: Some(6400),
                ..base
            },
        ),
        (
            2,
            OperatorCase {
                ends: [Some(6399), Some(6399)],
                ..base
            },
        ),
        (
            1,
            OperatorCase {
                ends: [Some(0), Some(5360)],
                arrivals: [0, 60],
                until: Some(5360),
                ..base
            },
        ),
    ] {
        let (pattern, mut options) = one_operation(copies);
        for cell in 0..2 {
            options["production"]["parallel"]["cells"][cell]["available_at_milliseconds"] =
                json!(case.starts[cell]);
            options["production"]["parallel"]["cells"][cell]["available_until_milliseconds"] =
                json!(case.ends[cell]);
        }
        shared_operator(&mut options, 40000);
        let operator = &mut options["production"]["parallel"]["shared_operator"];
        operator["available_at_milliseconds"] = json!(case.available);
        operator["available_until_milliseconds"] = json!(case.until);
        operator["initial_arrival_milliseconds"] =
            json!({"cell-a":case.arrivals[0],"cell-b":case.arrivals[1]});
        operator["transfers"][0]["milliseconds"] = json!(case.transfers[0][1]);
        operator["transfers"][1]["milliseconds"] = json!(case.transfers[1][0]);
        match (operator_oracle(copies, case), build(&pattern, options)) {
            (Some(exact), Ok(plan)) => {
                let report = plan.production.unwrap().parallel.unwrap();
                assert_eq!(report.selected.makespan_milliseconds, exact);
                assert!(report.lower_bound_makespan_milliseconds <= exact);
                assert_eq!(
                    report.optimality_proven,
                    report.lower_bound_makespan_milliseconds == exact
                );
                let labor = report.shared_operator.unwrap();
                assert!(labor.search_complete);
                if case.ends[0].is_some() {
                    assert!(labor.baseline_replaced);
                }
                for cell in report.selected.cells {
                    if let (Some(finish), Some(end)) =
                        (cell.finish_milliseconds, cell.available_until_milliseconds)
                    {
                        assert!(finish <= end);
                    }
                }
            }
            (None, Err(refusal)) => {
                // A bounded joint search without a complete schedule returns no usable result.
                assert_eq!(refusal.code, RefusalCode::NotConverged);
                assert!(
                    refusal
                        .message
                        .contains("joint operation-order and dispatch search")
                );
            }
            (expected, actual) => panic!("expected {expected:?}, got {actual:?}"),
        }
    }
}

#[test]
fn shared_operator_retains_a_bounded_complete_seed_and_refuses_only_valid_shift_bounds() {
    let (pattern, mut options) = one_operation(2);
    shared_operator(&mut options, 3);
    let plan = build(&pattern, options.clone()).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    assert_eq!(report.selected.makespan_milliseconds, 14300);
    assert!(!report.optimality_proven);
    assert!(report.budget_exhausted);
    let labor = report.shared_operator.unwrap();
    assert_eq!(labor.search_nodes, 3);
    assert_eq!(labor.selected.steps.len(), 3);
    assert!(!labor.search_complete);
    options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(2);
    let refused = build(&pattern, options.clone()).unwrap_err();
    assert_eq!(refused.code, RefusalCode::BudgetExceeded);
    assert!(refused.message.contains("complete first-cell seed"));
    options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(40000);
    options["production"]["parallel"]["shared_operator"]["available_until_milliseconds"] =
        json!(2599);
    let refused = build(&pattern, options.clone()).unwrap_err();
    assert_eq!(refused.code, RefusalCode::InvalidDocument);
    assert!(refused.message.contains("attended-work lower bounds"));
    options["production"]["parallel"]["shared_operator"]["available_until_milliseconds"] =
        json!(6399);
    assert_eq!(
        build(&pattern, options).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn shared_operator_source_domain_and_independent_consent_cannot_survive_changed_inputs() {
    let (pattern, mut original) = one_operation(2);
    shared_operator(&mut original, 40000);
    for field in [
        "allow_estimates",
        "model",
        "cells",
        "initial_arrival_milliseconds",
        "transfers",
    ] {
        let mut wrong = original.clone();
        wrong["production"]["parallel"]["shared_operator"][field] = match field {
            "allow_estimates" => json!(false),
            "model" => json!("fully-autonomous-with-no-source"),
            "transfers" => json!([]),
            _ => json!({}),
        };
        assert!(build(&pattern, wrong).is_err(), "{field}");
    }
    for (field, value) in [
        ("available_at_milliseconds", json!(1)),
        ("available_until_milliseconds", json!(50000)),
    ] {
        let mut wrong = original.clone();
        wrong["production"]["parallel"]["cells"][1][field] = value;
        let refused = build(&pattern, wrong).unwrap_err();
        assert!(refused.message.contains("content lock mismatch"));
    }
    let mut wrong = original.clone();
    wrong["passes"][0]["stitches_per_minute"] = json!(599.0);
    assert!(
        build(&pattern, wrong)
            .unwrap_err()
            .message
            .contains("content lock mismatch")
    );
    let mut wrong = original;
    wrong["production"]["parallel"]["time_basis"] = json!("ceil_cell_feed_milliseconds/1");
    assert!(build(&pattern, wrong).is_err());
}

#[test]
fn every_positive_autonomous_feed_keeps_its_own_ceiling_after_intervening_attended_work() {
    let (pattern, mut options) = heterogeneous();
    options["production"]["production_copies"] = json!(1);
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(0);
    let fast = &mut options["production"]["parallel"]["cells"][1];
    fast["configuration"]["machine"]["max_stitches_per_minute"] = json!(6_000_000.0);
    fast["configuration"]["qualifications"][0]["stitches_per_minute"] = json!([1.0, 6_000_000.0]);
    for operation in ["join", "reinforce"] {
        fast["configuration"]["recipes"][operation]["stitches_per_minute"] = json!(6_000_000.0);
    }
    refresh_cell_locks(fast);
    shared_operator(&mut options, 40000);
    let plan = build(&pattern, options).unwrap();
    let report = plan.production.unwrap().parallel.unwrap();
    let fast = &report.selected.cells[1];
    assert_eq!(fast.scheduled_feed_milliseconds, 2);
    assert!((fast.feed_padding_seconds - 0.0016).abs() < 1e-12);
    assert_eq!(fast.finish_milliseconds, Some(902));
    assert_eq!(report.lower_bound_makespan_milliseconds, 902);
    assert!(report.optimality_proven);
    let steps = &report.shared_operator.unwrap().selected.steps;
    assert_eq!(steps.len(), 3);
    for step in &steps[..2] {
        assert_eq!(
            step.feed_finish_milliseconds - step.operator_release_milliseconds,
            1
        );
    }
    assert_eq!(steps[1].handling_start_milliseconds, 601);
    assert_eq!(steps[2].handling_start_milliseconds, 702);
}

fn parallel_feed_fixture() -> (Pattern, Value) {
    let (pattern, mut options) = heterogeneous();
    let parallel = &mut options["production"]["parallel"];
    parallel["objective"] = json!("minimize_feed_milliseconds");
    parallel["feed_time_search"] = json!({});
    parallel["cells"][1]["available_at_milliseconds"] = json!(20000);
    (pattern, options)
}

fn parallel_feed_selection(options: Value) -> Value {
    let mut request = thread_cost_selection(options);
    request["schema"] = json!("ftx-sewing-selection/9");
    request["objective"] = json!("minimize_parallel_feed_milliseconds");
    request
}

#[test]
fn parallel_feed_preserves_the_fastest_complete_allocation_when_feed_is_tied() {
    let (pattern, mut options) = heterogeneous();
    let mut second = options["production"]["parallel"]["cells"][0].clone();
    second["id"] = json!("cell-b");
    options["production"]["parallel"]["cells"][1] = second;
    let fastest = build(&pattern, options.clone()).unwrap();
    let fastest = fastest
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert!(fastest.optimality_proven);
    assert!(
        fastest
            .selected
            .cells
            .iter()
            .all(|cell| !cell.copies.is_empty())
    );
    assert!(fastest.selected.makespan_milliseconds < fastest.baseline.makespan_milliseconds);
    for deadline in [None, Some(fastest.selected.makespan_milliseconds)] {
        let mut request = options.clone();
        request["production"]["parallel"]["objective"] = json!("minimize_feed_milliseconds");
        request["production"]["parallel"]["feed_time_search"] = json!({
            "completion_deadline_milliseconds":deadline
        });
        let plan = build(&pattern, request.clone()).unwrap();
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        assert_eq!(parallel.selected.scheduled_feed_milliseconds, 24000);
        // Feed search reserves two additional complete-allocation DPs (40 work units here),
        // reducing each cell trial cap from (10000 - 40) / 9 = 1106 to (10000 - 80) / 9 = 1102.
        assert!(
            fastest
                .selected
                .cells
                .iter()
                .all(|cell| cell.schedule_node_limit == 1106)
        );
        assert!(
            parallel
                .selected
                .cells
                .iter()
                .all(|cell| cell.schedule_node_limit == 1102)
        );
        let mut expected = fastest.selected.clone();
        for cell in &mut expected.cells {
            cell.schedule_node_limit = 1102;
        }
        assert_eq!(
            serde_json::to_value(&parallel.selected).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        assert!(parallel.optimality_proven);
        assert!(
            parallel
                .feed_time_search
                .as_ref()
                .unwrap()
                .optimality_proven
        );
        let replay = build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(plan).unwrap(),
            serde_json::to_value(replay).unwrap()
        );
    }
}

#[test]
fn parallel_feed_minimizes_exact_work_under_independently_enumerated_deadlines() {
    // A needs 8000 feed ms per garment and the independently enumerated serial setup/handling.
    // B needs 8000/3 feed ms per garment, starts at 20000, and adds 1100*n - 200 ms.
    // A faster finish can therefore consume more feed work than a later complete allocation.
    for deadline in [
        None,
        Some(31100),
        Some(31099),
        Some(27334),
        Some(27333),
        Some(25500),
        Some(25499),
        Some(500),
    ] {
        let (pattern, mut options) = parallel_feed_fixture();
        options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
            json!(deadline);
        let expected: Vec<_> = (0..=3usize)
            .filter_map(|a| {
                let b = 3 - a;
                let b_feed = (8000 * b as u64).div_ceil(3);
                let b_finish = if b == 0 {
                    0
                } else {
                    20000 + b_feed + 1100 * b as u64 - 200
                };
                let finish = serial_cost(a, 2, 5000).max(b_finish);
                deadline.is_none_or(|end| finish <= end).then_some((
                    a,
                    finish,
                    8000 * a as u64 + b_feed,
                ))
            })
            .collect();
        let actual = SewProgram::build(&pattern, &serde_json::from_value(options.clone()).unwrap());
        let Some(&(a, finish, feed)) = expected.iter().min_by_key(|row| row.2) else {
            let refusal = actual.unwrap_err();
            assert!(matches!(
                refusal.code,
                RefusalCode::InvalidDocument | RefusalCode::NotConverged
            ));
            if deadline == Some(500) {
                assert_eq!(refusal.code, RefusalCode::InvalidDocument);
            }
            continue;
        };
        let program = actual.unwrap();
        let plan = &program.plan;
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        let search = parallel.feed_time_search.as_ref().unwrap();
        assert_eq!(parallel.selected.cells[0].copies.len(), a);
        assert_eq!(parallel.selected.makespan_milliseconds, finish);
        assert_eq!(parallel.selected.scheduled_feed_milliseconds, feed);
        assert_eq!(search.selected_feed_milliseconds, feed);
        assert_eq!(search.lower_bound_feed_milliseconds, feed);
        assert!(search.lower_bound_attained && search.optimality_proven);
        assert_eq!(search.completion_deadline_milliseconds, deadline);
        assert_eq!(
            search.baseline_replaced,
            deadline.is_some_and(|end| end < 41100)
        );
        assert!(deadline.is_none_or(|end| parallel.baseline.makespan_milliseconds <= end));
        assert_eq!(program.stitches.len(), 80 * a + 40 * (3 - a));
        let copies: BTreeSet<_> = program
            .stitches
            .iter()
            .map(|step| step.copy.unwrap())
            .collect();
        assert_eq!(copies, BTreeSet::from([0, 1, 2]));
        for step in &program.stitches {
            let assigned = parallel
                .selected
                .cells
                .iter()
                .find(|cell| cell.cell == *step.cell.as_ref().unwrap())
                .unwrap();
            assert!(assigned.copies.contains(&step.copy.unwrap()));
            let source = plan.parallel_cell_plan(&assigned.cell).unwrap();
            assert_eq!(
                step.a_mm,
                source.seams[step.operation].stations.a[step.to_station]
            );
        }
        assert_eq!(parallel.schema, "ftx-sewing-parallel/8");
        assert_eq!(plan.schema, "ftx-sewing-plan/35");
        assert_eq!(
            plan.production.as_ref().unwrap().schema,
            "ftx-sewing-production/23"
        );
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &plan.options).unwrap()).unwrap()
        );
        if deadline.is_none() {
            let mut ordinary = options;
            ordinary["production"]["parallel"]["objective"] = json!("minimize_makespan");
            ordinary["production"]["parallel"]["feed_time_search"] = Value::Null;
            let faster = build(&pattern, ordinary).unwrap();
            let faster = &faster
                .production
                .as_ref()
                .unwrap()
                .parallel
                .as_ref()
                .unwrap()
                .selected;
            assert_eq!(faster.makespan_milliseconds, 25500);
            assert!(faster.makespan_milliseconds < finish);
            assert!(faster.scheduled_feed_milliseconds > feed);
            assert!(!parallel.optimality_proven);
        }
    }
}

#[test]
fn parallel_feed_preserves_each_cell_ceiling_and_unused_cell_zero_work() {
    let (pattern, mut options) = heterogeneous();
    options["production"]["production_copies"] = json!(2);
    for pass in options["passes"].as_array_mut().unwrap() {
        pass["stitches_per_minute"] = json!(613.0);
    }
    let mut second = options["production"]["parallel"]["cells"][0].clone();
    second["id"] = json!("cell-b");
    options["production"]["parallel"]["cells"][1] = second;
    options["production"]["parallel"]["objective"] = json!("minimize_feed_milliseconds");
    options["production"]["parallel"]["feed_time_search"] = json!({});
    let consolidated = build(&pattern, options.clone()).unwrap();
    let parallel = consolidated
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    // 80 stitches per garment: ceil(2 * 4800000 / 613) = 15661 ms.
    // Splitting the same raw work requires 2 * ceil(4800000 / 613) = 15662 ms.
    assert_eq!(parallel.selected.scheduled_feed_milliseconds, 15661);
    assert_eq!(
        parallel
            .selected
            .cells
            .iter()
            .filter(|cell| !cell.copies.is_empty())
            .count(),
        1
    );
    for cell in &parallel.selected.cells {
        if cell.copies.is_empty() {
            assert_eq!(cell.scheduled_feed_milliseconds, 0);
            assert!(cell.finish_milliseconds.is_none());
        }
    }
    // Both consolidated jobs consume 15661 ms of feed. The fastest overall job splits the
    // copies, but uses 15662 ms. Among the two feed minima, use the cell that opens first.
    for late in [0, 1] {
        let mut staggered = options.clone();
        staggered["production"]["parallel"]["cells"][late]["available_at_milliseconds"] =
            json!(1000);
        let program =
            SewProgram::build(&pattern, &serde_json::from_value(staggered).unwrap()).unwrap();
        let chosen = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .parallel
            .as_ref()
            .unwrap();
        assert_eq!(chosen.selected.scheduled_feed_milliseconds, 15661);
        assert_eq!(
            chosen.selected.makespan_milliseconds,
            parallel.selected.makespan_milliseconds
        );
        assert!(chosen.selected.cells[late].copies.is_empty());
        assert_eq!(chosen.selected.cells[1 - late].copies, [0, 1]);
        assert!(program.stitches.iter().all(
            |step| step.cell.as_deref() == Some(chosen.selected.cells[1 - late].cell.as_str())
        ));
    }
    options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(12000);
    let split = build(&pattern, options).unwrap();
    let parallel = split
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert!(
        parallel
            .selected
            .cells
            .iter()
            .all(|cell| cell.copies.len() == 1)
    );
    assert_eq!(parallel.selected.scheduled_feed_milliseconds, 15662);
    assert_eq!(
        (parallel.selected.feed_seconds * 1000.0).ceil() as u64,
        15661
    );
    assert_eq!(
        parallel
            .feed_time_search
            .as_ref()
            .unwrap()
            .selected_feed_milliseconds,
        15662
    );
    assert!(
        parallel
            .feed_time_search
            .as_ref()
            .unwrap()
            .optimality_proven
    );
}

#[test]
fn parallel_feed_retains_bounded_incumbents_without_proving_unresolved_cheaper_counts() {
    let (pattern, mut options) = parallel_feed_fixture();
    let parallel = &mut options["production"]["parallel"];
    parallel["cells"][1]["available_at_milliseconds"] = json!(0);
    parallel["feed_time_search"]["completion_deadline_milliseconds"] = json!(18500);
    // Four count DPs consume 80 nodes; six one-node trials and at most three replays use nine.
    parallel["max_search_nodes"] = json!(89);
    for cell in parallel["cells"].as_array_mut().unwrap() {
        for row in cell["handling"]["transitions"].as_array_mut().unwrap() {
            if row["relation"] == "different_copy" {
                row["milliseconds"] = json!(0);
            }
        }
    }
    for recipe in parallel["cells"][1]["configuration"]["recipes"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        recipe["stitches_per_minute"] = json!(275.0);
    }
    let limited = build(&pattern, options.clone()).unwrap();
    let parallel = limited
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let search = parallel.feed_time_search.as_ref().unwrap();
    assert_eq!(parallel.selected.cells[0].copies.len(), 1);
    assert!(parallel.selected.makespan_milliseconds <= 18500);
    assert!(parallel.budget_exhausted && !parallel.search_complete);
    assert!(parallel.search_nodes <= 89);
    assert!(search.unresolved_cell_counts > 0);
    assert!(search.lower_bound_feed_milliseconds < search.selected_feed_milliseconds);
    assert!(!search.lower_bound_attained && !search.optimality_proven);
    let old_feed = search.selected_feed_milliseconds;
    let mut request = parallel_feed_selection(options.clone());
    let selection =
        serde_json::from_value::<ftx_export::sewing_selection::Request>(request.clone())
            .unwrap()
            .select(&pattern)
            .unwrap();
    assert!(selection.selected_plan.is_some() && !selection.optimality_proven);
    assert!(
        selection
            .trials
            .iter()
            .all(|trial| trial.feed_optimality_proven == Some(false))
    );

    options["production"]["parallel"]["max_search_nodes"] = json!(10000);
    let complete = build(&pattern, options.clone()).unwrap();
    let parallel = complete
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let search = parallel.feed_time_search.as_ref().unwrap();
    assert_eq!(parallel.selected.cells[0].copies.len(), 2);
    assert_eq!(parallel.selected.makespan_milliseconds, 17800);
    assert!(search.selected_feed_milliseconds < old_feed);
    assert!(search.lower_bound_attained && search.optimality_proven);
    request["options"] = options;
    let selection = serde_json::from_value::<ftx_export::sewing_selection::Request>(request)
        .unwrap()
        .select(&pattern)
        .unwrap();
    assert!(selection.optimality_proven);
}

#[test]
fn parallel_feed_refuses_mismatched_sources_models_and_insufficient_work() {
    let (pattern, options) = parallel_feed_fixture();
    for case in [
        "missing_search",
        "wrong_objective",
        "cost_search",
        "shared_operator_wrong_rounding",
        "shared_operator_consent",
        "shared_operator_stale_source",
        "unconfigured",
        "stale_source",
        "wrong_rounding",
        "estimate_consent",
        "deadline_overflow",
        "allocation_budget",
    ] {
        let mut invalid = options.clone();
        match case {
            "missing_search" => invalid["production"]["parallel"]["feed_time_search"] = Value::Null,
            "wrong_objective" => {
                invalid["production"]["parallel"]["objective"] = json!("minimize_makespan")
            }
            "cost_search" => {
                invalid["production"]["parallel"]["thread_order_search"] =
                    json!({"max_search_nodes":100,"max_order_evaluations":1})
            }
            "shared_operator_wrong_rounding" => {
                shared_operator(&mut invalid, 40000);
                invalid["production"]["parallel"]["time_basis"] =
                    json!("ceil_cell_feed_milliseconds/1");
            }
            "shared_operator_consent" => {
                shared_operator(&mut invalid, 40000);
                invalid["production"]["parallel"]["shared_operator"]["allow_estimates"] =
                    json!(false);
            }
            "shared_operator_stale_source" => {
                shared_operator(&mut invalid, 40000);
                invalid["production"]["parallel"]["shared_operator"]["cells"]["cell-b"] =
                    json!("00".repeat(32));
            }
            "unconfigured" => {
                invalid["production"]["parallel"]["model"] =
                    json!("independent_whole_garment_cells/1")
            }
            "stale_source" => {
                invalid["production"]["parallel"]["cells"][0]["configuration"]["qualifications"]
                    [0]["source"]["note"] = json!("Changed unqualified source")
            }
            "wrong_rounding" => {
                invalid["production"]["parallel"]["time_basis"] =
                    json!("ceil_operation_feed_milliseconds/1")
            }
            "estimate_consent" => {
                invalid["production"]["parallel"]["allow_estimates"] = json!(false)
            }
            "deadline_overflow" => {
                invalid["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
                    json!(9007199254740992u64)
            }
            "allocation_budget" => {
                invalid["production"]["parallel"]["max_search_nodes"] = json!(80)
            }
            _ => unreachable!(),
        }
        assert!(build(&pattern, invalid).is_err(), "{case}");
    }
    let mut request = parallel_feed_selection(options);
    request["schema"] = json!("ftx-sewing-selection/5");
    request["objective"] = json!("minimize_parallel_makespan");
    assert!(
        serde_json::from_value::<ftx_export::sewing_selection::Request>(request)
            .unwrap()
            .select(&pattern)
            .is_err()
    );
}

#[test]
fn parallel_feed_recipe_selection_tightens_deadlines_and_replays_the_exact_winner() {
    use ftx_export::sewing_selection::{Request, deadline::Status};
    let (pattern, mut options) = parallel_feed_fixture();
    options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(41100);
    let mut request = parallel_feed_selection(options);
    request["completion_deadline_milliseconds"] = json!(27334);
    let typed: Request = serde_json::from_value(request).unwrap();
    let report = typed.select(&pattern).unwrap();
    assert_eq!(report.schema, "ftx-sewing-selection-report/9");
    assert_eq!(report.selected_scheduled_feed_milliseconds, Some(13334));
    assert!(report.selected_objective_seconds.is_none());
    assert!(report.search_complete && report.optimality_proven);
    assert!(report.trials.iter().all(|trial| {
        trial.scheduled_feed_milliseconds == Some(13334)
            && trial.feed_optimality_proven == Some(true)
            && trial.completion_deadline.as_ref().unwrap().status == Status::Feasible
    }));
    let plan = report.selected_plan.unwrap();
    let retained = plan
        .options
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(
        retained
            .feed_time_search
            .as_ref()
            .unwrap()
            .completion_deadline_milliseconds,
        Some(27334)
    );
    let original = typed
        .options
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(
        original
            .feed_time_search
            .as_ref()
            .unwrap()
            .completion_deadline_milliseconds,
        Some(41100)
    );
    assert_eq!(
        serde_json::to_value(&plan).unwrap(),
        serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap()
    );
}

#[test]
fn parallel_feed_studies_bind_deadlines_unused_sources_and_the_complete_recipe_domain() {
    use ftx_export::material_study::Request;
    let (pattern, mut options) = parallel_feed_fixture();
    thread_inventory(&mut options);
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(0);
    options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
        json!(50000);
    for selected in [false, true] {
        let input = if selected {
            parallel_feed_selection(options.clone())
        } else {
            options.clone()
        };
        for metric in [
            "feed_seconds",
            "thread_required_length_m",
            "sewing_scheduled_feed_milliseconds",
        ] {
            let study = |input: Value| {
                let mut request = json!({"schema":"ftx-material-study/1",
                    "variants":[{"key":"feed","changes":{"schema":"ftx-material-bindings/1",
                        "default":pattern.raw()["fabric"]["material"]}}],
                    "comparison":{"basis":"nominal","objectives":[{"metric":metric,"direction":"minimize"}]}});
                request[if selected {
                    "sewing_selection"
                } else {
                    "sewing"
                }] = input;
                let result = serde_json::to_value(
                    serde_json::from_value::<Request>(request)
                        .unwrap()
                        .evaluate(&pattern)
                        .unwrap(),
                )
                .unwrap();
                assert_eq!(result["comparison"]["frontier"], json!(["feed"]));
                let parallel =
                    &result["alternatives"][0]["sewing"]["result"]["production"]["parallel"];
                assert_eq!(parallel["selected"]["cells"][0]["copies"], json!([]));
                assert_eq!(
                    parallel["feed_time_search"]["selected_feed_milliseconds"],
                    8000
                );
                if metric == "sewing_scheduled_feed_milliseconds" {
                    assert_eq!(
                        result["comparison"]["alternatives"][0]["readings"][metric]["value"],
                        8000.0
                    );
                }
                result
            };
            let original = study(input.clone());
            for field in ["unused_cell", "deadline"] {
                let mut changed = input.clone();
                let options = if selected {
                    &mut changed["options"]
                } else {
                    &mut changed
                };
                match field {
                    "unused_cell" => {
                        options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] =
                            json!(1)
                    }
                    "deadline" => {
                        options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
                            json!(50001)
                    }
                    _ => unreachable!(),
                }
                let changed = study(changed);
                assert_eq!(
                    original["comparison"]["alternatives"][0]["readings"],
                    changed["comparison"]["alternatives"][0]["readings"]
                );
                assert_ne!(
                    original["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    changed["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    "selected={selected}, metric={metric}, field={field}"
                );
            }
            if selected {
                let mut changed = input.clone();
                changed["max_plan_evaluations"] = json!(3);
                let changed = study(changed);
                assert_eq!(
                    original["alternatives"][0]["sewing"]["result"],
                    changed["alternatives"][0]["sewing"]["result"]
                );
                assert_ne!(
                    original["comparison"]["alternatives"][0]["input_protocol_sha256"],
                    changed["comparison"]["alternatives"][0]["input_protocol_sha256"]
                );
            }
        }
    }
}

fn parallel_shared_feed_fixture(copies: usize) -> (Pattern, Value) {
    let (pattern, mut options) = one_operation(copies);
    let machine = options["machine"].clone();
    let qualifications = options["qualifications"].clone();
    let parallel = &mut options["production"]["parallel"];
    parallel["model"] = json!("independent_whole_garment_cells/2");
    parallel["objective"] = json!("minimize_feed_milliseconds");
    parallel["feed_time_search"] = json!({});
    let cells = parallel["cells"].as_array_mut().unwrap();
    for cell in cells.iter_mut() {
        cell["configuration"] =
            json!({"machine":machine,"qualifications":qualifications,"recipes":{}});
    }
    let fast = &mut cells[1];
    fast["configuration"]["machine"]["id"] = json!("synthetic-single-operation-fast-cell");
    let mut qualification = qualifications[0].clone();
    qualification["id"] = json!("synthetic-single-operation-fast-qualification");
    qualification["machine"] = fast["configuration"]["machine"]["id"].clone();
    qualification["needle"] = json!("fast-needle");
    qualification["thread"] = json!("fast-thread");
    fast["configuration"]["qualifications"] = json!([qualification]);
    fast["configuration"]["recipes"]["join"] = json!({
        "id":"fast-join","needle":"fast-needle","thread":"fast-thread",
        "max_stitch_mm":5.0,"stitches_per_minute":900.0
    });
    fast["ordering"]["initial_setup"] = json!({"needle":"fast-needle","thread":"idle"});
    fast["ordering"]["setup_times"]["machine"] = fast["configuration"]["machine"]["id"].clone();
    fast["ordering"]["setup_times"]["transitions"] = json!([{
        "from":{"needle":"fast-needle","thread":"idle"},
        "to":{"needle":"fast-needle","thread":"fast-thread"},"milliseconds":500
    }]);
    fast["handling"]["transitions"][0]["milliseconds"] = json!(1000);
    for cell in cells {
        refresh_cell_locks(cell);
        for path in [
            ["configuration", "qualification_refs"],
            ["handling", "qualifications"],
        ] {
            cell[path[0]][path[1]]
                .as_object_mut()
                .unwrap()
                .remove("reinforce");
        }
    }
    shared_operator(&mut options, 40000);
    (pattern, options)
}

// Independent exhaustive words over exact one-operation chains. Rows are authored first handling
// plus setup, repeated handling, per-operation feed ceiling, and final unloading milliseconds.
// No production receipts, search bounds, phases, pruning or source admission are reused here.
fn operator_count_oracle(
    copies: usize,
    case: OperatorCase,
    durations: [[u64; 4]; 2],
    deadline: Option<u64>,
) -> Vec<(usize, u64, u64)> {
    fn enumerate(
        case: OperatorCase,
        phases: &[Vec<(u64, u64)>; 2],
        positions: [usize; 2],
        ready: [u64; 2],
        previous: Option<usize>,
        free: u64,
        deadline: Option<u64>,
    ) -> Option<u64> {
        if (0..2).all(|cell| positions[cell] == phases[cell].len()) {
            return Some(
                (0..2)
                    .filter(|&cell| !phases[cell].is_empty())
                    .map(|cell| ready[cell])
                    .max()
                    .unwrap(),
            );
        }
        (0..2)
            .filter_map(|cell| {
                let &(attended, feed) = phases[cell].get(positions[cell])?;
                let travel =
                    previous.map_or(case.arrivals[cell], |from| case.transfers[from][cell]);
                let release = (free + travel).max(ready[cell]) + attended;
                let finish = release + feed;
                if case.until.is_some_and(|end| release > end)
                    || case.ends[cell].is_some_and(|end| finish > end)
                    || deadline.is_some_and(|end| finish > end)
                {
                    return None;
                }
                let mut next = positions;
                next[cell] += 1;
                let mut completion = ready;
                completion[cell] = finish;
                enumerate(
                    case,
                    phases,
                    next,
                    completion,
                    Some(cell),
                    release,
                    deadline,
                )
            })
            .min()
    }
    (0..=copies)
        .filter_map(|a| {
            let counts = [a, copies - a];
            let phases = std::array::from_fn(|cell| {
                let count = counts[cell];
                if count == 0 {
                    return Vec::new();
                }
                let [first, repeated, feed, unload] = durations[cell];
                let mut phases: Vec<_> = (0..count)
                    .map(|index| (if index == 0 { first } else { repeated }, feed))
                    .collect();
                phases.push((unload, 0));
                phases
            });
            let finish = enumerate(
                case,
                &phases,
                [0, 0],
                case.starts,
                None,
                case.available,
                deadline,
            )?;
            let feed = (0..2)
                .map(|cell| counts[cell] as u64 * durations[cell][2])
                .sum();
            Some((a, feed, finish))
        })
        .collect()
}

fn shared_thread_cost_fixture(copies: usize) -> (Pattern, Value) {
    let (pattern, mut options) = parallel_shared_feed_fixture(copies);
    thread_inventory(&mut options);
    let parallel = &mut options["production"]["parallel"];
    parallel["objective"] = json!("minimize_thread_observed_order_cost");
    parallel["feed_time_search"] = Value::Null;
    parallel["thread_order_search"] = json!({"max_search_nodes":1000,"max_order_evaluations":16});
    for (index, cell) in parallel["cells"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        for qualification in cell["configuration"]["qualifications"]
            .as_array_mut()
            .unwrap()
        {
            let channel = &mut qualification["thread_consumption"]["channels"][0];
            channel["metres_per_traversal"] = json!(if index == 0 { 0.0125 } else { 0.04 });
            channel["start_allowance_m"] = json!(0.0);
            channel["end_allowance_m"] = json!(0.0);
        }
        refresh_cell_locks(cell);
        for path in [
            ["configuration", "qualification_refs"],
            ["handling", "qualifications"],
        ] {
            cell[path[0]][path[1]]
                .as_object_mut()
                .unwrap()
                .remove("reinforce");
        }
    }
    refresh_operator_locks(&mut options);
    (pattern, options)
}

#[test]
fn parallel_thread_cost_shared_operator_matches_independent_complete_order_enumeration() {
    let base = OperatorCase {
        starts: [0, 0],
        ends: [None, None],
        available: 0,
        until: None,
        arrivals: [0, 0],
        transfers: [[0, 0], [0, 0]],
    };
    let durations = [[1100, 5000, 4000, 200], [600, 1000, 1334, 200]];
    for case in [
        base,
        OperatorCase {
            arrivals: [700, 100],
            transfers: [[0, 900], [200, 0]],
            ..base
        },
        OperatorCase {
            starts: [3000, 0],
            available: 500,
            ends: [Some(17000), Some(30000)],
            until: Some(29000),
            transfers: [[0, 250], [600, 0]],
            ..base
        },
    ] {
        for deadline in [
            None,
            Some(23300),
            Some(14300),
            Some(14299),
            Some(6802),
            Some(5900),
            Some(500),
        ] {
            let (pattern, mut options) = shared_thread_cost_fixture(3);
            for cell in 0..2 {
                options["production"]["parallel"]["cells"][cell]["available_at_milliseconds"] =
                    json!(case.starts[cell]);
                options["production"]["parallel"]["cells"][cell]["available_until_milliseconds"] =
                    json!(case.ends[cell]);
            }
            refresh_operator_locks(&mut options);
            let parallel = &mut options["production"]["parallel"];
            parallel["thread_order_search"]["completion_deadline_milliseconds"] = json!(deadline);
            let operator = &mut parallel["shared_operator"];
            operator["available_at_milliseconds"] = json!(case.available);
            operator["available_until_milliseconds"] = json!(case.until);
            operator["initial_arrival_milliseconds"] =
                json!({"cell-a":case.arrivals[0],"cell-b":case.arrivals[1]});
            operator["transfers"][0]["milliseconds"] = json!(case.transfers[0][1]);
            operator["transfers"][1]["milliseconds"] = json!(case.transfers[1][0]);
            // Complete demand is 0.5 m per slow-cell garment and 0.8 m per fast-cell garment.
            // One common order rounds to 2 m at USD10, or 4 m at the USD7-per-2m tier.
            let expected: Vec<_> = operator_count_oracle(3, case, durations, deadline)
                .into_iter()
                .map(|(a, _, finish)| {
                    let quantity = ((0.5 * a as f64 + 0.8 * (3 - a) as f64) / 2.0).ceil() as u64;
                    let cost = quantity * if quantity >= 2 { 7 } else { 10 };
                    (cost, finish, a)
                })
                .collect();
            let actual = SewProgram::build(&pattern, &serde_json::from_value(options).unwrap());
            let Some(&(price, finish, _)) = expected.iter().min() else {
                assert!(actual.is_err());
                continue;
            };
            let program = actual.unwrap();
            let plan = &program.plan;
            let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
            let search = parallel.thread_order_search.as_ref().unwrap();
            assert_eq!(search.selected_order_cost, Some(price as f64));
            assert_eq!(parallel.selected.makespan_milliseconds, finish);
            assert_eq!(
                search.search_scope,
                "shared_operator_bounded_joint_operation_order_search/1"
            );
            assert!(search.search_complete);
            assert_eq!(search.retained_order_optimality_proven, None);
            assert!(search.optimality_proven);
            assert_eq!(search.order_evaluations, expected.len());
            assert_eq!(search.unresolved_assignments, 0);
            assert_eq!(parallel.schema, "ftx-sewing-parallel/12");
            assert_eq!(plan.schema, "ftx-sewing-plan/39");
            assert_eq!(
                plan.production.as_ref().unwrap().schema,
                "ftx-sewing-production/27"
            );
            let a = parallel.selected.cells[0].copies.len();
            assert!(expected.contains(&(price, finish, a)));
            assert_eq!(program.stitches.len(), 40 * a + 20 * (3 - a));
            assert_eq!(
                program
                    .stitches
                    .iter()
                    .map(|step| step.copy.unwrap())
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([0, 1, 2])
            );
            assert!(
                parallel.search_nodes
                    <= plan
                        .options
                        .production
                        .as_ref()
                        .unwrap()
                        .parallel
                        .as_ref()
                        .unwrap()
                        .max_search_nodes
            );
            assert_eq!(
                serde_json::to_value(&program).unwrap(),
                serde_json::to_value(SewProgram::build(&pattern, &plan.options).unwrap()).unwrap()
            );
        }
    }
}

#[test]
fn parallel_thread_cost_shared_operator_retains_complete_incumbents_at_each_cap() {
    let (pattern, options) = shared_thread_cost_fixture(3);
    for cap in ["operator", "count", "prices"] {
        let mut limited = options.clone();
        let parallel = &mut limited["production"]["parallel"];
        match cap {
            "operator" => parallel["shared_operator"]["max_search_nodes"] = json!(4),
            "count" => parallel["thread_order_search"]["max_search_nodes"] = json!(1),
            "prices" => parallel["thread_order_search"]["max_order_evaluations"] = json!(1),
            _ => unreachable!(),
        }
        let plan = build(&pattern, limited).unwrap();
        let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        let search = report.thread_order_search.as_ref().unwrap();
        assert_eq!(search.selected_order_cost, Some(10.0));
        assert_eq!(report.selected.makespan_milliseconds, 23300);
        assert!(!search.search_complete && !search.optimality_proven);
        assert_eq!(search.retained_order_optimality_proven, None);
        assert_eq!(search.assignment_budget_exhausted, cap == "count");
        assert_eq!(search.order_budget_exhausted, cap == "prices");
        assert_eq!(
            report.shared_operator.as_ref().unwrap().budget_exhausted,
            cap == "operator"
        );
        assert!(report.budget_exhausted);
        assert_eq!(search.order_evaluations, 1);
        assert!(
            report.search_nodes
                <= plan
                    .options
                    .production
                    .as_ref()
                    .unwrap()
                    .parallel
                    .as_ref()
                    .unwrap()
                    .max_search_nodes
        );
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            serde_json::to_value(
                build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap()
            )
            .unwrap()
        );
    }
    let mut missing = options;
    missing["consumables"]["purchasing"]["quote_book"]["quotes"][0]["available"] = json!(false);
    let plan = build(&pattern, missing).unwrap();
    let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    let search = report.thread_order_search.as_ref().unwrap();
    assert_eq!(search.selected_order_cost, None);
    assert!(search.search_complete && report.shared_operator.as_ref().unwrap().search_complete);
    assert_eq!(search.retained_order_optimality_proven, None);
    assert_eq!(search.unresolved_assignments, 4);
    assert_eq!(search.order_evaluations, 4);
    // A loads first; B's two feeds finish at 3034/5368 ms. A unloads at 5100..5300,
    // followed by B's 5368..5568 unloading. Missing prices preserve this fastest complete job.
    assert_eq!(report.selected.makespan_milliseconds, 5568);
}

#[test]
fn parallel_thread_cost_shared_operator_deadlines_include_pools_calendars_and_final_unload() {
    for (calendar, finish) in [(false, 10400), (true, 11300)] {
        for deadline in [finish, finish - 1] {
            let (pattern, mut options) = shared_thread_cost_fixture(2);
            let mut second = options["production"]["parallel"]["cells"][0].clone();
            second["id"] = json!("cell-b");
            options["production"]["parallel"]["cells"][1] = second;
            shared_fixtures(&mut options, 1);
            if calendar {
                operator_calendars(
                    &mut options,
                    json!({"synthetic-person":windows(&[[0,1100],[6000,30000]])}),
                );
            }
            options["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"] =
                json!(deadline);
            let actual = build(&pattern, options);
            if deadline < finish {
                let refusal = actual.unwrap_err();
                assert_eq!(refusal.code, RefusalCode::NotConverged);
                assert!(
                    refusal
                        .message
                        .contains("joint operation-order and dispatch search")
                );
                continue;
            }
            let plan = actual.unwrap();
            let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
            let search = report.thread_order_search.as_ref().unwrap();
            assert_eq!(search.selected_order_cost, Some(10.0));
            assert_eq!(search.retained_order_optimality_proven, None);
            assert!(search.optimality_proven);
            assert_eq!(report.selected.makespan_milliseconds, finish);
            let pools = report.shared_workholding.as_ref().unwrap();
            assert_eq!(pools.selected.peak_occupancy["common-jigs"], 1);
            assert_eq!(pools.selected.final_occupancy["common-jigs"], 0);
            let labor = report.shared_operator.as_ref().unwrap();
            assert!(labor.selected.steps.last().unwrap().operation.is_none());
            assert_eq!(
                labor
                    .selected
                    .steps
                    .iter()
                    .map(|step| step.feed_finish_milliseconds)
                    .max(),
                Some(finish)
            );
            assert!(
                labor
                    .selected
                    .steps
                    .iter()
                    .all(|step| step.feed_finish_milliseconds <= deadline)
            );
            assert_eq!(
                serde_json::to_value(&plan).unwrap(),
                serde_json::to_value(
                    build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap()
                )
                .unwrap()
            );
        }
    }
}

#[test]
fn parallel_feed_shared_operator_matches_independent_allocation_and_dispatch_enumeration() {
    let base = OperatorCase {
        starts: [0, 20000],
        ends: [None, None],
        available: 0,
        until: None,
        arrivals: [0, 0],
        transfers: [[0, 0], [0, 0]],
    };
    // A's exact feed is 4000 ms; B's 20 stitches at 900/min require their own 1334 ms ceiling.
    // The less-feed winner finishes later than the minimum-makespan winner.
    let durations = [[1100, 5000, 4000, 200], [600, 1000, 1334, 200]];
    for case in [
        base,
        OperatorCase {
            arrivals: [700, 100],
            transfers: [[0, 900], [200, 0]],
            ..base
        },
        OperatorCase {
            starts: [3000, 0],
            available: 500,
            ends: [Some(15000), Some(30000)],
            until: Some(29000),
            transfers: [[0, 250], [600, 0]],
            ..base
        },
    ] {
        for deadline in [
            None,
            Some(26802),
            Some(26801),
            Some(24468),
            Some(24467),
            Some(22134),
            Some(22133),
            Some(500),
        ] {
            let (pattern, mut options) = parallel_shared_feed_fixture(3);
            for cell in 0..2 {
                options["production"]["parallel"]["cells"][cell]["available_at_milliseconds"] =
                    json!(case.starts[cell]);
                options["production"]["parallel"]["cells"][cell]["available_until_milliseconds"] =
                    json!(case.ends[cell]);
            }
            refresh_operator_locks(&mut options);
            let parallel = &mut options["production"]["parallel"];
            parallel["feed_time_search"]["completion_deadline_milliseconds"] = json!(deadline);
            let operator = &mut parallel["shared_operator"];
            operator["available_at_milliseconds"] = json!(case.available);
            operator["available_until_milliseconds"] = json!(case.until);
            operator["initial_arrival_milliseconds"] =
                json!({"cell-a":case.arrivals[0],"cell-b":case.arrivals[1]});
            operator["transfers"][0]["milliseconds"] = json!(case.transfers[0][1]);
            operator["transfers"][1]["milliseconds"] = json!(case.transfers[1][0]);
            let expected = operator_count_oracle(3, case, durations, deadline)
                .into_iter()
                .map(|(_, feed, finish)| (feed, finish))
                .min();
            let actual = SewProgram::build(&pattern, &serde_json::from_value(options).unwrap());
            let Some(expected) = expected else {
                let refusal = actual.unwrap_err();
                assert!(matches!(
                    refusal.code,
                    RefusalCode::InvalidDocument | RefusalCode::NotConverged
                ));
                continue;
            };
            let program = actual.unwrap();
            let parallel = program
                .plan
                .production
                .as_ref()
                .unwrap()
                .parallel
                .as_ref()
                .unwrap();
            let feed = parallel.feed_time_search.as_ref().unwrap();
            assert_eq!(parallel.schema, "ftx-sewing-parallel/12");
            assert_eq!(parallel.time_basis, "ceil_operation_feed_milliseconds/1");
            assert_eq!(
                feed.search_scope,
                "shared_operator_bounded_joint_operation_order_search/1"
            );
            assert_eq!(
                (
                    parallel.selected.scheduled_feed_milliseconds,
                    parallel.selected.makespan_milliseconds,
                ),
                expected
            );
            assert_eq!(feed.selected_feed_milliseconds, expected.0);
            assert!(feed.lower_bound_feed_milliseconds <= expected.0);
            assert_eq!(
                feed.optimality_proven,
                feed.lower_bound_feed_milliseconds == expected.0
            );
            assert_eq!(feed.lower_bound_attained, feed.optimality_proven);
            assert_eq!(
                parallel.optimality_proven,
                parallel.lower_bound_makespan_milliseconds == expected.1
            );
            assert!(parallel.shared_operator.as_ref().unwrap().search_complete);
            assert!(deadline.is_none_or(|end| {
                parallel.baseline.makespan_milliseconds <= end
                    && parallel.selected.makespan_milliseconds <= end
            }));
            let copies: BTreeSet<_> = program
                .stitches
                .iter()
                .map(|step| step.copy.unwrap())
                .collect();
            assert_eq!(copies, BTreeSet::from([0, 1, 2]));
            assert_eq!(
                program.stitches.len(),
                40 * parallel.selected.cells[0].copies.len()
                    + 20 * parallel.selected.cells[1].copies.len()
            );
            let mut last_release = 0;
            for step in &parallel.shared_operator.as_ref().unwrap().selected.steps {
                assert!(step.departure_milliseconds >= last_release);
                last_release = step.operator_release_milliseconds;
            }
            assert_eq!(
                serde_json::to_value(&program).unwrap(),
                serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                    .unwrap()
            );
        }
    }
}

#[test]
fn parallel_feed_shared_operator_keeps_faster_equal_feed_allocations_and_separate_proofs() {
    let (pattern, mut options) = parallel_shared_feed_fixture(2);
    let mut second = options["production"]["parallel"]["cells"][0].clone();
    second["id"] = json!("cell-b");
    options["production"]["parallel"]["cells"][1] = second;
    refresh_operator_locks(&mut options);
    let mut makespan_options = options.clone();
    makespan_options["production"]["parallel"]["objective"] = json!("minimize_makespan");
    makespan_options["production"]["parallel"]["feed_time_search"] = Value::Null;
    let fastest = build(&pattern, makespan_options).unwrap();
    let fastest = fastest
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    for deadline in [None, Some(6400)] {
        options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
            json!(deadline);
        let plan = build(&pattern, options.clone()).unwrap();
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        assert_eq!(parallel.selected.scheduled_feed_milliseconds, 8000);
        assert_eq!(parallel.selected.makespan_milliseconds, 6400);
        assert_eq!(
            serde_json::to_value(&parallel.selected).unwrap(),
            serde_json::to_value(&fastest.selected).unwrap()
        );
        assert!(
            parallel
                .feed_time_search
                .as_ref()
                .unwrap()
                .optimality_proven
        );
        assert!(!parallel.optimality_proven);
        assert!(parallel.shared_operator.as_ref().unwrap().search_complete);
    }
    options["production"]["parallel"]["feed_time_search"] = json!({});
    options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(3);
    let plan = build(&pattern, options).unwrap();
    let parallel = plan.production.unwrap().parallel.unwrap();
    assert_eq!(parallel.selected.makespan_milliseconds, 14300);
    assert_eq!(parallel.selected.scheduled_feed_milliseconds, 8000);
    assert!(parallel.budget_exhausted);
    assert!(!parallel.shared_operator.unwrap().search_complete);
    assert!(parallel.feed_time_search.unwrap().optimality_proven);
    assert!(!parallel.optimality_proven);
}

#[test]
fn parallel_feed_shared_operator_preserves_a_complete_unproved_low_budget_incumbent() {
    let (pattern, mut options) = parallel_shared_feed_fixture(3);
    options["production"]["parallel"]["cells"][1]["available_at_milliseconds"] = json!(20000);
    refresh_operator_locks(&mut options);
    options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(4);
    let program = SewProgram::build(&pattern, &serde_json::from_value(options).unwrap()).unwrap();
    let parallel = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    let feed = parallel.feed_time_search.as_ref().unwrap();
    assert_eq!(parallel.selected.cells[0].copies, vec![0, 1, 2]);
    assert_eq!(parallel.selected.makespan_milliseconds, 23300);
    assert_eq!(feed.selected_feed_milliseconds, 12000);
    assert_eq!(feed.lower_bound_feed_milliseconds, 4002);
    assert!(!feed.optimality_proven && !feed.lower_bound_attained);
    assert!(parallel.budget_exhausted);
    assert!(!parallel.shared_operator.as_ref().unwrap().search_complete);
    assert_eq!(program.stitches.len(), 120);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn parallel_feed_shared_operator_deadlines_include_calendar_delays_pools_and_final_unloading() {
    for (calendar, finish) in [(false, 10400), (true, 11300)] {
        for deadline in [finish, finish - 1] {
            let (pattern, mut options) = parallel_shared_feed_fixture(2);
            let mut second = options["production"]["parallel"]["cells"][0].clone();
            second["id"] = json!("cell-b");
            options["production"]["parallel"]["cells"][1] = second;
            shared_fixtures(&mut options, 1);
            if calendar {
                operator_calendars(
                    &mut options,
                    json!({"synthetic-person":windows(&[[0,1100],[6000,30000]])}),
                );
            }
            options["production"]["parallel"]["feed_time_search"]["completion_deadline_milliseconds"] =
                json!(deadline);
            let actual = build(&pattern, options);
            if deadline < finish {
                let refusal = actual.unwrap_err();
                assert_eq!(refusal.code, RefusalCode::NotConverged);
                assert!(
                    refusal
                        .message
                        .contains("joint operation-order and dispatch search")
                );
                continue;
            }
            let plan = actual.unwrap();
            let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
            assert_eq!(parallel.selected.makespan_milliseconds, finish);
            assert_eq!(parallel.selected.scheduled_feed_milliseconds, 8000);
            assert!(
                parallel
                    .feed_time_search
                    .as_ref()
                    .unwrap()
                    .optimality_proven
            );
            assert!(
                parallel
                    .feed_time_search
                    .as_ref()
                    .unwrap()
                    .baseline_replaced
            );
            let pools = parallel.shared_workholding.as_ref().unwrap();
            assert_eq!(pools.selected.peak_occupancy["common-jigs"], 1);
            assert_eq!(pools.selected.final_occupancy["common-jigs"], 0);
            assert_eq!(pools.selected.holds.len(), 2);
            let labor = parallel.shared_operator.as_ref().unwrap();
            assert!(
                labor
                    .selected
                    .steps
                    .iter()
                    .all(|step| step.feed_finish_milliseconds <= deadline)
            );
            assert_eq!(
                labor
                    .selected
                    .steps
                    .iter()
                    .map(|step| step.feed_finish_milliseconds)
                    .max(),
                Some(finish)
            );
            assert!(labor.selected.steps.last().unwrap().operation.is_none());
            let replay = build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap();
            assert_eq!(
                serde_json::to_value(&plan).unwrap(),
                serde_json::to_value(replay).unwrap()
            );
        }
    }
}

#[test]
fn independent_cell_calendars_prune_interchangeable_copy_starts_for_multi_copy_proof() {
    let (pattern, mut options) = calendar_order_fixture(12400);
    // 4 identical copies of join (2400 ms) -> reinforce (4000 ms), zero setup/handling.
    // Each 6000 ms opening fits either two joins (4800 ms) or one reinforce (4000 ms), never one
    // of each (6400 ms). The copy-ordered baseline needs 8 openings; interleaving fits in 6.
    options["production"]["production_copies"] = json!(4);
    options["passes"][1]["after"] = json!(["join"]);
    options["production"]["parallel"]["max_search_nodes"] = json!(20000);
    for cell in options["production"]["parallel"]["cells"]
        .as_array_mut()
        .unwrap()
    {
        cell["ordering"]["max_search_nodes"] = json!(2000);
    }

    // 5 openings (30000 ms >= 25600 ms total feed): relaxed capacity admits 4 copies, so proving
    // infeasibility requires exhaustive calendar search over all dependency-feasible orders.
    let mut five_openings = options.clone();
    independent_calendars(
        &mut five_openings,
        json!({
            "cell-a": windows(&[[0, 6000], [10000, 16000], [20000, 26000], [30000, 36000], [40000, 46000]]),
            "cell-b": windows(&[[0, 0]])
        }),
    );
    let refusal = build(&pattern, five_openings).unwrap_err();
    assert_eq!(
        refusal.code,
        RefusalCode::InvalidDocument,
        "expected exhaustive calendar infeasibility proof within 2000 nodes, got {refusal:?}"
    );

    // 6 openings: serial baseline fails, while symmetry-pruned calendar search finds and proves
    // the exact 54000 ms interleaved optimum inside the tight node budget and replays cleanly.
    independent_calendars(
        &mut options,
        json!({
            "cell-a": windows(&[[0, 6000], [10000, 16000], [20000, 26000], [30000, 36000], [40000, 46000], [50000, 56000]]),
            "cell-b": windows(&[[0, 0]])
        }),
    );
    let typed: SewOptions = serde_json::from_value(options).unwrap();
    let program = SewProgram::build(&pattern, &typed).unwrap();
    let parallel = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap();
    assert_eq!(parallel.selected.makespan_milliseconds, 54_000);
    assert_eq!(parallel.lower_bound_makespan_milliseconds, 54_000);
    assert!(parallel.optimality_proven);
    let schedule = parallel
        .selected
        .cells
        .iter()
        .find(|cell| cell.cell == "cell-a")
        .unwrap()
        .schedule
        .as_ref()
        .unwrap();
    let calendar = schedule.ordering.calendar_timing.as_ref().unwrap();
    assert_eq!(calendar.serial_incumbent_finish_milliseconds, None);
    assert_eq!(calendar.selected_finish_milliseconds, Some(54_000));
    assert!(calendar.optimality_proven && calendar.search_complete && !calendar.budget_exhausted);
    assert!(calendar.search_nodes < 2000);
    let replayed: Vec<_> = program
        .stitches
        .iter()
        .filter(|step| step.begins_run)
        .map(|step| {
            format!(
                "{}/{}",
                step.copy.unwrap(),
                program.plan.seams[step.operation].pass.operation_id()
            )
        })
        .collect();
    assert_eq!(replayed, schedule.ordering.selected_order);
}

#[derive(Clone, Copy)]
struct PoolWorkerCase {
    available: u64,
    until: Option<u64>,
    eligible: [bool; 2],
    arrivals: [u64; 2],
    transfers: [[u64; 2]; 2],
}

#[derive(Clone, Copy)]
struct PoolCase {
    starts: [u64; 2],
    ends: [Option<u64>; 2],
    workers: [PoolWorkerCase; 2],
}

// Exhaust all count assignments and labeled person/cell dispatch words, using only the known
// one-operation fixture durations. No scheduler phases, bounds, cache, start floor or reports enter.
fn operator_pool_oracle(copies: usize, case: PoolCase) -> Option<u64> {
    fn enumerate(
        case: PoolCase,
        phases: &[Vec<(u64, u64)>; 2],
        positions: [usize; 2],
        ready: [u64; 2],
        locations: [Option<usize>; 2],
        free: [u64; 2],
    ) -> Option<u64> {
        if (0..2).all(|cell| positions[cell] == phases[cell].len()) {
            return (0..2)
                .filter(|&cell| !phases[cell].is_empty())
                .map(|cell| ready[cell])
                .max();
        }
        let mut best = None;
        for cell in 0..2 {
            let Some(&(attended, feed)) = phases[cell].get(positions[cell]) else {
                continue;
            };
            for person in 0..2 {
                let worker = case.workers[person];
                if !worker.eligible[cell] {
                    continue;
                }
                let travel = locations[person]
                    .map_or(worker.arrivals[cell], |from| worker.transfers[from][cell]);
                let release = (free[person] + travel).max(ready[cell]) + attended;
                let finish = release + feed;
                if worker.until.is_some_and(|end| release > end)
                    || case.ends[cell].is_some_and(|end| finish > end)
                {
                    continue;
                }
                let mut next = positions;
                next[cell] += 1;
                let mut completion = ready;
                completion[cell] = finish;
                let mut released = free;
                released[person] = release;
                let mut arrived = locations;
                arrived[person] = Some(cell);
                if let Some(value) = enumerate(case, phases, next, completion, arrived, released) {
                    best = Some(best.map_or(value, |old: u64| old.min(value)));
                }
            }
        }
        best
    }
    (0..=copies)
        .filter_map(|a| {
            let phases = [a, copies - a].map(|count| {
                if count == 0 {
                    return Vec::new();
                }
                let mut phases: Vec<_> = (0..count)
                    .map(|index| (if index == 0 { 1100 } else { 5000 }, 4000))
                    .collect();
                phases.push((200, 0));
                phases
            });
            enumerate(
                case,
                &phases,
                [0, 0],
                case.starts,
                [None, None],
                case.workers.map(|worker| worker.available),
            )
        })
        .min()
}

#[test]
fn operator_pool_matches_independent_labeled_allocations_travel_eligibility_and_shifts() {
    let worker = PoolWorkerCase {
        available: 0,
        until: None,
        eligible: [true, true],
        arrivals: [0, 0],
        transfers: [[0, 0], [0, 0]],
    };
    let base = PoolCase {
        starts: [0, 0],
        ends: [None, None],
        workers: [worker; 2],
    };
    for (copies, case) in [
        (2, base),
        (3, base),
        (
            3,
            PoolCase {
                starts: [200, 400],
                workers: [
                    PoolWorkerCase {
                        arrivals: [700, 100],
                        transfers: [[0, 900], [200, 0]],
                        ..worker
                    },
                    PoolWorkerCase {
                        available: 500,
                        arrivals: [100, 800],
                        transfers: [[0, 200], [700, 0]],
                        ..worker
                    },
                ],
                ..base
            },
        ),
        (
            2,
            PoolCase {
                workers: [
                    PoolWorkerCase {
                        eligible: [true, false],
                        ..worker
                    },
                    PoolWorkerCase {
                        eligible: [false, true],
                        available: 300,
                        ..worker
                    },
                ],
                ends: [Some(5300), Some(5600)],
                ..base
            },
        ),
        (
            1,
            PoolCase {
                workers: [
                    PoolWorkerCase {
                        until: Some(0),
                        ..worker
                    },
                    worker,
                ],
                ..base
            },
        ),
        (
            1,
            PoolCase {
                workers: [
                    worker,
                    PoolWorkerCase {
                        available: 50_000,
                        ..worker
                    },
                ],
                ..base
            },
        ),
        (
            2,
            PoolCase {
                ends: [Some(5299), Some(5299)],
                ..base
            },
        ),
    ] {
        let (pattern, mut options) = one_operation(copies);
        for cell in 0..2 {
            options["production"]["parallel"]["cells"][cell]["available_at_milliseconds"] =
                json!(case.starts[cell]);
            options["production"]["parallel"]["cells"][cell]["available_until_milliseconds"] =
                json!(case.ends[cell]);
        }
        shared_operator(&mut options, 40000);
        operator_pool(&mut options);
        for (index, worker) in case.workers.iter().enumerate() {
            let policy = &mut options["production"]["parallel"]["shared_operator"];
            let declaration = if index == 0 {
                policy
            } else {
                &mut policy["additional_operators"][0]
            };
            declaration["available_at_milliseconds"] = json!(worker.available);
            declaration["available_until_milliseconds"] = json!(worker.until);
            declaration["eligible_cells"] = json!(
                (0..2)
                    .filter(|&cell| worker.eligible[cell])
                    .map(|cell| ["cell-a", "cell-b"][cell])
                    .collect::<Vec<_>>()
            );
            declaration["initial_arrival_milliseconds"] = json!(
                (0..2)
                    .filter(|&cell| worker.eligible[cell])
                    .map(|cell| (["cell-a", "cell-b"][cell], worker.arrivals[cell]))
                    .collect::<BTreeMap<_, _>>()
            );
            declaration["transfers"] = if worker.eligible == [true, true] {
                json!([{"from":"cell-a","to":"cell-b","milliseconds":worker.transfers[0][1]},
                    {"from":"cell-b","to":"cell-a","milliseconds":worker.transfers[1][0]}])
            } else {
                json!([])
            };
        }
        match (operator_pool_oracle(copies, case), build(&pattern, options)) {
            (Some(exact), Ok(plan)) => {
                assert_eq!(plan.schema, "ftx-sewing-plan/40");
                let production = plan.production.as_ref().unwrap();
                assert_eq!(production.schema, "ftx-sewing-production/28");
                let parallel = production.parallel.as_ref().unwrap();
                assert_eq!(parallel.schema, "ftx-sewing-parallel/13");
                assert_eq!(parallel.selected.makespan_milliseconds, exact);
                assert!(parallel.lower_bound_makespan_milliseconds <= exact);
                let labor = parallel.shared_operator.as_ref().unwrap();
                assert_eq!(labor.schema, "ftx-sewing-shared-operator/4");
                assert!(labor.search_complete && !labor.budget_exhausted);
                assert_eq!(labor.selected.operator_usage.len(), 2);
                assert_eq!(
                    labor.selected.busy_milliseconds,
                    labor
                        .selected
                        .operator_usage
                        .iter()
                        .map(|usage| usage.busy_milliseconds)
                        .sum::<u64>()
                );
                for (index, usage) in labor.selected.operator_usage.iter().enumerate() {
                    let mut free = case.workers[index].available;
                    let mut final_release = None;
                    for step in labor
                        .selected
                        .steps
                        .iter()
                        .filter(|step| step.operator.as_ref() == Some(&usage.operator))
                    {
                        assert!(step.departure_milliseconds >= free);
                        assert!(case.workers[index].eligible[usize::from(step.cell == "cell-b")]);
                        free = step.operator_release_milliseconds;
                        final_release = Some(free);
                    }
                    assert_eq!(usage.finish_milliseconds, final_release);
                    if final_release.is_none() {
                        assert_eq!(usage.busy_milliseconds + usage.waiting_milliseconds, 0);
                    }
                }
                let replay = build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap();
                assert_eq!(
                    serde_json::to_value(&plan).unwrap(),
                    serde_json::to_value(replay).unwrap()
                );
            }
            (None, Err(_)) => {}
            (expected, actual) => panic!("expected {expected:?}, got {actual:?}"),
        }
    }
}

#[test]
fn operator_pool_preserves_shared_fixture_chronology_and_final_unloads() {
    for (capacity, exact) in [(1, 10400), (2, 5300)] {
        let (pattern, mut options) = one_operation(2);
        shared_fixtures(&mut options, capacity);
        operator_pool(&mut options);
        let plan = build(&pattern, options).unwrap();
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        assert_eq!(parallel.selected.makespan_milliseconds, exact);
        let labor = parallel.shared_operator.as_ref().unwrap();
        assert!(labor.search_complete);
        assert!(
            labor
                .selected
                .steps
                .windows(2)
                .all(|steps| steps[0].handling_start_milliseconds
                    <= steps[1].handling_start_milliseconds)
        );
        let pools = parallel.shared_workholding.as_ref().unwrap();
        assert_eq!(pools.selected.peak_occupancy["common-jigs"], capacity);
        assert_eq!(pools.selected.final_occupancy["common-jigs"], 0);
        let mut holds: Vec<_> = pools.selected.holds.iter().collect();
        holds.sort_by_key(|hold| hold.acquired_at_milliseconds);
        if capacity == 1 {
            assert!(holds[1].acquired_at_milliseconds >= holds[0].released_at_milliseconds);
        } else {
            assert!(holds[1].acquired_at_milliseconds < holds[0].released_at_milliseconds);
        }
        assert_eq!(
            labor
                .selected
                .steps
                .iter()
                .filter(|step| step.operation.is_none())
                .count(),
            2
        );
        let replay = build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            serde_json::to_value(replay).unwrap()
        );
    }
}

#[test]
fn operator_pool_retains_a_complete_bounded_seed_and_legacy_shapes() {
    let (pattern, mut options) = one_operation(2);
    shared_operator(&mut options, 3);
    let legacy = build(&pattern, options.clone()).unwrap();
    let legacy_json = serde_json::to_value(&legacy).unwrap();
    let old = &legacy_json["production"]["parallel"]["shared_operator"];
    assert!(old.get("operators").is_none());
    assert!(old["selected"].get("operator_usage").is_none());
    assert!(old["selected"]["steps"][0].get("operator").is_none());
    operator_pool(&mut options);
    let plan = build(&pattern, options).unwrap();
    let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
    assert_eq!(parallel.selected.makespan_milliseconds, 14300);
    assert!(!parallel.optimality_proven);
    let labor = parallel.shared_operator.as_ref().unwrap();
    assert!(labor.budget_exhausted && !labor.search_complete);
    assert_eq!(labor.search_nodes, 3);
    assert_eq!(labor.selected.steps.len(), 3);
    assert!(labor.selected.steps.last().unwrap().operation.is_none());
    assert_eq!(labor.selected.operator_usage[1].finish_milliseconds, None);
}

#[test]
fn operator_pool_seed_keeps_its_reserved_nodes_when_the_first_worker_is_unavailable() {
    for calendar in [false, true] {
        let (pattern, mut options) = one_operation(2);
        shared_operator(&mut options, 3);
        operator_pool(&mut options);
        if calendar {
            operator_calendars(
                &mut options,
                json!({"synthetic-person": windows(&[[0, 0]])}),
            );
        } else {
            options["production"]["parallel"]["shared_operator"]["available_until_milliseconds"] =
                json!(0);
        }
        // Two operations and final unloading fit the reserved three dispatches on the second
        // worker. Testing the unavailable primary person's shift/calendar is not another branch.
        let typed: SewOptions = serde_json::from_value(options).unwrap();
        let program = SewProgram::build(&pattern, &typed).unwrap();
        let parallel = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .parallel
            .as_ref()
            .unwrap();
        assert_eq!(parallel.selected.cells[0].copies, vec![0, 1]);
        assert_eq!(parallel.selected.makespan_milliseconds, 14300);
        assert!(!parallel.optimality_proven);
        let labor = parallel.shared_operator.as_ref().unwrap();
        assert!(labor.budget_exhausted && !labor.search_complete);
        assert_eq!(labor.search_nodes, 3);
        assert_eq!(labor.selected.steps.len(), 3);
        assert!(labor.selected.steps.last().unwrap().operation.is_none());
        assert!(
            labor
                .selected
                .steps
                .iter()
                .all(|step| step.operator.as_deref() == Some("synthetic-second"))
        );
        assert_eq!(labor.selected.operator_usage[0].finish_milliseconds, None);
        assert_eq!(
            labor.selected.operator_usage[1].finish_milliseconds,
            Some(14300)
        );
        assert_eq!(program.stitches.len(), 80);
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &typed).unwrap()).unwrap()
        );
    }
}

#[test]
fn operator_pool_refuses_unknown_eligibility_travel_identity_calendars_and_stale_sources() {
    let (pattern, mut original) = one_operation(2);
    shared_operator(&mut original, 40000);
    operator_pool(&mut original);
    for mutation in [
        "legacy",
        "empty",
        "duplicate",
        "cell_identity",
        "unknown_cell",
        "duplicate_cell",
        "unknown_arrival",
        "missing_arrival",
        "missing_transfer",
        "unknown_transfer",
        "shift",
        "consent",
        "stale",
        "uncovered",
        "calendar",
    ] {
        let mut wrong = original.clone();
        let policy = &mut wrong["production"]["parallel"]["shared_operator"];
        match mutation {
            "legacy" => policy["model"] = json!("exclusive_setup_handling_autonomous_feed/1"),
            "empty" => policy["additional_operators"] = json!([]),
            "duplicate" => {
                policy["additional_operators"][0]["operator"] = policy["operator"].clone()
            }
            "cell_identity" => policy["additional_operators"][0]["operator"] = json!("cell-a"),
            "unknown_cell" => {
                policy["additional_operators"][0]["eligible_cells"] = json!(["unknown"])
            }
            "duplicate_cell" => {
                policy["additional_operators"][0]["eligible_cells"] = json!(["cell-a", "cell-a"])
            }
            "unknown_arrival" => {
                policy["additional_operators"][0]["initial_arrival_milliseconds"]["unknown"] =
                    json!(0)
            }
            "missing_arrival" => {
                policy["additional_operators"][0]["initial_arrival_milliseconds"]
                    .as_object_mut()
                    .unwrap()
                    .remove("cell-b");
            }
            "missing_transfer" => policy["additional_operators"][0]["transfers"] = json!([]),
            "unknown_transfer" => {
                policy["additional_operators"][0]["transfers"][0]["to"] = json!("unknown")
            }
            "shift" => {
                policy["additional_operators"][0]["available_at_milliseconds"] = json!(200);
                policy["additional_operators"][0]["available_until_milliseconds"] = json!(199);
            }
            "consent" => policy["allow_estimates"] = json!(false),
            "stale" => policy["cells"]["cell-b"] = json!("0".repeat(64)),
            "uncovered" => {
                policy["eligible_cells"] = json!(["cell-a"]);
                policy["initial_arrival_milliseconds"] = json!({"cell-a":0});
                policy["transfers"] = json!([]);
                policy["additional_operators"][0]["eligible_cells"] = json!(["cell-a"]);
                policy["additional_operators"][0]["initial_arrival_milliseconds"] =
                    json!({"cell-a":0});
                policy["additional_operators"][0]["transfers"] = json!([]);
            }
            "calendar" => {
                operator_calendars(&mut wrong, json!({"unknown-worker":windows(&[[0,10000]])}))
            }
            _ => unreachable!(),
        }
        assert!(build(&pattern, wrong).is_err(), "admitted {mutation}");
    }
}

fn assign_skills(policy: &mut Value) {
    for cell in ["cell-a", "cell-b"] {
        policy["attendance_by_cell"][cell] = json!({"operations":["join"],"final_unload":false});
        policy["additional_operators"][0]["attendance_by_cell"][cell] =
            json!({"operations":["reinforce"],"final_unload":true});
    }
}

#[test]
fn operator_pool_hands_off_each_qualified_pass_and_final_unload_for_every_copy() {
    let (pattern, mut options) = fixture(2);
    // Reserve exactly the complete first-cell seed. Ineligible people must consume no search nodes.
    shared_operator(&mut options, 5);
    operator_pool(&mut options);
    assign_skills(&mut options["production"]["parallel"]["shared_operator"]);
    for cap in [5, 40000] {
        options["production"]["parallel"]["shared_operator"]["max_search_nodes"] = json!(cap);
        let plan = build(&pattern, options.clone()).unwrap();
        let parallel = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
        let report = parallel.shared_operator.as_ref().unwrap();
        for timeline in [&report.baseline, &report.selected] {
            let mut seen = BTreeSet::new();
            let mut unloads = 0;
            for step in &timeline.steps {
                let person = step.operator.as_deref().unwrap();
                if let Some(scoped) = &step.operation {
                    let (_, pass) = scoped.split_once('/').unwrap();
                    assert!(seen.insert((step.copy.unwrap(), pass)));
                    assert_eq!(
                        person,
                        if pass == "join" {
                            "synthetic-person"
                        } else {
                            "synthetic-second"
                        }
                    );
                } else {
                    assert_eq!(person, "synthetic-second");
                    unloads += 1;
                }
            }
            assert_eq!(
                seen,
                BTreeSet::from([(0, "join"), (0, "reinforce"), (1, "join"), (1, "reinforce")])
            );
            assert!(unloads > 0);
        }
        let replay = build(&pattern, serde_json::to_value(&plan.options).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(plan).unwrap(),
            serde_json::to_value(replay).unwrap()
        );
    }
}

#[test]
fn operator_pool_demands_complete_operation_and_unloading_domains_on_all_cells() {
    let (pattern, mut options) = fixture(1);
    shared_operator(&mut options, 10000);
    operator_pool(&mut options);
    assign_skills(&mut options["production"]["parallel"]["shared_operator"]);
    for mutation in [
        "missing_cell",
        "foreign_cell",
        "unknown",
        "scoped",
        "duplicate",
        "missing_pass",
        "no_unloader",
    ] {
        let mut wrong = options.clone();
        let skills = &mut wrong["production"]["parallel"]["shared_operator"]["additional_operators"]
            [0]["attendance_by_cell"];
        match mutation {
            "missing_cell" => {
                skills.as_object_mut().unwrap().remove("cell-b");
            }
            "foreign_cell" => {
                skills["extra"] = skills["cell-a"].clone();
            }
            "unknown" => skills["cell-b"]["operations"] = json!(["unknown"]),
            "scoped" => skills["cell-b"]["operations"] = json!(["0/reinforce"]),
            "duplicate" => skills["cell-b"]["operations"] = json!(["reinforce", "reinforce"]),
            "missing_pass" => skills["cell-b"]["operations"] = json!([]),
            "no_unloader" => skills["cell-b"]["final_unload"] = json!(false),
            _ => unreachable!(),
        }
        assert!(build(&pattern, wrong).is_err(), "admitted {mutation}");
    }
}

#[test]
fn unloading_specialists_shift_sets_the_complete_batch_deadline() {
    let (pattern, mut options) = one_operation(1);
    shared_operator(&mut options, 10000);
    operator_pool(&mut options);
    let policy = &mut options["production"]["parallel"]["shared_operator"];
    for cell in ["cell-a", "cell-b"] {
        policy["attendance_by_cell"][cell] = json!({"operations":["join"],"final_unload":false});
        policy["additional_operators"][0]["attendance_by_cell"][cell] =
            json!({"operations":[],"final_unload":true});
    }
    policy["additional_operators"][0]["available_at_milliseconds"] = json!(7000);
    for (shift_end, feasible) in [(7200, true), (7199, false)] {
        options["production"]["parallel"]["shared_operator"]["additional_operators"][0]["available_until_milliseconds"] =
            json!(shift_end);
        let result = build(&pattern, options.clone());
        if feasible {
            let plan = result.unwrap();
            let report = plan.production.as_ref().unwrap().parallel.as_ref().unwrap();
            // The first worker releases at 1100 ms and the autonomous feed finishes at 5100.
            // Only the second worker can unload, starting at 7000, with 200 ms of qualified work.
            assert_eq!(report.selected.makespan_milliseconds, 7200);
            let steps = &report.shared_operator.as_ref().unwrap().selected.steps;
            assert_eq!(steps[0].feed_finish_milliseconds, 5100);
            assert_eq!(steps[1].handling_start_milliseconds, 7000);
            assert_eq!(steps[1].operator.as_deref(), Some("synthetic-second"));
        } else {
            assert!(result.is_err());
        }
    }
}
