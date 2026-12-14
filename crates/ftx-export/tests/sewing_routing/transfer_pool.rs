//! Invented independent movers exercise resource scheduling, not measured factory capacity.

use super::{
    attending_labor, availability_calendars, build, capture_routed_fixture, eligible_fixture,
    fixture, refresh_locks, retained_fixtures, source, worker_owned_transfer,
};
use ftx_core::RefusalCode;
use ftx_export::sewing::{SewPlan, program::SewProgram};
use serde_json::{Value, json};

fn pooled(mut options: Value, duration: u32) -> Value {
    let route = &mut options["production"]["routing"];
    let mut extra = route["transfer"].clone();
    extra["id"] = json!("second-mover");
    extra["source"] = source("second-mover");
    for edge in extra["transfers"].as_array_mut().unwrap() {
        edge["milliseconds"] = json!(duration);
    }
    route["transfer_pool"] = json!({
        "model":"independent_unloaded_transfer_resources/1",
        "additional_resources":[extra], "source":source("independent-movers"),
        "method":"Synthetic separately staffed movers can execute their complete ready-state-to-ready-state handoffs simultaneously, independently of attending workers and each other",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
    options
}

fn bounded(mut options: Value, capacity: usize) -> Value {
    options["production"]["routing"]["staging_capacity"] = json!(capacity);
    options["production"]["routing"]["bounded_staging"] = json!({
        "model":"finite_unloaded_cell_buffers/1", "source":source("pooled-transfer-slots"),
        "method":"Synthetic finite cell slots; each independent handoff occupies both its source and destination slots through its complete qualified duration",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
    options
}

fn qualified(mut options: Value) -> Value {
    let route = &mut options["production"]["routing"];
    route["transfer_pool"]["model"] = json!("qualified_unloaded_transfer_resources/1");
    route["transfer_pool"]["source"] = source("qualified-carrier-ownership");
    route["transfer_pool"]["method"] = json!(
        "Synthetic independent carriers do not share labor; each explicitly owned carrier shares its named attending worker, with its own qualified pickup and deposit boundaries"
    );
    route["attending_labor"]["method"] = json!(
        "Synthetic named workers attend whole operations and explicitly owned handoffs with one exclusive clock and location, including complete empty travel"
    );
    route["independence"] = json!(if route.get("shared_workholding").is_some() {
        "shared_attending_workers_workholding_and_qualified_transfer_resources/1"
    } else {
        "shared_attending_workers_and_qualified_transfer_resources/1"
    });
    options
}

fn additional_owned(options: Value, owner: usize, travel: u32, duration: u32) -> Value {
    let primary = options["production"]["routing"]["transfer"].clone();
    let mut options = worker_owned_transfer(options, owner, travel);
    let route = &mut options["production"]["routing"];
    let mut extra = route["transfer"].clone();
    extra["id"] = json!("attended-carrier");
    extra["source"] = source("additional-owned-carrier");
    for edge in extra["transfers"].as_array_mut().unwrap() {
        edge["milliseconds"] = json!(duration);
    }
    route["transfer"] = primary;
    route["transfer_pool"] = json!({
        "model":"qualified_unloaded_transfer_resources/1", "additional_resources":[extra],
        "source":source("qualified-carrier-ownership"), "method":"Synthetic qualified ownership",
        "conditions":{}, "evidence":"estimate", "allow_estimates":true
    });
    qualified(options)
}

fn partitioned_pool(copies: usize) -> (ftx_pattern::Pattern, Value) {
    let (pattern, mut raw) = fixture(copies);
    let mut pass = raw["passes"][1].clone();
    pass["id"] = json!("finish");
    pass["after"] = json!(["reinforce"]);
    raw["passes"].as_array_mut().unwrap().push(pass);
    let route = &mut raw["production"]["routing"];
    let mut third = route["cells"][1].clone();
    third["id"] = json!("cell-c");
    third["configuration"]["recipes"] =
        json!({"finish":third["configuration"]["recipes"]["reinforce"].clone()});
    third["handling"]["initial_milliseconds"] = json!({"finish":100});
    third["handling"]["final_milliseconds"] = json!({"finish":200});
    third["handling"]["source"] = source("cell-c-handling");
    third["ordering"]["setup_times"]["source"] = source("cell-c-setup");
    route["cells"].as_array_mut().unwrap().push(third);
    route["route"]
        .as_array_mut()
        .unwrap()
        .push(json!({"operation":"finish","cell":"cell-c"}));
    refresh_locks(&mut raw);
    let mut raw = pooled(raw, 900);
    raw["production"]["routing"]["transfer_pool"]["additional_resources"][0]["transfers"] =
        json!([{"from":"cell-b","to":"cell-c","milliseconds":900}]);
    (pattern, raw)
}

fn zoned_owned_pool(copies: usize) -> (ftx_pattern::Pattern, Value) {
    let (pattern, raw) = partitioned_pool(copies);
    let mut raw = worker_owned_transfer(
        attending_labor(raw, &[&["cell-a"], &["cell-b"], &["cell-c"]], 0),
        0,
        0,
    );
    let route = &mut raw["production"]["routing"];
    let extra = &mut route["transfer_pool"]["additional_resources"][0];
    extra["model"] = json!("attended_source_to_destination_handoffs/1");
    extra["attending_worker"] = json!("worker-1");
    extra["method"] = json!(
        "Synthetic source pickup through destination deposit inside the second worker's qualified zone"
    );
    let workers = &mut route["attending_labor"]["workers"];
    workers[0]["initial_arrival_milliseconds"] = json!({"cell-a":50,"cell-b":100});
    workers[0]["transfers"] = json!([
        {"from":"cell-a","to":"cell-b","milliseconds":125},
        {"from":"cell-b","to":"cell-a","milliseconds":175}
    ]);
    workers[1]["initial_arrival_milliseconds"] = json!({"cell-b":80,"cell-c":120});
    workers[1]["transfers"] = json!([
        {"from":"cell-b","to":"cell-c","milliseconds":225},
        {"from":"cell-c","to":"cell-b","milliseconds":275}
    ]);
    (pattern, qualified(raw))
}

#[test]
fn zoned_owned_carriers_keep_exact_qualified_visits_and_replay_complete_stitches() {
    let (pattern, raw) = zoned_owned_pool(1);
    let program = SewProgram::build(&pattern, &serde_json::from_value(raw).unwrap())
        .expect("each carrier owner qualifies the complete union of their actual visit endpoints");
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    // The first worker reaches A at 50. Complete A work is 5300, A->B carrying 700,
    // B work 2800, B->C carrying 900 and C work 2800. The carriers already stand
    // at their pickup cells; empty A->B/B->C travel is not charged a second time.
    assert_eq!(route.selected.makespan_milliseconds, 12550);
    assert_eq!(route.baseline.makespan_milliseconds, 12550);
    assert_eq!(labor.selected.attended_milliseconds, 10900);
    assert_eq!(labor.selected.transfer_milliseconds, Some(1600));
    assert_eq!(labor.selected.travel_milliseconds, 130);
    assert_eq!(
        labor
            .selected
            .transfers
            .as_ref()
            .unwrap()
            .iter()
            .map(|step| (
                step.worker.as_str(),
                step.source_cell.as_str(),
                step.destination_cell.as_str(),
                step.start_milliseconds,
                step.finish_milliseconds
            ))
            .collect::<Vec<_>>(),
        [
            ("worker-0", "cell-a", "cell-b", 5350, 6050),
            ("worker-1", "cell-b", "cell-c", 8850, 9750)
        ]
    );
    assert_eq!(
        labor.policy.workers[0].initial_arrival_milliseconds.len(),
        2
    );
    assert_eq!(
        labor.policy.workers[1].initial_arrival_milliseconds.len(),
        2
    );
    assert_eq!(program.stitches.len(), 80);
    assert!(!labor.physical_labor_validated && !program.plan.hardware_execution_authorized);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    capture_routed_fixture("zoned-owned-carriers-pattern.json", pattern.raw());
    capture_routed_fixture("zoned-owned-carriers-options.json", &program.plan.options);
    capture_routed_fixture("zoned-owned-carriers-program.json", &program);
}

#[test]
fn zoned_owned_carriers_preserve_return_trips_and_legacy_complete_travel_tables() {
    let (pattern, raw) = zoned_owned_pool(2);
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    for (worker, from, to, milliseconds) in [
        ("worker-0", "cell-b", "cell-a", 175),
        ("worker-1", "cell-c", "cell-b", 275),
    ] {
        let step = labor
            .selected
            .steps
            .iter()
            .find(|step| {
                step.worker == worker && step.from_cell.as_deref() == Some(from) && step.cell == to
            })
            .expect("the next garment needs the worker's qualified empty return trip");
        assert_eq!(
            step.arrival_milliseconds - step.departure_milliseconds,
            milliseconds
        );
        let mut occupied: Vec<_> = labor
            .selected
            .steps
            .iter()
            .filter(|step| step.worker == worker)
            .map(|step| (step.departure_milliseconds, step.finish_milliseconds))
            .chain(
                labor
                    .selected
                    .transfers
                    .as_ref()
                    .unwrap()
                    .iter()
                    .filter(|step| step.worker == worker)
                    .map(|step| (step.departure_milliseconds, step.finish_milliseconds)),
            )
            .collect();
        occupied.sort_unstable();
        assert!(occupied.windows(2).all(|pair| pair[0].1 <= pair[1].0));
    }
    let mut complete = raw;
    for (index, extra) in [(0, "cell-c"), (1, "cell-a")] {
        let worker = &mut complete["production"]["routing"]["attending_labor"]["workers"][index];
        worker["initial_arrival_milliseconds"][extra] = json!(900);
        for cell in ["cell-a", "cell-b", "cell-c"]
            .into_iter()
            .filter(|cell| *cell != extra)
        {
            worker["transfers"].as_array_mut().unwrap().extend([
                json!({"from":extra,"to":cell,"milliseconds":900}),
                json!({"from":cell,"to":extra,"milliseconds":900}),
            ]);
        }
    }
    let legacy = build(&pattern, complete).unwrap();
    let legacy = legacy
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(
        serde_json::to_value(&route.selected).unwrap(),
        serde_json::to_value(&legacy.selected).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&legacy.baseline).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&labor.selected).unwrap(),
        serde_json::to_value(&legacy.attending_labor.as_ref().unwrap().selected).unwrap()
    );
    assert_eq!(
        route.lower_bound_makespan_milliseconds,
        legacy.lower_bound_makespan_milliseconds
    );
}

#[test]
fn zoned_owned_carriers_require_every_owned_endpoint_and_complete_declared_travel() {
    let (pattern, raw) = zoned_owned_pool(1);
    for (path, value) in [
        (
            "/production/routing/attending_labor/workers/0/cells",
            json!(["unknown-cell"]),
        ),
        (
            "/production/routing/attending_labor/workers/0/initial_arrival_milliseconds",
            json!({"cell-a":50}),
        ),
        (
            "/production/routing/attending_labor/workers/1/initial_arrival_milliseconds",
            json!({"cell-c":120}),
        ),
        (
            "/production/routing/attending_labor/workers/0/initial_arrival_milliseconds",
            json!({"cell-a":50,"unknown-cell":100}),
        ),
        (
            "/production/routing/attending_labor/workers/0/cells",
            json!(["cell-a", "cell-a"]),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers",
            json!([{"from":"cell-a","to":"cell-b","milliseconds":125}]),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers",
            json!([
                {"from":"cell-a","to":"cell-b","milliseconds":125},
                {"from":"cell-a","to":"cell-b","milliseconds":175}
            ]),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers/1/from",
            json!("cell-c"),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers/1/milliseconds",
            json!(86_400_001),
        ),
        // A worker owning both carriers must also qualify C, even though their machine stays at A.
        (
            "/production/routing/transfer_pool/additional_resources/0/attending_worker",
            json!("worker-0"),
        ),
        (
            "/production/routing/transfer_pool/additional_resources/0/attending_worker",
            json!("unknown-worker"),
        ),
        (
            "/production/routing/attending_labor/allow_estimates",
            json!(false),
        ),
        (
            "/production/routing/attending_labor/source/reference",
            json!(""),
        ),
    ] {
        let mut invalid = raw.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        assert_eq!(
            build(&pattern, invalid).unwrap_err().code,
            RefusalCode::InvalidDocument,
            "{path}"
        );
    }
    let mut incomplete_superset = raw.clone();
    incomplete_superset["production"]["routing"]["attending_labor"]["workers"][0]["initial_arrival_milliseconds"]
        ["cell-c"] = json!(900);
    assert_eq!(
        build(&pattern, incomplete_superset).unwrap_err().code,
        RefusalCode::InvalidDocument
    );
    // Non-carriers retain their original exact machine-cell travel domain.
    let mut unrelated = raw;
    unrelated["production"]["routing"]["attending_labor"]["workers"][2]["initial_arrival_milliseconds"]
        ["cell-a"] = json!(0);
    assert_eq!(
        build(&pattern, unrelated).unwrap_err().code,
        RefusalCode::InvalidDocument
    );
}

#[test]
fn zoned_owned_carriers_retain_inclusive_shifts_calendars_and_finite_staging() {
    let (pattern, mut raw) = zoned_owned_pool(1);
    for (worker, end) in [(0, 6050), (1, 9750), (2, 12550)] {
        raw["production"]["routing"]["attending_labor"]["workers"][worker]["available_until_milliseconds"] =
            json!(end);
    }
    let raw = availability_calendars(
        bounded(raw, 1),
        json!({
            "worker-0":[{"start_milliseconds":0,"end_milliseconds":6050}],
            "worker-1":[{"start_milliseconds":0,"end_milliseconds":9750}],
            "worker-2":[{"start_milliseconds":0,"end_milliseconds":12550}]
        }),
    );
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 12550);
    let staging = &route.bounded_staging.as_ref().unwrap().selected;
    for cell in ["cell-a", "cell-b", "cell-c"] {
        assert!(staging.peak_reserved_slots[cell] <= 1);
        assert_eq!(staging.final_reserved_slots[cell], 0);
    }
    let mut too_short = raw;
    too_short["production"]["routing"]["attending_labor"]["workers"][0]["available_until_milliseconds"] =
        json!(6049);
    too_short["production"]["routing"]["availability_calendars"]["resources"]["worker-0"][0]["end_milliseconds"] =
        json!(6049);
    assert_eq!(
        build(&pattern, too_short).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn zoned_owned_carriers_union_all_edges_owned_by_the_same_person() {
    let (pattern, mut raw) = zoned_owned_pool(1);
    let route = &mut raw["production"]["routing"];
    route["transfer_pool"]["additional_resources"][0]["attending_worker"] = json!("worker-0");
    // The second person no longer owns a carrier; retain only their qualified machine travel.
    let workers = &mut route["attending_labor"]["workers"];
    workers[1]["initial_arrival_milliseconds"] = json!({"cell-b":80});
    workers[1]["transfers"] = json!([]);
    assert_eq!(
        build(&pattern, raw.clone()).unwrap_err().code,
        RefusalCode::InvalidDocument
    );

    let owner = &mut raw["production"]["routing"]["attending_labor"]["workers"][0];
    owner["initial_arrival_milliseconds"]["cell-c"] = json!(900);
    owner["transfers"].as_array_mut().unwrap().extend([
        json!({"from":"cell-a","to":"cell-c","milliseconds":900}),
        json!({"from":"cell-c","to":"cell-a","milliseconds":900}),
        json!({"from":"cell-b","to":"cell-c","milliseconds":900}),
        json!({"from":"cell-c","to":"cell-b","milliseconds":900}),
    ]);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 12550);
    assert!(
        labor
            .selected
            .transfers
            .as_ref()
            .unwrap()
            .iter()
            .all(|step| step.worker == "worker-0")
    );
    assert_eq!(labor.policy.workers[0].cells, ["cell-a"]);
    assert_eq!(
        labor.policy.workers[0].initial_arrival_milliseconds.len(),
        3
    );
}

fn dedicated_carrier_pool(copies: usize) -> (ftx_pattern::Pattern, Value) {
    let (pattern, mut raw) = zoned_owned_pool(copies);
    let route = &mut raw["production"]["routing"];
    route["attending_labor"]["model"] = json!("eligible_full_operation_attendance/1");
    route["attending_labor"]["method"] = json!(
        "Synthetic machine attendants retain their explicit skills while a dedicated carrier owns both qualified handoff edges, with one clock and complete empty travel"
    );
    route["transfer"]["attending_worker"] = json!("worker-3");
    route["transfer_pool"]["additional_resources"][0]["attending_worker"] = json!("worker-3");
    route["transfer_pool"]["additional_resources"][0]["method"] = json!(
        "Synthetic dedicated carrier pickup at B through complete deposit at C; empty approach is separate"
    );
    let workers = &mut route["attending_labor"]["workers"];
    workers[0]["initial_arrival_milliseconds"] = json!({"cell-a":50});
    workers[0]["transfers"] = json!([]);
    workers[1]["initial_arrival_milliseconds"] = json!({"cell-b":80});
    workers[1]["transfers"] = json!([]);
    workers.as_array_mut().unwrap().push(json!({
        "id":"worker-3", "cells":[], "available_at_milliseconds":0,
        "initial_arrival_milliseconds":{"cell-a":100,"cell-b":150,"cell-c":200},
        "transfers":[
            {"from":"cell-a","to":"cell-b","milliseconds":125},
            {"from":"cell-b","to":"cell-a","milliseconds":175},
            {"from":"cell-a","to":"cell-c","milliseconds":325},
            {"from":"cell-c","to":"cell-a","milliseconds":375},
            {"from":"cell-b","to":"cell-c","milliseconds":225},
            {"from":"cell-c","to":"cell-b","milliseconds":275}
        ]
    }));
    (pattern, raw)
}

#[test]
fn dedicated_carriers_replay_handoffs_without_acquiring_machine_qualifications() {
    let (pattern, mut raw) = dedicated_carrier_pool(1);
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(raw.clone()).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert!(labor.policy.workers[3].cells.is_empty());
    assert!(labor.policy.workers[3].operation_cells.is_none());
    assert_eq!(labor.owned_transfers.as_ref().unwrap().len(), 2);
    for (schedule, timeline) in [
        (&route.baseline, &labor.baseline),
        (&route.selected, &labor.selected),
    ] {
        // Three actual machine attendants retain their original qualifications. The fourth
        // person only approaches A, carries A->B, waits at B and carries B->C.
        assert_eq!(schedule.makespan_milliseconds, 12550);
        for operation in &schedule.operations {
            let expected = match operation.cell.as_str() {
                "cell-a" => "worker-0",
                "cell-b" => "worker-1",
                "cell-c" => "worker-2",
                cell => panic!("unexpected cell {cell}"),
            };
            assert_eq!(operation.attending_worker.as_deref(), Some(expected));
        }
        assert_eq!(timeline.travel_milliseconds, 230);
        assert_eq!(timeline.attended_milliseconds, 10900);
        let owner = &timeline.worker_usage.as_ref().unwrap()[3];
        assert_eq!((owner.operations, owner.handoffs), (0, 2));
        assert_eq!(owner.attended_milliseconds, 0);
        assert_eq!(owner.transfer_milliseconds, 1600);
        assert_eq!(owner.travel_milliseconds, 100);
        assert_eq!(owner.waiting_milliseconds, 8050);
        assert_eq!(owner.first_departure_milliseconds, Some(0));
        assert_eq!(owner.last_finish_milliseconds, Some(9750));
        assert!(timeline.steps.iter().all(|step| step.worker != "worker-3"));
        assert!(
            timeline
                .transfers
                .as_ref()
                .unwrap()
                .iter()
                .all(|step| step.worker == "worker-3")
        );
    }
    assert!(route.lower_bound_makespan_milliseconds <= 12550);
    assert_eq!(program.stitches.len(), 80);
    assert!(!labor.physical_labor_validated && !program.plan.hardware_execution_authorized);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    capture_routed_fixture("dedicated-carriers-pattern.json", pattern.raw());
    capture_routed_fixture("dedicated-carriers-options.json", &program.plan.options);
    capture_routed_fixture("dedicated-carriers-program.json", &program);

    // The same dedicated worker can own the single unpooled resource's qualified edges.
    let route = &mut raw["production"]["routing"];
    let pool = route
        .as_object_mut()
        .unwrap()
        .remove("transfer_pool")
        .unwrap();
    route["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .extend(
            pool["additional_resources"][0]["transfers"]
                .as_array()
                .unwrap()
                .iter()
                .cloned(),
        );
    route["independence"] = json!("shared_attending_workers_and_worker_owned_transfer_resource/1");
    let unpooled = build(&pattern, raw).unwrap();
    let route = unpooled
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 12550);
    let owner = &route
        .attending_labor
        .as_ref()
        .unwrap()
        .selected
        .worker_usage
        .as_ref()
        .unwrap()[3];
    assert_eq!((owner.operations, owner.handoffs), (0, 2));
}

#[test]
fn dedicated_carriers_share_one_person_clock_across_resources_and_keep_distinct_people_parallel() {
    let (pattern, mut raw) = dedicated_carrier_pool(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    raw["production"]["routing"]["transfer_pool"]["additional_resources"][0]["transfers"][0]["milliseconds"] =
        json!(10000);
    let shared_plan = build(&pattern, raw.clone()).unwrap();
    let shared = shared_plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();

    let route = &mut raw["production"]["routing"];
    route["transfer_pool"]["additional_resources"][0]["attending_worker"] = json!("worker-4");
    let workers = &mut route["attending_labor"]["workers"];
    let mut second = workers[3].clone();
    second["id"] = json!("worker-4");
    second["initial_arrival_milliseconds"] = json!({"cell-b":150,"cell-c":200});
    second["transfers"] = json!([
        {"from":"cell-b","to":"cell-c","milliseconds":225},
        {"from":"cell-c","to":"cell-b","milliseconds":275}
    ]);
    workers[3]["initial_arrival_milliseconds"] = json!({"cell-a":100,"cell-b":150});
    workers[3]["transfers"] = json!([
        {"from":"cell-a","to":"cell-b","milliseconds":125},
        {"from":"cell-b","to":"cell-a","milliseconds":175}
    ]);
    workers.as_array_mut().unwrap().push(second);
    let split_plan = build(&pattern, raw).unwrap();
    let split = split_plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(split.selected.makespan_milliseconds < shared.selected.makespan_milliseconds);
    for route in [shared, split] {
        let labor = route.attending_labor.as_ref().unwrap();
        let moves = labor.selected.transfers.as_ref().unwrap();
        assert_eq!(moves.len(), 4);
        assert_eq!(labor.selected.transfer_milliseconds, Some(40000));
        assert!(
            labor
                .selected
                .steps
                .iter()
                .all(|step| step.worker != "worker-3" && step.worker != "worker-4")
        );
        for worker in ["worker-3", "worker-4"] {
            let mut occupied: Vec<_> = moves
                .iter()
                .filter(|step| step.worker == worker)
                .map(|step| (step.departure_milliseconds, step.finish_milliseconds))
                .collect();
            occupied.sort_unstable();
            assert!(occupied.windows(2).all(|pair| pair[0].1 <= pair[1].0));
        }
        assert!(moves.iter().any(|step| {
            step.from_cell
                .as_deref()
                .is_some_and(|from| from != step.source_cell.as_str())
                && step.arrival_milliseconds > step.departure_milliseconds
        }));
        assert!(route.lower_bound_makespan_milliseconds <= route.selected.makespan_milliseconds);
    }
    let shared_owner = &shared
        .attending_labor
        .as_ref()
        .unwrap()
        .selected
        .worker_usage
        .as_ref()
        .unwrap()[3];
    assert_eq!((shared_owner.operations, shared_owner.handoffs), (0, 4));
    let moves = split
        .attending_labor
        .as_ref()
        .unwrap()
        .selected
        .transfers
        .as_ref()
        .unwrap();
    assert!(
        moves
            .iter()
            .enumerate()
            .any(|(index, left)| moves[index + 1..]
                .iter()
                .any(|right| left.worker != right.worker
                    && left.start_milliseconds < right.finish_milliseconds
                    && right.start_milliseconds < left.finish_milliseconds))
    );
    assert_eq!(
        serde_json::to_value(&split_plan).unwrap(),
        serde_json::to_value(SewPlan::build(&pattern, &split_plan.options).unwrap()).unwrap()
    );
}

#[test]
fn dedicated_carriers_retain_inclusive_shifts_calendars_and_finite_staging() {
    let (pattern, mut raw) = dedicated_carrier_pool(1);
    let route = &mut raw["production"]["routing"];
    route["attending_labor"]["workers"][3]["available_at_milliseconds"] = json!(1000);
    route["attending_labor"]["workers"][3]["available_until_milliseconds"] = json!(9750);
    route["transfer"]["available_at_milliseconds"] = json!(5350);
    route["transfer"]["available_until_milliseconds"] = json!(6050);
    route["transfer_pool"]["additional_resources"][0]["available_at_milliseconds"] = json!(8850);
    route["transfer_pool"]["additional_resources"][0]["available_until_milliseconds"] = json!(9750);
    let raw = availability_calendars(
        bounded(raw, 1),
        json!({
            "worker-3":[{"start_milliseconds":1000,"end_milliseconds":9750}],
            "handoff-worker":[{"start_milliseconds":5350,"end_milliseconds":6050}],
            "second-mover":[{"start_milliseconds":8850,"end_milliseconds":9750}]
        }),
    );
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 12550);
    let owner = &route
        .attending_labor
        .as_ref()
        .unwrap()
        .selected
        .worker_usage
        .as_ref()
        .unwrap()[3];
    assert_eq!(owner.first_departure_milliseconds, Some(1000));
    assert_eq!(owner.last_finish_milliseconds, Some(9750));
    assert_eq!(owner.waiting_milliseconds, 7050);
    let staging = &route.bounded_staging.as_ref().unwrap().selected;
    for cell in ["cell-a", "cell-b", "cell-c"] {
        assert!(staging.peak_reserved_slots[cell] <= 1);
        assert_eq!(staging.final_reserved_slots[cell], 0);
    }
    for (resource, policy) in [
        ("worker-3", "/production/routing/attending_labor/workers/3"),
        (
            "second-mover",
            "/production/routing/transfer_pool/additional_resources/0",
        ),
    ] {
        let mut too_short = raw.clone();
        too_short.pointer_mut(policy).unwrap()["available_until_milliseconds"] = json!(9749);
        too_short["production"]["routing"]["availability_calendars"]["resources"][resource][0]["end_milliseconds"] =
            json!(9749);
        assert_eq!(
            build(&pattern, too_short).unwrap_err().code,
            RefusalCode::NotConverged
        );
    }
}

#[test]
fn dedicated_carriers_require_real_attendants_owned_edges_and_separate_source_consent() {
    let (pattern, raw) = dedicated_carrier_pool(1);
    let mut cases = Vec::new();
    let mut missing_attendant = raw.clone();
    missing_attendant["production"]["routing"]["attending_labor"]["workers"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    cases.push(("missing machine attendant", missing_attendant));
    let mut exclusive = raw.clone();
    let policy = &mut exclusive["production"]["routing"]["attending_labor"];
    policy["model"] = json!("exclusive_full_operation_attendance/1");
    policy["workers"][0]["cells"] = json!(["cell-a", "cell-b"]);
    policy["workers"][0]["initial_arrival_milliseconds"] = json!({"cell-a":50,"cell-b":80});
    policy["workers"][0]["transfers"] = json!([
        {"from":"cell-a","to":"cell-b","milliseconds":125},
        {"from":"cell-b","to":"cell-a","milliseconds":175}
    ]);
    policy["workers"].as_array_mut().unwrap().remove(1);
    cases.push(("exclusive carrier-only worker", exclusive));
    let mut unowned = raw.clone();
    let route = &mut unowned["production"]["routing"];
    route["transfer"]["attending_worker"] = json!("worker-0");
    route["transfer_pool"]["additional_resources"][0]["attending_worker"] = json!("worker-0");
    let workers = &mut route["attending_labor"]["workers"];
    workers[0]["initial_arrival_milliseconds"] = workers[3]["initial_arrival_milliseconds"].clone();
    workers[0]["transfers"] = workers[3]["transfers"].clone();
    workers[3]["initial_arrival_milliseconds"] = json!({});
    workers[3]["transfers"] = json!([]);
    cases.push(("empty ordinary worker", unowned));
    for operations in [json!({}), json!({"join":["cell-a"]})] {
        let mut unqualified = raw.clone();
        unqualified["production"]["routing"]["attending_labor"]["workers"][3]["operation_cells"] =
            operations;
        cases.push(("invented operation qualification", unqualified));
    }
    for path in [
        "/production/routing/attending_labor/allow_estimates",
        "/production/routing/transfer/allow_estimates",
        "/production/routing/transfer_pool/allow_estimates",
    ] {
        let mut unconsented = raw.clone();
        *unconsented.pointer_mut(path).unwrap() = json!(false);
        cases.push(("missing independent estimate consent", unconsented));
    }
    let mut unsourced = raw.clone();
    unsourced["production"]["routing"]["attending_labor"]["source"]["reference"] = json!("");
    cases.push(("missing labor source", unsourced));
    let mut missing_endpoint = raw;
    missing_endpoint["production"]["routing"]["attending_labor"]["workers"][3]["initial_arrival_milliseconds"].as_object_mut().unwrap().remove("cell-c");
    cases.push(("missing carrier endpoint", missing_endpoint));
    for (case, raw) in cases {
        assert_eq!(
            build(&pattern, raw).unwrap_err().code,
            RefusalCode::InvalidDocument,
            "{case}"
        );
    }
}

#[test]
fn dedicated_carriers_refuse_empty_owned_edge_domains_even_with_unused_travel() {
    let (pattern, mut raw) = fixture(1);
    raw["passes"].as_array_mut().unwrap().truncate(1);
    let route = &mut raw["production"]["routing"];
    route["cells"].as_array_mut().unwrap().truncate(1);
    route["route"].as_array_mut().unwrap().truncate(1);
    route["transfer"]["transfers"] = json!([]);
    refresh_locks(&mut raw);
    let mut raw = worker_owned_transfer(attending_labor(raw, &[&["cell-a"], &["cell-a"]], 0), 1, 0);
    raw["production"]["routing"]["attending_labor"]["model"] =
        json!("eligible_full_operation_attendance/1");
    // A real machine-qualified owner can remain idle on a route requiring no handoffs.
    build(&pattern, raw.clone()).expect("the single-cell no-handoff control is admitted");
    raw["production"]["routing"]["attending_labor"]["workers"][1]["cells"] = json!([]);
    for initial in [json!({"cell-a":0}), json!({})] {
        let mut empty = raw.clone();
        empty["production"]["routing"]["attending_labor"]["workers"][1]["initial_arrival_milliseconds"] =
            initial;
        assert_eq!(
            build(&pattern, empty).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
}

#[test]
fn partitioned_carriers_jointly_cover_three_specialists_without_a_universal_mover() {
    let (pattern, raw) = partitioned_pool(1);
    let program = SewProgram::build(&pattern, &serde_json::from_value(raw.clone()).unwrap())
        .expect("the two independently qualified carrier domains cover the entire route");
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    // A: 5300 ms; A->B: 700; B: 2800; B->C: 900; C: 2800. Each cell includes
    // its own initial setup, loading and unloading; no carrier qualifies both edges.
    assert_eq!(route.baseline.makespan_milliseconds, 12500);
    assert_eq!(route.selected.makespan_milliseconds, 12500);
    assert_eq!(route.selected.transfer_milliseconds, 1600);
    assert_eq!(program.stitches.len(), 80);
    assert!(!route.baseline_replaced);
    assert_eq!(
        route
            .selected
            .transfers
            .iter()
            .map(|row| (
                row.from.as_str(),
                row.to.as_str(),
                row.resource.as_deref().unwrap(),
                row.start_milliseconds,
                row.finish_milliseconds
            ))
            .collect::<Vec<_>>(),
        [
            ("cell-a", "cell-b", "handoff-worker", 5300, 6000),
            ("cell-b", "cell-c", "second-mover", 8800, 9700)
        ]
    );
    let pool = route.transfer_pool.as_ref().unwrap();
    assert_eq!(pool.primary.transfers.len(), 1);
    assert_eq!(
        pool.selected
            .iter()
            .map(|usage| usage.handoffs)
            .collect::<Vec<_>>(),
        [1, 1]
    );
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    capture_routed_fixture("partitioned-transfer-pool-pattern.json", pattern.raw());
    capture_routed_fixture(
        "partitioned-transfer-pool-options.json",
        &program.plan.options,
    );
    capture_routed_fixture("partitioned-transfer-pool-program.json", &program);
}

#[test]
fn partitioned_carrier_seed_is_complete_and_uses_authored_order_on_equal_edges() {
    let (pattern, mut raw) = partitioned_pool(2);
    raw["production"]["routing"]["max_search_nodes"] = json!(6);
    let extras = raw["production"]["routing"]["transfer_pool"]["additional_resources"]
        .as_array_mut()
        .unwrap();
    let mut equal = extras[0].clone();
    equal["id"] = json!("equal-second-zone-mover");
    equal["source"] = source("equal-second-zone-mover");
    extras.push(equal);
    for first in ["second-mover", "equal-second-zone-mover"] {
        let program =
            SewProgram::build(&pattern, &serde_json::from_value(raw.clone()).unwrap()).unwrap();
        let route = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .routing
            .as_ref()
            .unwrap();
        assert_eq!(route.selected.makespan_milliseconds, 15800);
        assert_eq!(route.selected.operations.len(), 6);
        assert_eq!(program.stitches.len(), 160);
        assert_eq!((route.search_nodes, route.work_used), (6, 18));
        assert!(route.budget_exhausted && !route.baseline_replaced && !route.optimality_proven);
        for transfer in &route.selected.transfers {
            assert_eq!(
                transfer.resource.as_deref(),
                Some(if transfer.from == "cell-a" {
                    "handoff-worker"
                } else {
                    first
                })
            );
        }
        assert_eq!(
            serde_json::to_value(&route.baseline).unwrap(),
            serde_json::to_value(&route.selected).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
        raw["production"]["routing"]["transfer_pool"]["additional_resources"]
            .as_array_mut()
            .unwrap()
            .reverse();
    }
}

#[test]
fn partitioned_carrier_pools_require_the_exact_complete_edge_union() {
    let (pattern, raw) = partitioned_pool(1);
    let mut uncovered = raw.clone();
    uncovered["production"]["routing"]["transfer_pool"]["additional_resources"][0]["transfers"] =
        json!([{"from":"cell-a","to":"cell-b","milliseconds":900}]);
    assert_eq!(
        build(&pattern, uncovered).unwrap_err().code,
        RefusalCode::NotConverged
    );
    let mut unpooled = raw.clone();
    unpooled["production"]["routing"]["transfer_pool"] = Value::Null;
    assert_eq!(
        build(&pattern, unpooled).unwrap_err().code,
        RefusalCode::NotConverged
    );
    for edges in [
        json!([]),
        json!([{"from":"cell-a","to":"cell-c","milliseconds":700}]),
        json!([{"from":"cell-a","to":"unknown-cell","milliseconds":700}]),
    ] {
        let mut invalid = raw.clone();
        invalid["production"]["routing"]["transfer"]["transfers"] = edges;
        assert_eq!(
            build(&pattern, invalid).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
    let mut short = raw;
    short["production"]["routing"]["transfer_pool"]["additional_resources"][0]["available_until_milliseconds"] =
        json!(9699);
    assert_eq!(
        build(&pattern, short).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn partitioned_owned_carriers_share_labor_and_preserve_finite_buffers() {
    let (pattern, raw) = partitioned_pool(2);
    let mut raw = worker_owned_transfer(
        attending_labor(raw, &[&["cell-a", "cell-b", "cell-c"]], 0),
        0,
        0,
    );
    let extra = &mut raw["production"]["routing"]["transfer_pool"]["additional_resources"][0];
    extra["model"] = json!("attended_source_to_destination_handoffs/1");
    extra["attending_worker"] = json!("worker-0");
    extra["method"] = json!(
        "Synthetic source pickup through destination deposit, with separately qualified empty travel"
    );
    let raw = bounded(qualified(raw), 1);
    let program = SewProgram::build(&pattern, &serde_json::from_value(raw).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 23000);
    assert_eq!(labor.selected.attended_milliseconds, 19800);
    assert_eq!(labor.selected.transfer_milliseconds, Some(3200));
    let mut occupied: Vec<_> = labor
        .selected
        .steps
        .iter()
        .map(|row| (row.departure_milliseconds, row.finish_milliseconds))
        .chain(
            labor
                .selected
                .transfers
                .as_ref()
                .unwrap()
                .iter()
                .map(|row| (row.departure_milliseconds, row.finish_milliseconds)),
        )
        .collect();
    occupied.sort_unstable();
    assert!(occupied.windows(2).all(|pair| pair[0].1 <= pair[1].0));
    for transfer in &route.selected.transfers {
        assert_eq!(
            transfer.resource.as_deref(),
            Some(if transfer.from == "cell-a" {
                "handoff-worker"
            } else {
                "second-mover"
            })
        );
    }
    let staging = &route.bounded_staging.as_ref().unwrap().selected;
    for cell in ["cell-a", "cell-b", "cell-c"] {
        assert!(staging.peak_reserved_slots[cell] <= 1);
        assert_eq!(staging.final_reserved_slots[cell], 0);
    }
    assert_eq!(program.stitches.len(), 160);
    assert!(!program.plan.hardware_execution_authorized);
}

#[test]
fn qualified_carriers_mix_independent_transport_and_owned_work_without_duplicating_labor() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let raw = additional_owned(
        attending_labor(raw, &[&["cell-a", "cell-b"]], 0),
        0,
        0,
        3000,
    );
    let mut raw = bounded(raw, 2);
    raw["production"]["routing"]["bounded_staging"]["method"] = json!(
        "Synthetic independent moves reserve both buffers for the full ready-state handoff; named workers release at pickup and acquire only at deposit"
    );
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(raw.clone()).unwrap()).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    let pool = route.transfer_pool.as_ref().unwrap();
    let staging = route.bounded_staging.as_ref().unwrap();
    assert_eq!(program.plan.schema, "ftx-sewing-plan/29");
    assert_eq!(production.schema, "ftx-sewing-production/17");
    assert_eq!(route.schema, "ftx-sewing-routing/12");
    assert_eq!(labor.schema, "ftx-sewing-attending-labor/4");
    assert_eq!(pool.schema, "ftx-sewing-transfer-pool/2");
    assert_eq!(staging.schema, "ftx-sewing-routing-staging/2");
    assert_eq!(
        staging.handoff_reservations,
        "selected_carrier_source_boundaries/1"
    );
    assert_eq!(route.baseline.makespan_milliseconds, 34700);
    assert_eq!(route.selected.makespan_milliseconds, 17700);
    assert_eq!(route.selected.transfer_milliseconds, 13000);
    assert_eq!(labor.selected.transfer_milliseconds, Some(3000));
    assert_eq!(labor.selected.attended_milliseconds, 14700);
    assert_eq!(labor.selected.waiting_milliseconds, 0);
    assert_eq!(labor.selected.travel_milliseconds, 0);
    assert_eq!(program.stitches.len(), 120);
    assert!(route.search_complete && !route.budget_exhausted);
    assert!(route.lower_bound_makespan_milliseconds <= 17700);
    assert!(labor.transfer.is_none());
    let owned = labor.owned_transfers.as_ref().unwrap();
    assert_eq!(owned.len(), 1);
    assert_eq!(owned[0].id, "attended-carrier");
    assert_eq!(owned[0].attending_worker.as_deref(), Some("worker-0"));
    let actual = &labor.selected.transfers.as_ref().unwrap()[0];
    assert_eq!(
        (actual.start_milliseconds, actual.finish_milliseconds),
        (9600, 12600)
    );
    assert_eq!(actual.worker, "worker-0");
    assert_eq!(actual.resource, "attended-carrier");
    let usage = &labor.selected.worker_usage.as_ref().unwrap()[0];
    assert_eq!((usage.operations, usage.handoffs), (4, 1));
    assert_eq!(usage.last_finish_milliseconds, Some(17700));
    assert_eq!(
        pool.selected
            .iter()
            .map(|row| row.handoffs)
            .collect::<Vec<_>>(),
        [1, 1]
    );
    let reservations = &staging.selected.reservations;
    assert_eq!(reservations.len(), 2);
    assert!(reservations.iter().all(|row| row.copy == 0));
    for (cell, finish) in [("cell-a", 15300), ("cell-b", 15400)] {
        let row = reservations.iter().find(|row| row.cell == cell).unwrap();
        assert_eq!(
            (row.start_milliseconds, row.finish_milliseconds),
            (5300, finish)
        );
        assert_eq!(staging.selected.peak_reserved_slots[cell], 1);
        assert_eq!(staging.selected.final_reserved_slots[cell], 0);
    }
    assert!(!program.plan.hardware_execution_authorized && !labor.physical_labor_validated);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    capture_routed_fixture("qualified-transfer-pool-pattern.json", pattern.raw());
    capture_routed_fixture(
        "qualified-transfer-pool-options.json",
        &program.plan.options,
    );
    capture_routed_fixture("qualified-transfer-pool-program.json", &program);
}

#[test]
fn owned_carrier_choices_share_one_worker_but_distinct_workers_can_carry_together() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let raw = worker_owned_transfer(attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0), 1, 0);
    for (owner, expected) in [(1, 30400), (0, 21900)] {
        let plan = build(&pattern, additional_owned(raw.clone(), owner, 0, 10000)).unwrap();
        let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
        let labor = route.attending_labor.as_ref().unwrap();
        assert_eq!(route.selected.makespan_milliseconds, expected);
        assert_eq!(labor.selected.transfer_milliseconds, Some(20000));
        assert_eq!(labor.owned_transfers.as_ref().unwrap().len(), 2);
        assert_eq!(
            labor.transfer.as_ref().unwrap().attending_worker.as_deref(),
            Some("worker-1")
        );
        let mut moves: Vec<_> = labor.selected.transfers.as_ref().unwrap().iter().collect();
        moves.sort_unstable_by_key(|row| row.start_milliseconds);
        assert_eq!(
            moves[0].finish_milliseconds > moves[1].start_milliseconds,
            owner == 0
        );
        for worker in ["worker-0", "worker-1"] {
            let mut intervals: Vec<_> = labor
                .selected
                .steps
                .iter()
                .filter(|row| row.worker == worker)
                .map(|row| (row.departure_milliseconds, row.finish_milliseconds))
                .chain(
                    moves
                        .iter()
                        .filter(|row| row.worker == worker)
                        .map(|row| (row.departure_milliseconds, row.finish_milliseconds)),
                )
                .collect();
            intervals.sort_unstable();
            assert!(intervals.windows(2).all(|pair| pair[0].1 <= pair[1].0));
        }
        assert!(route.lower_bound_makespan_milliseconds <= expected);
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            serde_json::to_value(SewPlan::build(&pattern, &plan.options).unwrap()).unwrap()
        );
    }
}

#[test]
fn unavailable_owned_seed_can_use_an_independent_carrier_without_extending_its_workers_shift() {
    let (pattern, raw) = fixture(1);
    let mut raw = pooled(
        worker_owned_transfer(attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0), 0, 0),
        700,
    );
    let route = &mut raw["production"]["routing"];
    route["attending_labor"]["workers"][0]["available_until_milliseconds"] = json!(5300);
    let extra = &mut route["transfer_pool"]["additional_resources"][0];
    extra.as_object_mut().unwrap().remove("attending_worker");
    extra["model"] = json!("serialized_unloaded_handoffs/1");
    extra["source"] = source("independent-seed-replacement");
    extra["method"] = json!(
        "Synthetic independent ready-state to ready-state handoff including positioning and return"
    );
    let raw = qualified(raw);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert!(route.baseline_replaced && route.search_complete);
    assert_eq!(route.selected.makespan_milliseconds, 8800);
    assert_eq!(
        route.selected.transfers[0].resource.as_deref(),
        Some("second-mover")
    );
    assert!(labor.selected.transfers.as_ref().unwrap().is_empty());
    assert_eq!(labor.selected.transfer_milliseconds, Some(0));
    let owner = &labor.selected.worker_usage.as_ref().unwrap()[0];
    assert_eq!((owner.operations, owner.handoffs), (1, 0));
    assert_eq!(owner.last_finish_milliseconds, Some(5300));
    assert!(route.lower_bound_makespan_milliseconds <= 8800);
}

#[test]
fn selected_owned_carrier_keeps_approach_calendars_and_exact_pickup_deposit_buffer_boundaries() {
    let (pattern, raw) = fixture(1);
    let mut raw = additional_owned(
        attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0),
        1,
        500,
        700,
    );
    let route = &mut raw["production"]["routing"];
    route["transfer"]["available_until_milliseconds"] = json!(0);
    let worker = &mut route["attending_labor"]["workers"][1];
    worker["available_at_milliseconds"] = json!(1000);
    worker["available_until_milliseconds"] = json!(11500);
    worker["initial_arrival_milliseconds"]["cell-a"] = json!(300);
    let carrier = &mut route["transfer_pool"]["additional_resources"][0];
    carrier["available_at_milliseconds"] = json!(8000);
    carrier["available_until_milliseconds"] = json!(8700);
    let raw = availability_calendars(
        bounded(raw, 1),
        json!({
            "worker-1":[{"start_milliseconds":1000,"end_milliseconds":11500}],
            "attended-carrier":[{"start_milliseconds":8000,"end_milliseconds":8700}]
        }),
    );
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    let transfer = &labor.selected.transfers.as_ref().unwrap()[0];
    assert!(route.baseline_replaced);
    assert_eq!(route.selected.makespan_milliseconds, 11500);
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
    assert_eq!(labor.selected.travel_milliseconds, 300);
    assert_eq!(labor.selected.waiting_milliseconds, 6700);
    let destination = &labor.selected.steps[1];
    assert_eq!(destination.from_cell.as_deref(), Some("cell-b"));
    assert_eq!(destination.arrival_milliseconds, 8700);
    let slots = &route.bounded_staging.as_ref().unwrap().selected;
    assert_eq!(slots.reservations.len(), 1);
    let hold = &slots.reservations[0];
    assert_eq!(hold.cell, "cell-a");
    assert_eq!(
        (hold.start_milliseconds, hold.finish_milliseconds),
        (5300, 8000)
    );
    assert_eq!(slots.final_reserved_slots["cell-a"], 0);
    assert_eq!(slots.final_reserved_slots["cell-b"], 0);
    for (id, end) in [("worker-1", 11499), ("attended-carrier", 8699)] {
        let mut short = raw.clone();
        short["production"]["routing"]["availability_calendars"]["resources"][id][0]["end_milliseconds"] =
            json!(end);
        assert_eq!(
            build(&pattern, short).unwrap_err().code,
            RefusalCode::NotConverged
        );
    }
}

#[test]
fn qualified_pool_requires_independent_ownership_sources_and_the_complete_owners_travel_domain() {
    let (pattern, raw) = fixture(1);
    let valid = additional_owned(
        attending_labor(raw, &[&["cell-a"], &["cell-b"]], 0),
        0,
        500,
        700,
    );
    assert!(build(&pattern, valid.clone()).is_ok());
    for (path, value) in [
        (
            "/production/routing/transfer_pool/model",
            json!("independent_unloaded_transfer_resources/1"),
        ),
        (
            "/production/routing/transfer_pool/source/reference",
            json!(""),
        ),
        ("/production/routing/transfer_pool/method", json!("")),
        (
            "/production/routing/transfer_pool/allow_estimates",
            json!(false),
        ),
        (
            "/production/routing/transfer_pool/additional_resources/0/attending_worker",
            json!("unknown-person"),
        ),
        (
            "/production/routing/transfer_pool/additional_resources/0/id",
            json!("worker-0"),
        ),
        (
            "/production/routing/transfer_pool/additional_resources/0/model",
            json!("serialized_unloaded_handoffs/1"),
        ),
        (
            "/production/routing/transfer_pool/additional_resources/0/source/note",
            json!(""),
        ),
        (
            "/production/routing/transfer_pool/additional_resources/0/allow_estimates",
            json!(false),
        ),
        ("/production/routing/attending_labor", Value::Null),
        (
            "/production/routing/attending_labor/workers/0/initial_arrival_milliseconds",
            json!({"cell-a":0}),
        ),
        (
            "/production/routing/attending_labor/workers/0/transfers",
            json!([]),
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
        let mut invalid = valid.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        assert_eq!(
            build(&pattern, invalid).unwrap_err().code,
            RefusalCode::InvalidDocument,
            "{path}"
        );
    }
    let mut no_owner = valid;
    let extra = &mut no_owner["production"]["routing"]["transfer_pool"]["additional_resources"][0];
    extra.as_object_mut().unwrap().remove("attending_worker");
    extra["model"] = json!("serialized_unloaded_handoffs/1");
    assert_eq!(
        build(&pattern, no_owner).unwrap_err().code,
        RefusalCode::InvalidDocument
    );
}

#[test]
fn mixed_pool_search_budget_keeps_a_complete_replayable_primary_seed() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    raw["production"]["routing"]["max_search_nodes"] = json!(4);
    let raw = additional_owned(
        attending_labor(raw, &[&["cell-a", "cell-b"]], 0),
        0,
        0,
        3000,
    );
    let program = SewProgram::build(&pattern, &serde_json::from_value(raw).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    assert!(route.budget_exhausted && !route.search_complete && !route.optimality_proven);
    assert_eq!((route.search_nodes, route.work_used), (4, 12));
    assert_eq!(route.selected.makespan_milliseconds, 34700);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(program.stitches.len(), 120);
    assert!(
        route
            .selected
            .transfers
            .iter()
            .all(|row| row.resource.as_deref() == Some("handoff-worker"))
    );
    let labor = route.attending_labor.as_ref().unwrap();
    assert!(labor.selected.transfers.as_ref().unwrap().is_empty());
    assert_eq!(labor.selected.transfer_milliseconds, Some(0));
    assert_eq!(labor.owned_transfers.as_ref().unwrap().len(), 1);
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn late_unused_eligible_carrier_owners_do_not_raise_mandatory_work_bounds() {
    let (pattern, raw) = fixture(1);
    let mut raw = attending_labor(raw, &[&["cell-a", "cell-b"], &["cell-a", "cell-b"]], 0);
    raw["production"]["routing"]["attending_labor"]["model"] =
        json!("eligible_full_operation_attendance/1");
    raw["production"]["routing"]["attending_labor"]["workers"][1]["available_at_milliseconds"] =
        json!(86400000);
    let raw = additional_owned(raw, 1, 0, 100);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 8800);
    assert!(route.lower_bound_makespan_milliseconds <= 8800);
    assert!(route.search_complete && !route.baseline_replaced);
    assert!(
        route
            .selected
            .operations
            .iter()
            .all(|row| row.attending_worker.as_deref() == Some("worker-0"))
    );
    let unused = &labor.selected.worker_usage.as_ref().unwrap()[1];
    assert_eq!((unused.operations, unused.handoffs), (0, 0));
    assert!(
        unused.first_departure_milliseconds.is_none() && unused.last_finish_milliseconds.is_none()
    );
    assert!(labor.selected.transfers.as_ref().unwrap().is_empty());
    assert_eq!(
        route.transfer_pool.as_ref().unwrap().selected[1].handoffs,
        0
    );
}

#[test]
fn selected_owned_carriers_keep_retained_fixtures_and_finite_staging_live_across_reentry() {
    let (pattern, raw) = retained_fixtures(1, Some(2));
    let raw = additional_owned(attending_labor(raw, &[&["cell-a", "cell-b"]], 0), 0, 0, 100);
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(bounded(raw, 1)).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(route.selected.operations.len(), 6);
    assert_eq!(route.selected.transfers.len(), 4);
    assert_eq!(program.stitches.len(), 200);
    assert_eq!(labor.selected.transfer_milliseconds, Some(400));
    assert!(
        route
            .selected
            .transfers
            .iter()
            .all(|row| row.resource.as_deref() == Some("attended-carrier"))
    );
    let fixtures = route.workholding.as_ref().unwrap();
    for hold in &fixtures.selected.holds {
        let acquired = route
            .selected
            .operations
            .iter()
            .find(|op| op.id == hold.operation)
            .unwrap();
        assert_eq!(
            hold.acquired_at_milliseconds,
            acquired.loading_start_milliseconds
        );
        let release = route
            .selected
            .operations
            .iter()
            .find(|op| {
                op.copy == acquired.copy
                    && op.cell == hold.cell
                    && op.finish_milliseconds == hold.released_at_milliseconds
            })
            .unwrap();
        assert!(release.route_index >= acquired.route_index);
    }
    for cell in ["cell-a", "cell-b"] {
        assert_eq!(fixtures.selected.local_peak_occupancy[cell]["jig"], 1);
        assert_eq!(fixtures.selected.local_final_occupancy[cell]["jig"], 0);
        assert_eq!(
            route
                .bounded_staging
                .as_ref()
                .unwrap()
                .selected
                .final_reserved_slots[cell],
            0
        );
    }
    assert_eq!(fixtures.selected.shared_final_occupancy["common-jigs"], 0);
    assert!(!fixtures.physical_pool_access_validated);
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn independent_movers_overlap_complete_handoffs_and_replay_actual_stitches() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let raw = pooled(raw, 10000);
    let program =
        SewProgram::build(&pattern, &serde_json::from_value(raw.clone()).unwrap()).unwrap();
    let production = program.plan.production.as_ref().unwrap();
    let route = production.routing.as_ref().unwrap();
    assert_eq!(program.plan.schema, "ftx-sewing-plan/27");
    assert_eq!(production.schema, "ftx-sewing-production/15");
    assert_eq!(route.schema, "ftx-sewing-routing/10");
    assert_eq!(route.baseline.makespan_milliseconds, 27600);
    assert_eq!(route.selected.makespan_milliseconds, 21900);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(route.selected.scheduled_feed_milliseconds, 12000);
    assert_eq!(route.selected.setup_milliseconds, 1500);
    assert_eq!(route.selected.handling_milliseconds, 1200);
    assert_eq!(route.selected.transfer_milliseconds, 20000);
    assert_eq!(program.stitches.len(), 120);
    assert!(route.lower_bound_makespan_milliseconds <= 21900);
    assert!(route.search_complete && !route.budget_exhausted && !route.baseline_replaced);
    assert!(!route.physical_routing_validated);
    let mut handoffs: Vec<_> = route
        .selected
        .transfers
        .iter()
        .map(|row| {
            (
                row.start_milliseconds,
                row.finish_milliseconds,
                row.resource.as_deref().unwrap(),
            )
        })
        .collect();
    handoffs.sort_unstable();
    // The first A operation ends at 5300; its next copy ends at 9600. Both movers can work
    // together while B completes its first 2800 ms and later 2300 ms operation.
    assert_eq!(
        handoffs.iter().map(|&(a, b, _)| (a, b)).collect::<Vec<_>>(),
        [(5300, 15300), (9600, 19600)]
    );
    assert_ne!(handoffs[0].2, handoffs[1].2);
    let report = serde_json::to_value(route).unwrap();
    let pool = &report["transfer_pool"];
    assert_eq!(pool["schema"], "ftx-sewing-transfer-pool/1");
    assert_eq!(
        pool["policy"],
        raw["production"]["routing"]["transfer_pool"]
    );
    assert_eq!(pool["primary"], raw["production"]["routing"]["transfer"]);
    assert_eq!(pool["physical_pool_validated"], false);
    for use_row in pool["selected"].as_array().unwrap() {
        assert_eq!(use_row["handoffs"], 1);
        assert_eq!(use_row["occupied_milliseconds"], 10000);
    }
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
    capture_routed_fixture("transfer-pool-pattern.json", pattern.raw());
    capture_routed_fixture("transfer-pool-options.json", &program.plan.options);
    capture_routed_fixture("transfer-pool-program.json", &program);
}

#[test]
fn fast_carrier_controls_actual_duration_and_late_unused_carriers_do_not_raise_the_bound() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let mut raw = pooled(raw, 100);
    let extras = raw["production"]["routing"]["transfer_pool"]["additional_resources"]
        .as_array_mut()
        .unwrap();
    let mut late = extras[0].clone();
    late["id"] = json!("late-unused-mover");
    late["source"] = source("late-unused-mover");
    late["available_at_milliseconds"] = json!(86400000);
    extras.push(late);
    // This also exercises independent finite-buffer reconstruction with selected durations that
    // differ from the primary transfer table. Neither handoff lasts the primary's 10000 ms.
    let plan = build(&pattern, bounded(raw, 2)).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 12000);
    assert!(route.lower_bound_makespan_milliseconds <= 12000);
    assert_eq!(route.selected.transfer_milliseconds, 200);
    assert_eq!(route.selected.transfers.len(), 2);
    for row in &route.selected.transfers {
        assert_eq!(row.resource.as_deref(), Some("second-mover"));
        assert_eq!(row.finish_milliseconds - row.start_milliseconds, 100);
    }
    let report = serde_json::to_value(route).unwrap();
    let uses = report["transfer_pool"]["selected"].as_array().unwrap();
    assert_eq!(uses.len(), 3);
    for id in ["handoff-worker", "late-unused-mover"] {
        let unused = uses.iter().find(|row| row["resource"] == id).unwrap();
        assert_eq!(unused["handoffs"], 0);
        assert_eq!(unused["occupied_milliseconds"], 0);
        assert!(unused["first_start_milliseconds"].is_null());
        assert!(unused["last_finish_milliseconds"].is_null());
    }
    let slots = route.bounded_staging.as_ref().unwrap();
    assert!(
        slots
            .selected
            .reservations
            .iter()
            .all(|row| { row.finish_milliseconds - row.start_milliseconds == 100 })
    );
    for cell in ["cell-a", "cell-b"] {
        assert_eq!(slots.selected.final_reserved_slots[cell], 0);
    }
}

#[test]
fn eligible_routes_use_only_each_carriers_qualified_directed_edges() {
    let (pattern, mut raw) = eligible_fixture(2);
    for edge in raw["production"]["routing"]["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
    {
        edge["milliseconds"] = json!(10000);
    }
    let mut raw = pooled(raw, 100);
    raw["production"]["routing"]["transfer_pool"]["additional_resources"][0]["transfers"] =
        json!([{"from":"cell-c", "to":"cell-b", "milliseconds":100}]);
    raw["production"]["routing"]["transfer"]["transfers"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let program = SewProgram::build(&pattern, &serde_json::from_value(raw).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    // C must unload by 3300 and A by 5300, forcing one copy per eligible first cell. C reaches
    // B at 3400 and finishes at 6200; A arrives at 15300 and finishes B's next operation at 17600.
    assert_eq!(route.selected.makespan_milliseconds, 17600);
    assert_eq!(route.selected.transfer_milliseconds, 10100);
    assert_eq!(program.stitches.len(), 100);
    assert!(route.baseline_replaced && route.search_complete);
    assert!(route.lower_bound_makespan_milliseconds <= 17600);
    assert_eq!(route.selected.transfers.len(), 2);
    for row in &route.selected.transfers {
        let (carrier, duration) = match row.from.as_str() {
            "cell-a" => ("handoff-worker", 10000),
            "cell-c" => ("second-mover", 100),
            other => panic!("unexpected actual source cell {other}"),
        };
        assert_eq!(row.to, "cell-b");
        assert_eq!(row.resource.as_deref(), Some(carrier));
        assert_eq!(row.finish_milliseconds - row.start_milliseconds, duration);
    }
}

#[test]
fn carrier_calendars_admit_whole_handoffs_and_replace_an_unavailable_primary_seed() {
    let (pattern, mut raw) = fixture(1);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let mut raw = pooled(raw, 10000);
    raw["production"]["routing"]["transfer"]["available_until_milliseconds"] = json!(15299);
    raw["production"]["routing"]["transfer_pool"]["additional_resources"][0]["available_until_milliseconds"] =
        json!(27000);
    let raw = availability_calendars(
        raw,
        json!({
            "handoff-worker":[{"start_milliseconds":0,"end_milliseconds":15299}],
            "second-mover":[{"start_milliseconds":0,"end_milliseconds":15299},
                {"start_milliseconds":17000,"end_milliseconds":27000}]
        }),
    );
    let plan = build(&pattern, raw.clone()).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.baseline_replaced && route.search_complete);
    assert_eq!(route.selected.makespan_milliseconds, 29800);
    let handoff = &route.selected.transfers[0];
    assert_eq!(handoff.resource.as_deref(), Some("second-mover"));
    assert_eq!(
        (handoff.start_milliseconds, handoff.finish_milliseconds),
        (17000, 27000)
    );
    assert_eq!(
        serde_json::to_value(route.availability_calendars.as_ref().unwrap()).unwrap(),
        raw["production"]["routing"]["availability_calendars"]
    );
    let mut short = raw;
    short["production"]["routing"]["availability_calendars"]["resources"]["second-mover"][1]["end_milliseconds"] =
        json!(26999);
    assert_eq!(
        build(&pattern, short).unwrap_err().code,
        RefusalCode::NotConverged
    );
}

#[test]
fn multiple_movers_still_respect_shared_finite_cell_buffer_capacity() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let raw = pooled(raw, 10000);
    for (capacity, finish) in [(1, 27600), (2, 21900)] {
        let program = SewProgram::build(
            &pattern,
            &serde_json::from_value(bounded(raw.clone(), capacity)).unwrap(),
        )
        .unwrap();
        let route = program
            .plan
            .production
            .as_ref()
            .unwrap()
            .routing
            .as_ref()
            .unwrap();
        assert_eq!(route.selected.makespan_milliseconds, finish);
        assert_eq!(program.stitches.len(), 120);
        let slots = route.bounded_staging.as_ref().unwrap();
        for cell in ["cell-a", "cell-b"] {
            assert_eq!(slots.selected.peak_reserved_slots[cell], capacity);
            assert_eq!(slots.selected.final_reserved_slots[cell], 0);
        }
        let mut transfers: Vec<_> = route.selected.transfers.iter().collect();
        transfers.sort_unstable_by_key(|row| row.start_milliseconds);
        assert_eq!(transfers.len(), 2);
        assert_eq!(
            transfers[0].finish_milliseconds <= transfers[1].start_milliseconds,
            capacity == 1
        );
        assert_eq!(
            serde_json::to_value(&program).unwrap(),
            serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap())
                .unwrap()
        );
    }
}

#[test]
fn independent_movers_do_not_duplicate_or_release_a_shared_machine_attendant() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    let raw = attending_labor(pooled(raw, 10000), &[&["cell-a", "cell-b"]], 0);
    let plan = build(&pattern, raw).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert_eq!(route.selected.makespan_milliseconds, 21900);
    let labor = route.attending_labor.as_ref().unwrap();
    assert_eq!(labor.selected.steps.len(), 4);
    assert_eq!(labor.selected.attended_milliseconds, 14700);
    assert_eq!(labor.selected.travel_milliseconds, 0);
    assert_eq!(labor.selected.waiting_milliseconds, 7200);
    assert!(labor.transfer.is_none() && labor.selected.transfers.is_none());
    assert!(
        labor
            .selected
            .steps
            .iter()
            .all(|row| row.worker == "worker-0")
    );
    assert!(
        labor
            .selected
            .steps
            .windows(2)
            .all(|pair| { pair[0].finish_milliseconds <= pair[1].departure_milliseconds })
    );
    assert_eq!(
        route
            .selected
            .operations
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        labor
            .selected
            .steps
            .iter()
            .map(|row| row.operation.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn pooled_handoffs_preserve_retained_fixture_lifetimes_shared_labor_and_finite_buffers() {
    let (pattern, raw) = retained_fixtures(1, Some(2));
    let raw = bounded(
        attending_labor(pooled(raw, 100), &[&["cell-a", "cell-b"]], 0),
        1,
    );
    let program = SewProgram::build(&pattern, &serde_json::from_value(raw).unwrap()).unwrap();
    let route = program
        .plan
        .production
        .as_ref()
        .unwrap()
        .routing
        .as_ref()
        .unwrap();
    // A retains its sole jig through both complete handoffs and the B operation. Faster movers
    // cannot manufacture another jig, release the attending worker during feed, or skip unloading.
    assert_eq!(route.baseline.makespan_milliseconds, 41100);
    assert_eq!(route.selected.makespan_milliseconds, 38700);
    assert_eq!(route.selected.operations.len(), 6);
    assert_eq!(route.selected.transfers.len(), 4);
    assert_eq!(route.selected.transfer_milliseconds, 400);
    assert_eq!(program.stitches.len(), 200);
    let fixtures = route.workholding.as_ref().unwrap();
    for (cell, expected) in [
        ("cell-a", [(0, 17600), (17600, 38700)]),
        ("cell-b", [(5400, 8200), (27000, 29300)]),
    ] {
        let mut intervals: Vec<_> = fixtures
            .selected
            .holds
            .iter()
            .filter(|hold| hold.cell == cell)
            .map(|hold| (hold.acquired_at_milliseconds, hold.released_at_milliseconds))
            .collect();
        intervals.sort_unstable();
        assert_eq!(intervals, expected);
        assert_eq!(fixtures.selected.local_peak_occupancy[cell]["jig"], 1);
        assert_eq!(fixtures.selected.local_final_occupancy[cell]["jig"], 0);
        let slots = &route.bounded_staging.as_ref().unwrap().selected;
        assert_eq!(slots.peak_reserved_slots[cell], 1);
        assert_eq!(slots.final_reserved_slots[cell], 0);
    }
    assert_eq!(fixtures.selected.shared_peak_occupancy["common-jigs"], 2);
    assert_eq!(fixtures.selected.shared_final_occupancy["common-jigs"], 0);
    let labor = &route.attending_labor.as_ref().unwrap().selected;
    assert_eq!(labor.steps.len(), 6);
    assert!(
        labor
            .steps
            .windows(2)
            .all(|pair| { pair[0].finish_milliseconds <= pair[1].departure_milliseconds })
    );
    assert!(route.selected.transfers.iter().all(|row| {
        row.resource.as_deref() == Some("second-mover")
            && row.finish_milliseconds - row.start_milliseconds == 100
    }));
    assert_eq!(
        serde_json::to_value(&program).unwrap(),
        serde_json::to_value(SewProgram::build(&pattern, &program.plan.options).unwrap()).unwrap()
    );
}

#[test]
fn a_transfer_search_limit_retains_the_complete_primary_seed() {
    let (pattern, mut raw) = fixture(2);
    raw["production"]["routing"]["transfer"]["transfers"][0]["milliseconds"] = json!(10000);
    raw["production"]["routing"]["max_search_nodes"] = json!(4);
    let plan = build(&pattern, pooled(raw, 10000)).unwrap();
    let route = plan.production.as_ref().unwrap().routing.as_ref().unwrap();
    assert!(route.budget_exhausted && !route.search_complete && !route.optimality_proven);
    assert_eq!((route.search_nodes, route.work_used), (4, 12));
    assert_eq!(route.selected.makespan_milliseconds, 27600);
    assert_eq!(route.selected.operations.len(), 4);
    assert_eq!(route.selected.transfers.len(), 2);
    assert!(
        route
            .selected
            .transfers
            .iter()
            .all(|row| { row.resource.as_deref() == Some("handoff-worker") })
    );
    assert_eq!(
        serde_json::to_value(&route.baseline).unwrap(),
        serde_json::to_value(&route.selected).unwrap()
    );
}

#[test]
fn transfer_pools_require_own_sources_distinct_resources_and_supported_edges() {
    let (pattern, raw) = fixture(1);
    let valid = pooled(raw, 700);
    assert!(build(&pattern, valid.clone()).is_ok());
    let prefix = "/production/routing/transfer_pool";
    for (field, value) in [
        ("model", json!("unqualified_parallel_transfers/1")),
        ("method", json!("")),
        ("source/reference", json!("")),
        ("allow_estimates", json!(false)),
        ("additional_resources/0/id", json!("handoff-worker")),
        ("additional_resources/0/id", json!("cell-a")),
        ("additional_resources/0/id", json!("")),
        (
            "additional_resources/0/model",
            json!("attended_source_to_destination_handoffs/1"),
        ),
        ("additional_resources/0/source/note", json!("")),
        ("additional_resources/0/allow_estimates", json!(false)),
        (
            "additional_resources/0/available_at_milliseconds",
            json!(86400001),
        ),
        ("additional_resources/0/transfers", json!([])),
        ("additional_resources/0/transfers/0/to", json!("cell-a")),
        (
            "additional_resources/0/transfers/0/from",
            json!("unknown-cell"),
        ),
        (
            "additional_resources/0/transfers/0/milliseconds",
            json!(86400001),
        ),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(&format!("{prefix}/{field}")).unwrap() = value;
        assert_eq!(
            build(&pattern, invalid).unwrap_err().code,
            RefusalCode::InvalidDocument,
            "{field}"
        );
    }
    for count in [0, 8] {
        let mut invalid = valid.clone();
        let extras = (0..count)
            .map(|index| {
                let mut extra =
                    valid["production"]["routing"]["transfer_pool"]["additional_resources"][0]
                        .clone();
                extra["id"] = json!(format!("extra-{index}"));
                extra
            })
            .collect::<Vec<_>>();
        invalid["production"]["routing"]["transfer_pool"]["additional_resources"] = json!(extras);
        assert!(
            build(&pattern, invalid).is_err(),
            "{count} additional carriers"
        );
    }
    let mut duplicate = valid.clone();
    let edge =
        duplicate["production"]["routing"]["transfer_pool"]["additional_resources"][0]["transfers"]
            [0]
        .clone();
    duplicate["production"]["routing"]["transfer_pool"]["additional_resources"][0]["transfers"] =
        json!([edge.clone(), edge]);
    assert!(build(&pattern, duplicate).is_err());
    let mut unqualified_primary = valid.clone();
    unqualified_primary["production"]["routing"]["transfer"]["transfers"] = json!([]);
    assert!(build(&pattern, unqualified_primary).is_err());
    let mut missing_consent = valid.clone();
    missing_consent["production"]["routing"]["transfer_pool"]
        .as_object_mut()
        .unwrap()
        .remove("allow_estimates");
    assert!(build(&pattern, missing_consent).is_err());

    let labor = attending_labor(valid, &[&["cell-a"], &["cell-b"]], 0);
    assert!(build(&pattern, labor.clone()).is_ok());
    let mut collision = labor.clone();
    collision["production"]["routing"]["transfer_pool"]["additional_resources"][0]["id"] =
        json!("worker-0");
    assert!(build(&pattern, collision).is_err());
    let mut owner = labor.clone();
    owner["production"]["routing"]["transfer_pool"]["additional_resources"][0]["attending_worker"] =
        json!("worker-0");
    assert!(build(&pattern, owner).is_err());
    assert!(build(&pattern, worker_owned_transfer(labor, 0, 0)).is_err());
}

#[test]
fn absent_transfer_pool_keeps_the_single_resource_wire_contract() {
    let (pattern, raw) = fixture(2);
    let legacy = serde_json::to_value(build(&pattern, raw.clone()).unwrap()).unwrap();
    let route = &legacy["production"]["routing"];
    assert_eq!(route["schema"], "ftx-sewing-routing/1");
    assert!(route.get("transfer_pool").is_none());
    for timeline in ["baseline", "selected"] {
        assert!(
            route[timeline]["transfers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| { row.get("resource").is_none() })
        );
    }
    let mut null = raw;
    null["production"]["routing"]["transfer_pool"] = Value::Null;
    assert_eq!(
        legacy,
        serde_json::to_value(build(&pattern, null).unwrap()).unwrap()
    );
}
