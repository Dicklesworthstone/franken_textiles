//! Actual native commands and portable adapters consume one complete production plan and quantity.
//! All source fixtures are synthetic; these checks establish software integration only.

use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const PATTERN: &str =
    include_str!("../../../tests/fixtures/materials/synthetic-sewing-pattern.json");
const OPTIONS: &str = include_str!("../../../examples/sewing-production-options.json");
const WORKHOLDING: &str = include_str!("../../../examples/sewing-workholding-options.json");
const ACCESS: &str = include_str!("../../../examples/sewing-access-options.json");
const HANDLING: &str = include_str!("../../../examples/sewing-handling-options.json");
const PARALLEL: &str = include_str!("../../../examples/sewing-parallel-options.json");
const HETEROGENEOUS: &str = include_str!("../../../examples/sewing-heterogeneous-options.json");
const TIMED_SELECTION: &str =
    include_str!("../../../tests/fixtures/materials/synthetic-sewing-timed-selection.json");
static NEXT: AtomicU64 = AtomicU64::new(0);

fn workspace() -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "ftx-sewing-production-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&directory).unwrap();
    directory
}

fn run(main: bool, directory: &Path, action: &str, pattern: &str, request: &str) -> Value {
    let mut command = Command::new(if main {
        env!("CARGO_BIN_EXE_ftx")
    } else {
        env!("CARGO_BIN_EXE_ftx-materials")
    });
    command.current_dir(directory);
    if main {
        command.args(["--json", "materials"]);
    }
    let output = command.args([action, pattern, request]).output().unwrap();
    assert!(
        output.status.success(),
        "{main}/{action}: {} / {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    report.get("result").unwrap_or(&report).clone()
}

fn portable(text: String) -> Value {
    serde_json::from_str(&text).unwrap()
}

fn refresh_shared_cell_locks(options: &mut Value) {
    let typed: ftx_export::sewing::SewOptions = serde_json::from_value(options.clone()).unwrap();
    let locks: std::collections::BTreeMap<_, _> = typed
        .production
        .as_ref()
        .unwrap()
        .parallel
        .as_ref()
        .unwrap()
        .cells
        .iter()
        .map(|cell| {
            (
                cell.id.clone(),
                ftx_export::sewing::production::parallel::operator::cell_sha256(cell, &typed)
                    .unwrap(),
            )
        })
        .collect();
    options["production"]["parallel"]["shared_operator"]["cells"] = json!(locks);
    if options["production"]["parallel"]["shared_workholding"].is_object() {
        options["production"]["parallel"]["shared_workholding"]["cells"] = json!(locks);
    }
}

fn shared_operator_options(windowed: bool) -> Value {
    let mut options: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    let parallel = &mut options["production"]["parallel"];
    parallel["time_basis"] = json!("ceil_operation_feed_milliseconds/1");
    parallel["independence"] = json!("independent_machines_and_fixtures_shared_operator/1");
    parallel["max_search_nodes"] = json!(60000);
    if windowed {
        parallel["cells"][0]["available_until_milliseconds"] = json!(9899);
        parallel["cells"][1]["available_until_milliseconds"] = json!(11104);
    }
    parallel["shared_operator"] = json!({
        "model":"exclusive_setup_handling_autonomous_feed/1","operator":"synthetic-worker",
        "available_at_milliseconds":0,"available_until_milliseconds":if windowed {11104} else {50000},
        "cells":{},"initial_arrival_milliseconds":{"cell-a":0,"cell-b":0},
        "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":0},
            {"from":"cell-b","to":"cell-a","milliseconds":0}],"max_search_nodes":40000,
        "source":{"reference":"test:portable-shared-operator","accessed_on":"2026-10-27",
            "note":"Invented one-worker protocol, zero travel and unattended feed; no measured machine claim"},
        "method":"Nonpreemptive travel, handling and setup followed by qualified unattended feed; safe waiting explicitly assumed",
        "evidence":"estimate","allow_estimates":true
    });
    refresh_shared_cell_locks(&mut options);
    options
}

fn routed_specialist_options() -> Value {
    let mut options: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    let mut cells = options["production"]["parallel"]["cells"].clone();
    for (cell, operation) in cells
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(["join", "reinforce"])
    {
        for key in ["recipes", "qualification_refs"] {
            cell["configuration"][key]
                .as_object_mut()
                .unwrap()
                .retain(|id, _| id == operation);
        }
        let admitted: Vec<_> = cell["configuration"]["qualification_refs"][operation]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["id"].clone())
            .collect();
        cell["configuration"]["qualifications"]
            .as_array_mut()
            .unwrap()
            .retain(|q| admitted.contains(&q["id"]));
        for key in [
            "qualifications",
            "initial_milliseconds",
            "final_milliseconds",
        ] {
            cell["handling"][key]
                .as_object_mut()
                .unwrap()
                .retain(|id, _| id == operation);
        }
        cell["handling"]["transitions"] = json!([]);
        cell["handling"]["method"] = json!(
            "Load and unload every separate routed operation; no retained garment or fixture"
        );
        cell.as_object_mut().unwrap().remove("workholding");
    }
    let source = json!({"reference":"test:native-specialist-route","accessed_on":"2026-10-27",
        "note":"Synthetic complete handoffs and independent attended cells; no physical process validation"});
    options["qualifications"] = json!([]);
    options["consumables"]["production_copies"] = json!(2);
    options["production"] = json!({"production_copies":2,
        "ordering":{"objective":"minimize_setup_changes","max_search_nodes":1},
        "routing":{"model":"fixed_operation_route/1","objective":"minimize_makespan",
            "time_basis":"ceil_operation_feed_milliseconds/1","protocol":"unloaded_between_operations/1",
            "independence":"independent_attended_cells_and_transfer_resource/1",
            "max_search_nodes":10000,"staging_capacity":2,"cells":cells,"cell_locks":{},
            "route":[{"operation":"join","cell":"cell-a"},{"operation":"reinforce","cell":"cell-b"}],
            "transfer":{"id":"transfer-worker","model":"serialized_unloaded_handoffs/1",
                "available_at_milliseconds":0,"transfers":[{"from":"cell-a","to":"cell-b","milliseconds":700}],
                "source":source,"method":"Position, pick up, move, deposit and return ready; outside cell loading and unloading",
                "evidence":"estimate","allow_estimates":true},
            "source":source,"method":"Dedicated attending worker per machine; sufficient staging at every cell; separate handoff worker",
            "evidence":"estimate","allow_estimates":true}});
    refresh_routed_locks(&mut options);
    options
}

fn refresh_routed_locks(options: &mut Value) {
    let typed: ftx_export::sewing::SewOptions = serde_json::from_value(options.clone()).unwrap();
    let locks: std::collections::BTreeMap<_, _> = typed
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
                ftx_export::sewing::production::parallel::operator::cell_sha256(cell, &typed)
                    .unwrap(),
            )
        })
        .collect();
    options["production"]["routing"]["cell_locks"] = json!(locks);
}

fn calendar_order_options() -> Value {
    let mut options: Value = serde_json::from_str(PARALLEL).unwrap();
    options["production"]["production_copies"] = json!(1);
    options["passes"][0]["stitches_per_minute"] = json!(1000.0);
    options["passes"][1]["after"] = json!([]);
    options["production"]["workholding"] = Value::Null;
    let parallel = &mut options["production"]["parallel"];
    parallel["time_basis"] = json!("ceil_operation_feed_milliseconds/1");
    parallel["availability_calendars"] = json!({
        "model":"nonpreemptive_resource_windows/1", "resources":{
            "cell-a":[{"start_milliseconds":0,"end_milliseconds":4000},
                {"start_milliseconds":10000,"end_milliseconds":12400}],
            "cell-b":[{"start_milliseconds":0,"end_milliseconds":0}]},
        "source":{"reference":"test:calendar-order-native-replay","accessed_on":"2026-11-23",
            "note":"Synthetic source-qualified windows and retained fixture state; no physical measurement"},
        "method":"Nonpreemptive complete phases with explicitly retained setup between openings",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    for cell in parallel["cells"].as_array_mut().unwrap() {
        cell["workholding"] = Value::Null;
        for transition in cell["ordering"]["setup_times"]["transitions"]
            .as_array_mut()
            .unwrap()
        {
            transition["milliseconds"] = json!(0);
        }
        for key in ["initial_milliseconds", "final_milliseconds"] {
            for value in cell["handling"][key].as_object_mut().unwrap().values_mut() {
                *value = json!(0);
            }
        }
        for transition in cell["handling"]["transitions"].as_array_mut().unwrap() {
            transition["milliseconds"] = json!(0);
        }
    }
    options
}

#[test]
fn independent_cell_calendar_order_search_reaches_native_and_portable_stitches() {
    let options = calendar_order_options();
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let report = &plan["production"]["parallel"];
    assert_eq!(
        report["calendar_order_scope"],
        "bounded_calendar_order_search/1"
    );
    assert_eq!(report["selected"]["makespan_milliseconds"], 12400);
    assert_eq!(report["optimality_proven"], true);
    let ordering = &report["selected"]["cells"][0]["schedule"]["ordering"];
    assert_eq!(ordering["selected_order"], json!(["0/reinforce", "0/join"]));
    assert!(ordering["calendar_timing"]["serial_incumbent_finish_milliseconds"].is_null());
    assert_eq!(
        ordering["calendar_timing"]["selected_finish_milliseconds"],
        12400
    );
    let stitches = program["stitches"].as_array().unwrap();
    assert_eq!(stitches.len(), 80);
    assert!(stitches[..40].iter().all(|step| step["operation"] == 1));
    assert!(stitches[40..].iter().all(|step| step["operation"] == 0));
    let replay = plan["options"].to_string();
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &replay).unwrap()),
        *plan
    );
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &replay).unwrap()),
        program
    );
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), &text).unwrap();
    fs::write(directory.join("replay.json"), &replay).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "replay.json"
            ),
            program
        );
    }
}

#[test]
fn shared_operator_calendar_order_search_reaches_native_portable_stitches_and_studies() {
    let mut options = calendar_order_options();
    let parallel = &mut options["production"]["parallel"];
    let calendars = parallel
        .as_object_mut()
        .unwrap()
        .remove("availability_calendars")
        .unwrap();
    parallel["independence"] = json!("independent_machines_and_fixtures_shared_operator/1");
    parallel["max_search_nodes"] = json!(60000);
    parallel["shared_operator"] = json!({
        "model":"exclusive_setup_handling_autonomous_feed/1","operator":"synthetic-worker",
        "available_at_milliseconds":0,"available_until_milliseconds":12400,
        "availability_calendars":calendars,
        "cells":{},"initial_arrival_milliseconds":{"cell-a":0,"cell-b":0},
        "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":0},
            {"from":"cell-b","to":"cell-a","milliseconds":0}],"max_search_nodes":40000,
        "source":{"reference":"test:joint-calendar-order-native-replay","accessed_on":"2026-11-24",
            "note":"Synthetic zero attendance and travel with explicitly qualified autonomous feed; no physical validation"},
        "method":"Nonpreemptive travel and attendance; retain setup and garment state through cell closures",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    refresh_shared_cell_locks(&mut options);
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let parallel = &plan["production"]["parallel"];
    assert_eq!(parallel["schema"], "ftx-sewing-parallel/12");
    assert_eq!(
        parallel["shared_operator"]["schema"],
        "ftx-sewing-shared-operator/3"
    );
    assert_eq!(
        parallel["shared_operator"]["serial_order_scope"],
        "bounded_joint_operation_order_search/1"
    );
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 12400);
    assert_eq!(parallel["shared_operator"]["search_complete"], true);
    assert_eq!(parallel["shared_operator"]["baseline_replaced"], true);
    assert_eq!(
        parallel["selected"]["cells"][0]["schedule"]["ordering"]["selected_order"],
        json!(["0/reinforce", "0/join"])
    );
    let stitches = program["stitches"].as_array().unwrap();
    assert_eq!(stitches.len(), 80);
    assert!(stitches[..40].iter().all(|step| step["operation"] == 1));
    assert!(stitches[40..].iter().all(|step| step["operation"] == 0));
    let replay = plan["options"].to_string();
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &replay).unwrap()),
        *plan
    );
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &replay).unwrap()),
        program
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"joint-order","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing":options,
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &report["alternatives"][0];
    let bound = row["binding"]["result"]["pattern_json"].as_str().unwrap();
    let rebound = portable(ftx_wasm::manufacturing::sew_plan(bound, &text).unwrap());
    assert_eq!(row["sewing"]["result"], rebound);
    assert_eq!(
        rebound["production"]["parallel"]["shared_operator"],
        parallel["shared_operator"]
    );
    assert_eq!(row["metrics"]["sewing_parallel_makespan_seconds"], 12.4);
    assert_eq!(report["comparison"]["frontier"], json!(["joint-order"]));
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), &text).unwrap();
    fs::write(directory.join("replay.json"), &replay).unwrap();
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "replay.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
}

#[test]
fn copy_deadlines_replay_exact_native_and_portable_plans_and_refusals() {
    let mut options = routed_specialist_options();
    options["production"]["routing"]["copy_windows"] = json!({
        "model":"explicit_copy_release_and_completion/1",
        "copies":[{"copy":1,"available_at_milliseconds":0,"complete_by_milliseconds":8134},
            {"copy":0,"available_at_milliseconds":6000,"complete_by_milliseconds":20000}],
        "source":{"reference":"test:native-copy-deadlines","accessed_on":"2026-11-08",
            "note":"Invented unloaded arrivals and authored deadlines, not measured factory evidence"},
        "method":"Synthetic availability and unloaded waiting at every first-cell choice before loading",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    let text = options.to_string();
    let program_text = ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap();
    let program = portable(program_text.clone());
    let plan = &program["plan"];
    let windows = &plan["production"]["routing"]["copy_windows"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/31");
    assert_eq!(windows["schema"], "ftx-sewing-copy-windows/1");
    assert_eq!(
        windows["policy"],
        options["production"]["routing"]["copy_windows"]
    );
    for schedule in ["baseline", "selected"] {
        let rows = windows[schedule].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["copy"], 0);
        assert!(rows[0]["loading_start_milliseconds"].as_u64().unwrap() >= 6000);
        assert_eq!(rows[1]["copy"], 1);
        assert_eq!(rows[1]["finish_milliseconds"], 8134);
        assert_eq!(rows[1]["deadline_slack_milliseconds"], 0);
    }
    let replay = plan["options"].to_string();
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &replay).unwrap()),
        *plan
    );
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &replay).unwrap()),
        program
    );
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), &text).unwrap();
    fs::write(directory.join("replay.json"), &replay).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "replay.json"
            ),
            program
        );
    }
    for (index, (release, deadline)) in [(6000, 5999), (0, 0)].into_iter().enumerate() {
        let mut invalid = options.clone();
        invalid["production"]["routing"]["copy_windows"]["copies"][1]["available_at_milliseconds"] =
            json!(release);
        invalid["production"]["routing"]["copy_windows"]["copies"][1]["complete_by_milliseconds"] =
            json!(deadline);
        let invalid_text = invalid.to_string();
        let file = format!("invalid-{index}.json");
        fs::write(directory.join(&file), &invalid_text).unwrap();
        let refusal = ftx_wasm::manufacturing::sew_plan(PATTERN, &invalid_text).unwrap_err();
        assert_eq!(
            refusal.code,
            if index == 0 {
                ftx_core::RefusalCode::InvalidDocument
            } else {
                ftx_core::RefusalCode::NotConverged
            }
        );
        assert_eq!(
            ftx_wasm::manufacturing::sew_stitches(PATTERN, &invalid_text).unwrap_err(),
            refusal
        );
        for main in [false, true] {
            for action in ["sew-plan", "sew-stitches"] {
                let mut command = Command::new(if main {
                    env!("CARGO_BIN_EXE_ftx")
                } else {
                    env!("CARGO_BIN_EXE_ftx-materials")
                });
                command.current_dir(&directory);
                if main {
                    command.args(["--json", "materials"]);
                }
                let output = command
                    .args([action, "pattern.json", &file])
                    .output()
                    .unwrap();
                assert_eq!(output.status.code(), Some(if main { 3 } else { 2 }));
                let response: Value =
                    serde_json::from_slice(if main { &output.stdout } else { &output.stderr })
                        .unwrap();
                assert_eq!(response["refusal"], json!(refusal));
                assert!(response.get("result").is_none());
            }
        }
        assert_eq!(
            fs::read_to_string(directory.join(file)).unwrap(),
            invalid_text
        );
    }
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        PATTERN
    );
    assert_eq!(
        fs::read_to_string(directory.join("options.json")).unwrap(),
        text
    );
    assert_eq!(
        fs::read_to_string(directory.join("replay.json")).unwrap(),
        replay
    );
    if let Some(capture) = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY") {
        use std::io::Write;
        let capture = PathBuf::from(capture).join("copy-windows");
        fs::create_dir_all(&capture).unwrap();
        for (name, text) in [
            ("pattern.json", PATTERN.to_owned()),
            ("options.json", text),
            ("program.json", program_text),
        ] {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(capture.join(name))
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        }
    }
}

#[test]
fn per_cell_staging_capacities_replay_complete_jobs_through_native_and_portable_commands() {
    let directory = workspace();
    let mut options = routed_specialist_options();
    let route = &mut options["production"]["routing"];
    route["cells"][0]["available_until_milliseconds"] = json!(9600);
    route["transfer"]["available_at_milliseconds"] = json!(20000);
    route["staging_capacity"] = json!(1);
    route["bounded_staging"] = json!({
        "model":"finite_unloaded_cell_buffers/1",
        "cell_capacities":{"cell-a":2,"cell-b":1},
        "source":{"reference":"test:portable-per-cell-buffers","accessed_on":"2026-11-11",
            "note":"Invented finite storage and arrival boundaries; no measured factory claim"},
        "method":"Two source slots and one destination slot with first-load entry and final-unload exit; independent handoffs reserve both cells throughout movement",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    refresh_routed_locks(&mut options);
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let routing = &plan["production"]["routing"];
    let slots = &routing["bounded_staging"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/33");
    assert_eq!(slots["schema"], "ftx-sewing-routing-staging/3");
    assert_eq!(slots["cell_capacities"], json!({"cell-a":2,"cell-b":1}));
    assert_eq!(
        slots["selected"]["peak_reserved_slots"],
        json!({"cell-a":2,"cell-b":1})
    );
    assert_eq!(
        slots["selected"]["final_reserved_slots"],
        json!({"cell-a":0,"cell-b":0})
    );
    assert_eq!(
        routing["selected"]["operations"].as_array().unwrap().len(),
        4
    );
    assert_eq!(program["stitches"].as_array().unwrap().len(), 120);
    let replay = plan["options"].to_string();
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &replay).unwrap()),
        *plan
    );
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &replay).unwrap()),
        program
    );
    for (name, content) in [
        ("pattern.json", PATTERN),
        ("options.json", text.as_str()),
        ("replay.json", replay.as_str()),
    ] {
        fs::write(directory.join(name), content).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "replay.json"
            ),
            program
        );
    }
    options["production"]["routing"]["bounded_staging"]["cell_capacities"] = json!({"cell-a":2});
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &options.to_string()).is_err());
}

#[test]
fn qualified_carrier_pools_replay_actual_stitches_and_material_studies_through_both_commands() {
    let directory = workspace();
    let mut options = routed_specialist_options();
    let source = json!({"reference":"test:portable-qualified-carrier-pool","accessed_on":"2026-11-06",
        "note":"Invented source-qualified ownership, travel and carrier phases; no measured factory claim"});
    let route = &mut options["production"]["routing"];
    route["independence"] = json!("shared_attending_workers_and_qualified_transfer_resources/1");
    route["attending_labor"] = json!({
        "model":"exclusive_full_operation_attendance/1", "cells":route["cell_locks"],
        "workers":[{"id":"attendant", "cells":["cell-a","cell-b"], "available_at_milliseconds":0,
            "initial_arrival_milliseconds":{"cell-a":0,"cell-b":0},
            "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":500},
                {"from":"cell-b","to":"cell-a","milliseconds":500}]}],
        "source":source, "method":"Synthetic whole-operation attendance and named carriage share one person's exclusive clock, location and complete empty travel",
        "evidence":"estimate", "allow_estimates":true
    });
    let mut carrier = route["transfer"].clone();
    carrier["id"] = json!("attended-carrier");
    carrier["model"] = json!("attended_source_to_destination_handoffs/1");
    carrier["attending_worker"] = json!("attendant");
    carrier["source"] = source.clone();
    carrier["method"] = json!(
        "Synthetic unloaded pickup through complete destination deposit; empty approach is separate and no return is included"
    );
    route["transfer"]["available_until_milliseconds"] = json!(0);
    route["transfer_pool"] = json!({
        "model":"qualified_unloaded_transfer_resources/1", "additional_resources":[carrier],
        "source":source, "method":"Synthetic independently staffed primary carrier and explicitly attending-owned alternative; the named owner remains the same physical worker",
        "evidence":"estimate", "allow_estimates":true
    });
    route["staging_capacity"] = json!(1);
    route["bounded_staging"] = json!({
        "model":"finite_unloaded_cell_buffers/1", "source":source,
        "method":"Synthetic full independent-handoff buffer reservations and actual named-owner pickup/deposit boundaries; first loading enters and final unloading exits",
        "evidence":"estimate", "allow_estimates":true
    });
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let routing = &plan["production"]["routing"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/29");
    assert_eq!(routing["baseline_replaced"], true);
    assert_eq!(
        routing["selected"]["operations"].as_array().unwrap().len(),
        4
    );
    assert_eq!(
        routing["selected"]["transfers"].as_array().unwrap().len(),
        2
    );
    assert!(
        routing["selected"]["transfers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["resource"] == "attended-carrier")
    );
    assert_eq!(
        routing["attending_labor"]["selected"]["transfer_milliseconds"],
        1400
    );
    assert_eq!(
        routing["attending_labor"]["selected"]["worker_usage"][0]["handoffs"],
        2
    );
    assert_eq!(
        routing["bounded_staging"]["handoff_reservations"],
        "selected_carrier_source_boundaries/1"
    );
    assert_eq!(plan["hardware_execution_authorized"], false);
    let replay = plan["options"].to_string();
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &replay).unwrap()),
        *plan
    );
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &replay).unwrap()),
        program
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"qualified-carriers","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}], "sewing":options,
        "comparison":{"basis":"nominal", "required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let alternative = &report["alternatives"][0];
    let bound = alternative["binding"]["result"]["pattern_json"]
        .as_str()
        .unwrap();
    let bound_plan = portable(ftx_wasm::manufacturing::sew_plan(bound, &text).unwrap());
    assert_eq!(alternative["sewing"]["result"], bound_plan);
    assert_eq!(
        alternative["metrics"]["sewing_parallel_makespan_seconds"],
        routing["selected"]["makespan_milliseconds"]
            .as_u64()
            .unwrap() as f64
            / 1000.0
    );
    assert_eq!(
        report["comparison"]["frontier"],
        json!(["qualified-carriers"])
    );
    for (name, content) in [
        ("pattern.json", PATTERN.to_string()),
        ("options.json", text.clone()),
        ("replay.json", replay),
        ("study.json", study.to_string()),
    ] {
        fs::write(directory.join(name), content).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "replay.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
    let mut invalid = options;
    invalid["production"]["routing"]["transfer_pool"]["additional_resources"][0]["attending_worker"] =
        json!("unqualified-person");
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &invalid.to_string()).is_err());
    assert!(ftx_wasm::manufacturing::sew_stitches(PATTERN, &invalid.to_string()).is_err());
    if let Some(capture) = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY") {
        let capture = PathBuf::from(capture).join("qualified-carrier-pool");
        fs::create_dir_all(&capture).unwrap();
        for (name, content) in [
            ("pattern.json", PATTERN.to_string()),
            ("options.json", text),
            ("program.json", program.to_string()),
            ("study-request.json", study.to_string()),
            ("study-result.json", report.to_string()),
        ] {
            fs::write(capture.join(name), content).unwrap();
        }
    }
}

fn eligible_route_options(windowed: bool) -> Value {
    let mut options = routed_specialist_options();
    let original: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    let route = &mut options["production"]["routing"];
    route["model"] = json!("eligible_operation_route/1");
    route["route"][0]["eligible_cells"] = json!(["cell-a", "cell-b"]);
    route["route"][1]["eligible_cells"] = json!(["cell-b"]);
    // Cell A still qualifies only join. Cell B independently qualifies either original pass.
    route["cells"][1] = original["production"]["parallel"]["cells"][1].clone();
    route["cells"][1]
        .as_object_mut()
        .unwrap()
        .remove("workholding");
    route["cells"][1]["handling"]["transitions"] = json!([]);
    route["cells"][1]["handling"]["method"] =
        json!("Load and unload every separate routed operation; no retained garment or fixture");
    if windowed {
        // A can complete one join. B can complete exactly three operations after its 5000 ms
        // release: 500 ms initial setup + 3 * (100 load + 1334 feed + 200 unload).
        route["cells"][0]["available_until_milliseconds"] = json!(5300);
        route["cells"][1]["available_at_milliseconds"] = json!(5000);
        route["cells"][1]["available_until_milliseconds"] = json!(10402);
    }
    refresh_routed_locks(&mut options);
    options
}

#[test]
fn routed_attending_workers_replay_actual_operations_through_both_native_commands() {
    for (eligible, owned_transfer) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut options = if eligible {
            eligible_route_options(false)
        } else {
            routed_specialist_options()
        };
        let route = &mut options["production"]["routing"];
        route["independence"] = json!("shared_attending_workers_and_transfer_resource/1");
        route["method"] = json!(
            "One explicitly shared attending worker and an independent unloaded-garment handoff resource"
        );
        route["attending_labor"] = json!({
            "model":"exclusive_full_operation_attendance/1",
            "cells":route["cell_locks"],
            "workers":[{"id":"synthetic-attending-worker","cells":["cell-a","cell-b"],
                "available_at_milliseconds":0,"available_until_milliseconds":50000,
                "initial_arrival_milliseconds":{"cell-a":120,"cell-b":240},
                "transfers":[{"from":"cell-a","to":"cell-b","milliseconds":300},
                    {"from":"cell-b","to":"cell-a","milliseconds":500}]}],
            "source":{"reference":"test:native-routed-attending-worker","accessed_on":"2026-10-29",
                "note":"Synthetic fully attended operations and directed travel; no measured labor claim"},
            "method":"Exclusive travel, waiting, loading, setup, feed and unloading; garment handoffs use a separate resource",
            "conditions":{},"evidence":"estimate","allow_estimates":true
        });
        if owned_transfer {
            route["independence"] =
                json!("shared_attending_workers_and_worker_owned_transfer_resource/1");
            route["method"] = json!(
                "One explicitly shared attending worker also owns the unloaded-garment transfer resource"
            );
            route["source"] = json!({
                "reference":"test:native-worker-owned-route","accessed_on":"2026-10-29",
                "note":"Synthetic explicit common worker ownership; no measured process claim"
            });
            route["transfer"]["model"] = json!("attended_source_to_destination_handoffs/1");
            route["transfer"]["attending_worker"] = json!("synthetic-attending-worker");
            route["transfer"]["source"] = json!({
                "reference":"test:native-worker-owned-handoff","accessed_on":"2026-10-29",
                "note":"Invented source-pickup through destination-deposit duration, excluding empty approach and return"
            });
            route["transfer"]["method"] = json!(
                "Source pickup, carrying and destination deposit, ending at the destination; empty approach uses the qualified worker travel table"
            );
            route["transfer"]["conditions"] = json!({});
            route["attending_labor"]["method"] = json!(
                "Exclusive empty travel, waiting and full machine attendance, plus explicit source-to-destination garment handoffs by the same worker"
            );
        }
        let program_json =
            ftx_wasm::manufacturing::sew_stitches(PATTERN, &options.to_string()).unwrap();
        let program = portable(program_json.clone());
        let plan = &program["plan"];
        let route = &plan["production"]["routing"];
        let labor = &route["attending_labor"];
        assert_eq!(
            plan["schema"],
            if owned_transfer {
                "ftx-sewing-plan/22"
            } else {
                "ftx-sewing-plan/21"
            }
        );
        assert_eq!(
            plan["production"]["schema"],
            if owned_transfer {
                "ftx-sewing-production/10"
            } else {
                "ftx-sewing-production/9"
            }
        );
        assert_eq!(
            route["schema"],
            if owned_transfer {
                "ftx-sewing-routing/5"
            } else {
                "ftx-sewing-routing/4"
            }
        );
        assert_eq!(
            labor["schema"],
            if owned_transfer {
                "ftx-sewing-attending-labor/2"
            } else {
                "ftx-sewing-attending-labor/1"
            }
        );
        assert_eq!(labor["physical_labor_validated"], false);
        assert_eq!(
            labor["policy"],
            options["production"]["routing"]["attending_labor"]
        );
        let mut prior_finish = 0;
        let mut attended = 0;
        let operations = route["selected"]["operations"].as_array().unwrap();
        let steps = labor["selected"]["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 4);
        for step in steps {
            let operation = operations
                .iter()
                .find(|op| op["id"] == step["operation"])
                .unwrap();
            assert_eq!(step["worker"], "synthetic-attending-worker");
            assert_eq!(step["cell"], operation["cell"]);
            assert_eq!(step["copy"], operation["copy"]);
            for phase in [
                "loading_start_milliseconds",
                "setup_start_milliseconds",
                "feed_start_milliseconds",
                "feed_finish_milliseconds",
                "finish_milliseconds",
            ] {
                assert_eq!(step[phase], operation[phase]);
            }
            assert!(step["departure_milliseconds"].as_u64().unwrap() >= prior_finish);
            assert!(
                step["arrival_milliseconds"].as_u64().unwrap()
                    <= step["loading_start_milliseconds"].as_u64().unwrap()
            );
            prior_finish = step["finish_milliseconds"].as_u64().unwrap();
            attended += prior_finish - step["loading_start_milliseconds"].as_u64().unwrap();
        }
        assert_eq!(labor["selected"]["attended_milliseconds"], attended);
        assert_eq!(route["selected"]["makespan_milliseconds"], prior_finish);
        if owned_transfer {
            assert_eq!(
                labor["transfer"],
                options["production"]["routing"]["transfer"]
            );
            let transfers = labor["selected"]["transfers"].as_array().unwrap();
            let handoffs = route["selected"]["transfers"].as_array().unwrap();
            assert_eq!(transfers.len(), handoffs.len());
            let mut intervals: Vec<_> = steps
                .iter()
                .map(|step| {
                    (
                        step["departure_milliseconds"].as_u64().unwrap(),
                        step["finish_milliseconds"].as_u64().unwrap(),
                    )
                })
                .collect();
            let mut transfer_total = 0;
            for movement in transfers {
                let handoff = handoffs
                    .iter()
                    .find(|handoff| {
                        let copy = handoff["copy"].as_u64().unwrap();
                        handoff["copy"] == movement["copy"]
                            && format!("{copy}/{}", handoff["from_operation"].as_str().unwrap())
                                == movement["from_operation"]
                            && format!("{copy}/{}", handoff["to_operation"].as_str().unwrap())
                                == movement["to_operation"]
                    })
                    .unwrap();
                assert_eq!(movement["worker"], "synthetic-attending-worker");
                assert_eq!(
                    movement["resource"],
                    options["production"]["routing"]["transfer"]["id"]
                );
                assert_eq!(movement["source_cell"], handoff["from"]);
                assert_eq!(movement["destination_cell"], handoff["to"]);
                assert_eq!(
                    movement["start_milliseconds"],
                    handoff["start_milliseconds"]
                );
                assert_eq!(
                    movement["finish_milliseconds"],
                    handoff["finish_milliseconds"]
                );
                let departure = movement["departure_milliseconds"].as_u64().unwrap();
                let arrival = movement["arrival_milliseconds"].as_u64().unwrap();
                let start = movement["start_milliseconds"].as_u64().unwrap();
                let finish = movement["finish_milliseconds"].as_u64().unwrap();
                assert!(departure <= arrival && arrival <= start && start <= finish);
                let predecessor = operations
                    .iter()
                    .find(|op| op["id"] == movement["from_operation"])
                    .unwrap();
                let successor = operations
                    .iter()
                    .find(|op| op["id"] == movement["to_operation"])
                    .unwrap();
                assert!(start >= predecessor["finish_milliseconds"].as_u64().unwrap());
                assert!(finish <= successor["loading_start_milliseconds"].as_u64().unwrap());
                intervals.push((departure, finish));
                transfer_total += finish - start;
            }
            intervals.sort_unstable();
            assert!(intervals.windows(2).all(|pair| pair[0].1 <= pair[1].0));
            assert_eq!(labor["selected"]["transfer_milliseconds"], transfer_total);
            assert_eq!(route["selected"]["transfer_milliseconds"], transfer_total);
            if !eligible {
                assert!(!transfers.is_empty());
            }
        }
        assert_eq!(
            portable(
                ftx_wasm::manufacturing::sew_stitches(PATTERN, &plan["options"].to_string())
                    .unwrap()
            ),
            program
        );
        let directory = workspace();
        fs::write(directory.join("pattern.json"), PATTERN).unwrap();
        fs::write(directory.join("options.json"), options.to_string()).unwrap();
        for main in [false, true] {
            assert_eq!(
                run(main, &directory, "sew-plan", "pattern.json", "options.json"),
                *plan
            );
            assert_eq!(
                run(
                    main,
                    &directory,
                    "sew-stitches",
                    "pattern.json",
                    "options.json"
                ),
                program
            );
        }
        if let Some(capture) = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY") {
            use std::io::Write;
            let capture = PathBuf::from(capture).join(match (eligible, owned_transfer) {
                (false, false) => "attending-fixed",
                (true, false) => "attending-eligible",
                (false, true) => "attending-owned-fixed",
                (true, true) => "attending-owned-eligible",
            });
            fs::create_dir_all(&capture).unwrap();
            for (name, text) in [
                ("pattern.json", PATTERN.to_owned()),
                ("options.json", options.to_string()),
                ("program.json", program_json),
            ] {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(capture.join(name))
                    .unwrap()
                    .write_all(text.as_bytes())
                    .unwrap();
            }
        }
    }
}

#[test]
fn routed_calendars_replay_complete_delayed_operations_through_native_and_portable_commands() {
    let mut options = routed_specialist_options();
    options["production"]["routing"]["availability_calendars"] = json!({
        "model":"nonpreemptive_resource_windows/1",
        "resources":{
            "cell-a":[{"start_milliseconds":0,"end_milliseconds":5299},
                {"start_milliseconds":10000,"end_milliseconds":20000}],
            "transfer-worker":[{"start_milliseconds":0,"end_milliseconds":15999},
                {"start_milliseconds":17000,"end_milliseconds":23000}]},
        "source":{"reference":"test:native-routed-calendars","accessed_on":"2026-10-29",
            "note":"Invented resource windows; no measured factory availability"},
        "method":"Complete machine operations and unloaded handoffs fit one declared window",
        "conditions":{},"evidence":"estimate","allow_estimates":true
    });
    let program_json =
        ftx_wasm::manufacturing::sew_stitches(PATTERN, &options.to_string()).unwrap();
    let program = portable(program_json.clone());
    let plan = &program["plan"];
    let routing = &plan["production"]["routing"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/23");
    assert_eq!(plan["production"]["schema"], "ftx-sewing-production/11");
    assert_eq!(routing["schema"], "ftx-sewing-routing/6");
    assert_eq!(
        routing["availability_calendars"],
        options["production"]["routing"]["availability_calendars"]
    );
    // First join: 100 load + 1000 initial setup + 4000 feed + 200 unload = 5300 ms.
    // It misses the first window by 1 ms, so the whole operation starts at 10000 ms.
    // The second join retains setup and occupies 4300 ms; neither is split across the break.
    let timeline = &routing["selected"];
    let joins: Vec<_> = timeline["operations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|operation| operation["cell"] == "cell-a")
        .collect();
    assert_eq!(joins.len(), 2);
    assert_eq!(joins[0]["loading_start_milliseconds"], 10000);
    assert_eq!(joins[0]["finish_milliseconds"], 15300);
    assert_eq!(joins[1]["loading_start_milliseconds"], 15300);
    assert_eq!(joins[1]["finish_milliseconds"], 19600);
    // The first 700 ms handoff would end at 16000, one millisecond after its own window.
    // Staging permits waiting, then a complete handoff from 17000 through 17700.
    let handoffs = timeline["transfers"].as_array().unwrap();
    assert_eq!(handoffs.len(), 2);
    assert_eq!(handoffs[0]["start_milliseconds"], 17000);
    assert_eq!(handoffs[0]["finish_milliseconds"], 17700);
    assert_eq!(timeline["makespan_milliseconds"], 21934);
    assert_eq!(timeline["scheduled_feed_milliseconds"], 10668);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 120);
    assert_eq!(
        portable(
            ftx_wasm::manufacturing::sew_stitches(PATTERN, &plan["options"].to_string()).unwrap()
        ),
        program
    );
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), options.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
    }
    if let Some(capture) = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY") {
        use std::io::Write;
        let capture = PathBuf::from(capture).join("calendar-fixed");
        fs::create_dir_all(&capture).unwrap();
        for (name, text) in [
            ("pattern.json", PATTERN.to_owned()),
            ("options.json", options.to_string()),
            ("program.json", program_json),
        ] {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(capture.join(name))
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        }
    }
}

#[test]
fn eligible_routes_replay_actual_cell_choices_yarn_and_studies_through_both_native_commands() {
    for windowed in [false, true] {
        let options = eligible_route_options(windowed);
        let program =
            portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &options.to_string()).unwrap());
        let plan = &program["plan"];
        let batch = &plan["production"];
        let route = &batch["routing"];
        let expected_intervals = if windowed { 100 } else { 80 };
        let expected_length = if windowed { 1.9 } else { 1.6 };
        let expected_completion = if windowed { 10402 } else { 7036 };
        assert_eq!(plan["schema"], "ftx-sewing-plan/19");
        assert_eq!(batch["schema"], "ftx-sewing-production/7");
        assert_eq!(route["schema"], "ftx-sewing-routing/2");
        assert_eq!(route["reference_scope"], "seed_route_one_garment/1");
        assert_eq!(route["baseline_replaced"], windowed);
        assert_eq!(
            route["selected"]["makespan_milliseconds"],
            expected_completion
        );
        assert_eq!(
            route["selected"]["scheduled_feed_milliseconds"],
            if windowed { 8002 } else { 5336 }
        );
        assert_eq!(batch["stitch_intervals"], expected_intervals);
        let steps = program["stitches"].as_array().unwrap();
        assert_eq!(steps.len(), expected_intervals);
        let operations = route["selected"]["operations"].as_array().unwrap();
        assert_eq!(operations.len(), 4);
        assert_eq!(
            operations
                .iter()
                .filter(|step| step["cell"] == "cell-a")
                .count(),
            usize::from(windowed)
        );
        assert_eq!(
            route["selected"]["transfers"].as_array().unwrap().len(),
            usize::from(windowed)
        );
        for operation in operations {
            let source = route["cell_plans"]
                .as_array()
                .unwrap()
                .iter()
                .find(|source| source["cell"] == operation["cell"])
                .unwrap();
            let seam_index = operation["seam_index"].as_u64().unwrap() as usize;
            let seam = &source["plan"]["seams"][seam_index];
            assert_eq!(seam["pass"]["id"], operation["operation_id"]);
            let actual: Vec<_> = steps
                .iter()
                .filter(|step| {
                    step["cell"] == operation["cell"]
                        && step["copy"] == operation["copy"]
                        && step["operation"] == operation["seam_index"]
                })
                .collect();
            assert_eq!(
                actual.len(),
                if operation["cell"] == "cell-a" {
                    40
                } else {
                    20
                }
            );
            for step in actual {
                let station = step["to_station"].as_u64().unwrap() as usize;
                assert_eq!(step["a_mm"], seam["stations"]["a"][station]);
                assert_eq!(step["b_mm"], seam["stations"]["b"][station]);
            }
            let expanded = batch["operations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|step| step["id"] == operation["id"])
                .unwrap();
            assert_eq!(expanded["cell"], operation["cell"]);
            assert_eq!(expanded["seam_index"], operation["seam_index"]);
            assert_eq!(expanded["stitch_intervals"], seam["stitch_intervals"]);
            assert_eq!(expanded["qualification_id"], seam["qualification_id"]);
        }
        let consumption = &plan["consumables"];
        assert!(
            (consumption["total_required_length_m"].as_f64().unwrap() - expected_length).abs()
                < 1e-12
        );
        let channels = consumption["operation_channels"].as_array().unwrap();
        for (cell, operation, count, length) in [
            (
                "cell-a",
                "join",
                if windowed { 40 } else { 0 },
                if windowed { 0.7 } else { 0.0 },
            ),
            (
                "cell-b",
                "join",
                if windowed { 20 } else { 40 },
                if windowed { 0.4 } else { 0.8 },
            ),
            ("cell-b", "reinforce", 40, 0.8),
        ] {
            let actual: Vec<_> = channels
                .iter()
                .filter(|row| row["cell"] == cell && row["operation_id"] == operation)
                .collect();
            assert_eq!(
                actual
                    .iter()
                    .map(|row| row["stitch_intervals"].as_u64().unwrap())
                    .sum::<u64>(),
                count
            );
            assert!(
                (actual
                    .iter()
                    .map(|row| row["required_length_m"].as_f64().unwrap())
                    .sum::<f64>()
                    - length)
                    .abs()
                    < 1e-12
            );
        }
        assert_eq!(
            consumption["purchasing"]["material_orders"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            consumption["purchasing"]["least_observed_independent_order_total"],
            10.0
        );
        assert_eq!(
            portable(
                ftx_wasm::manufacturing::sew_stitches(PATTERN, &plan["options"].to_string())
                    .unwrap()
            ),
            program
        );
        let mut selection = json!({"schema":"ftx-sewing-selection/5","options":options,
            "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
            "alternatives":[{"operation":"join","recipes":[{"id":"same-qualified-recipe",
                "needle":"example-needle","thread":"example-thread-a","max_stitch_mm":2.5,"stitches_per_minute":600.0}]}]});
        let selected = portable(ftx_wasm::sew_select(PATTERN, &selection.to_string()).unwrap());
        assert_eq!(selected["report"]["selected_plan"], *plan);
        assert_eq!(
            portable(
                ftx_wasm::manufacturing::sew_stitches(
                    PATTERN,
                    selected["selected_options_json"].as_str().unwrap()
                )
                .unwrap()
            ),
            program
        );
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let study = json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"eligible","changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
            "sewing":options,"comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
                "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"},
                    {"metric":"thread_required_length_m","direction":"minimize"}]}});
        let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
        let row = &report["alternatives"][0];
        assert_eq!(report["comparison"]["frontier"], json!(["eligible"]));
        assert_eq!(row["metrics"]["stitch_intervals"], expected_intervals);
        assert!(
            (row["metrics"]["thread_required_length_m"].as_f64().unwrap() - expected_length).abs()
                < 1e-12
        );
        let bound_plan = portable(
            ftx_wasm::manufacturing::sew_plan(
                row["binding"]["result"]["pattern_json"].as_str().unwrap(),
                &row["sewing"]["result"]["options"].to_string(),
            )
            .unwrap(),
        );
        assert_eq!(row["sewing"]["result"], bound_plan);
        assert_eq!(
            bound_plan["production"]["routing"]["selected"],
            route["selected"]
        );
        let directory = workspace();
        for (name, text) in [
            ("pattern.json", PATTERN.to_owned()),
            ("options.json", options.to_string()),
            ("program.json", program.to_string()),
            ("selection.json", selection.to_string()),
            ("selection-report.json", selected.to_string()),
            ("study.json", study.to_string()),
            ("study-report.json", report.to_string()),
        ] {
            fs::write(directory.join(name), text).unwrap();
        }
        for main in [false, true] {
            assert_eq!(
                run(
                    main,
                    &directory,
                    "sew-stitches",
                    "pattern.json",
                    "options.json"
                ),
                program
            );
            assert_eq!(
                run(
                    main,
                    &directory,
                    "sew-select",
                    "pattern.json",
                    "selection.json"
                ),
                selected
            );
            assert_eq!(
                run(main, &directory, "study", "pattern.json", "study.json"),
                report
            );
        }
        if windowed && let Some(capture) = std::env::var_os("FTX_ELIGIBLE_ROUTING_REPLAY") {
            let capture = std::path::PathBuf::from(capture);
            fs::create_dir_all(&capture).unwrap();
            for name in [
                "pattern.json",
                "options.json",
                "program.json",
                "selection.json",
                "selection-report.json",
                "study.json",
                "study-report.json",
            ] {
                fs::copy(directory.join(name), capture.join(name)).unwrap();
            }
        }
        eprintln!(
            "eligible routing replay (windowed={windowed}): {}",
            directory.display()
        );
        for (schema, objective) in [
            ("ftx-sewing-selection/1", "minimize_feed_seconds"),
            (
                "ftx-sewing-selection/3",
                "minimize_thread_observed_order_cost",
            ),
        ] {
            selection["schema"] = json!(schema);
            selection["objective"] = json!(objective);
            assert!(ftx_wasm::sew_select(PATTERN, &selection.to_string()).is_err());
        }
    }
}

#[test]
fn routed_specialists_replay_actual_native_stitches_inventory_previews_and_material_studies() {
    let options = routed_specialist_options();
    let options_text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &options_text).unwrap());
    let plan = &program["plan"];
    let route = &plan["production"]["routing"];
    assert_eq!(program["schema"], "ftx-sewing-program/7");
    assert_eq!(route["selected"]["makespan_milliseconds"], 11934);
    assert_eq!(route["selected"]["scheduled_feed_milliseconds"], 10668);
    assert_eq!(route["selected"]["transfers"].as_array().unwrap().len(), 2);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 120);
    assert!(
        (plan["consumables"]["total_required_length_m"]
            .as_f64()
            .unwrap()
            - 2.2)
            .abs()
            < 1e-12
    );
    assert_eq!(
        plan["consumables"]["purchasing"]["material_orders"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        plan["consumables"]["purchasing"]["least_observed_independent_order_total"],
        14.0
    );
    for source in route["cell_plans"].as_array().unwrap() {
        assert_eq!(source["plan"]["pattern_sha256"], plan["pattern_sha256"]);
        assert_eq!(source["plan"]["seams"].as_array().unwrap().len(), 1);
    }
    let replay = portable(
        ftx_wasm::manufacturing::sew_stitches(PATTERN, &plan["options"].to_string()).unwrap(),
    );
    assert_eq!(program, replay);
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"specialists","changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
        "sewing":options,"comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"},
                {"metric":"thread_required_length_m","direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(report["comparison"]["frontier"], json!(["specialists"]));
    let bound_plan = portable(
        ftx_wasm::manufacturing::sew_plan(
            report["alternatives"][0]["binding"]["result"]["pattern_json"]
                .as_str()
                .unwrap(),
            &options.to_string(),
        )
        .unwrap(),
    );
    assert_eq!(
        report["alternatives"][0]["sewing"]["result"]["production"]["routing"],
        bound_plan["production"]["routing"]
    );
    assert_eq!(
        bound_plan["production"]["routing"]["selected"],
        route["selected"]
    );
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), options_text).unwrap();
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
    for (cell, operation) in [("cell-a", "join"), ("cell-b", "reinforce")] {
        let svg =
            ftx_wasm::manufacturing::sew_cell_svg(PATTERN, &options.to_string(), cell, operation)
                .unwrap();
        assert!(svg.contains(cell) && svg.contains(operation));
    }
    assert!(
        ftx_wasm::manufacturing::sew_cell_svg(PATTERN, &options.to_string(), "cell-a", "reinforce")
            .is_err()
    );
    let mut stale = options;
    stale["production"]["routing"]["cells"][1]["configuration"]["machine"]["max_stitches_per_minute"] =
        json!(1.0);
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &stale.to_string()).is_err());
}

#[test]
fn authored_route_selection_replays_native_portable_stitches_yarn_orders_and_material_studies() {
    replay_authored_route_selection(false);
}

#[test]
fn fixed_route_cost_selection_respects_deadlines_and_replays_actual_native_orders() {
    replay_authored_route_selection(true);
}

fn replay_authored_route_selection(cost: bool) {
    let capture = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY")
        .map(PathBuf::from)
        .map(|root| root.join(if cost { "route-cost" } else { "route-time" }));
    if let Some(capture) = &capture {
        fs::create_dir_all(capture).unwrap();
        fs::write(capture.join("pattern.json"), PATTERN).unwrap();
    }
    let mut original = routed_specialist_options();
    original["production"]["routing"]["cells"][1]["available_at_milliseconds"] = json!(18000);
    refresh_routed_locks(&mut original);
    let mut alternative = original.clone();
    let route = &mut alternative["production"]["routing"];
    route["cells"][1]["id"] = json!("cell-c");
    route["cells"][1]["available_at_milliseconds"] = json!(0);
    route["cells"][1]["configuration"]["recipes"]["reinforce"]["max_stitch_mm"] = json!(4.0);
    route["route"][1]["cell"] = json!("cell-c");
    route["transfer"]["transfers"][0]["to"] = json!("cell-c");
    refresh_routed_locks(&mut alternative);
    if cost {
        // Independent synthetic consumption makes the late template cheaper. Source locks
        // change with the authored coefficients; no material or machine qualification is relaxed.
        for (options, coefficient) in [(&mut original, 0.01), (&mut alternative, 0.02)] {
            let cells = options["production"]["routing"]["cells"]
                .as_array_mut()
                .unwrap();
            for cell in cells {
                let mut hashes = std::collections::BTreeMap::new();
                for qualification in cell["configuration"]["qualifications"]
                    .as_array_mut()
                    .unwrap()
                {
                    for channel in qualification["thread_consumption"]["channels"]
                        .as_array_mut()
                        .unwrap()
                    {
                        channel["metres_per_traversal"] = json!(coefficient);
                        channel["start_allowance_m"] = json!(0);
                        channel["end_allowance_m"] = json!(0);
                    }
                    let typed = serde_json::from_value(qualification.clone()).unwrap();
                    hashes.insert(
                        qualification["id"].as_str().unwrap().to_owned(),
                        ftx_export::sewing::production::workholding::qualification_sha256(&typed)
                            .unwrap(),
                    );
                }
                for path in [
                    "/configuration/qualification_refs",
                    "/handling/qualifications",
                ] {
                    for references in cell
                        .pointer_mut(path)
                        .unwrap()
                        .as_object_mut()
                        .unwrap()
                        .values_mut()
                    {
                        for reference in references.as_array_mut().unwrap() {
                            reference["sha256"] = json!(hashes[reference["id"].as_str().unwrap()]);
                        }
                    }
                }
            }
            refresh_routed_locks(options);
        }
    }
    let mut request = json!({"schema":"ftx-sewing-selection/6","options":original,
        "objective":if cost {"minimize_thread_observed_order_cost"} else {"minimize_parallel_makespan"},
        "max_plan_evaluations":2,
        "route_candidates":[{"id":"available-specialists","routing":alternative["production"]["routing"]}]});
    if cost {
        let unconstrained = portable(ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap());
        assert_eq!(
            unconstrained["report"]["schema"],
            "ftx-sewing-selection-report/6"
        );
        assert_eq!(unconstrained["report"]["selected_route"], "template");
        assert_eq!(unconstrained["report"]["selected_thread_order_cost"], 10.0);
        assert_eq!(unconstrained["report"]["optimality_proven"], true);
        assert!(unconstrained["report"]["selected_objective_seconds"].is_null());
        if let Some(capture) = &capture {
            fs::write(
                capture.join("unconstrained-request.json"),
                request.to_string(),
            )
            .unwrap();
            fs::write(
                capture.join("unconstrained-result.json"),
                unconstrained.to_string(),
            )
            .unwrap();
        }
        let fast_plan =
            portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &alternative.to_string()).unwrap());
        let deadline = fast_plan["production"]["routing"]["selected"]["makespan_milliseconds"]
            .as_u64()
            .unwrap();
        assert!(deadline < 18000);
        request["completion_deadline_milliseconds"] = json!(deadline);
    }
    let selected_text = ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap();
    assert_eq!(
        selected_text,
        ftx_export::sewing_selection::select_json(PATTERN, &request.to_string()).unwrap()
    );
    let selected = portable(selected_text);
    assert_eq!(
        selected["report"]["selected_route"],
        "available-specialists"
    );
    assert_eq!(selected["report"]["candidate_combinations"], 2);
    if cost {
        let report = &selected["report"];
        assert_eq!(report["schema"], "ftx-sewing-selection-report/7");
        assert_eq!(report["selected_thread_order_cost"], 14.0);
        assert_eq!(report["optimality_proven"], true);
        assert_eq!(report["unresolved_trials"], 0);
        assert_eq!(report["trials"][0]["thread_order_cost"], 10.0);
        assert_eq!(
            report["trials"][0]["completion_deadline"]["status"],
            "excluded"
        );
        assert_eq!(report["trials"][1]["thread_order_cost"], 14.0);
        assert_eq!(
            report["trials"][1]["completion_deadline"]["status"],
            "feasible"
        );
        assert_eq!(
            report["trials"][1]["completion_deadline"]["selected_makespan_milliseconds"],
            request["completion_deadline_milliseconds"]
        );
        assert!(report["selected_objective_seconds"].is_null());
    }
    let options = selected["selected_options_json"].as_str().unwrap();
    let plan = &selected["report"]["selected_plan"];
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, options).unwrap()),
        *plan
    );
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, options).unwrap());
    assert_eq!(program["plan"], *plan);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 130);
    assert!(
        program["stitches"]
            .as_array()
            .unwrap()
            .iter()
            .all(|stitch| { matches!(stitch["cell"].as_str(), Some("cell-a" | "cell-c")) })
    );
    assert_eq!(plan["consumables"]["complete_consumption_coverage"], true);
    assert!(
        plan["consumables"]["purchasing"]["least_observed_independent_order_total"]
            .as_f64()
            .is_some()
    );
    let svg =
        ftx_wasm::manufacturing::sew_cell_svg(PATTERN, options, "cell-c", "reinforce").unwrap();
    assert!(svg.contains("cell-c") && svg.contains("reinforce"));
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"specialists","changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
        "sewing_selection":request,
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
            "objectives":[{"metric":if cost {"thread_observed_order_cost"} else {"sewing_parallel_makespan_seconds"},
                "direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &report["alternatives"][0];
    assert_eq!(
        row["sewing_selection"]["result"]["selected_route"],
        "available-specialists"
    );
    assert_eq!(
        row["sewing_selection"]["result"]["trials"],
        selected["report"]["trials"]
    );
    assert_eq!(
        row["sewing"]["result"]["production"]["routing"]["selected"],
        plan["production"]["routing"]["selected"]
    );
    assert_eq!(row["sewing"]["result"]["consumables"], plan["consumables"]);
    assert_eq!(report["comparison"]["frontier"], json!(["specialists"]));
    if let Some(capture) = &capture {
        for (name, text) in [
            ("request.json", request.to_string()),
            ("selection.json", selected.to_string()),
            ("selected-options.json", options.to_owned()),
            ("program.json", program.to_string()),
            ("study.json", study.to_string()),
            ("study-report.json", report.to_string()),
        ] {
            fs::write(capture.join(name), text).unwrap();
        }
    }
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("request.json"), request.to_string()).unwrap();
    fs::write(directory.join("selected-options.json"), options).unwrap();
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "request.json"
            ),
            selected
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-plan",
                "pattern.json",
                "selected-options.json"
            ),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "selected-options.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
}

#[test]
fn shared_operator_replays_actual_heterogeneous_geometry_inventory_and_bound_material_study() {
    for windowed in [false, true] {
        let directory = workspace();
        let options = shared_operator_options(windowed);
        let text = options.to_string();
        let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
        let plan = &program["plan"];
        let parallel = &plan["production"]["parallel"];
        assert_eq!(parallel["schema"], "ftx-sewing-parallel/12");
        assert_eq!(
            parallel["selected"]["makespan_milliseconds"],
            if windowed { 11104 } else { 9900 }
        );
        assert_eq!(
            parallel["shared_operator"]["serial_order_scope"],
            "bounded_joint_operation_order_search/1"
        );
        assert_eq!(parallel["shared_operator"]["baseline_replaced"], windowed);
        assert_eq!(
            program["stitches"].as_array().unwrap().len(),
            if windowed { 120 } else { 160 }
        );
        let yarn = plan["consumables"]["total_required_length_m"]
            .as_f64()
            .unwrap();
        assert!((yarn - if windowed { 2.4 } else { 3.0 }).abs() < 1e-12);
        let mut free = 0;
        for phase in parallel["shared_operator"]["selected"]["steps"]
            .as_array()
            .unwrap()
        {
            assert_eq!(phase["departure_milliseconds"], free);
            free = phase["operator_release_milliseconds"].as_u64().unwrap();
            if let Some(copy) = phase["copy"].as_u64() {
                assert!(
                    program["stitches"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|step| step["cell"] == phase["cell"] && step["copy"] == copy)
                );
            }
        }
        assert_eq!(parallel["selected"]["makespan_milliseconds"], free);
        assert_eq!(
            portable(
                ftx_wasm::manufacturing::sew_plan(PATTERN, &plan["options"].to_string()).unwrap()
            ),
            *plan
        );
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let study = json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"one-worker","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern["fabric"]["material"]}}],"sewing":options,
            "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
                "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
        let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
        let row = &report["alternatives"][0];
        let bound = row["binding"]["result"]["pattern_json"].as_str().unwrap();
        let rebound = portable(ftx_wasm::manufacturing::sew_plan(bound, &text).unwrap());
        assert_eq!(row["sewing"]["result"], rebound);
        assert_eq!(
            rebound["production"]["parallel"]["shared_operator"],
            parallel["shared_operator"]
        );
        assert_eq!(
            row["metrics"]["sewing_parallel_makespan_seconds"],
            if windowed { 11.104 } else { 9.9 }
        );
        assert_eq!(report["comparison"]["frontier"], json!(["one-worker"]));
        fs::write(directory.join("pattern.json"), PATTERN).unwrap();
        fs::write(directory.join("options.json"), &text).unwrap();
        fs::write(directory.join("study.json"), study.to_string()).unwrap();
        fs::write(directory.join("bound.json"), bound).unwrap();
        for main in [false, true] {
            assert_eq!(
                run(main, &directory, "sew-plan", "pattern.json", "options.json"),
                *plan
            );
            assert_eq!(
                run(
                    main,
                    &directory,
                    "sew-stitches",
                    "pattern.json",
                    "options.json"
                ),
                program
            );
            assert_eq!(
                run(main, &directory, "study", "pattern.json", "study.json"),
                report
            );
            assert_eq!(
                run(main, &directory, "sew-plan", "bound.json", "options.json"),
                rebound
            );
        }
        let mut refused_study = study;
        refused_study["sewing"]["production"]["parallel"]["shared_operator"]["available_until_milliseconds"] =
            json!(0);
        assert!(
            ftx_wasm::manufacturing::sew_plan(PATTERN, &refused_study["sewing"].to_string())
                .is_err()
        );
        let refused =
            portable(ftx_wasm::materials::study(PATTERN, &refused_study.to_string()).unwrap());
        assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
        assert!(
            refused["comparison"]["frontier"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn eligible_operator_pool_replays_calendars_unloading_stitches_and_material_studies() {
    let mut options: Value = serde_json::from_str(PARALLEL).unwrap();
    options["production"]["production_copies"] = json!(2);
    let source = json!({"reference":"test:portable-qualified-operator-pool",
        "accessed_on":"2026-11-28","note":"Synthetic separate workers and explicit operating windows; no measured factory throughput"});
    let parallel = &mut options["production"]["parallel"];
    parallel["time_basis"] = json!("ceil_operation_feed_milliseconds/1");
    parallel["independence"] = json!("independent_machines_and_fixtures_shared_operator/1");
    parallel["max_search_nodes"] = json!(60000);
    parallel["source"] = source.clone();
    parallel["method"] = json!(
        "Separate machines and fixtures; only the explicitly eligible attending workers are shared"
    );
    parallel["conditions"] =
        json!({"scope":"Synthetic exact cell-level attendance, autonomous feed and final unload"});
    parallel["cells"][0]["available_until_milliseconds"] = json!(10000);
    parallel["cells"][1]["available_until_milliseconds"] = json!(10300);
    parallel["shared_operator"] = json!({
        "model":"eligible_setup_handling_autonomous_feed/1",
        "operator":"synthetic-worker-a","eligible_cells":["cell-a"],
        "available_at_milliseconds":0,"available_until_milliseconds":10000,
        "cells":{},"initial_arrival_milliseconds":{"cell-a":0},"transfers":[],
        "additional_operators":[{"operator":"synthetic-worker-b","eligible_cells":["cell-b"],
            "available_at_milliseconds":300,"available_until_milliseconds":10300,
            "initial_arrival_milliseconds":{"cell-b":100},"transfers":[]}],
        "availability_calendars":{"model":"nonpreemptive_resource_windows/1",
            "resources":{"synthetic-worker-a":[
                {"start_milliseconds":0,"end_milliseconds":1100},
                {"start_milliseconds":5200,"end_milliseconds":10000}]},
            "source":source,"method":"Retain machine feed and garment through the worker's declared calendar gap",
            "evidence":"estimate","allow_estimates":true},
        "max_search_nodes":40000,"source":source,
        "method":"Each named worker attends only its qualified cell; first arrival, safe waiting, complete handling and setup precede autonomous feed",
        "evidence":"estimate","allow_estimates":true
    });
    refresh_shared_cell_locks(&mut options);
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let parallel = &plan["production"]["parallel"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/40");
    assert_eq!(plan["production"]["schema"], "ftx-sewing-production/28");
    assert_eq!(parallel["schema"], "ftx-sewing-parallel/13");
    let operators = &parallel["shared_operator"];
    assert_eq!(operators["schema"], "ftx-sewing-shared-operator/4");
    assert_eq!(
        operators["operators"],
        json!(["synthetic-worker-a", "synthetic-worker-b"])
    );
    assert_eq!(operators["search_complete"], true);
    assert_eq!(operators["physical_timing_validated"], false);
    // Each garment has two independently known 4000 ms feeds. A's calendar delays the second
    // 600 ms handling/setup interval until 5200; its 200 ms final unload ends at 10000.
    // B first arrives at 400, feeds after 1100 ms attendance, then needs 600 ms attendance,
    // another 4000 ms feed and 200 ms unload: 400 + 1100 + 4000 + 600 + 4000 + 200.
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 10300);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 160);
    assert_eq!(
        operators["selected"]["operator_usage"],
        json!([
            {"operator":"synthetic-worker-a","transfer_milliseconds":0,
                "waiting_milliseconds":4000,"busy_milliseconds":1900,
                "calendar_delay_milliseconds":4100,"finish_milliseconds":10000},
            {"operator":"synthetic-worker-b","transfer_milliseconds":100,
                "waiting_milliseconds":8000,"busy_milliseconds":2000,
                "calendar_delay_milliseconds":0,"finish_milliseconds":10300}
        ])
    );
    let steps = operators["selected"]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 6);
    assert!(steps.windows(2).all(|pair| {
        pair[0]["handling_start_milliseconds"].as_u64().unwrap()
            <= pair[1]["handling_start_milliseconds"].as_u64().unwrap()
    }));
    for (worker, cell, available, expected_finish) in [
        ("synthetic-worker-a", "cell-a", 0, 10000),
        ("synthetic-worker-b", "cell-b", 300, 10300),
    ] {
        let attended: Vec<_> = steps
            .iter()
            .filter(|step| step["operator"] == worker)
            .collect();
        assert_eq!(attended.len(), 3);
        let mut free = available;
        for step in &attended {
            assert_eq!(step["cell"], cell);
            let departure = step["departure_milliseconds"].as_u64().unwrap();
            let release = step["operator_release_milliseconds"].as_u64().unwrap();
            assert!(departure >= free);
            if worker == "synthetic-worker-a" {
                assert!(release <= 1100 || departure >= 5200);
            }
            free = release;
        }
        assert_eq!(free, expected_finish);
        let unload = attended.last().unwrap();
        assert!(unload["operation"].is_null());
        assert_eq!(unload["feed_finish_milliseconds"], expected_finish);
    }
    assert!(steps.iter().any(|left| steps.iter().any(|right| {
        left["operator"] != right["operator"]
            && left["departure_milliseconds"].as_u64().unwrap()
                < right["operator_release_milliseconds"].as_u64().unwrap()
            && right["departure_milliseconds"].as_u64().unwrap()
                < left["operator_release_milliseconds"].as_u64().unwrap()
    })));
    assert_eq!(
        portable(
            ftx_wasm::manufacturing::sew_stitches(PATTERN, &plan["options"].to_string()).unwrap()
        ),
        program
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"qualified-worker-pool","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing":options,
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let studied = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &studied["alternatives"][0];
    assert_eq!(row["metrics"]["sewing_parallel_makespan_seconds"], 10.3);
    assert_eq!(
        row["sewing"]["result"]["production"]["parallel"]["shared_operator"],
        *operators
    );
    assert_eq!(
        studied["comparison"]["frontier"],
        json!(["qualified-worker-pool"])
    );
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), &text).unwrap();
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            studied
        );
    }
    let mut unavailable = options.clone();
    unavailable["production"]["parallel"]["shared_operator"]["additional_operators"][0]["available_until_milliseconds"] =
        json!(10299);
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &unavailable.to_string()).is_err());
    let mut stale = options;
    stale["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(10001);
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &stale.to_string()).is_err());
}

#[test]
fn shared_fixture_pools_change_actual_cell_geometry_and_replay_through_both_commands() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    for (capacity, milliseconds, intervals, yarn_m) in [(1, 11104, 120, 2.4), (2, 9900, 160, 3.0)] {
        let mut options = shared_operator_options(false);
        let parallel = &mut options["production"]["parallel"];
        parallel["independence"] =
            json!("independent_machines_shared_operator_and_workholding_pools/1");
        parallel["source"]["note"] = json!(
            "Synthetic independent machines with one shared worker and the explicitly mapped jig pool"
        );
        parallel["method"] = json!(
            "Synthetic whole-garment cells sharing the declared operator and pooled reusable fixtures"
        );
        parallel["conditions"] =
            json!({"sharing":"Only the declared jig units and operator are shared"});
        for cell in parallel["cells"].as_array_mut().unwrap() {
            cell["workholding"]["resources"][0]["capacity"] = json!(1);
            cell["workholding"]["source"]["note"] = json!(
                "Synthetic local concurrent-hold limit; units come from the explicitly shared pool"
            );
            cell["handling"]["method"] = json!(
                "Synthetic source includes local pool access and return in existing handling; a jig is available when the release feed completes"
            );
            cell["handling"]["source"]["note"] = json!(
                "Synthetic phase durations attended by the common operator, including declared pool movement"
            );
            cell["ordering"]["setup_times"]["method"] = json!(
                "Synthetic complete needle/thread changes attended by the common operator, excluding feed and handling"
            );
        }
        parallel["shared_workholding"] = json!({
            "model":"shared_workholding_pools/1",
            "release_protocol":"available_at_feed_completion_with_access_in_cell_handling/1",
            "cells":{},"resources":[{"id":"shared-jigs","capacity":capacity}],
            "bindings":[{"cell":"cell-a","resource":"jigs-a","pool":"shared-jigs"},
                {"cell":"cell-b","resource":"jigs-b","pool":"shared-jigs"}],
            "source":{"reference":"test:native-shared-fixture-pool","accessed_on":"2026-10-27",
                "note":"Invented common fixture inventory; no measured handling or hardware qualification"},
            "method":"Continuous shared occupancy from initial handling until reinforcement feed completion; pool access and return included in each cell handling source",
            "evidence":"estimate","allow_estimates":true
        });
        refresh_shared_cell_locks(&mut options);
        let text = options.to_string();
        let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
        let plan = &program["plan"];
        let parallel = &plan["production"]["parallel"];
        // Cell B's six feeds each ceil to 1334 ms. One jig makes its three complete
        // garments preferable to the A/B split; two jigs admit A's 9900 ms completion.
        assert_eq!(parallel["selected"]["makespan_milliseconds"], milliseconds);
        assert_eq!(program["stitches"].as_array().unwrap().len(), intervals);
        assert!(
            (plan["consumables"]["total_required_length_m"]
                .as_f64()
                .unwrap()
                - yarn_m)
                .abs()
                < 1e-12
        );
        assert_eq!(
            parallel["selected"]["cells"][0]["copies"],
            if capacity == 1 { json!([]) } else { json!([0]) }
        );
        assert_eq!(
            parallel["selected"]["cells"][1]["copies"],
            if capacity == 1 {
                json!([0, 1, 2])
            } else {
                json!([1, 2])
            }
        );
        let pools = &parallel["shared_workholding"];
        assert_eq!(pools["schema"], "ftx-sewing-shared-workholding/1");
        assert_eq!(pools["resources"][0]["capacity"], capacity);
        assert_eq!(pools["selected"]["peak_occupancy"]["shared-jigs"], capacity);
        assert_eq!(pools["selected"]["final_occupancy"]["shared-jigs"], 0);
        assert_eq!(pools["physical_pool_access_validated"], false);
        let holds = pools["selected"]["holds"].as_array().unwrap();
        let phases = parallel["shared_operator"]["selected"]["steps"]
            .as_array()
            .unwrap();
        assert_eq!(holds.len(), 3);
        let mut events = Vec::new();
        let mut copies = std::collections::BTreeSet::new();
        for hold in holds {
            assert!(copies.insert(hold["copy"].as_u64().unwrap()));
            assert_eq!(hold["pool"], "shared-jigs");
            assert_eq!(hold["units"], 1);
            let acquire = phases
                .iter()
                .find(|phase| {
                    phase["cell"] == hold["cell"] && phase["operation"] == hold["acquire"]
                })
                .unwrap();
            let release = phases
                .iter()
                .find(|phase| {
                    phase["cell"] == hold["cell"] && phase["operation"] == hold["release"]
                })
                .unwrap();
            assert_eq!(acquire["copy"], hold["copy"]);
            assert_eq!(release["copy"], hold["copy"]);
            assert_eq!(
                hold["acquired_at_milliseconds"],
                acquire["handling_start_milliseconds"]
            );
            assert_eq!(
                hold["released_at_milliseconds"],
                release["feed_finish_milliseconds"]
            );
            events.push((hold["acquired_at_milliseconds"].as_u64().unwrap(), 1));
            events.push((hold["released_at_milliseconds"].as_u64().unwrap(), -1));
        }
        assert_eq!(copies, std::collections::BTreeSet::from([0, 1, 2]));
        // Independent interval sweep: completion releases precede equal-time acquisitions.
        events.sort_unstable();
        let mut occupied = 0;
        for (_, change) in events {
            occupied += change;
            assert!((0..=capacity).contains(&occupied));
        }
        assert_eq!(occupied, 0);
        assert_eq!(plan["hardware_execution_authorized"], false);
        let replay = plan["options"].to_string();
        assert_eq!(
            portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &replay).unwrap()),
            *plan
        );
        assert_eq!(
            portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &replay).unwrap()),
            program
        );

        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let study = json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"pooled-fixtures","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern["fabric"]["material"]}}],"sewing":options,
            "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
                "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
        let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
        let row = &report["alternatives"][0];
        let bound = row["binding"]["result"]["pattern_json"].as_str().unwrap();
        let rebound = portable(ftx_wasm::manufacturing::sew_plan(bound, &text).unwrap());
        assert_eq!(row["sewing"]["result"], rebound);
        assert_eq!(
            rebound["production"]["parallel"]["shared_workholding"],
            *pools
        );
        assert_eq!(
            row["metrics"]["sewing_parallel_makespan_seconds"],
            f64::from(milliseconds) / 1000.0
        );
        assert_eq!(report["comparison"]["frontier"], json!(["pooled-fixtures"]));
        let filename = format!("shared-fixtures-{capacity}.json");
        let study_filename = format!("shared-fixture-study-{capacity}.json");
        let replay_filename = format!("shared-fixture-replay-{capacity}.json");
        fs::write(directory.join(&filename), &text).unwrap();
        fs::write(directory.join(&study_filename), study.to_string()).unwrap();
        fs::write(directory.join(&replay_filename), &replay).unwrap();
        for main in [false, true] {
            assert_eq!(
                run(main, &directory, "sew-plan", "pattern.json", &filename),
                *plan
            );
            assert_eq!(
                run(main, &directory, "sew-stitches", "pattern.json", &filename),
                program
            );
            assert_eq!(
                run(
                    main,
                    &directory,
                    "sew-stitches",
                    "pattern.json",
                    &replay_filename
                ),
                program
            );
            assert_eq!(
                run(main, &directory, "study", "pattern.json", &study_filename),
                report
            );
        }

        // Even a cell left idle by the scarce-pool allocation remains source-locked.
        // Updating the operator lock alone must not bless an old fixture qualification.
        let mut changed = options.clone();
        changed["production"]["parallel"]["cells"][0]["handling"]["initial_milliseconds"]["join"] =
            json!(101);
        let stale_pool_locks =
            changed["production"]["parallel"]["shared_workholding"]["cells"].clone();
        refresh_shared_cell_locks(&mut changed);
        changed["production"]["parallel"]["shared_workholding"]["cells"] = stale_pool_locks;
        assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &changed.to_string()).is_err());
        assert!(ftx_wasm::manufacturing::sew_stitches(PATTERN, &changed.to_string()).is_err());
        let refused_filename = format!("shared-fixture-stale-{capacity}.json");
        fs::write(directory.join(&refused_filename), changed.to_string()).unwrap();
        for main in [false, true] {
            for action in ["sew-plan", "sew-stitches"] {
                let mut command = Command::new(if main {
                    env!("CARGO_BIN_EXE_ftx")
                } else {
                    env!("CARGO_BIN_EXE_ftx-materials")
                });
                command.current_dir(&directory);
                if main {
                    command.args(["--json", "materials"]);
                }
                let refused = command
                    .args([action, "pattern.json", &refused_filename])
                    .output()
                    .unwrap();
                assert!(!refused.status.success());
                let message = format!(
                    "{}{}",
                    String::from_utf8_lossy(&refused.stdout),
                    String::from_utf8_lossy(&refused.stderr)
                );
                assert!(message.contains("content lock mismatch"), "{message}");
            }
        }
        let mut refused_study = study;
        refused_study["sewing"] = changed;
        let refused =
            portable(ftx_wasm::materials::study(PATTERN, &refused_study.to_string()).unwrap());
        assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
        assert_eq!(refused["comparison"]["frontier"], json!([]));
        assert_eq!(fs::read_to_string(directory.join(filename)).unwrap(), text);
    }
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        PATTERN
    );
}

#[test]
fn finite_cell_windows_replay_actual_assignment_and_inventory_in_both_commands() {
    let directory = workspace();
    let mut options: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    options["production"]["parallel"]["cells"][0]["available_until_milliseconds"] = json!(9899);
    options["production"]["parallel"]["cells"][1]["available_until_milliseconds"] = json!(11100);
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let parallel = &plan["production"]["parallel"];
    assert_eq!(parallel["schema"], "ftx-sewing-parallel/3");
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 11100);
    assert_eq!(parallel["availability"]["baseline_replaced"], true);
    assert_eq!(parallel["selected"]["cells"][0]["copies"], json!([]));
    assert_eq!(parallel["selected"]["cells"][1]["copies"], json!([0, 1, 2]));
    assert_eq!(program["stitches"].as_array().unwrap().len(), 120);
    assert!(
        (plan["consumables"]["total_required_length_m"]
            .as_f64()
            .unwrap()
            - 2.4)
            .abs()
            < 1e-12
    );
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &plan["options"].to_string()).unwrap()),
        *plan
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"window-qualified","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing":options,
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &report["alternatives"][0];
    // Binding freezes the selected material into a new pattern identity. Replay that exact
    // document so configured cell plans retain the correct source hash.
    let bound_plan = portable(
        ftx_wasm::manufacturing::sew_plan(
            row["binding"]["result"]["pattern_json"].as_str().unwrap(),
            &options.to_string(),
        )
        .unwrap(),
    );
    assert_eq!(
        row["sewing"]["result"]["production"],
        bound_plan["production"]
    );
    assert_eq!(
        report["alternatives"][0]["sewing"]["result"]["consumables"],
        plan["consumables"]
    );
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), text).unwrap();
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
    // A limit 1 ms before the only remaining cell's completion invalidates the entire sewing
    // consumer; neither the native portable plan nor the study may reuse the earlier assignment.
    let mut too_short = options;
    too_short["production"]["parallel"]["cells"][1]["available_until_milliseconds"] = json!(11099);
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &too_short.to_string()).is_err());
    let mut refused_study = study;
    refused_study["sewing"] = too_short;
    let refused =
        portable(ftx_wasm::materials::study(PATTERN, &refused_study.to_string()).unwrap());
    assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
    assert!(
        refused["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn heterogeneous_cells_replay_actual_stitches_and_combined_thread_orders_through_studies() {
    let directory = workspace();
    let options: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, HETEROGENEOUS).unwrap());
    let plan = &program["plan"];
    let parallel = &plan["production"]["parallel"];
    assert_eq!(parallel["schema"], "ftx-sewing-parallel/2");
    assert_eq!(parallel["optimality_proven"], true);
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 9900);
    let steps = program["stitches"].as_array().unwrap();
    assert_eq!(steps.len(), 160);
    let feed: f64 = steps
        .iter()
        .map(|step| step["feed_seconds"].as_f64().unwrap())
        .sum();
    assert!((feed - plan["production"]["feed_seconds"].as_f64().unwrap()).abs() < 1e-10);
    for cell in parallel["selected"]["cells"].as_array().unwrap() {
        let copies = cell["copies"].as_array().unwrap();
        if copies.is_empty() {
            continue;
        }
        let source = parallel["cell_plans"]
            .as_array()
            .unwrap()
            .iter()
            .find(|source| source["cell"] == cell["cell"])
            .unwrap();
        let policy = options["production"]["parallel"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|policy| policy["id"] == cell["cell"])
            .unwrap();
        let mut local = source["plan"]["options"].clone();
        local["production"] = json!({"production_copies":copies.len(),"ordering":policy["ordering"],
            "handling":policy["handling"],"workholding":policy["workholding"]});
        local["production"]["ordering"]["max_search_nodes"] = cell["schedule_node_limit"].clone();
        let replay =
            portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &local.to_string()).unwrap());
        assert_eq!(replay["plan"]["production"], cell["schedule"]);
        let expected: Vec<_> = replay["stitches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| {
                let mut global = step.clone();
                global["copy"] = copies[step["copy"].as_u64().unwrap() as usize].clone();
                global["cell"] = cell["cell"].clone();
                global
            })
            .collect();
        assert_eq!(
            steps
                .iter()
                .filter(|step| step["cell"] == cell["cell"])
                .cloned()
                .collect::<Vec<_>>(),
            expected
        );
    }
    let consumption = &plan["consumables"];
    assert_eq!(consumption["complete_consumption_coverage"], true);
    assert!((consumption["total_required_length_m"].as_f64().unwrap() - 3.0).abs() < 1e-12);
    assert_eq!(
        consumption["material_requirements"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        consumption["purchasing"]["material_orders"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        consumption["purchasing"]["least_observed_independent_order_total"],
        14.0
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let mut study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"heterogeneous","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing":options,
        "assembly_mass":{"schema":"ftx-assembly-mass/1","inventory_complete":true,"extras":[],"seam_allowance_mm":0},
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_consumables","sewing_purchasing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"},
                {"metric":"thread_required_length_m","direction":"minimize"},
                {"metric":"thread_required_mass_kg","direction":"minimize"},
                {"metric":"thread_observed_order_cost","direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &report["alternatives"][0];
    let bound_plan = portable(
        ftx_wasm::manufacturing::sew_plan(
            row["binding"]["result"]["pattern_json"].as_str().unwrap(),
            &options.to_string(),
        )
        .unwrap(),
    );
    assert_eq!(
        row["sewing"]["result"]["production"],
        bound_plan["production"]
    );
    assert_eq!(row["sewing"]["result"]["consumables"], *consumption);
    assert_eq!(
        row["metrics"]["feed_seconds"],
        plan["production"]["feed_seconds"]
    );
    assert_eq!(row["metrics"]["stitch_intervals"], 160);
    assert!((row["metrics"]["thread_required_length_m"].as_f64().unwrap() - 3.0).abs() < 1e-12);
    assert_eq!(row["metrics"]["thread_observed_order_cost"], 14.0);
    assert_eq!(report["comparison"]["frontier"], json!(["heterogeneous"]));
    for (name, text) in [
        ("pattern.json", PATTERN.to_owned()),
        ("options.json", HETEROGENEOUS.to_owned()),
        ("program.json", program.to_string()),
        ("study.json", study.to_string()),
        ("study-report.json", report.to_string()),
    ] {
        fs::write(directory.join(name), text).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
    eprintln!("heterogeneous production replay: {}", directory.display());
    study["sewing"]["production"]["parallel"]["cells"][0]["configuration"]["machine"]["max_stitches_per_minute"] =
        json!(1.0);
    let refused = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
    assert_eq!(
        refused["alternatives"][0]["assembly_mass"]["status"],
        "available"
    );
}

fn parallel_thread_cost_options(mut options: Value) -> Value {
    use ftx_export::sewing::production::workholding::qualification_sha256;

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
    let qualifications: Vec<ftx_export::sewing::SewingQualification> =
        serde_json::from_value(slow["configuration"]["qualifications"].clone()).unwrap();
    let locks: std::collections::BTreeMap<_, _> = qualifications
        .iter()
        .map(|source| (source.id.as_str(), qualification_sha256(source).unwrap()))
        .collect();
    for path in [
        "/configuration/qualification_refs",
        "/handling/qualifications",
        "/workholding/qualifications",
    ] {
        for references in slow
            .pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .values_mut()
        {
            for reference in references.as_array_mut().unwrap() {
                reference["sha256"] = json!(locks[reference["id"].as_str().unwrap()]);
            }
        }
    }
    options["production"]["parallel"]["objective"] = json!("minimize_thread_observed_order_cost");
    options["production"]["parallel"]["thread_order_search"] = json!({
        "max_search_nodes":1000,"max_order_evaluations":16});
    if options["production"]["parallel"]["shared_operator"].is_object() {
        refresh_shared_cell_locks(&mut options);
    }
    options
}

#[test]
fn parallel_thread_cost_replays_complete_native_orders_deadlines_and_material_studies() {
    let directory = workspace();
    let options = parallel_thread_cost_options(serde_json::from_str(HETEROGENEOUS).unwrap());
    let program =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &options.to_string()).unwrap());
    let parallel = &program["plan"]["production"]["parallel"];
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 25500);
    assert_eq!(parallel["thread_order_search"]["selected_order_cost"], 10.0);
    assert_eq!(parallel["thread_order_search"]["optimality_proven"], true);
    assert_eq!(parallel["optimality_proven"], false);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 200);
    let pass = &options["passes"][0];
    let selection = json!({"schema":"ftx-sewing-selection/3","options":options,
        "objective":"minimize_thread_observed_order_cost","max_plan_evaluations":2,
        "completion_deadline_milliseconds":25499,
        "alternatives":[{"operation":"join","recipes":[{"id":"same-qualified-recipe",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let selected = portable(ftx_wasm::sew_select(PATTERN, &selection.to_string()).unwrap());
    assert_eq!(selected["report"]["selected_thread_order_cost"], 14.0);
    assert_eq!(selected["report"]["optimality_proven"], true);
    let selected_options = selected["selected_options_json"].as_str().unwrap();
    let replay =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected_options).unwrap());
    assert_eq!(replay["plan"], selected["report"]["selected_plan"]);
    assert_eq!(
        replay["plan"]["production"]["parallel"]["selected"]["makespan_milliseconds"],
        9900
    );
    assert_eq!(replay["stitches"].as_array().unwrap().len(), 160);
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"cost","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing_selection":selection,
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_purchasing"],
            "objectives":[{"metric":"thread_observed_order_cost","direction":"minimize"},
                {"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let studied = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &studied["alternatives"][0];
    assert_eq!(studied["comparison"]["frontier"], json!(["cost"]));
    assert_eq!(row["metrics"]["thread_observed_order_cost"], 14.0);
    assert_eq!(row["metrics"]["sewing_parallel_makespan_seconds"], 9.9);
    let bound = portable(
        ftx_wasm::manufacturing::sew_plan(
            row["binding"]["result"]["pattern_json"].as_str().unwrap(),
            selected_options,
        )
        .unwrap(),
    );
    assert_eq!(row["sewing"]["result"], bound);
    for (name, text) in [
        ("pattern.json", PATTERN.to_owned()),
        ("options.json", options.to_string()),
        ("program.json", program.to_string()),
        ("selection.json", selection.to_string()),
        ("selection-result.json", selected.to_string()),
        ("study.json", study.to_string()),
        ("study-report.json", studied.to_string()),
    ] {
        fs::write(directory.join(name), text).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            selected
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            studied
        );
    }
    eprintln!(
        "parallel thread-cost production replay: {}",
        directory.display()
    );
}

#[test]
fn shared_operator_thread_cost_replays_orders_deadlines_and_material_studies() {
    let directory = workspace();
    let options = parallel_thread_cost_options(shared_operator_options(false));
    let options_text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &options_text).unwrap());
    let plan = &program["plan"];
    let parallel = &plan["production"]["parallel"];
    let order = &parallel["thread_order_search"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/39");
    assert_eq!(plan["production"]["schema"], "ftx-sewing-production/27");
    assert_eq!(parallel["schema"], "ftx-sewing-parallel/12");
    assert_eq!(order["selected_order_cost"], 10.0);
    assert_eq!(
        order["search_scope"],
        "shared_operator_bounded_joint_operation_order_search/1"
    );
    assert!(order.get("retained_order_optimality_proven").is_none());
    assert_eq!(order["search_complete"], true);
    assert_eq!(order["optimality_proven"], true);
    assert_eq!(parallel["optimality_proven"], false);
    assert_eq!(
        plan["consumables"]["purchasing"]["least_observed_independent_order_total"],
        10.0
    );
    assert_eq!(program["stitches"].as_array().unwrap().len(), 200);

    let mut fastest_options = options.clone();
    fastest_options["production"]["parallel"]["objective"] = json!("minimize_makespan");
    fastest_options["production"]["parallel"]
        .as_object_mut()
        .unwrap()
        .remove("thread_order_search");
    let fastest =
        portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &fastest_options.to_string()).unwrap());
    let deadline = fastest["production"]["parallel"]["selected"]["makespan_milliseconds"]
        .as_u64()
        .unwrap();
    assert!(
        parallel["selected"]["makespan_milliseconds"]
            .as_u64()
            .unwrap()
            > deadline
    );
    assert_eq!(
        fastest["consumables"]["purchasing"]["least_observed_independent_order_total"],
        14.0
    );
    let pass = &options["passes"][0];
    let selection = json!({"schema":"ftx-sewing-selection/3","options":options,
        "objective":"minimize_thread_observed_order_cost","max_plan_evaluations":2,
        "completion_deadline_milliseconds":deadline,
        "alternatives":[{"operation":"join","recipes":[{"id":"same-qualified-recipe",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let selected = portable(ftx_wasm::sew_select(PATTERN, &selection.to_string()).unwrap());
    assert_eq!(selected["report"]["selected_thread_order_cost"], 14.0);
    assert_eq!(selected["report"]["optimality_proven"], true);
    let selected_options = selected["selected_options_json"].as_str().unwrap();
    let replay =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected_options).unwrap());
    assert_eq!(replay["plan"], selected["report"]["selected_plan"]);
    assert_eq!(
        replay["plan"]["production"]["parallel"]["selected"]["makespan_milliseconds"],
        deadline
    );
    assert_eq!(
        replay["plan"]["production"]["parallel"]["thread_order_search"]["completion_deadline_milliseconds"],
        deadline
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"shared-cost","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing_selection":selection,
        "comparison":{"basis":"nominal","required_consumers":["sewing","sewing_purchasing"],
            "objectives":[{"metric":"thread_observed_order_cost","direction":"minimize"},
                {"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let studied = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(studied["comparison"]["frontier"], json!(["shared-cost"]));
    assert_eq!(
        studied["alternatives"][0]["metrics"]["thread_observed_order_cost"],
        14.0
    );
    assert_eq!(
        studied["alternatives"][0]["metrics"]["sewing_parallel_makespan_seconds"],
        deadline as f64 / 1000.0
    );
    let row = &studied["alternatives"][0];
    let rebound = portable(
        ftx_wasm::manufacturing::sew_plan(
            row["binding"]["result"]["pattern_json"].as_str().unwrap(),
            selected_options,
        )
        .unwrap(),
    );
    assert_eq!(row["sewing"]["result"], rebound);
    for (name, text) in [
        ("pattern.json", PATTERN.to_owned()),
        ("options.json", options_text),
        ("program.json", program.to_string()),
        ("selection.json", selection.to_string()),
        ("selection-report.json", selected.to_string()),
        ("study.json", study.to_string()),
        ("study-report.json", studied.to_string()),
    ] {
        fs::write(directory.join(name), text).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            selected
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            studied
        );
    }
    eprintln!(
        "shared-operator thread-cost replay: {}",
        directory.display()
    );
}

#[test]
fn split_thread_orders_replay_actual_configured_and_specialist_copies_in_both_clis() {
    for (kind, mut options) in [
        (
            "configured",
            serde_json::from_str::<Value>(HETEROGENEOUS).unwrap(),
        ),
        ("routed", routed_specialist_options()),
        ("eligible", eligible_route_options(true)),
    ] {
        let original = options["consumables"]["purchasing"]["quote_book"]["quotes"][0].clone();
        let quotes: Vec<_> = (0..4)
            .map(|index| {
                let mut offer = original.clone();
                offer["offer_id"] = json!(format!("supplier-{index}"));
                offer["sku"] = json!(format!("independent-stock-{index}"));
                offer["available_quantity"] = json!(1.0);
                offer["minimum_quantity"] = json!(0.1);
                offer["order_increment"] = json!(0.1);
                offer
            })
            .collect();
        options["consumables"]["purchasing"]["quote_book"]["quotes"] = json!(quotes);
        options["consumables"]["purchasing"]["market"]["split_orders"] =
            json!({"schema":"ftx-thread-order-allocation/1","max_search_nodes":10000});
        let options_text = options.to_string();
        let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &options_text).unwrap());
        let program =
            portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &options_text).unwrap());
        assert_eq!(program["plan"], plan);
        let consumed = &plan["consumables"];
        let purchased = &consumed["purchasing"];
        assert_eq!(
            purchased["complete_offer_coverage"], true,
            "{kind}: {purchased}"
        );
        let channels = consumed["operation_channels"].as_array().unwrap();
        let segments = purchased["segments"].as_array().unwrap();
        let mut identities = std::collections::BTreeSet::new();
        for segment in segments {
            let index = segment["operation_channel"].as_u64().unwrap() as usize;
            let channel = &channels[index];
            let copy = segment["copy"].as_u64().unwrap();
            assert!(
                identities.insert((index, copy)),
                "a physical thread segment was duplicated"
            );
            assert_eq!(
                segment["required_length_m"],
                channel["per_copy"]["required_length_m"]
            );
            if kind == "configured" {
                let cell = plan["production"]["parallel"]["selected"]["cells"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|cell| cell["cell"] == channel["cell"])
                    .unwrap();
                assert!(cell["copies"].as_array().unwrap().contains(&json!(copy)));
            } else {
                assert!(
                    plan["production"]["routing"]["selected"]["operations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|operation| operation["cell"] == channel["cell"]
                            && operation["operation_id"] == channel["operation_id"]
                            && operation["copy"] == copy)
                );
            }
        }
        let mut assigned: Vec<_> = purchased["material_orders"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|material| {
                material["allocation"]["selected_orders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|order| {
                        order["segment_indices"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|index| index.as_u64().unwrap() as usize)
                    })
            })
            .collect();
        assigned.sort_unstable();
        assert_eq!(assigned, (0..segments.len()).collect::<Vec<_>>());
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let study = json!({"schema":"ftx-material-study/1",
            "variants":[{"key":"split","changes":{"schema":"ftx-material-bindings/1",
                "default":pattern["fabric"]["material"]}}],"sewing":options,
            "comparison":{"basis":"nominal","required_consumers":["sewing_purchasing"],
                "objectives":[{"metric":"thread_observed_order_cost","direction":"minimize"}]}});
        let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
        assert_eq!(report["comparison"]["frontier"], json!(["split"]));
        assert_eq!(
            report["alternatives"][0]["metrics"]["thread_observed_order_cost"],
            purchased["selected_observed_order_total"]
        );
        let directory = workspace();
        for (name, text) in [
            ("pattern.json", PATTERN.to_owned()),
            ("options.json", options_text),
            ("study.json", study.to_string()),
        ] {
            fs::write(directory.join(name), text).unwrap();
        }
        for main in [false, true] {
            for (action, input, expected) in [
                ("sew-plan", "options.json", &plan),
                ("sew-stitches", "options.json", &program),
                ("study", "study.json", &report),
            ] {
                assert_eq!(
                    run(main, &directory, action, "pattern.json", input),
                    *expected,
                    "{kind}/{main}/{action}"
                );
            }
        }
    }
}

#[test]
fn heterogeneous_recipe_selection_uses_cell_setup_domains_and_refuses_other_allocation_optima() {
    let options: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    let mut request = json!({"schema":"ftx-sewing-selection/5","options":options,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "alternatives":[{"operation":"join","recipes":[{"id":"faster-qualified",
            "needle":"example-needle","thread":"example-thread-a","max_stitch_mm":2.5,"stitches_per_minute":1000.0}]}]});
    let result = portable(ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap());
    assert!(result["report"]["selected_plan"].is_object());
    assert_eq!(result["report"]["search_complete"], true);
    let selected = result["selected_options_json"].as_str().unwrap();
    assert_eq!(
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected).unwrap())["plan"],
        result["report"]["selected_plan"]
    );
    for (schema, objective) in [
        ("ftx-sewing-selection/1", "minimize_feed_seconds"),
        (
            "ftx-sewing-selection/3",
            "minimize_thread_observed_order_cost",
        ),
    ] {
        request["schema"] = json!(schema);
        request["objective"] = json!(objective);
        let refusal = ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap_err();
        assert!(
            refusal.message.contains("depend on that allocation"),
            "{refusal}"
        );
    }
}

#[test]
fn parallel_cells_replay_through_native_commands_studies_and_each_independent_cell() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("parallel.json"), PARALLEL).unwrap();
    let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, PARALLEL).unwrap());
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, PARALLEL).unwrap());
    let parallel = &plan["production"]["parallel"];
    assert_eq!(plan["schema"], "ftx-sewing-plan/16");
    assert_eq!(program["schema"], "ftx-sewing-program/5");
    assert_eq!(program["plan"], plan);
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 25500);
    assert_eq!(parallel["baseline"]["makespan_milliseconds"], 41100);
    assert_eq!(parallel["optimality_proven"], true);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 240);
    for cell in parallel["selected"]["cells"].as_array().unwrap() {
        let copies = cell["copies"].as_array().unwrap();
        if copies.is_empty() {
            continue;
        }
        let source = plan["options"]["production"]["parallel"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|source| source["id"] == cell["cell"])
            .unwrap();
        let mut options = plan["options"].clone();
        options["production"]
            .as_object_mut()
            .unwrap()
            .remove("parallel");
        options["production"]["production_copies"] = json!(copies.len());
        options["production"]["ordering"] = source["ordering"].clone();
        options["production"]["ordering"]["max_search_nodes"] = cell["schedule_node_limit"].clone();
        options["production"]["handling"] = source["handling"].clone();
        options["production"]["workholding"] = source["workholding"].clone();
        let replay =
            portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &options.to_string()).unwrap());
        assert_eq!(replay["production"], cell["schedule"]);
        let stream: Vec<_> = program["stitches"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|step| step["cell"] == cell["cell"])
            .collect();
        assert_eq!(stream.len(), copies.len() * 80);
        assert!(stream.iter().all(|step| copies.contains(&step["copy"])));
    }
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let mut study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"cells","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],
        "sewing":serde_json::from_str::<Value>(PARALLEL).unwrap(),
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}],
            "constraints":[{"metric":"sewing_parallel_makespan_seconds","maximum":26.0}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &report["alternatives"][0];
    assert_eq!(row["sewing"]["result"]["production"], plan["production"]);
    assert_eq!(row["metrics"]["sewing_parallel_makespan_seconds"], 25.5);
    assert_eq!(row["metrics"]["feed_seconds"], 24.0);
    assert!(row["metrics"]["sewing_modeled_production_seconds"].is_null());
    assert!(row["metrics"]["sewing_setup_seconds"].is_null());
    assert_eq!(report["comparison"]["frontier"], json!(["cells"]));
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-plan",
                "pattern.json",
                "parallel.json"
            ),
            plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "parallel.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
    }
    study["sewing"]["production"]["parallel"]["allow_estimates"] = json!(false);
    let refused = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(refused["alternatives"][0]["binding"]["status"], "available");
    assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
    assert!(refused["alternatives"][0]["metrics"]["sewing_parallel_makespan_seconds"].is_null());
    assert_eq!(refused["comparison"]["frontier"], json!([]));
    assert_eq!(
        fs::read_to_string(directory.join("parallel.json")).unwrap(),
        PARALLEL
    );
}

#[test]
fn completion_deadline_selects_a_costlier_complete_job_and_replays_every_consumer() {
    use ftx_export::sewing::production::workholding::{machine_sha256, qualification_sha256};

    let mut request: Value = serde_json::from_str(include_str!(
        "../../../examples/sewing-thread-cost-selection.json"
    ))
    .unwrap();
    let typed: ftx_export::sewing::SewOptions =
        serde_json::from_value(request["options"].clone()).unwrap();
    let locks: Vec<_> = typed
        .qualifications
        .iter()
        .map(|qualification| {
            json!({"id":qualification.id,"sha256":qualification_sha256(qualification).unwrap()})
        })
        .collect();
    let mut handling =
        serde_json::from_str::<Value>(HANDLING).unwrap()["production"]["handling"].clone();
    handling["machine_sha256"] = json!(machine_sha256(&typed.machine).unwrap());
    handling["qualifications"] = json!({"side":locks});
    handling["initial_milliseconds"] = json!({"side":100});
    handling["final_milliseconds"] = json!({"side":200});
    handling["transitions"] = json!([]);
    let mut ordering =
        serde_json::from_str::<Value>(TIMED_SELECTION).unwrap()["options"]["ordering"].clone();
    ordering["objective"] = json!("minimize_production_time");
    for transition in ordering["setup_times"]["transitions"]
        .as_array_mut()
        .unwrap()
    {
        transition["milliseconds"] = json!(1000);
    }
    request["options"]["production"] =
        json!({"production_copies":1,"ordering":ordering,"handling":handling});
    let unconstrained = portable(ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap());
    assert_eq!(
        unconstrained["report"]["selected_choices"],
        json!({"side":"template"})
    );
    assert_eq!(unconstrained["report"]["selected_thread_order_cost"], 10.0);
    request["completion_deadline_milliseconds"] = json!(3300);
    let selected = portable(ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap());
    let selection = &selected["report"];
    assert_eq!(selection["schema"], "ftx-sewing-selection-report/7");
    let retained: ftx_export::sewing_selection::Request =
        serde_json::from_value(request.clone()).unwrap();
    assert_eq!(
        selection["request"],
        serde_json::to_value(retained).unwrap()
    );
    assert_eq!(
        selection["selected_choices"],
        json!({"side":"faster-qualified"})
    );
    assert_eq!(selection["selected_thread_order_cost"], 14.0);
    assert_eq!(selection["optimality_proven"], true);
    assert_eq!(selection["unresolved_trials"], 0);
    for (trial, status, seconds, cost) in [(0, "excluded", 4.3, 10.0), (1, "feasible", 3.3, 14.0)] {
        let receipt = &selection["trials"][trial]["completion_deadline"];
        assert_eq!(receipt["schema"], "ftx-sewing-completion-deadline/1");
        assert_eq!(receipt["status"], status);
        assert_eq!(receipt["basis"], "serial_feed_setup_handling/1");
        assert_eq!(receipt["limit_milliseconds"], 3300);
        assert_eq!(receipt["timing_optimality_proven"], true);
        assert!((receipt["selected_completion_seconds"].as_f64().unwrap() - seconds).abs() < 1e-12);
        assert_eq!(selection["trials"][trial]["thread_order_cost"], cost);
    }
    let options = selected["selected_options_json"].as_str().unwrap();
    let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, options).unwrap());
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, options).unwrap());
    assert_eq!(selection["selected_plan"], plan);
    assert_eq!(program["plan"], plan);
    assert_eq!(plan["feed_seconds"], 2.0);
    assert_eq!(
        plan["production"]["ordering"]["handling_timing"]["selected_handling_milliseconds"],
        300
    );
    assert_eq!(
        plan["production"]["ordering"]["timing"]["selected_setup_milliseconds"],
        1000
    );

    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let mut study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"retained","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing_selection":request,
        "assembly_mass":{"schema":"ftx-assembly-mass/1","inventory_complete":true,
            "extras":[],"seam_allowance_mm":0},
        "comparison":{"basis":"nominal","required_consumers":["sewing_purchasing"],
            "objectives":[{"metric":"thread_observed_order_cost","direction":"minimize"}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &report["alternatives"][0];
    assert_eq!(report["comparison"]["frontier"], json!(["retained"]));
    assert_eq!(
        row["sewing_selection"]["result"]["trials"],
        selection["trials"]
    );
    assert_eq!(row["sewing"]["result"]["production"], plan["production"]);
    assert_eq!(row["metrics"]["thread_observed_order_cost"], 14.0);
    assert_eq!(row["assembly_mass"]["status"], "available");
    let bound = row["binding"]["result"]["pattern_json"].as_str().unwrap();
    assert_eq!(
        row["sewing"]["result"],
        portable(ftx_wasm::manufacturing::sew_plan(bound, options).unwrap())
    );
    let directory = workspace();
    for (name, text) in [
        ("pattern.json", PATTERN.to_owned()),
        ("selection.json", request.to_string()),
        ("selection-report.json", selected.to_string()),
        ("options.json", options.to_owned()),
        ("program.json", program.to_string()),
        ("study.json", study.to_string()),
        ("study-report.json", report.to_string()),
    ] {
        fs::write(directory.join(name), text).unwrap();
    }
    for main in [false, true] {
        for (action, input, expected) in [
            ("sew-select", "selection.json", &selected),
            ("sew-plan", "options.json", &plan),
            ("sew-stitches", "options.json", &program),
            ("study", "study.json", &report),
        ] {
            assert_eq!(
                run(main, &directory, action, "pattern.json", input),
                *expected
            );
        }
    }
    if let Some(capture) = std::env::var_os("FTX_ROUTED_FIXTURE_REPLAY") {
        use std::io::Write;
        let capture = PathBuf::from(capture).join("deadline-cost");
        fs::create_dir_all(&capture).unwrap();
        for name in [
            "pattern.json",
            "selection.json",
            "selection-report.json",
            "options.json",
            "program.json",
            "study.json",
            "study-report.json",
        ] {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(capture.join(name))
                .unwrap()
                .write_all(&fs::read(directory.join(name)).unwrap())
                .unwrap();
        }
    }
    // One millisecond less excludes both complete jobs without erasing independent mass.
    study["sewing_selection"]["completion_deadline_milliseconds"] = json!(3299);
    let refused = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    let row = &refused["alternatives"][0];
    assert_eq!(row["sewing"]["status"], "refused");
    assert_eq!(row["assembly_mass"]["status"], "available");
    assert_eq!(
        row["sewing_selection"]["result"]["no_feasible_listed_recipe"],
        true
    );
    assert!(row["metrics"]["thread_observed_order_cost"].is_null());
    assert_eq!(refused["comparison"]["frontier"], json!([]));
}

#[test]
fn parallel_recipe_selection_uses_elapsed_completion_and_preserves_independent_consumer_failures() {
    let directory = workspace();
    let options: Value = serde_json::from_str(PARALLEL).unwrap();
    let mut request = json!({"schema":"ftx-sewing-selection/5","options":options,
        "objective":"minimize_parallel_makespan","max_plan_evaluations":2,
        "alternatives":[{"operation":"join","recipes":[{"id":"faster-qualified",
            "needle":"example-needle","thread":"example-thread-a",
            "max_stitch_mm":2.5,"stitches_per_minute":1000.0}]}]});
    let result = portable(ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap());
    let report = &result["report"];
    assert_eq!(report["schema"], "ftx-sewing-selection-report/5");
    assert_eq!(
        report["selected_choices"],
        json!({"join":"faster-qualified"})
    );
    assert_eq!(report["optimality_proven"], true);
    assert_eq!(report["trials"][0]["objective_seconds"], 25.5);
    assert_eq!(report["selected_objective_seconds"], 22.3);
    let selected = result["selected_options_json"].as_str().unwrap();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected).unwrap());
    assert_eq!(program["plan"], report["selected_plan"]);
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("selection.json"), request.to_string()).unwrap();
    fs::write(directory.join("selected.json"), selected).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            result
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "selected.json"
            ),
            program
        );
    }
    // Forty allocation transitions, six count trials and three reserved schedule replays.
    request["options"]["production"]["parallel"]["max_search_nodes"] = json!(49);
    let bounded = portable(ftx_wasm::sew_select(PATTERN, &request.to_string()).unwrap());
    assert_eq!(bounded["report"]["search_complete"], true);
    assert_eq!(bounded["report"]["optimality_proven"], false);
    assert!(bounded["report"]["unresolved_trials"].as_u64().unwrap() > 0);
    assert!(bounded["report"]["selected_plan"].is_object());
    request["options"] = options.clone();
    request["max_plan_evaluations"] = json!(64);
    assert_eq!(
        ftx_wasm::sew_select(PATTERN, &request.to_string())
            .unwrap_err()
            .code,
        ftx_core::RefusalCode::BudgetExceeded
    );
    request["max_plan_evaluations"] = json!(2);
    // Invalid scheduling is one independent consumer, not a reason to erase complete assembly mass.
    request["options"]["ordering"] = options["production"]["ordering"].clone();
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"independent","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing_selection":request,
        "assembly_mass":{"schema":"ftx-assembly-mass/1","inventory_complete":true,
            "extras":[],"seam_allowance_mm":0}});
    let outcome = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(
        outcome["alternatives"][0]["assembly_mass"]["status"],
        "available"
    );
    assert_eq!(outcome["alternatives"][0]["sewing"]["status"], "refused");
    assert!(outcome["alternatives"][0]["metrics"]["sewing_parallel_makespan_seconds"].is_null());
}

#[test]
fn both_native_plan_and_stitch_commands_execute_the_documented_batch_and_match_portable() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("options.json"), OPTIONS).unwrap();
    let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, OPTIONS).unwrap());
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, OPTIONS).unwrap());
    assert_eq!(plan["schema"], "ftx-sewing-plan/12");
    assert_eq!(plan["production"]["production_copies"], 3);
    assert_eq!(plan["production"]["stitch_intervals"], 240);
    assert_eq!(plan["production"]["feed_seconds"], 24.0);
    assert_eq!(
        plan["production"]["ordering"]["timing"]["feed_and_setup_seconds"],
        25.5
    );
    assert_eq!(program["schema"], "ftx-sewing-program/4");
    assert_eq!(program["stitches"].as_array().unwrap().len(), 240);
    assert_eq!(program["plan"], plan);
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
    }
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        PATTERN
    );
    assert_eq!(
        fs::read_to_string(directory.join("options.json")).unwrap(),
        OPTIONS
    );
}

#[test]
fn finite_fixture_inventory_changes_both_native_schedules_and_the_real_stitch_program() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    for (capacity, setup_seconds) in [(1, 6.5), (2, 4.0), (3, 1.5)] {
        let mut options: Value = serde_json::from_str(WORKHOLDING).unwrap();
        options["production"]["workholding"]["resources"][0]["capacity"] = json!(capacity);
        let text = options.to_string();
        let filename = format!("fixtures-{capacity}.json");
        fs::write(directory.join(&filename), &text).unwrap();
        let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, &text).unwrap());
        let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
        assert_eq!(plan["schema"], "ftx-sewing-plan/13");
        assert_eq!(plan["production"]["schema"], "ftx-sewing-production/2");
        assert_eq!(plan["production"]["stitch_intervals"], 240);
        assert_eq!(plan["production"]["feed_seconds"], 24.0);
        let ordering = &plan["production"]["ordering"];
        assert_eq!(ordering["optimality_proven"], true);
        assert_eq!(
            ordering["timing"]["feed_and_setup_seconds"],
            24.0 + setup_seconds
        );
        let workholding = &plan["production"]["workholding"];
        assert_eq!(workholding["schema"], "ftx-sewing-workholding/1");
        assert_eq!(workholding["fixture_geometry_and_access_validated"], false);
        assert_eq!(workholding["holds"].as_array().unwrap().len(), 3);
        let resource = workholding["resources"][0]["id"].as_str().unwrap();
        assert_eq!(workholding["baseline"]["peak_occupancy"][resource], 1);
        assert_eq!(
            workholding["selected"]["peak_occupancy"][resource],
            capacity
        );
        let timeline = workholding["selected"]["operations"].as_array().unwrap();
        assert_eq!(timeline.len(), 6);
        assert_eq!(timeline.last().unwrap()["occupied_after"][resource], 0);
        for (step, operation) in timeline
            .iter()
            .zip(ordering["selected_order"].as_array().unwrap())
        {
            assert_eq!(step["operation"], *operation);
            assert!(step["occupied_during"][resource].as_u64().unwrap() <= capacity);
        }
        assert_eq!(program["plan"], plan);
        assert_eq!(program["stitches"].as_array().unwrap().len(), 240);
        assert_eq!(plan["hardware_execution_authorized"], false);
        for main in [false, true] {
            assert_eq!(
                run(main, &directory, "sew-plan", "pattern.json", &filename),
                plan
            );
            assert_eq!(
                run(main, &directory, "sew-stitches", "pattern.json", &filename),
                program
            );
        }
        assert_eq!(fs::read_to_string(directory.join(filename)).unwrap(), text);
    }
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        PATTERN
    );
}

#[test]
fn both_native_commands_and_portable_exports_enforce_the_same_planar_tool_sweep() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("access.json"), ACCESS).unwrap();
    let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, ACCESS).unwrap());
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, ACCESS).unwrap());
    assert_eq!(plan["schema"], "ftx-sewing-plan/14");
    assert_eq!(program["plan"], plan);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 240);
    for seam in plan["seams"].as_array().unwrap() {
        assert_eq!(seam["access"]["minimum_clearance_mm"], 3.0);
        assert_eq!(seam["access"]["checked_segments"], 40);
        assert_eq!(seam["access"]["physical_access_validated"], false);
    }
    let mut collision: Value = serde_json::from_str(ACCESS).unwrap();
    collision["passes"][0]["access"]["tool_radius_mm"] = json!(6.0);
    let collision = collision.to_string();
    fs::write(directory.join("collision.json"), &collision).unwrap();
    assert!(
        ftx_wasm::manufacturing::sew_plan(PATTERN, &collision)
            .unwrap_err()
            .message
            .contains("planar access")
    );
    assert!(
        ftx_wasm::manufacturing::sew_stitches(PATTERN, &collision)
            .unwrap_err()
            .message
            .contains("planar access")
    );
    for main in [false, true] {
        for (action, expected) in [("sew-plan", &plan), ("sew-stitches", &program)] {
            assert_eq!(
                run(main, &directory, action, "pattern.json", "access.json"),
                *expected
            );
            let mut command = Command::new(if main {
                env!("CARGO_BIN_EXE_ftx")
            } else {
                env!("CARGO_BIN_EXE_ftx-materials")
            });
            command.current_dir(&directory);
            if main {
                command.args(["--json", "materials"]);
            }
            let refused = command
                .args([action, "pattern.json", "collision.json"])
                .output()
                .unwrap();
            assert!(!refused.status.success());
            let message = format!(
                "{}{}",
                String::from_utf8_lossy(&refused.stdout),
                String::from_utf8_lossy(&refused.stderr)
            );
            assert!(message.contains("planar access"), "{message}");
        }
    }
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        PATTERN
    );
    assert_eq!(
        fs::read_to_string(directory.join("access.json")).unwrap(),
        ACCESS
    );
    assert_eq!(
        fs::read_to_string(directory.join("collision.json")).unwrap(),
        collision
    );
}

#[test]
fn qualified_handling_changes_the_actual_batch_and_replays_through_study_and_commands() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    fs::write(directory.join("handling.json"), HANDLING).unwrap();
    let plan = portable(ftx_wasm::manufacturing::sew_plan(PATTERN, HANDLING).unwrap());
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, HANDLING).unwrap());
    assert_eq!(plan["schema"], "ftx-sewing-plan/15");
    assert_eq!(program["plan"], plan);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 240);
    let production = &plan["production"];
    assert_eq!(
        production["ordering"]["selected_order"],
        json!([
            "0/join",
            "0/reinforce",
            "1/join",
            "1/reinforce",
            "2/join",
            "2/reinforce"
        ])
    );
    assert_eq!(production["ordering"]["optimality_proven"], true);
    assert_eq!(
        production["ordering"]["timing"]["selected_setup_milliseconds"],
        6500
    );
    let timing = &production["ordering"]["handling_timing"];
    assert_eq!(timing["selected_handling_milliseconds"], 10600);
    assert!(
        (timing["selected_modeled_production_seconds"]
            .as_f64()
            .unwrap()
            - 41.1)
            .abs()
            < 1e-12
    );
    assert_eq!(
        production["handling"]["selected"]["steps"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(
        production["workholding"]["selected"]["peak_occupancy"]["holding-jig"],
        1
    );
    assert_eq!(plan["hardware_execution_authorized"], false);

    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let mut request = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"retained","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],
        "sewing":serde_json::from_str::<Value>(HANDLING).unwrap(),
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_modeled_production_seconds","direction":"minimize"}],
            "constraints":[{"metric":"sewing_handling_seconds","maximum":11.0}]}});
    let report = portable(ftx_wasm::materials::study(PATTERN, &request.to_string()).unwrap());
    let row = &report["alternatives"][0];
    let bound_pattern = row["binding"]["result"]["pattern_json"].as_str().unwrap();
    let resolved_options = row["sewing"]["result"]["options"].to_string();
    assert_eq!(
        row["sewing"]["result"],
        portable(ftx_wasm::manufacturing::sew_plan(bound_pattern, &resolved_options).unwrap())
    );
    assert_eq!(row["sewing"]["result"]["production"], *production);
    assert_eq!(row["metrics"]["sewing_handling_seconds"], 10.6);
    assert_eq!(
        row["metrics"]["sewing_modeled_production_seconds"],
        timing["selected_modeled_production_seconds"]
    );
    assert_eq!(report["comparison"]["frontier"], json!(["retained"]));
    fs::write(directory.join("study.json"), request.to_string()).unwrap();
    fs::write(directory.join("bound.json"), bound_pattern).unwrap();
    fs::write(directory.join("resolved.json"), &resolved_options).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-plan",
                "pattern.json",
                "handling.json"
            ),
            plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "handling.json"
            ),
            program
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            report
        );
        assert_eq!(
            run(main, &directory, "sew-plan", "bound.json", "resolved.json"),
            row["sewing"]["result"]
        );
    }

    // Unsupported source qualification withdraws the time objective without erasing binding.
    request["sewing"]["production"]["handling"]["machine_sha256"] = json!("0".repeat(64));
    let refused = portable(ftx_wasm::materials::study(PATTERN, &request.to_string()).unwrap());
    assert_eq!(refused["alternatives"][0]["binding"]["status"], "available");
    assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
    assert!(refused["alternatives"][0]["metrics"]["sewing_modeled_production_seconds"].is_null());
    assert_eq!(refused["comparison"]["frontier"], json!([]));
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        PATTERN
    );
    assert_eq!(
        fs::read_to_string(directory.join("handling.json")).unwrap(),
        HANDLING
    );
}

#[test]
fn cutting_quantity_reaches_batch_studies_and_exact_standalone_native_replay() {
    let directory = workspace();
    let mut pattern: Value = serde_json::from_str(PATTERN).unwrap();
    pattern["fabric"]["material"]["record"]["properties"]["width"] = json!({
        "value":0.2,"unit":"m","evidence":"estimate","source":"test",
        "method":"Synthetic stock width for complete production integration"
    });
    let pattern_text = pattern.to_string();
    fs::write(directory.join("pattern.json"), &pattern_text).unwrap();
    let mut options: Value = serde_json::from_str(OPTIONS).unwrap();
    options["production"]
        .as_object_mut()
        .unwrap()
        .remove("production_copies");
    let mut study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"original","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],
        "cutting":{"copies":3,"gap_mm":2.0,"edge_margin_mm":0.0,"end_margin_mm":0.0},
        "sewing":options,
        "comparison":{"basis":"nominal","required_consumers":["cutting","sewing"],
            "objectives":[{"metric":"sewing_feed_and_setup_seconds","direction":"minimize"}]}});
    let expected = portable(ftx_wasm::materials::study(&pattern_text, &study.to_string()).unwrap());
    let row = &expected["alternatives"][0];
    assert_eq!(row["cutting"]["status"], "available");
    assert_eq!(row["sewing"]["status"], "available");
    let plan = &row["sewing"]["result"];
    assert_eq!(plan["options"]["production"]["production_copies"], 3);
    assert_eq!(row["metrics"]["stitch_intervals"], 240);
    assert_eq!(row["metrics"]["feed_seconds"], 24.0);
    assert_eq!(row["metrics"]["sewing_setup_seconds"], 1.5);
    assert_eq!(row["metrics"]["sewing_feed_and_setup_seconds"], 25.5);
    assert_eq!(expected["comparison"]["frontier"], json!(["original"]));
    fs::write(directory.join("study.json"), study.to_string()).unwrap();
    fs::write(
        directory.join("bound.json"),
        row["binding"]["result"]["pattern_json"].as_str().unwrap(),
    )
    .unwrap();
    fs::write(directory.join("resolved.json"), plan["options"].to_string()).unwrap();
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            expected
        );
        assert_eq!(
            run(main, &directory, "sew-plan", "bound.json", "resolved.json"),
            *plan
        );
    }

    // A contradictory authored schedule withdraws sewing while preserving independent stock planning.
    study["sewing"]["production"]["production_copies"] = json!(2);
    fs::write(directory.join("mismatch.json"), study.to_string()).unwrap();
    let refused = portable(ftx_wasm::materials::study(&pattern_text, &study.to_string()).unwrap());
    assert_eq!(refused["alternatives"][0]["cutting"], row["cutting"]);
    assert_eq!(refused["alternatives"][0]["sewing"]["status"], "refused");
    assert!(refused["alternatives"][0]["metrics"]["feed_seconds"].is_null());
    assert_eq!(refused["comparison"]["frontier"], json!([]));
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "mismatch.json"),
            refused
        );
    }
    assert_eq!(
        fs::read_to_string(directory.join("pattern.json")).unwrap(),
        pattern_text
    );
}

#[test]
fn complete_batch_timing_changes_recipe_choice_and_both_commands_replay_the_selected_plan() {
    let directory = workspace();
    fs::write(directory.join("pattern.json"), PATTERN).unwrap();
    let single = portable(ftx_wasm::sew_select(PATTERN, TIMED_SELECTION).unwrap());
    assert_eq!(single["report"]["selected_objective_seconds"], 8.0);
    assert_eq!(
        single["report"]["selected_choices"],
        json!({"join":"template","finish":"template"})
    );
    let mut request: Value = serde_json::from_str(TIMED_SELECTION).unwrap();
    let ordering = request["options"]
        .as_object_mut()
        .unwrap()
        .remove("ordering")
        .unwrap();
    request["options"]["production"] = json!({"production_copies":3,"ordering":ordering});
    let text = request.to_string();
    fs::write(directory.join("selection.json"), &text).unwrap();
    let selected = portable(ftx_wasm::sew_select(PATTERN, &text).unwrap());
    assert_eq!(selected["report"]["selected_objective_seconds"], 22.0);
    assert_eq!(
        selected["report"]["selected_choices"],
        json!({"join":"fast","finish":"fast"})
    );
    assert_eq!(selected["report"]["optimality_proven"], true);
    assert_eq!(
        selected["report"]["trials"]
            .as_array()
            .unwrap()
            .iter()
            .map(|trial| trial["objective_seconds"].as_f64().unwrap())
            .collect::<Vec<_>>(),
        [24.0, 35.0, 28.0, 22.0]
    );
    fs::write(
        directory.join("selected.json"),
        selected["selected_options_json"].as_str().unwrap(),
    )
    .unwrap();
    let program = portable(
        ftx_wasm::manufacturing::sew_stitches(
            PATTERN,
            selected["selected_options_json"].as_str().unwrap(),
        )
        .unwrap(),
    );
    assert_eq!(program["plan"], selected["report"]["selected_plan"]);
    assert_eq!(program["plan"]["feed_seconds"], 4.0);
    assert_eq!(program["plan"]["production"]["feed_seconds"], 12.0);
    assert_eq!(program["stitches"].as_array().unwrap().len(), 150);
    for main in [false, true] {
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            selected
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "selected.json"
            ),
            program
        );
    }
    assert_eq!(
        fs::read_to_string(directory.join("selection.json")).unwrap(),
        text
    );
}

#[test]
fn parallel_feed_shared_operator_replays_deadlines_recipe_selection_and_material_comparison() {
    let directory = workspace();
    let mut options = shared_operator_options(false);
    let parallel = &mut options["production"]["parallel"];
    parallel["objective"] = json!("minimize_feed_milliseconds");
    parallel["feed_time_search"] = json!({});
    parallel["cells"][1]["available_at_milliseconds"] = json!(20000);
    refresh_shared_cell_locks(&mut options);
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let parallel = &plan["production"]["parallel"];
    // All three garments on B use six independent ceil(4/3 s) feed slots.
    // Initial setup/load, two inter-copy moves, three within-copy moves and
    // final unloading add 3100 ms after the cell opens at 20000 ms.
    assert_eq!(plan["schema"], "ftx-sewing-plan/39");
    assert_eq!(plan["production"]["schema"], "ftx-sewing-production/27");
    assert_eq!(parallel["schema"], "ftx-sewing-parallel/12");
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 31104);
    assert_eq!(
        parallel["feed_time_search"]["selected_feed_milliseconds"],
        8004
    );
    assert_eq!(parallel["feed_time_search"]["optimality_proven"], true);
    assert_eq!(
        parallel["feed_time_search"]["search_scope"],
        "shared_operator_bounded_joint_operation_order_search/1"
    );
    assert_eq!(parallel["time_basis"], "ceil_operation_feed_milliseconds/1");

    let pass = &options["passes"][0];
    let selection = json!({"schema":"ftx-sewing-selection/9","options":options,
        "objective":"minimize_parallel_feed_milliseconds","max_plan_evaluations":2,
        "completion_deadline_milliseconds":27336,
        "alternatives":[{"operation":"join","recipes":[{"id":"same-qualified-recipe",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let selected = portable(ftx_wasm::sew_select(PATTERN, &selection.to_string()).unwrap());
    // The inclusive deadline admits one garment on A and two on B: 8000 + 4*1334.
    assert_eq!(
        selected["report"]["selected_scheduled_feed_milliseconds"],
        13336
    );
    assert_eq!(selected["report"]["optimality_proven"], true);
    let selected_options = selected["selected_options_json"].as_str().unwrap();
    let replay =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected_options).unwrap());
    assert_eq!(replay["plan"], selected["report"]["selected_plan"]);
    let chosen = &replay["plan"]["production"]["parallel"];
    assert_eq!(chosen["selected"]["makespan_milliseconds"], 27336);
    assert_eq!(
        chosen["feed_time_search"]["completion_deadline_milliseconds"],
        27336
    );
    let mut release = 0;
    for phase in chosen["shared_operator"]["selected"]["steps"]
        .as_array()
        .unwrap()
    {
        assert!(phase["departure_milliseconds"].as_u64().unwrap() >= release);
        release = phase["operator_release_milliseconds"].as_u64().unwrap();
    }
    assert_eq!(release, 27336);
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"shared-feed","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing_selection":selection,
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_scheduled_feed_milliseconds","direction":"minimize"},
                {"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let studied = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(studied["comparison"]["frontier"], json!(["shared-feed"]));
    assert_eq!(
        studied["comparison"]["alternatives"][0]["readings"]["sewing_scheduled_feed_milliseconds"]
            ["value"],
        13336.0
    );
    for (name, value) in [
        ("pattern.json", PATTERN.to_owned()),
        ("options.json", text.clone()),
        ("selection.json", selection.to_string()),
        ("study.json", study.to_string()),
        ("selected.json", selected_options.to_owned()),
    ] {
        fs::write(directory.join(name), value).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            selected
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            studied
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "selected.json"
            ),
            replay
        );
    }
    assert_eq!(
        fs::read_to_string(directory.join("options.json")).unwrap(),
        text
    );
    options["production"]["parallel"]["cells"][1]["available_at_milliseconds"] = json!(20001);
    assert!(ftx_wasm::manufacturing::sew_plan(PATTERN, &options.to_string()).is_err());
}

#[test]
fn parallel_feed_replays_exact_work_and_deadline_choices_through_both_clis_and_portable() {
    let directory = workspace();
    let mut options: Value = serde_json::from_str(HETEROGENEOUS).unwrap();
    options["production"]["parallel"]["objective"] = json!("minimize_feed_milliseconds");
    options["production"]["parallel"]["feed_time_search"] = json!({});
    options["production"]["parallel"]["cells"][1]["available_at_milliseconds"] = json!(20000);
    let program =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &options.to_string()).unwrap());
    let parallel = &program["plan"]["production"]["parallel"];
    assert_eq!(parallel["selected"]["makespan_milliseconds"], 31100);
    assert_eq!(
        parallel["feed_time_search"]["selected_feed_milliseconds"],
        8000
    );
    assert_eq!(parallel["feed_time_search"]["optimality_proven"], true);
    assert_eq!(parallel["optimality_proven"], false);

    let pass = &options["passes"][0];
    let selection = json!({"schema":"ftx-sewing-selection/9","options":options,
        "objective":"minimize_parallel_feed_milliseconds","max_plan_evaluations":2,
        "completion_deadline_milliseconds":27334,
        "alternatives":[{"operation":"join","recipes":[{"id":"same-qualified-recipe",
            "needle":pass["needle"],"thread":pass["thread"],"max_stitch_mm":pass["max_stitch_mm"],
            "stitches_per_minute":pass["stitches_per_minute"]}]}]});
    let selected = portable(ftx_wasm::sew_select(PATTERN, &selection.to_string()).unwrap());
    assert_eq!(
        selected["report"]["selected_scheduled_feed_milliseconds"],
        13334
    );
    assert_eq!(selected["report"]["optimality_proven"], true);
    let selected_options = selected["selected_options_json"].as_str().unwrap();
    let replay =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected_options).unwrap());
    assert_eq!(replay["plan"], selected["report"]["selected_plan"]);
    assert_eq!(
        replay["plan"]["production"]["parallel"]["selected"]["makespan_milliseconds"],
        27334
    );
    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({"schema":"ftx-material-study/1",
        "variants":[{"key":"feed","changes":{"schema":"ftx-material-bindings/1",
            "default":pattern["fabric"]["material"]}}],"sewing_selection":selection,
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_scheduled_feed_milliseconds","direction":"minimize"},
                {"metric":"sewing_parallel_makespan_seconds","direction":"minimize"}]}});
    let studied = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(studied["comparison"]["frontier"], json!(["feed"]));
    assert_eq!(
        studied["comparison"]["alternatives"][0]["readings"]["sewing_scheduled_feed_milliseconds"]
            ["value"],
        13334.0
    );
    for (name, text) in [
        ("pattern.json", PATTERN.to_owned()),
        ("options.json", options.to_string()),
        ("selection.json", selection.to_string()),
        ("study.json", study.to_string()),
    ] {
        fs::write(directory.join(name), text).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            program["plan"]
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "options.json"
            ),
            program
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            selected
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            studied
        );
    }
}

#[test]
fn delivery_tardiness_selection_replays_deadlines_and_studies_through_both_clis_and_portable() {
    let directory = workspace();
    let mut options = routed_specialist_options();
    options["production"]["routing"]["objective"] = json!("minimize_maximum_tardiness");
    options["production"]["routing"]["copy_windows"] = json!({
        "model": "explicit_copy_release_and_completion/1",
        "copies": [
            {"copy": 1, "available_at_milliseconds": 0, "due_at_milliseconds": 7000},
            {"copy": 0, "available_at_milliseconds": 0, "due_at_milliseconds": 20000}
        ],
        "source": {
            "reference": "test:native-delivery-tardiness-selection",
            "accessed_on": "2026-11-29",
            "note": "Synthetic arrivals and authored copy due times; no empirical factory qualification"
        },
        "method": "Synthetic copy availability and soft due times at final unloading",
        "conditions": {},
        "evidence": "estimate",
        "allow_estimates": true
    });
    let text = options.to_string();
    let program = portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, &text).unwrap());
    let plan = &program["plan"];
    let tardiness = &plan["production"]["routing"]["maximum_tardiness"];
    let direct_tardiness = tardiness["selected_milliseconds"].as_u64().unwrap();
    assert!(direct_tardiness > 0);
    assert_eq!(tardiness["optimality_proven"], true);
    let makespan = plan["production"]["routing"]["selected"]["makespan_milliseconds"]
        .as_u64()
        .unwrap();

    let pass = &options["passes"][0];
    let selection = json!({
        "schema": "ftx-sewing-selection/10",
        "options": options,
        "objective": "minimize_maximum_tardiness_milliseconds",
        "max_plan_evaluations": 2,
        "completion_deadline_milliseconds": makespan,
        "alternatives": [{
            "operation": "join",
            "recipes": [{
                "id": "same-qualified-recipe",
                "needle": pass["needle"],
                "thread": pass["thread"],
                "max_stitch_mm": pass["max_stitch_mm"],
                "stitches_per_minute": pass["stitches_per_minute"]
            }]
        }]
    });
    let selected = portable(ftx_wasm::sew_select(PATTERN, &selection.to_string()).unwrap());
    assert_eq!(
        selected["report"]["schema"],
        "ftx-sewing-selection-report/10"
    );
    assert_eq!(
        selected["report"]["selected_maximum_tardiness_milliseconds"],
        direct_tardiness
    );
    assert!(selected["report"]["selected_scheduled_feed_milliseconds"].is_null());
    assert_eq!(selected["report"]["optimality_proven"], true);
    assert!(
        selected["report"]["request"]["options"]["production"]["routing"]["copy_windows"]["copies"]
            [0]["complete_by_milliseconds"]
            .is_null()
    );
    let selected_options = selected["selected_options_json"].as_str().unwrap();
    let parsed_selected: Value = serde_json::from_str(selected_options).unwrap();
    for copy in parsed_selected["production"]["routing"]["copy_windows"]["copies"]
        .as_array()
        .unwrap()
    {
        assert_eq!(copy["complete_by_milliseconds"], makespan);
    }
    let replay =
        portable(ftx_wasm::manufacturing::sew_stitches(PATTERN, selected_options).unwrap());
    assert_eq!(replay["plan"], selected["report"]["selected_plan"]);

    let pattern: Value = serde_json::from_str(PATTERN).unwrap();
    let study = json!({
        "schema": "ftx-material-study/1",
        "variants": [{
            "key": "delivery",
            "changes": {
                "schema": "ftx-material-bindings/1",
                "default": pattern["fabric"]["material"]
            }
        }],
        "sewing_selection": selection,
        "comparison": {
            "basis": "nominal",
            "required_consumers": ["sewing"],
            "objectives": [{
                "metric": "sewing_parallel_makespan_seconds",
                "direction": "minimize"
            }]
        }
    });
    let studied = portable(ftx_wasm::materials::study(PATTERN, &study.to_string()).unwrap());
    assert_eq!(studied["comparison"]["frontier"], json!(["delivery"]));
    assert_eq!(
        studied["alternatives"][0]["sewing_selection"]["result"]["selected_maximum_tardiness_milliseconds"],
        direct_tardiness
    );
    for (name, body) in [
        ("pattern.json", PATTERN.to_owned()),
        ("options.json", text),
        ("selection.json", selection.to_string()),
        ("selected.json", selected_options.to_owned()),
        ("study.json", study.to_string()),
    ] {
        fs::write(directory.join(name), body).unwrap();
    }
    for main in [false, true] {
        assert_eq!(
            run(main, &directory, "sew-plan", "pattern.json", "options.json"),
            *plan
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-stitches",
                "pattern.json",
                "selected.json"
            ),
            replay
        );
        assert_eq!(
            run(
                main,
                &directory,
                "sew-select",
                "pattern.json",
                "selection.json"
            ),
            selected
        );
        assert_eq!(
            run(main, &directory, "study", "pattern.json", "study.json"),
            studied
        );
    }
}
