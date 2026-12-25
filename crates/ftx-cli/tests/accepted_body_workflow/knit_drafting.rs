//! Measured girths and an accepted synthetic shape reach the real three-branch knit compiler.
//! The existing synthetic closed prism tests source reuse, never anatomical or physical fit.

use super::{invoke, model_bytes_with_locals, receipt, setup};
use ftx_core::receipt::sha256_hex;
use ftx_pattern::BodyMeasure;
use serde_json::{Value, json};
use std::path::Path;

const CREATED: &str = "2026-11-28T12:00";
const SHAPE: &str = "synthetic-head-radius";

fn input() -> Value {
    json!({
        "machine":"hand-knit", "use_priors":false,
        "gauge":{"wales_per_100mm":20.0,"courses_per_100mm":25.0,"needle_pitch_mm":4.0,
            "yarn_tex":180.0,"thickness_mm":2.0,"relaxed_after_wash":true},
        "design":{"name":"synthetic-measured-pullover","wearer_age_class":"adult",
            "chest_ease_mm":21.0,"neck_ease_mm":10.0,"upper_arm_ease_mm":21.0,"wrist_ease_mm":-1.0,
            "yoke_depth_mm":40.0,"body_length_below_arm_mm":80.0,"sleeve_length_below_arm_mm":60.0,
            "hem_rib_courses":2,"collar_rib_courses":2,"cuff_rib_courses":2,
            "cam_setting":13.0,"yarn_id":"synthetic-yarn","body_carrier_id":"2",
            "left_sleeve_carrier_id":"1","right_sleeve_carrier_id":"3","has_hood_or_neck_drawstring":false}
    })
}

fn measurements() -> Value {
    let records: Vec<_> = [
        ("chest", 180.0),
        ("neck_base", 90.0),
        ("upper_arm", 60.0),
        ("wrist", 40.0),
    ]
    .into_iter()
    .map(|(name, value)| {
        ftx_measure::make_record(
            name,
            value,
            1.0,
            "MEASURED_TAPE",
            "synthetic numerical test only",
            None,
            "",
        )
        .unwrap()
    })
    .collect();
    json!({"schema":"fabric-measurements/1","wearer":{},"records":records,
        "fused":{"chest":{"value_mm":999.0}}})
}

fn text(value: &Value) -> String {
    format!("\n{}\n", serde_json::to_string_pretty(value).unwrap())
}

fn run(dir: &Path, output: &str, accepted: bool, expected: i32) -> Value {
    let mut args = vec![
        "knit",
        "measured",
        "--input",
        "design.json",
        "--measurements",
        "measurements.json",
        "--created",
        CREATED,
        "--out",
        output,
    ];
    if accepted {
        args.extend(["--body-fit", "fit.json", "--model", "model.ftxbody"]);
    }
    serde_json::from_slice(&invoke(dir, &args, expected).stdout).unwrap()
}

fn check_artifacts(dir: &Path, native: &Value, portable: &Value) {
    for key in [
        "pattern_sha256",
        "drafting",
        "body_source",
        "vm_report",
        "cert",
        "files",
    ] {
        assert_eq!(native["result"][key], portable[key], "{key}");
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("pattern.knit.json")).unwrap(),
        portable["pattern_json"].as_str().unwrap()
    );
    for entry in portable["files"].as_array().unwrap() {
        let bytes = std::fs::read(dir.join(entry["name"].as_str().unwrap())).unwrap();
        assert_eq!(entry["sha256"], sha256_hex(&bytes));
        assert_eq!(entry["bytes"], bytes.len());
    }
    assert_eq!(portable["fit_claimed"], false);
    assert_eq!(portable["hardware_execution_authorized"], false);
    assert!(!portable["archive_base64"].as_str().unwrap().is_empty());
}

#[test]
fn original_measurements_reach_identical_native_and_portable_pullover_artifacts() {
    let dir = setup();
    let design = text(&input());
    let evidence = text(&measurements());
    std::fs::write(dir.join("design.json"), &design).unwrap();
    std::fs::write(dir.join("measurements.json"), &evidence).unwrap();
    let native = run(&dir, "complete", false, 0);
    let request = json!({"input_json":design,"measurements_json":evidence,"created":CREATED});
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit_body::knit_body_json(&request.to_string(), &[]).unwrap(),
    )
    .unwrap();
    check_artifacts(&dir.join("complete"), &native, &portable);
    assert_eq!(
        std::fs::read_to_string(dir.join("complete/input.source.json")).unwrap(),
        design
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("complete/measurements.source.json")).unwrap(),
        evidence
    );
    assert_eq!(
        portable["drafting"]["dimensions"]["chest_girth_mm"]["body_value_mm"],
        180.0
    );
    let saved = std::fs::read(dir.join("complete/cert.json")).unwrap();
    run(&dir, "complete", false, 3);
    assert_eq!(
        std::fs::read(dir.join("complete/cert.json")).unwrap(),
        saved
    );

    let mut incomplete = measurements();
    incomplete["records"].as_array_mut().unwrap().pop();
    std::fs::write(dir.join("measurements.json"), text(&incomplete)).unwrap();
    run(&dir, "missing-wrist", false, 3);
    assert!(!dir.join("missing-wrist").exists());

    std::fs::write(dir.join("measurements.json"), &evidence).unwrap();
    let mut unqualified = input();
    unqualified["machine"] = json!("kniterate-7e");
    unqualified["gauge"]["needle_pitch_mm"] = json!(25.4 / 7.0);
    unqualified["design"]["cam_setting"] = json!(7.0);
    std::fs::write(dir.join("design.json"), text(&unqualified)).unwrap();
    let refused = run(&dir, "unqualified", false, 3);
    assert_eq!(refused["refusal"]["code"], "unqualified_process");
    assert!(!dir.join("unqualified").exists());
}

#[test]
fn measured_beanie_reaches_native_and_portable_artifacts_with_only_head_evidence() {
    let dir = setup();
    let mut design = input();
    design["garment"] = json!("beanie");
    design["design"] = json!({
        "name":"synthetic-measured-beanie","wearer_age_class":"infant_under3",
        "head_ease_mm":-21.0,"body_height_mm":101.0,"crown_depth_mm":91.0,
        "brim_rib_courses":8,"cam_setting":13.0,"yarn_id":"synthetic-yarn","carrier_id":"1"
    });
    let record = ftx_measure::make_record(
        "head",
        480.0,
        1.0,
        "MEASURED_TAPE",
        "synthetic numerical test only",
        None,
        "",
    )
    .unwrap();
    let evidence = json!({"schema":"fabric-measurements/1","wearer":{"age_months":30.0},
        "records":[record],"fused":{"head":{"value_mm":999.0}}});
    let design_text = text(&design);
    let evidence_text = text(&evidence);
    std::fs::write(dir.join("design.json"), &design_text).unwrap();
    std::fs::write(dir.join("measurements.json"), &evidence_text).unwrap();
    let native = run(&dir, "beanie", false, 0);
    let request =
        json!({"input_json":design_text,"measurements_json":evidence_text,"created":CREATED});
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit_body::knit_body_json(&request.to_string(), &[]).unwrap(),
    )
    .unwrap();
    check_artifacts(&dir.join("beanie"), &native, &portable);
    assert_eq!(native["result"]["garment"], "beanie");
    assert_eq!(portable["garment"], "beanie");
    assert_eq!(
        portable["drafting"]["dimensions"]["head_girth_mm"]["body_value_mm"],
        480.0
    );
    assert_eq!(
        portable["drafting"]["dimensions"]["head_girth_mm"]["residual_mm"],
        1.0
    );
    assert_eq!(portable["drafting"]["crown_requires_sewing"], true);
    assert_eq!(
        portable["body_source"]["body_values"]
            .as_object()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        portable["body_source"]["body_values"]["head"]["readiness"]["status"],
        "OK"
    );
    let instructions = std::fs::read_to_string(dir.join("beanie/instructions.txt")).unwrap();
    assert!(instructions.contains("permanently sew"));
    let mut missing = evidence;
    missing["records"] = json!([]);
    std::fs::write(dir.join("measurements.json"), text(&missing)).unwrap();
    let refused = run(&dir, "missing-head", false, 3);
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("head")
    );
    assert!(!dir.join("missing-head").exists());
}

#[test]
fn measured_trousers_share_native_portable_sources_and_exact_connected_garment() {
    let dir = setup();
    let mut design = input();
    design["garment"] = json!("trousers");
    design["design"] = json!({
        "name":"synthetic-measured-trousers","wearer_age_class":"adult",
        "waist_ease_mm":0.0,"hip_ease_mm":0.0,"thigh_ease_mm":0.0,"ankle_ease_mm":0.0,
        "leg_length_below_crotch_mm":80.0,"crotch_to_hip_mm":40.0,"hip_to_waist_mm":40.0,
        "cuff_rib_courses":2,"waist_rib_courses":2,"cam_setting":13.0,
        "yarn_id":"synthetic-yarn","left_leg_carrier":"1","right_leg_carrier":"2"
    });
    let records: Vec<_> = [
        ("waist", 160.0),
        ("hip", 200.0),
        ("thigh", 120.0),
        ("ankle", 80.0),
    ]
    .into_iter()
    .map(|(name, value)| {
        ftx_measure::make_record(
            name,
            value,
            1.0,
            "MEASURED_TAPE",
            "synthetic numerical test only",
            None,
            "",
        )
        .unwrap()
    })
    .collect();
    let evidence = json!({
        "schema":"fabric-measurements/1","wearer":{},"records":records,
        "fused":{"waist":{"value_mm":999.0}}
    });
    let design_text = text(&design);
    let evidence_text = text(&evidence);
    std::fs::write(dir.join("design.json"), &design_text).unwrap();
    std::fs::write(dir.join("measurements.json"), &evidence_text).unwrap();
    let native = run(&dir, "trousers", false, 0);
    let request =
        json!({"input_json":design_text,"measurements_json":evidence_text,"created":CREATED});
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit_body::knit_body_json(&request.to_string(), &[]).unwrap(),
    )
    .unwrap();
    check_artifacts(&dir.join("trousers"), &native, &portable);
    assert_eq!(native["result"]["garment"], "trousers");
    assert_eq!(portable["garment"], "trousers");
    for (dimension, expected) in [
        ("waist_girth_mm", 160.0),
        ("hip_girth_mm", 200.0),
        ("thigh_girth_mm", 120.0),
        ("cuff_girth_mm", 80.0),
    ] {
        let report = &portable["drafting"]["dimensions"][dimension];
        assert_eq!(report["body_value_mm"], expected);
        assert_eq!(report["actual_mm"], expected);
        assert_eq!(report["residual_mm"], 0.0);
        assert_eq!(report["basis"], "FUSED_MEASUREMENTS");
    }
    assert_eq!(portable["drafting"]["crotch_join_girth_mm"], 230.0);
    assert_eq!(
        portable["drafting"]["total_length_with_waist_rib_mm"],
        168.0
    );
    assert_eq!(portable["drafting"]["bind_off_height_mm"], 4.0);
    assert_eq!(
        portable["body_source"]["body_values"]["ankle"]["readiness"]["status"],
        "OK"
    );
    assert_eq!(
        portable["body_source"]["measurement_readiness"]["closed_ankle_cuff"]["status"],
        "NOT_READY"
    );
    let doc: ftx_pattern::knit::KnitDoc =
        serde_json::from_str(portable["pattern_json"].as_str().unwrap()).unwrap();
    assert_eq!(doc.yarn_runs.len(), 2);
    let instructions = std::fs::read_to_string(dir.join("trousers/instructions.txt")).unwrap();
    for phrase in [
        "left-leg carrier 1",
        "crotch join at course 21",
        "hip at course 30",
    ] {
        assert!(instructions.contains(phrase), "{phrase}");
    }
    assert!(doc.stitches.iter().any(|node| node.split_to.is_some()));
    assert!(
        doc.stitches
            .iter()
            .all(|node| { node.kind != ftx_pattern::knit::LoopKind::CastOn || node.course == 0 })
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("trousers/input.source.json")).unwrap(),
        design_text
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("trousers/measurements.source.json")).unwrap(),
        evidence_text
    );

    let mut missing = evidence;
    missing["records"].as_array_mut().unwrap().pop();
    std::fs::write(dir.join("measurements.json"), text(&missing)).unwrap();
    let refused = run(&dir, "missing-ankle", false, 3);
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("ankle")
    );
    assert!(!dir.join("missing-ankle").exists());
    std::fs::write(dir.join("measurements.json"), &evidence_text).unwrap();
    design["design"]["hip_ease_mm"] = json!(200.0);
    std::fs::write(dir.join("design.json"), text(&design)).unwrap();
    run(&dir, "unsupported-hip-expansion", false, 3);
    assert!(!dir.join("unsupported-hip-expansion").exists());
}

#[test]
fn accepted_shape_supplies_model_girths_without_refitting_or_promoting_tape_readiness() {
    let dir = setup();
    let bytes = model_bytes_with_locals(true, &[SHAPE]);
    let hash = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    let evidence = text(&measurements());
    std::fs::write(dir.join("measurements.json"), &evidence).unwrap();
    let pullover_text = text(&input());
    // The accepted shape widens the prism's head, an exact 16-gon of about 640 and 671 mm.
    let mut design = input();
    design["garment"] = json!("beanie");
    design["design"] = json!({
        "name":"synthetic-accepted-beanie","wearer_age_class":"adult",
        "head_ease_mm":-21.0,"body_height_mm":101.0,"crown_depth_mm":160.0,
        "brim_rib_courses":8,"cam_setting":13.0,"yarn_id":"synthetic-yarn","carrier_id":"1"
    });
    let design_text = text(&design);
    let fused = ftx_measure::fuse(&measurements(), false).unwrap();
    let mut previous = None;
    for (i, change) in [0.25, 0.75].into_iter().enumerate() {
        let mut accepted = receipt(&hash);
        let layout = json!([{"name":SHAPE,"lower":0.0,"upper":1.0}]);
        accepted["model"]["shape"] = layout.clone();
        accepted["anny_configuration"]["shape_parameters"] = layout;
        accepted["anny_configuration"]["fixed_shape"] = json!({"height":0.6});
        accepted["anny_configuration"]["age_years"] = json!(18.0);
        accepted["solution"]["anny_parameters"]["phenotype"]["age"] =
            json!(ftx_body::age_parameter_for_years(18.0));
        accepted["solution"]["shape"] = json!([change]);
        accepted["solution"]["anny_parameters"]["local_changes"] = json!([change]);
        let source = text(&accepted);
        std::fs::write(dir.join("fit.json"), &source).unwrap();
        let body = ftx_drape::drafting::PreparedPatternBody::prepare(
            &model,
            &hash,
            &fused,
            Some(&source),
            &[],
        )
        .unwrap();
        // The prism's arms are its trunk, so its "upper arm" is arm and trunk together (`ftx-n4et`). A pullover
        // from this body is refused by name, never sized from the tape or from a default.
        assert!(body.value("upper_arm").is_err());
        std::fs::write(dir.join("design.json"), &pullover_text).unwrap();
        let refused = run(&dir, "joined-arm", true, 3);
        let request = json!({"input_json":pullover_text,"measurements_json":evidence,
            "body_fit_json":source,"created":CREATED});
        let portable = ftx_wasm::knit_body::knit_body_json(&request.to_string(), &bytes);
        let message = portable.unwrap_err().message;
        assert!(message.contains("'upper_arm'"), "{message}");
        assert_eq!(refused["refusal"]["message"], message);
        let refused = invoke(
            &dir,
            &[
                "knit",
                "draft",
                "--style",
                "pullover",
                "--machine",
                "hand-knit",
                "--age-class",
                "adult",
                "--measurements",
                "measurements.json",
                "--body-fit",
                "fit.json",
                "--model",
                "model.ftxbody",
                "--out",
                "joined-arm",
            ],
            3,
        );
        let refused: Value = serde_json::from_slice(&refused.stdout).unwrap();
        assert!(
            refused["refusal"].to_string().contains("--upper-arm-mm"),
            "{refused}"
        );
        assert!(!dir.join("joined-arm").exists());

        std::fs::write(dir.join("design.json"), &design_text).unwrap();
        let output = format!("accepted-{i}");
        let native = run(&dir, &output, true, 0);
        let request = json!({"input_json":design_text,"measurements_json":evidence,
            "body_fit_json":source,"created":CREATED});
        let portable: Value = serde_json::from_str(
            &ftx_wasm::knit_body::knit_body_json(&request.to_string(), &bytes).unwrap(),
        )
        .unwrap();
        check_artifacts(&dir.join(&output), &native, &portable);
        let value = &portable["drafting"]["dimensions"]["head_girth_mm"];
        assert_eq!(value["basis"], "MODEL_FIT");
        assert_eq!(value["body_value_mm"], body.value("head").unwrap());
        assert!(value.get("sigma_mm").is_none());
        assert_eq!(portable["body_source"]["body_refitted"], false);
        assert_eq!(
            portable["body_source"]["body_fit_sha256"],
            sha256_hex(source.as_bytes())
        );
        assert!(
            portable["body_source"]["measurement_comparisons"]
                .as_array()
                .unwrap()
                .iter()
                .all(|comparison| comparison["used_to_refit"] == false)
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(&output).join("body_fit.source.json")).unwrap(),
            source
        );
        if let Some(before) = previous {
            assert_ne!(value["body_value_mm"], before);
        }
        previous = Some(value["body_value_mm"].clone());
    }
    let mut child_source: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("fit.json")).unwrap()).unwrap();
    child_source["anny_configuration"]["age_years"] = json!(2.5);
    child_source["solution"]["anny_parameters"]["phenotype"]["age"] =
        json!(ftx_body::age_parameter_for_years(2.5));
    std::fs::write(dir.join("fit.json"), text(&child_source)).unwrap();
    let refused = run(&dir, "wrong-age-class", true, 3);
    assert_eq!(refused["refusal"]["code"], "material_process_hazard");
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("wearer_age_class")
    );
    assert!(!dir.join("wrong-age-class").exists());
}
