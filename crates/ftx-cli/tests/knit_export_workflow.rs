//! Saved knit documents must produce identical artifacts through the CLI and portable bindings.
//! All yarn/geometry in these tests is synthetic calibration data, never physical qualification.

use ftx_core::receipt::sha256_hex;
use ftx_export::knit::{export_calibration_swatch_kit, export_knit_document};
use ftx_pattern::knit::{
    KnitInspectOptions, MachineProfile, WearerAgeClass, draft_calibration_swatch, inspect_knit_doc,
};
use ftx_pattern::materials::Evidence;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

fn workspace(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "ftx-knit-export-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    path
}

fn run(dir: &std::path::Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        output.status.success(),
        success,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn saved_inspection_matches_native_and_portable_without_rewriting_source() {
    let dir = workspace("inspect-parity");
    let profile = MachineProfile::kniterate_7e();
    let mut doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[7.0]).unwrap();
    doc.gauge.yarn_tex = Some(200.0);
    // The declared run is an independent synthetic accounting input, not a physical measurement.
    doc.yarn_runs[0].total_yarn_length_m = 2.0;
    let source = format!("\n{}\n", serde_json::to_string_pretty(&doc).unwrap());
    let source_sha = doc.canonical_sha256().unwrap();
    fs::write(dir.join("saved.json"), &source).unwrap();
    let mut actual_gauge = doc.gauge.clone();
    actual_gauge.wales_per_100mm *= 1.25;
    actual_gauge.courses_per_100mm *= 0.8;
    actual_gauge.relaxed_after_wash = true;
    fs::write(
        dir.join("actual-gauge.json"),
        serde_json::to_vec(&actual_gauge).unwrap(),
    )
    .unwrap();
    let options = KnitInspectOptions {
        actual_gauge: Some(actual_gauge),
        skein_length_m: Some(1.0),
        waste_factor_pct: Some(10.0),
        machines: vec!["kniterate-7e".into(), "hand-knit".into()],
        ..KnitInspectOptions::default()
    };
    let native = inspect_knit_doc(&doc, &options).unwrap();
    let cli = run(
        &dir,
        &[
            "knit",
            "inspect",
            "saved.json",
            "--actual-gauge",
            "actual-gauge.json",
            "--skein-length-m",
            "1",
            "--waste-pct",
            "10",
            "--machines",
            "kniterate-7e, hand-knit",
        ],
        true,
    );
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit::knit_inspect_json(
            &json!({"pattern_json": source, "options": options}).to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cli["result"], serde_json::to_value(&native).unwrap());
    assert_eq!(portable["report"], cli["result"]);
    assert_eq!(native.pattern_sha256, source_sha);
    assert_eq!(fs::read_to_string(dir.join("saved.json")).unwrap(), source);
    assert_eq!(native.yarn_bom.total_yarn_m, Some(2.0));
    assert!((native.yarn_bom.total_with_waste_m.unwrap() - 2.2).abs() < 1e-12);
    assert!((native.yarn_bom.total_weight_g.unwrap() - 0.44).abs() < 1e-12);
    assert_eq!(native.yarn_bom.total_skeins, Some(3));
    let drift = native.gauge_drift.unwrap();
    assert!((drift.width_delta_pct + 20.0).abs() < 1e-10);
    assert!((drift.height_delta_pct - 25.0).abs() < 1e-10);
    for flag in [
        "hardware_execution_authorized",
        "physical_knitting_validated",
        "fit_claimed",
    ] {
        assert_eq!(portable[flag], false);
        assert_eq!(cli["result"][flag], false);
    }
    assert!(
        portable["text"]
            .as_str()
            .unwrap()
            .contains("synthetic-yarn")
    );
}

#[test]
fn inspection_refuses_malformed_sources_options_and_missing_arguments() {
    let dir = workspace("inspect-refusals");
    let profile = MachineProfile::kniterate_7e();
    let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[7.0]).unwrap();
    let source = serde_json::to_string(&doc).unwrap();
    fs::write(dir.join("saved.json"), &source).unwrap();
    fs::write(dir.join("malformed.json"), "{broken").unwrap();
    for (args, code) in [
        (vec!["knit", "inspect"], "invalid_document"),
        (
            vec!["knit", "inspect", "malformed.json"],
            "invalid_document",
        ),
        (
            vec![
                "knit",
                "inspect",
                "saved.json",
                "--actual-gauge",
                "malformed.json",
            ],
            "invalid_document",
        ),
        (
            vec!["knit", "inspect", "saved.json", "--qual", "malformed.json"],
            "invalid_document",
        ),
        (
            vec![
                "knit",
                "inspect",
                "saved.json",
                "--machines",
                "unknown-machine",
            ],
            "invalid_document",
        ),
        (
            vec!["knit", "inspect", "saved.json", "--skein-length-m", "0"],
            "out_of_range",
        ),
        (
            vec!["knit", "inspect", "saved.json", "--waste-pct", "101"],
            "out_of_range",
        ),
    ] {
        let refused = run(&dir, &args, false);
        assert_eq!(refused["refusal"]["code"], code, "{args:?}");
    }
    assert_eq!(fs::read_to_string(dir.join("saved.json")).unwrap(), source);
}

#[test]
fn saved_calibration_exports_match_native_and_portable_artifacts() {
    let dir = workspace("parity");
    let created = "2026-11-27T08:00";
    for profile in [
        MachineProfile::kniterate_7e(),
        MachineProfile::brother_kh930_ayab(),
        MachineProfile::hand_knit(4.0),
        MachineProfile::stoll_12e_handoff(),
    ] {
        let cam = (profile.cam_setting_range[0] + profile.cam_setting_range[1]) * 0.5;
        let machine = if profile.id.starts_with("hand-knit-") {
            "hand-knit"
        } else {
            &profile.id
        };
        let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[cam]).unwrap();
        let source = serde_json::to_string_pretty(&doc).unwrap();
        fs::write(dir.join("saved.knit.json"), &source).unwrap();
        let args = [
            "knit",
            "export",
            "saved.knit.json",
            "--machine",
            machine,
            "--out",
            &profile.id,
            "--created",
            created,
        ];
        let cli = run(&dir, &args, true);
        let native = export_knit_document(&doc, &profile, None, None, None, created).unwrap();
        let portable: Value = serde_json::from_str(
            &ftx_wasm::knit::knit_export_json(
                &json!({
                    "machine": machine,
                    "pattern_json": source,
                    "created": created,
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(cli["result"]["cert"], portable["cert"]);
        assert_eq!(cli["result"]["pattern_sha256"], portable["pattern_sha256"]);
        for (name, bytes) in &native.files {
            assert_eq!(
                fs::read(dir.join(&profile.id).join(name)).unwrap(),
                *bytes,
                "{name}"
            );
            let entry = portable["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["name"] == *name)
                .unwrap();
            assert_eq!(entry["sha256"], sha256_hex(bytes));
            assert_eq!(entry["bytes"], bytes.len());
        }
        assert_eq!(portable["hardware_execution_authorized"], false);
        assert_eq!(portable["physical_knitting_validated"], false);
        assert_eq!(portable["fit_claimed"], false);
        // Existing output is never overwritten, even when the new request is otherwise valid.
        let before = fs::read(dir.join(&profile.id).join("cert.json")).unwrap();
        run(&dir, &args, false);
        assert_eq!(
            fs::read(dir.join(&profile.id).join("cert.json")).unwrap(),
            before
        );
    }
}

#[test]
fn refused_saved_documents_leave_no_partial_export_directory() {
    let dir = workspace("refusals");
    let profile = MachineProfile::kniterate_7e();
    let mut doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[7.0]).unwrap();
    doc.wearer_age_class = WearerAgeClass::Adult;
    fs::write(
        dir.join("unqualified.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let refused = run(
        &dir,
        &["knit", "export", "unqualified.json", "--out", "refused"],
        false,
    );
    assert_eq!(refused["refusal"]["code"], "unqualified_process");
    assert!(!dir.join("refused").exists());

    fs::write(dir.join("malformed.json"), b"{broken").unwrap();
    run(
        &dir,
        &["knit", "export", "malformed.json", "--out", "malformed"],
        false,
    );
    assert!(!dir.join("malformed").exists());

    doc.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;
    fs::write(dir.join("saved.json"), serde_json::to_vec(&doc).unwrap()).unwrap();
    fs::write(dir.join("receipt.json"), b"{}").unwrap();
    run(
        &dir,
        &[
            "knit",
            "export",
            "saved.json",
            "--out",
            "bad-evidence",
            "--drape-receipt",
            "receipt.json",
            "--material-sha256",
            "synthetic",
        ],
        false,
    );
    assert!(!dir.join("bad-evidence").exists());
}

#[test]
fn production_export_consumes_the_selected_qualification_and_rejects_stale_gauge() {
    let dir = workspace("qualification");
    let profile = MachineProfile::kniterate_7e();
    let kit = export_calibration_swatch_kit(
        &profile,
        "synthetic-lot",
        "synthetic-material",
        8,
        4,
        &[7.0],
    )
    .unwrap();
    let mut doc = kit.doc;
    let mut qual = kit.qualification_template;
    doc.wearer_age_class = WearerAgeClass::Adult;
    doc.gauge.relaxed_after_wash = true;
    doc.gauge.thickness_mm = Some(2.0);
    doc.metadata
        .insert("material_sha256".into(), "synthetic-material".into());
    doc.metadata
        .insert("yarn_lot_id".into(), "synthetic-lot".into());
    qual.yarn_lot_id = "synthetic-lot".into();
    qual.was_washed_and_blocked = true;
    qual.wales_per_100mm = doc.gauge.wales_per_100mm;
    qual.courses_per_100mm = doc.gauge.courses_per_100mm;
    qual.thickness_mm = 2.0;
    qual.cam_stitch_setting = 7.0;
    qual.evidence = Evidence::Estimate;
    qual.allow_estimates = true;
    doc.metadata.insert(
        "qualification_sha256".into(),
        qual.canonical_sha256().unwrap(),
    );
    fs::write(dir.join("saved.json"), serde_json::to_vec(&doc).unwrap()).unwrap();
    fs::write(dir.join("qual.json"), serde_json::to_vec(&qual).unwrap()).unwrap();
    let cli = run(
        &dir,
        &[
            "knit",
            "export",
            "saved.json",
            "--qual",
            "qual.json",
            "--material-sha256",
            "synthetic-material",
            "--out",
            "qualified",
            "--created",
            "2026-11-27T08:00",
        ],
        true,
    );
    assert_eq!(
        cli["result"]["cert"]["qualification_sha256"],
        qual.canonical_sha256().unwrap()
    );
    assert!(dir.join("qualified/qualification.json").exists());
    assert!(dir.join("qualified/program.kc").exists());
    assert!(dir.join("qualified/kcode_verification.json").exists());
    assert!(cli["result"]["backend_export_refusal"].is_null());
    assert_eq!(
        cli["result"]["kcode_verification"]["hardware_execution_authorized"],
        false
    );

    let inspection_args = [
        "knit",
        "inspect",
        "saved.json",
        "--qual",
        "qual.json",
        "--material-sha256",
        "synthetic-material",
        "--machines",
        "kniterate-7e,generic-vbed-12e",
    ];
    let inspection = run(&dir, &inspection_args, true);
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit::knit_inspect_json(
            &json!({
                "pattern_json": fs::read_to_string(dir.join("saved.json")).unwrap(),
                "qualification_json": fs::read_to_string(dir.join("qual.json")).unwrap(),
                "options": {
                    "machines": ["kniterate-7e", "generic-vbed-12e"],
                    "material_sha256": "synthetic-material",
                },
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(inspection["result"], portable["report"]);
    assert_eq!(
        inspection["result"]["pattern_sha256"],
        doc.canonical_sha256().unwrap()
    );
    let matrix = inspection["result"]["machine_compatibility"]
        .as_array()
        .unwrap();
    assert_eq!(matrix[0]["hardware_compatible"], true);
    assert_eq!(matrix[0]["estimated_time"]["software_estimate_only"], true);
    assert_eq!(matrix[1]["hardware_compatible"], false);
    assert!(matrix[1].get("estimated_time").is_none());
    // A report without the independently selected evidence must retain the source binding.
    let unqualified = run(
        &dir,
        &[
            "knit",
            "inspect",
            "saved.json",
            "--machines",
            "kniterate-7e",
        ],
        true,
    );
    assert_eq!(
        unqualified["result"]["machine_compatibility"][0]["hardware_compatible"],
        false
    );
    assert!(
        unqualified["result"]["machine_compatibility"][0]
            .get("estimated_time")
            .is_none()
    );

    // Changing the pattern after measurement must not leave a seemingly certified directory.
    doc.gauge.wales_per_100mm += 1.0;
    fs::write(dir.join("changed.json"), serde_json::to_vec(&doc).unwrap()).unwrap();
    let refused = run(
        &dir,
        &[
            "knit",
            "export",
            "changed.json",
            "--qual",
            "qual.json",
            "--material-sha256",
            "synthetic-material",
            "--out",
            "stale-gauge",
        ],
        false,
    );
    assert_eq!(refused["refusal"]["code"], "verification_mismatch");
    assert!(!dir.join("stale-gauge").exists());
    let mut stale_inspection_args = inspection_args;
    stale_inspection_args[2] = "changed.json";
    let stale = run(&dir, &stale_inspection_args, true);
    let row = &stale["result"]["machine_compatibility"][0];
    assert_eq!(row["hardware_compatible"], false);
    assert!(row.get("estimated_time").is_none());
    assert!(
        row["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| { reason.as_str().unwrap().contains("verification_mismatch") })
    );
}

#[test]
fn brother_ayab_fair_isle_texture_cli_and_portable_export_match() {
    let dir = workspace("ayab-fair-isle");
    let profile = MachineProfile::brother_kh930_ayab();
    let kit = export_calibration_swatch_kit(
        &profile,
        "main-lot",
        "synthetic-ayab-material",
        16,
        6,
        &[5.0],
    )
    .unwrap();
    let mut base = kit.doc;
    let mut qual = kit.qualification_template;
    base.wearer_age_class = WearerAgeClass::InfantUnder3;
    base.gauge.wales_per_100mm = 100.0 / profile.needle_pitch_mm;
    base.gauge.courses_per_100mm = 100.0 / (profile.needle_pitch_mm * 0.8);
    base.gauge.relaxed_after_wash = true;
    base.gauge.thickness_mm = Some(2.0);
    base.metadata
        .insert("material_sha256".into(), "synthetic-ayab-material".into());
    base.metadata
        .insert("yarn_lot_id".into(), "main-lot".into());
    qual.yarn_lot_id = "main-lot".into();
    qual.was_washed_and_blocked = true;
    qual.wales_per_100mm = base.gauge.wales_per_100mm;
    qual.courses_per_100mm = base.gauge.courses_per_100mm;
    qual.thickness_mm = 2.0;
    qual.cam_stitch_setting = 5.0;
    qual.evidence = Evidence::Estimate;
    qual.allow_estimates = true;

    fs::write(
        dir.join("base.knit.json"),
        serde_json::to_vec_pretty(&base).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("qual.json"),
        serde_json::to_vec_pretty(&qual).unwrap(),
    )
    .unwrap();

    // Apply an infant-safe float-trapped 2-color Fair Isle motif via `ftx knit texture`.
    let textured = run(
        &dir,
        &[
            "knit",
            "texture",
            "base.knit.json",
            "--machine",
            "brother-kh930-ayab",
            "--texture",
            "stranded_fair_isle",
            "--secondary-carrier",
            "B",
            "--secondary-yarn",
            "contrast-lot",
            "--motif",
            "#......#/.#......",
            "--start-course",
            "2",
            "--end-course",
            "5",
            "--selvedge",
            "1",
            "--trap-floats",
            "--out",
            "fair_isle.knit.json",
        ],
        true,
    );
    assert!(
        textured["result"]["texture_report"]["trapped_float_cells"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        textured["result"]["texture_report"]["max_float_mm"]
            .as_f64()
            .unwrap()
            <= profile.child_float_cap_mm
    );

    // Export the textured pattern through `ftx knit export --target ayab` and compare byte-for-byte
    // against portable `ftx_wasm::knit::knit_export_json`.
    let created = "2026-11-30T12:00";
    let cli = run(
        &dir,
        &[
            "knit",
            "export",
            "fair_isle.knit.json",
            "--target",
            "ayab",
            "--qual",
            "qual.json",
            "--material-sha256",
            "synthetic-ayab-material",
            "--out",
            "ayab_out",
            "--created",
            created,
        ],
        true,
    );
    let fair_isle_source = fs::read_to_string(dir.join("fair_isle.knit.json")).unwrap();
    let qual_source = fs::read_to_string(dir.join("qual.json")).unwrap();
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit::knit_export_json(
            &json!({
                "machine": "brother-kh930-ayab",
                "pattern_json": fair_isle_source,
                "qualification_json": qual_source,
                "material_sha256": "synthetic-ayab-material",
                "created": created,
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();

    assert_eq!(cli["result"]["cert"], portable["cert"]);
    assert_eq!(cli["result"]["pattern_sha256"], portable["pattern_sha256"]);
    assert_eq!(cli["result"]["hardware_execution_authorized"], false);
    assert_eq!(portable["hardware_execution_authorized"], false);

    let checklist_bytes = fs::read(dir.join("ayab_out/ayab_session_checklist.json")).unwrap();
    let checklist: Value = serde_json::from_slice(&checklist_bytes).unwrap();
    assert_eq!(checklist["schema"], "ftx-ayab-checklist/2");
    assert_eq!(checklist["machine_id"], "brother-kh930-ayab");
    assert_eq!(checklist["automated_needle_selection"], true);
    assert_eq!(checklist["automated_carriage_control"], false);
    assert!(
        checklist["passes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["carriage_mode"] == "KC-I+MC" && p["feeder"] == "A+B")
    );
    let png_bytes = fs::read(dir.join("ayab_out/pattern_ayab.png")).unwrap();
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let portable_png = portable["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "pattern_ayab.png")
        .unwrap();
    assert_eq!(portable_png["sha256"], sha256_hex(&png_bytes));
    let portable_checklist = portable["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "ayab_session_checklist.json")
        .unwrap();
    assert_eq!(portable_checklist["sha256"], sha256_hex(&checklist_bytes));
}
