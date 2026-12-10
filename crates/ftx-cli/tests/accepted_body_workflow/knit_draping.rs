//! Browser and native drapes retain the same source surface, body and constitutive computation.
//! Uses the existing closed synthetic Anny-format body; no measured garment or fit claim.

use super::{model_bytes_with_rig, receipt, setup};
use ftx_core::{RefusalCode, receipt::sha256_hex, shaping::EaseShellMesh};
use ftx_pattern::knit::{
    AutoKnitConfig, CarrierId, GaugeSpec, MachineProfile, ParametricPanelSpec, WearerAgeClass,
    draft_autoknit_from_shell, draft_shaped_panel,
};
use serde_json::{Value, json};

fn source_text(value: &Value) -> String {
    format!("\n{}\n", serde_json::to_string_pretty(value).unwrap())
}

fn pattern() -> String {
    let profile = MachineProfile::kniterate_7e();
    let doc = draft_shaped_panel(
        &ParametricPanelSpec {
            name: "synthetic-browser-drape".into(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            hem_width_mm: 40.0,
            chest_width_mm: 40.0,
            length_mm: 32.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 2,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".into(),
            carrier_id: CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
        },
        &GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        },
        &profile,
    )
    .unwrap();
    source_text(&serde_json::to_value(doc).unwrap())
}

fn material() -> Value {
    let mut selection: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap();
    selection["record"]["knit_response"]["bending"]["parameters"]["kappa0"] =
        json!([0.0, 0.0, 0.0]);
    selection["record"]["knit_response"]
        .as_object_mut()
        .unwrap()
        .remove("hysteresis");
    selection["record"]["knit_response"]["membrane"]["conditions"]["fitted_green_strain_range"] =
        json!(serde_json::to_string(&[[-0.01, 0.01]; 3]).unwrap());
    selection["record"]["knit_response"]["membrane"]["source"] = json!("synthetic-fit");
    selection["record"]["sources"]["synthetic-fit"] = json!({
        "reference":"local:ftx-strip-coupled-knit-calibration/portable-support-regression",
        "accessed_on":"2026-11-28",
        "note":"Authored synthetic support for consumer propagation; no measured fit or textile qualification."
    });
    selection
}

#[test]
fn source_sleeves_reach_native_and_portable_drapes_on_their_selected_arms() {
    let bytes = model_bytes_with_rig(true);
    let fit_text = source_text(&receipt(&sha256_hex(&bytes)));
    let measurements_text = source_text(&json!({"wearer":{"stature_mm":1111.0}}));
    let material_text = source_text(&material());
    let profile = MachineProfile::hand_knit(4.0);
    let gauge = GaugeSpec {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    };
    for (side, proximal, arm_deg) in [("left", true, 35.0), ("right", false, 50.0)] {
        let dir = setup();
        let mut shell: EaseShellMesh = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/knit/synthetic-annular-shell.json"
        ))
        .unwrap();
        shell.boundary_rings[0].name = format!("{side}_wrist_cuff");
        shell.boundary_rings[0].is_start = proximal;
        shell.boundary_rings[1].name = format!("{side}_armhole");
        shell.boundary_rings[1].is_start = !proximal;
        // A horizontal source axis cannot acquire its anatomical direction from world height.
        for vertex in &mut shell.vertices_m {
            let [x, y, z] = *vertex;
            *vertex = [z, y, -x];
        }
        let shaped = draft_autoknit_from_shell(
            &shell,
            &gauge,
            &profile,
            &AutoKnitConfig {
                name: format!("synthetic-{side}-sleeve"),
                wearer_age_class: WearerAgeClass::InfantUnder3,
                yarn_id: "synthetic-yarn".into(),
                carrier_id: CarrierId("1".into()),
                cam_setting: 13.0,
                max_idt_flips: 1024,
                has_hood_or_neck_drawstring: false,
                allow_excess_girth_residual: false,
            },
        )
        .unwrap();
        let pattern_text = serde_json::to_string_pretty(&shaped.doc).unwrap();
        std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
        for (name, text) in [
            ("knit.json", &pattern_text),
            ("measurements.json", &measurements_text),
            ("fit.json", &fit_text),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        std::fs::write(
            dir.join("fabric.json"),
            source_text(&json!({"material":material()})),
        )
        .unwrap();
        let native = std::process::Command::new(env!("CARGO_BIN_EXE_ftx"))
            .current_dir(&dir)
            .args([
                "drape",
                "knit.json",
                "--measurements",
                "measurements.json",
                "--body-fit",
                "fit.json",
                "--model",
                "model.ftxbody",
                "--fabric",
                "fabric.json",
                "--sew",
                "3",
                "--drape",
                "3",
                "--time-step-s",
                "0.000001",
                "--arm-deg",
            ])
            .arg(arm_deg.to_string())
            .args(["--out", "sleeve-drape", "--json"])
            .output()
            .unwrap();
        assert!(
            matches!(native.status.code(), Some(0 | 2)),
            "{} / {}",
            String::from_utf8_lossy(&native.stdout),
            String::from_utf8_lossy(&native.stderr)
        );
        let native: Value = serde_json::from_slice(&native.stdout).unwrap();
        let request = json!({
            "pattern_json":pattern_text, "material_json":material_text,
            "measurements_json":measurements_text, "body_fit_json":fit_text,
            "arm_abduction_deg":arm_deg,
            "settings":{"sew_steps":3,"drape_steps":3,"step_s":0.000001,"self_contact":true},
        });
        let portable: Value = serde_json::from_str(
            &ftx_wasm::knit_drape::knit_drape_json(&request.to_string(), &bytes).unwrap(),
        )
        .unwrap();
        let report = &portable["report"];
        assert_eq!(report["surface"]["placement"], format!("{side}_sleeve"));
        assert_eq!(
            report["material"]["placement"]["part"],
            if side == "left" { "arm_L" } else { "arm_R" }
        );
        assert_eq!(report["material"]["placement"]["landmark"], "wrist");
        assert_eq!(report["material"]["placement"]["dimensions_resized"], false);
        assert_eq!(report["surface"]["course_growth_upward"], proximal);
        for key in [
            "material",
            "receipt_sha256",
            "steps_run",
            "max_speed_m_s",
            "gating",
        ] {
            assert_eq!(native["result"][key], report[key], "{side}: {key}");
        }
        for (file, field) in [
            ("knit_surface.json", "surface_json"),
            ("drape_uncertainty_receipt.json", "receipt_json"),
        ] {
            assert_eq!(
                std::fs::read_to_string(dir.join("sleeve-drape").join(file)).unwrap(),
                portable[field].as_str().unwrap()
            );
        }
        let garment = std::fs::read(dir.join("sleeve-drape/garment.obj")).unwrap();
        let artifact = portable["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["name"] == "garment.obj")
            .unwrap();
        assert_eq!(artifact["sha256"], sha256_hex(&garment));
        assert_eq!(report["fit_claimed"], false);
        assert_eq!(report["physical_knitting_validated"], false);
        assert_eq!(report["hardware_execution_authorized"], false);
    }
}

#[test]
fn accepted_source_knit_drape_matches_native_geometry_laws_and_receipt() {
    source_knit_drape_matches_native(material());
}

#[test]
fn fixed_liquid_knit_drape_matches_native_geometry_laws_and_receipt() {
    let mut selected = material();
    let record = &mut selected["record"];
    record["structure"]["mechanical_mass_model"] =
        json!(ftx_pattern::material_mass::RETAINED_LIQUID_MODEL);
    for quantity in record["properties"].as_object_mut().unwrap().values_mut() {
        quantity["conditions"]["specimen_id"] = json!("synthetic-knit-coupon");
        quantity["conditions"]["conditioning"] = json!("synthetic closed wet state");
        quantity["conditions"]["retained_liquid_kg_m2"] = json!("0.1");
    }
    for component in ["membrane", "bending"] {
        let conditions = &mut record["knit_response"][component]["conditions"];
        conditions["specimen_id"] = json!("synthetic-knit-coupon");
        conditions["conditioning"] = json!("synthetic closed wet state");
        conditions["retained_liquid_kg_m2"] = json!("0.1");
    }
    let dry = &mut record["properties"]["areal_density"];
    dry["conditions"]["reference_area_basis"] = json!("dry_textile_reference_area");
    dry["conditions"]["mass_basis"] = json!("dry_textile_excluding_retained_liquid");
    let mut liquid = dry.clone();
    liquid["value"] = json!(0.1);
    liquid["method"] = json!("Independent synthetic retained liquid; no measured wet-knit claim");
    liquid["conditions"]["mass_basis"] = json!("additional_retained_liquid");
    liquid["conditions"]["retention_basis"] = json!("closed_co_moving_no_exchange");
    liquid["conditions"]["qualification"] =
        json!("Synthetic fixed co-moving liquid retained on reference area");
    record["properties"]["retained_liquid_areal_density"] = liquid;
    source_knit_drape_matches_native(selected);
}

fn source_knit_drape_matches_native(selected: Value) {
    let dir = setup();
    let bytes = model_bytes_with_rig(true);
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    let model_hash = sha256_hex(&bytes);
    let pattern_text = pattern();
    let material_text = source_text(&selected);
    let measurements_text = source_text(&json!({"wearer":{"stature_mm":1111.0}}));
    let fit_text = source_text(&receipt(&model_hash));
    for (name, text) in [
        ("knit.json", &pattern_text),
        ("measurements.json", &measurements_text),
        ("fit.json", &fit_text),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    std::fs::write(
        dir.join("fabric.json"),
        source_text(&json!({"material":&selected})),
    )
    .unwrap();
    let native = std::process::Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(&dir)
        .args([
            "drape",
            "knit.json",
            "--measurements",
            "measurements.json",
            "--body-fit",
            "fit.json",
            "--model",
            "model.ftxbody",
            "--fabric",
            "fabric.json",
            "--sew",
            "2",
            "--drape",
            "6",
            "--time-step-s",
            "0.000001",
            "--audit-patch",
            "all",
            "--audit-patch-rung1",
            "selvedge",
            "--out",
            "knit-drape",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(native.status.code(), Some(0 | 2)),
        "{} / {}",
        String::from_utf8_lossy(&native.stdout),
        String::from_utf8_lossy(&native.stderr)
    );
    let native: Value = serde_json::from_slice(&native.stdout).unwrap();
    let request = json!({
        "pattern_json":pattern_text,"material_json":material_text,
        "measurements_json":measurements_text,"body_fit_json":fit_text,
        "settings":{"sew_steps":2,"drape_steps":6,"step_s":0.000001,"self_contact":true},
        "audit_patch":"all","audit_patch_rung1":"selvedge","created":"2026-11-28T12:00",
    });
    let request_text = source_text(&request);
    std::fs::write(dir.join("portable-knit-drape-request.json"), &request_text).unwrap();
    let portable_text = ftx_wasm::knit_drape::knit_drape_json(&request_text, &bytes).unwrap();
    std::fs::write(
        dir.join("portable-knit-drape-response.json"),
        &portable_text,
    )
    .unwrap();
    let portable: Value = serde_json::from_str(&portable_text).unwrap();
    let report = &portable["report"];
    if selected["record"]["structure"]
        .get("mechanical_mass_model")
        .is_some()
    {
        assert_eq!(
            report["material"]["retained_liquid_mass"]["mass"]["retained_liquid_kg_m2"],
            0.1
        );
        assert!(
            (report["material"]["mechanics"]["areal_kg_m2"]
                .as_f64()
                .unwrap()
                - 0.3)
                .abs()
                < 1e-15
        );
    } else {
        assert!(report["material"].get("retained_liquid_mass").is_none());
    }
    for key in [
        "gating",
        "settled",
        "is_tubular",
        "steps_run",
        "sew_steps_run",
        "drape_steps_run",
        "quiet_gravity_steps",
        "material_sha256",
        "material",
        "drape_uncertainty_receipt",
        "receipt_sha256",
        "patch_audit",
        "patch_audit_rung1",
    ] {
        assert_eq!(native["result"][key], report[key], "{key}");
    }
    assert_eq!(report["patch_audit_rung1"]["zone_id"], "selvedge");
    assert_eq!(
        report["patch_audit_rung1"]["free_selvedge_edge_released"],
        true
    );
    assert_eq!(report["patch_audit_rung1"]["evidence"], "estimate");
    assert_eq!(
        report["patch_audit_rung1"]["hardware_execution_authorized"],
        false
    );
    assert_eq!(
        report["patch_audit_rung1"]["physical_knitting_validated"],
        false
    );
    assert_eq!(report["patch_audit_rung1"]["fit_claimed"], false);
    assert_eq!(
        serde_json::from_str::<Value>(portable["report_json"].as_str().unwrap()).unwrap(),
        *report
    );
    for (file, field) in [
        ("knit_surface.json", "surface_json"),
        ("drape_uncertainty_receipt.json", "receipt_json"),
    ] {
        assert_eq!(
            std::fs::read_to_string(dir.join("knit-drape").join(file)).unwrap(),
            portable[field].as_str().unwrap()
        );
    }
    for file in [
        "garment.obj",
        "body.obj",
        "patch_audit.json",
        "patch_audit_rung1.json",
    ] {
        let native_bytes = std::fs::read(dir.join("knit-drape").join(file)).unwrap();
        let item = portable["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == file)
            .unwrap();
        assert_eq!(item["sha256"], sha256_hex(&native_bytes), "{file}");
        assert_eq!(item["bytes"], native_bytes.len());
    }
    for (file, source) in [
        ("request.source.json", request_text.as_str()),
        ("pattern.source.json", pattern_text.as_str()),
        ("material.source.json", material_text.as_str()),
        ("measurements.source.json", measurements_text.as_str()),
        ("body_fit.source.json", fit_text.as_str()),
    ] {
        let item = portable["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == file)
            .unwrap();
        assert_eq!(item["sha256"], sha256_hex(source.as_bytes()), "{file}");
        assert_eq!(item["bytes"], source.len());
    }
    assert_eq!(report["source"]["model_sha256"], model_hash);
    assert_eq!(report["wearer_age_class"], "infant_under3");
    assert_eq!(
        report["body"]["source_fit"]["anny_configuration"]["age_years"],
        2.5
    );
    assert_eq!(report["body"]["shape_source"]["refitted"], false);
    assert_eq!(report["body"]["shape_source"]["image_poses_reused"], false);
    assert_eq!(report["complete_knit_assessment"], false);
    assert_eq!(
        report["material"]["fitted_strain_range"],
        json!(vec![[-0.01, 0.01]; 3])
    );
    assert_eq!(report["swatch_qualification_checked"], false);
    assert_eq!(
        portable["mesh"]["garment"]["frames_m"]
            .as_array()
            .unwrap()
            .len(),
        9
    );
    let surface: Value = serde_json::from_str(portable["surface_json"].as_str().unwrap()).unwrap();
    let stitch_ids: Vec<_> = surface["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["stitch_id"].clone())
        .collect();
    assert_eq!(portable["mesh"]["garment"]["stitch_ids"], json!(stitch_ids));
    assert_eq!(
        portable["mesh"]["garment"]["triangles"],
        surface["triangles"]
    );
    for key in [
        "hardware_execution_authorized",
        "physical_knitting_validated",
        "fit_claimed",
    ] {
        assert_eq!(report[key], false);
        assert_eq!(portable[key], false);
    }
    assert_eq!(
        ftx_wasm::knit_drape::knit_drape_json(&request_text, &bytes).unwrap(),
        portable_text
    );

    let mut changed = request.clone();
    let mut accepted = receipt(&model_hash);
    accepted["solution"]["shape"] = json!([0.7]);
    accepted["solution"]["anny_parameters"]["phenotype"]["height"] = json!(0.7);
    changed["body_fit_json"] = json!(source_text(&accepted));
    let changed: Value = serde_json::from_str(
        &ftx_wasm::knit_drape::knit_drape_json(&changed.to_string(), &bytes).unwrap(),
    )
    .unwrap();
    assert_ne!(
        changed["report"]["source"]["body_fit_source_sha256"],
        report["source"]["body_fit_source_sha256"]
    );
    assert_ne!(
        changed["mesh"]["body"]["vertices_m"],
        portable["mesh"]["body"]["vertices_m"]
    );
    // This synthetic height blend changes only surface z coordinates. Its shoulder bones and
    // front extent stay fixed, so the short supported-panel trajectory need not move. Check the
    // actual selected collider and retained shape; body reuse must not resize source stitch gauge.
    assert_eq!(
        changed["report"]["body"]["shape_parameters"]["phenotype"]["height"],
        0.7
    );
    assert_eq!(changed["surface_json"], portable["surface_json"]);
    assert_eq!(changed["report"]["body"]["shape_source"]["refitted"], false);

    let mut rejected = request.clone();
    accepted["status"] = json!("REJECTED");
    rejected["body_fit_json"] = json!(source_text(&accepted));
    assert!(ftx_wasm::knit_drape::knit_drape_json(&rejected.to_string(), &bytes).is_err());
    rejected = request.clone();
    rejected["settings"]["drape_steps"] = json!(512);
    assert_eq!(
        ftx_wasm::knit_drape::knit_drape_json(&rejected.to_string(), &[])
            .unwrap_err()
            .code,
        RefusalCode::BudgetExceeded
    );
    rejected = request;
    let mut unauthorized = selected;
    unauthorized["allow_estimates"] = json!(false);
    rejected["material_json"] = json!(source_text(&unauthorized));
    let refusal = ftx_wasm::knit_drape::knit_drape_json(&rejected.to_string(), &[]).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::InvalidDocument);
    assert!(refusal.message.contains("allow_estimates"));
}
