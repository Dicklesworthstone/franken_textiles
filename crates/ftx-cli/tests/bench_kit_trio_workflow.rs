//! E2E and negative-control tests for the turnkey Plan §25.1 3-archetype physical bench-kit
//! lab binder (`--preset plan-25-trio`) and fixed-pattern replay (`bench-ingest-trio`).

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

use ftx_core::receipt::sha256_hex;
use ftx_pattern::material_bench_kit::{BenchObservations, plan_25_trio_specs};
use serde_json::Value;

#[path = "support/bench_observations.rs"]
mod bench_observations;
use bench_observations::make_synthetic_observations;

fn ftx_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ftx")
}

fn ftx_materials_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ftx-materials")
}

fn fresh_temp_dir(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("ftx_bench_trio_{tag}_{}", std::process::id()));
    let mut candidate = base.clone();
    let mut n = 0usize;
    while candidate.exists() {
        n += 1;
        candidate =
            std::env::temp_dir().join(format!("ftx_bench_trio_{tag}_{}_{n}", std::process::id()));
    }
    candidate
}

fn oracle_bolero_fixture_files(dir: &std::path::Path) -> (PathBuf, PathBuf) {
    let drafts: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/oracle/pattern/drafts.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let case = drafts["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "zouave_bolero-920")
        .unwrap();
    let pat_path = dir.join("bolero_pattern.json");
    let meas_path = dir.join("bolero_meas.json");
    std::fs::write(
        &pat_path,
        serde_json::to_vec_pretty(&case["input"]["pattern"]).unwrap(),
    )
    .unwrap();
    std::fs::write(
        &meas_path,
        serde_json::to_vec_pretty(&case["input"]["measurements"]).unwrap(),
    )
    .unwrap();
    (pat_path, meas_path)
}

#[test]
fn plan_25_trio_binder_emits_deterministic_7of7_rank_certificates_and_refuses_overwrite() {
    let out_a = fresh_temp_dir("binder_a");
    let out_b = fresh_temp_dir("binder_b");
    let out_c = fresh_temp_dir("binder_c");

    let run_a = Command::new(ftx_bin())
        .args([
            "materials",
            "bench-kit",
            "--preset",
            "plan-25-trio",
            "--out",
            out_a.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        run_a.status.success(),
        "bench-kit --preset failed: {}",
        String::from_utf8_lossy(&run_a.stderr)
    );
    let env_a: Value = serde_json::from_slice(&run_a.stdout).unwrap();
    let manifest_a = &env_a["result"];
    assert_eq!(manifest_a["schema"], "ftx-bench-trio-binder/1");
    assert_eq!(manifest_a["all_full_rank_7_of_7"], true);
    assert_eq!(manifest_a["archetype_count"], 3);
    assert_eq!(manifest_a["planning_prior_only"], true);
    assert_eq!(manifest_a["real_specimen_qualified"], false);
    assert_eq!(manifest_a["fit_claim"], false);
    assert_eq!(manifest_a["empirical_validation_claim"], false);
    assert_eq!(manifest_a["hardware_execution_authorized"], false);

    // Every archetype emits worksheet, printable SVG, observation template, and 7/7 Fisher cert.
    for arch in ["woven_linen", "bovine_leather", "performance_knit"] {
        let sub = out_a.join(arch);
        assert!(sub.join("worksheet.json").is_file());
        let svg = std::fs::read_to_string(sub.join("gauge_checklist.svg")).unwrap();
        assert!(svg.contains("<svg") && svg.contains("100.0 mm") && svg.contains("41.5"));
        assert!(sub.join("observations_template.json").is_file());
        let cert: Value = serde_json::from_str(
            &std::fs::read_to_string(sub.join("fisher_design_certificate.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(cert["rank"], 7);
        assert_eq!(cert["parameter_count"], 7);
        assert_eq!(cert["identifiable"], true);
        assert_eq!(cert["planning_prior_only"], true);
        assert_eq!(cert["fit_claim"], false);
    }

    // Second run into fresh directory must be byte-identical per artifact.
    let run_b = Command::new(ftx_materials_bin())
        .args([
            "bench-kit",
            "--preset",
            "plan-25-trio",
            "--out",
            out_b.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run_b.status.success(),
        "ftx-materials bench-kit --preset failed: {}",
        String::from_utf8_lossy(&run_b.stderr)
    );
    for arch in ["woven_linen", "bovine_leather", "performance_knit"] {
        for file in [
            "worksheet.json",
            "gauge_checklist.svg",
            "observations_template.json",
            "fisher_design_certificate.json",
        ] {
            assert_eq!(
                std::fs::read(out_a.join(arch).join(file)).unwrap(),
                std::fs::read(out_b.join(arch).join(file)).unwrap(),
                "nondeterministic artifact {arch}/{file}"
            );
        }
    }

    // Negative control: existing directory must be refused fail-closed.
    let overwrite = Command::new(ftx_bin())
        .args([
            "materials",
            "bench-kit",
            "--preset",
            "plan-25-trio",
            "--out",
            out_a.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        !overwrite.status.success(),
        "existing --out dir must refuse"
    );

    // Negative control: unknown preset refuses fail-closed.
    let bad_preset = Command::new(ftx_bin())
        .args([
            "materials",
            "bench-kit",
            "--preset",
            "unknown-preset",
            "--out",
            out_c.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(!bad_preset.status.success(), "unknown preset must refuse");
    assert!(!out_c.exists());
}

#[test]
fn trio_targets_explicit_shell_pieces_and_refuses_inert_substitutions() {
    let work = fresh_temp_dir("explicit_shell");
    std::fs::create_dir_all(&work).unwrap();
    let (pat_path, meas_path) = oracle_bolero_fixture_files(&work);
    let mut source: Value = serde_json::from_slice(&std::fs::read(&pat_path).unwrap()).unwrap();
    for spec in plan_25_trio_specs() {
        let observations = make_synthetic_observations(&spec.archetype, true);
        std::fs::write(
            work.join(format!("{}.json", spec.archetype)),
            serde_json::to_vec(&observations).unwrap(),
        )
        .unwrap();
    }
    let original = ftx_pattern::material_bench_kit::ingest_bench_observations(
        &make_synthetic_observations("woven_linen", true),
    )
    .unwrap();
    let fabric = serde_json::json!({"material": original.selection});
    source["fabric"] = fabric.clone();
    for piece in source["pieces"].as_array_mut().unwrap() {
        piece["fabric"] = fabric.clone();
    }
    let pieces = source["pieces"].as_array().unwrap();
    let ids: Vec<_> = pieces.iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert!(ids.len() >= 3);
    let active: Vec<_> = pieces
        .iter()
        .filter(|p| p["sim"] != false)
        .map(|p| p["id"].as_str().unwrap())
        .take(2)
        .collect();
    assert_eq!(active.len(), 2);
    std::fs::write(&pat_path, serde_json::to_vec(&source).unwrap()).unwrap();
    let pool_path = work.join("interfaces.json");
    let run = |standalone: bool, target: Option<&str>, out: &std::path::Path| {
        let mut command = if standalone {
            Command::new(ftx_materials_bin())
        } else {
            let mut command = Command::new(ftx_bin());
            command.args(["materials", "--json"]);
            command
        };
        command
            .arg("bench-ingest-trio")
            .arg(&work)
            .arg("--pattern")
            .arg(&pat_path)
            .arg("--measurements")
            .arg(&meas_path)
            .arg("--out")
            .arg(out);
        if let Some(target) = target {
            command.args(["--pieces", target]);
        }
        if pool_path.exists() {
            command.arg("--interface-pool").arg(&pool_path);
        }
        command.output().unwrap()
    };
    let refused = work.join("refused");
    let duplicate = serde_json::to_string(&[ids[0], ids[0]]).unwrap();
    for target in [
        None,
        Some("[]"),
        Some(&duplicate[..]),
        Some(r#"["unknown"]"#),
    ] {
        let output = run(true, target, &refused);
        assert!(!output.status.success(), "accepted {target:?}");
        assert!(!refused.exists());
    }
    let targets = serde_json::to_string(&[active[1], active[0]]).unwrap();
    for standalone in [false, true] {
        let out = work.join(format!("shell-{standalone}"));
        let output = run(standalone, Some(&targets), &out);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let read = |path: &str| -> Value {
            serde_json::from_slice(&std::fs::read(out.join(path)).unwrap()).unwrap()
        };
        let summary = read("trio_ingest_report.json");
        assert_eq!(summary["target_piece_ids"], serde_json::json!(active));
        assert_eq!(summary["all_self_contact_ready"], false);
        assert_eq!(summary["interface_scope"], "preserve_original");
        assert_eq!(
            summary["simulated_target_piece_ids"],
            summary["target_piece_ids"]
        );
        let study = read("study_request.json");
        for variant in &study["variants"].as_array().unwrap()[1..] {
            let arch = variant["key"].as_str().unwrap();
            let bound = read(&format!("{arch}/bound_pattern.json"));
            let selected = read(&format!("{arch}/selection.json"));
            let mut expected = source.clone();
            for piece in expected["pieces"].as_array_mut().unwrap() {
                if active.contains(&piece["id"].as_str().unwrap()) {
                    piece["fabric"]["material"] = selected.clone();
                }
            }
            assert_eq!(bound, expected);
            let changes: ftx_pattern::material_binding::Changes =
                serde_json::from_value(variant["changes"].clone()).unwrap();
            let replay = changes
                .apply(&ftx_pattern::Pattern::new(source.clone()))
                .unwrap();
            assert_eq!(replay["pattern"], bound);
        }
    }

    // An excluded piece inheriting the default cannot turn a no-op into a simulated swap.
    let mut excluded = source.clone();
    excluded["pieces"][0]
        .as_object_mut()
        .unwrap()
        .remove("fabric");
    excluded["pieces"][0]["sim"] = Value::Bool(false);
    std::fs::write(&pat_path, serde_json::to_vec(&excluded).unwrap()).unwrap();
    let trim = serde_json::to_string(&[ids[0]]).unwrap();
    for target in [None, Some(trim.as_str())] {
        let output = run(true, target, &refused);
        assert!(!output.status.success());
        assert!(!refused.exists());
    }

    // The original sleeve stays linen. The two other shell choices each require an
    // independent observation, while linen on linen uses its own diagonal coefficient.
    let mut assigned = source.clone();
    assigned.as_object_mut().unwrap().remove("fabric");
    std::fs::write(&pat_path, serde_json::to_vec(&assigned).unwrap()).unwrap();
    let pair = |name: &str| {
        let other = ftx_pattern::material_bench_kit::ingest_bench_observations(
            &make_synthetic_observations(name, true),
        )
        .unwrap();
        serde_json::json!({"materials":[original.material_sha256, other.material_sha256],
            "friction":{"value":0.33,"unit":"1","source":"pair","evidence":"estimate",
                "method":"Synthetic pair for a software regression"},
            "sources":{"pair":{"reference":"test:trio","accessed_on":"2026-10-14",
                "note":"Synthetic only"}},"allow_estimates":true})
    };
    let leather = pair("bovine_leather");
    let knit = pair("performance_knit");
    let mut duplicate = leather.clone();
    duplicate["materials"].as_array_mut().unwrap().reverse();
    std::fs::write(
        &pool_path,
        serde_json::json!([leather, duplicate]).to_string(),
    )
    .unwrap();
    assert!(!run(true, Some(&targets), &refused).status.success());
    assert!(!refused.exists());
    for (tag, pool, complete) in [
        ("empty", serde_json::json!([]), false),
        ("partial", serde_json::json!([leather]), false),
        ("full", serde_json::json!([knit, leather]), true),
    ] {
        let raw = format!(" {pool}\n");
        std::fs::write(&pool_path, &raw).unwrap();
        for standalone in [false, true] {
            let out = work.join(format!("pool-{tag}-{standalone}"));
            let output = run(standalone, Some(&targets), &out);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let read = |path: &str| -> Value {
                serde_json::from_slice(&std::fs::read(out.join(path)).unwrap()).unwrap()
            };
            let summary = read("trio_ingest_report.json");
            assert_eq!(summary["all_self_contact_ready"], complete);
            assert_eq!(summary["all_simulation_ready"], true);
            assert_eq!(summary["interface_pool_sha256"], sha256_hex(raw.as_bytes()));
            assert_eq!(
                std::fs::read_to_string(out.join("interface_pool.json")).unwrap(),
                raw
            );
            let study = read("study_request.json");
            assert!(study["variants"][0]["changes"].get("interfaces").is_none());
            for (row, variant) in summary["archetypes"]
                .as_array()
                .unwrap()
                .iter()
                .zip(&study["variants"].as_array().unwrap()[1..])
            {
                let arch = row["archetype"].as_str().unwrap();
                let expected = match arch {
                    "bovine_leather" if tag != "empty" => serde_json::json!([leather]),
                    "performance_knit" if complete => serde_json::json!([knit]),
                    _ => serde_json::json!([]),
                };
                let count = expected.as_array().unwrap().len();
                let ready = arch == "woven_linen" || count > 0;
                assert_eq!(row["self_contact_ready"], ready, "{row}");
                assert_eq!(row["self_contact_refusal"].is_null(), ready);
                assert_eq!(row["matched_interface_count"], count);
                assert_eq!(variant["changes"]["interfaces"], expected);
                let edits: ftx_pattern::material_binding::Changes =
                    serde_json::from_value(variant["changes"].clone()).unwrap();
                let replay = edits
                    .apply(&ftx_pattern::Pattern::new(assigned.clone()))
                    .unwrap();
                assert_eq!(replay, read(&format!("{arch}/binding_report.json")));
            }
        }
    }
}

#[test]
fn trio_executes_the_declared_consumers_and_preserves_replay_and_unknowns() {
    let work = fresh_temp_dir("mass");
    std::fs::create_dir_all(&work).unwrap();
    let (_, measurements) = oracle_bolero_fixture_files(&work);
    for spec in plan_25_trio_specs() {
        let obs = make_synthetic_observations(&spec.archetype, true);
        std::fs::write(
            work.join(format!("{}.json", spec.archetype)),
            serde_json::to_vec(&obs).unwrap(),
        )
        .unwrap();
    }
    // Two 20 x 100 mm panels, no allowance. The original has thickness but no areal mass.
    let pattern = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/materials/synthetic-sewing-pattern.json"
    );
    let options = work.join("options.json");
    let run = |standalone: bool, settings: &Value, output: &std::path::Path| {
        std::fs::write(&options, serde_json::to_vec(settings).unwrap()).unwrap();
        let mut command = if standalone {
            Command::new(ftx_materials_bin())
        } else {
            let mut cmd = Command::new(ftx_bin());
            cmd.args(["materials", "--json"]);
            cmd
        };
        command
            .arg("bench-ingest-trio")
            .arg(&work)
            .args(["--pattern", pattern, "--measurements"])
            .arg(&measurements)
            .arg("--study-options")
            .arg(&options)
            .arg("--out")
            .arg(output)
            .output()
            .unwrap()
    };
    let mut settings = serde_json::json!({
        "schema":"ftx-material-study/1",
        "assembly_mass":{"schema":"ftx-assembly-mass/1","inventory_complete":true,
                         "seam_allowance_mm":0.0,"extras":[]}
    });
    for complete in [true, false] {
        settings["assembly_mass"]["inventory_complete"] = Value::Bool(complete);
        let out = work.join(format!("mass-{complete}"));
        let result = run(complete, &settings, &out);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let bytes = std::fs::read(out.join("material_study.json")).unwrap();
        let report: Value = serde_json::from_slice(&bytes).unwrap();
        let summary: Value =
            serde_json::from_slice(&std::fs::read(out.join("trio_ingest_report.json")).unwrap())
                .unwrap();
        assert_eq!(summary["simulation"]["status"], "not_requested");
        assert_eq!(
            summary["manufacturing"]["report_sha256"],
            sha256_hex(&bytes)
        );
        let rows = report["alternatives"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let density = match row["key"].as_str().unwrap() {
                "baseline" => {
                    assert!(row["metrics"]["assembly_mass_kg"].is_null());
                    continue;
                }
                "woven_linen" => 0.210,
                "bovine_leather" => 0.850,
                "performance_knit" => 0.240,
                key => panic!("unexpected variant {key}"),
            };
            let sheet = &row["assembly_mass"]["result"]["sheet_mass"]["kg"];
            assert!((sheet.as_f64().unwrap() - 0.004 * density).abs() < 1e-12);
            assert_eq!(row["metrics"]["assembly_mass_kg"].is_number(), complete);
        }
        let replay = Command::new(ftx_materials_bin())
            .arg("study")
            .arg(out.join("source_pattern.json"))
            .arg(out.join("study_request.json"))
            .output()
            .unwrap();
        assert!(replay.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&replay.stdout).unwrap(),
            report
        );
    }
    for key in ["variants", "designs", "combinations", "screened", "unknown"] {
        let mut bad = settings.clone();
        bad[key] = serde_json::json!([]);
        let out = work.join(key);
        assert!(!run(true, &bad, &out).status.success());
        assert!(!out.exists());
    }
}

#[test]
fn bench_ingest_trio_prepares_fixed_jacket_inputs_and_enforces_negative_controls() {
    let work = fresh_temp_dir("ingest_work");
    std::fs::create_dir_all(&work).unwrap();
    let (pat_path, meas_path) = oracle_bolero_fixture_files(&work);

    // 1. Positive synthetic-lab trio: must succeed, bind unchanged geometry, and strictly refuse
    //    real_specimen_qualified promotion (`all_real_specimen_qualified == false`).
    let synth_dir = work.join("synth_inputs");
    for arch in ["woven_linen", "bovine_leather", "performance_knit"] {
        let sub = synth_dir.join(arch);
        std::fs::create_dir_all(&sub).unwrap();
        let obs = make_synthetic_observations(arch, true);
        std::fs::write(
            sub.join("observations.json"),
            serde_json::to_vec_pretty(&obs).unwrap(),
        )
        .unwrap();
    }
    let out_synth = work.join("out_synth");
    let run = Command::new(ftx_bin())
        .args([
            "materials",
            "bench-ingest-trio",
            synth_dir.to_str().unwrap(),
            "--pattern",
            pat_path.to_str().unwrap(),
            "--measurements",
            meas_path.to_str().unwrap(),
            "--out",
            out_synth.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "bench-ingest-trio failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let env: Value = serde_json::from_slice(&run.stdout).unwrap();
    let res = &env["result"];
    assert_eq!(res["schema"], "ftx-bench-trio-ingest-report/1");
    assert_eq!(res["all_simulation_ready"], true);
    assert_eq!(res["any_synthetic_lab_only"], true);
    assert_eq!(res["all_real_specimen_qualified"], false);
    assert_eq!(res["fit_claim"], false);
    assert_eq!(res["empirical_validation_claim"], false);
    assert_eq!(res["hardware_execution_authorized"], false);
    assert_eq!(res["fixed_pattern"]["geometry_changed"], false);
    assert_eq!(res["simulation"]["status"], "not_requested");
    assert!(!out_synth.join("scenario_study.json").exists());
    for (source, output) in [
        (&pat_path, "source_pattern.json"),
        (&meas_path, "body_input.json"),
    ] {
        assert_eq!(
            std::fs::read(source).unwrap(),
            std::fs::read(out_synth.join(output)).unwrap()
        );
    }
    let study_bytes = std::fs::read(out_synth.join("study_request.json")).unwrap();
    assert_eq!(res["study_request_sha256"], sha256_hex(&study_bytes));
    let study: Value = serde_json::from_slice(&study_bytes).unwrap();
    assert_eq!(study["variants"].as_array().unwrap().len(), 4);
    let rows = res["archetypes"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_ne!(rows[0]["material_sha256"], rows[1]["material_sha256"]);
    assert_ne!(rows[1]["material_sha256"], rows[2]["material_sha256"]);
    for row in rows {
        assert_eq!(row["real_specimen_qualified"], false);
        assert_eq!(row["simulation_ready"], true);
        assert_eq!(row["geometry_changed"], false);
        let archetype = row["archetype"].as_str().unwrap();
        for (file, digest) in [
            ("selection.json", "selection_sha256"),
            ("bound_pattern.json", "bound_pattern_sha256"),
            ("binding_report.json", "binding_report_sha256"),
            ("observations.json", "observations_file_sha256"),
            ("ingest_report.json", "ingest_report_sha256"),
        ] {
            assert_eq!(
                row[digest],
                sha256_hex(&std::fs::read(out_synth.join(archetype).join(file)).unwrap())
            );
        }
        let bound: Value = serde_json::from_slice(
            &std::fs::read(out_synth.join(archetype).join("bound_pattern.json")).unwrap(),
        )
        .unwrap();
        let source: Value = serde_json::from_slice(&std::fs::read(&pat_path).unwrap()).unwrap();
        assert_eq!(bound["pieces"], source["pieces"]);
        assert_eq!(
            study["variants"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["key"] == archetype)
                .unwrap()["changes"]["default"],
            bound["fabric"]["material"]
        );
    }

    // Both entry points refuse incomplete replay options before reading a scenario or writing.
    for (binary, prefix) in [
        (ftx_bin(), vec!["materials"]),
        (ftx_materials_bin(), vec![]),
    ] {
        for option in ["--scenario", "--model", "--nedo-weights"] {
            let bad_out = work.join(format!("out_partial_{}_{}", prefix.len(), &option[2..]));
            let output = Command::new(binary)
                .args(&prefix)
                .args([
                    "bench-ingest-trio",
                    synth_dir.to_str().unwrap(),
                    "--pattern",
                    pat_path.to_str().unwrap(),
                    "--measurements",
                    meas_path.to_str().unwrap(),
                    "--out",
                    bad_out.to_str().unwrap(),
                    option,
                    "missing-input",
                ])
                .output()
                .unwrap();
            assert!(
                !output.status.success(),
                "{option} requires the complete replay input set"
            );
            assert!(!bad_out.exists());
        }
    }

    // Default replacement must not hide a malformed explicit lining/cuff assignment.
    let mut invalid_pattern: Value =
        serde_json::from_slice(&std::fs::read(&pat_path).unwrap()).unwrap();
    invalid_pattern["pieces"][0]["fabric"] =
        serde_json::json!({"material":{"id":"missing-retained-piece-material"}});
    let invalid_path = work.join("invalid-piece-pattern.json");
    std::fs::write(&invalid_path, serde_json::to_vec(&invalid_pattern).unwrap()).unwrap();
    let invalid_out = work.join("out_invalid_piece");
    let output = Command::new(ftx_materials_bin())
        .args([
            "bench-ingest-trio",
            synth_dir.to_str().unwrap(),
            "--pattern",
            invalid_path.to_str().unwrap(),
            "--measurements",
            meas_path.to_str().unwrap(),
            "--out",
            invalid_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!invalid_out.exists());

    // 2. Negative control: missing 45 deg bias cut drops Fisher rank < 7 and recommends 45 deg cut.
    let mut no_bias = plan_25_trio_specs()[0].request.clone();
    no_bias.include_bias_45 = false;
    let no_bias_path = work.join("no_bias_req.json");
    std::fs::write(&no_bias_path, serde_json::to_vec_pretty(&no_bias).unwrap()).unwrap();
    let doe_run = Command::new(ftx_bin())
        .args([
            "materials",
            "bench-kit",
            no_bias_path.to_str().unwrap(),
            "--check-design",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(doe_run.status.success());
    let doe_env: Value = serde_json::from_slice(&doe_run.stdout).unwrap();
    assert!(doe_env["result"]["rank"].as_u64().unwrap() < 7);
    assert_eq!(doe_env["result"]["identifiable"], false);

    // 3. Negative controls on bench-ingest-trio: missing conditioning, mg/cm2, PII, failed CHECK.
    let mutate_and_expect_refusal = |tag: &str, mutator: &dyn Fn(&mut BenchObservations)| {
        let bad_dir = work.join(format!("bad_{tag}"));
        for arch in ["woven_linen", "bovine_leather", "performance_knit"] {
            let sub = bad_dir.join(arch);
            std::fs::create_dir_all(&sub).unwrap();
            let mut obs = make_synthetic_observations(arch, true);
            if arch == "woven_linen" {
                mutator(&mut obs);
            }
            std::fs::write(
                sub.join("observations.json"),
                serde_json::to_vec_pretty(&obs).unwrap(),
            )
            .unwrap();
        }
        let bad_out = work.join(format!("out_bad_{tag}"));
        let out = Command::new(ftx_bin())
            .args([
                "materials",
                "bench-ingest-trio",
                bad_dir.to_str().unwrap(),
                "--pattern",
                pat_path.to_str().unwrap(),
                "--measurements",
                meas_path.to_str().unwrap(),
                "--out",
                bad_out.to_str().unwrap(),
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "negative control '{tag}' must refuse fail-closed"
        );
        assert!(
            !bad_out.exists(),
            "refused run '{tag}' must not create output directory"
        );
    };

    mutate_and_expect_refusal("zero_conditioning", &|obs| {
        obs.conditioning.conditioning_hours = 0.0;
    });
    mutate_and_expect_refusal("mg_cm2_unit", &|obs| {
        obs.mass.unit = "mg/cm2".into();
    });
    mutate_and_expect_refusal("pii_email", &|obs| {
        obs.conditioning.supplier_id = "wearer@example.com".into();
    });
    mutate_and_expect_refusal("failed_check_coupon", &|obs| {
        obs.mass.check_values = vec![340.0];
    });
    mutate_and_expect_refusal("swapped_material_form", &|obs| {
        obs.form = ftx_pattern::materials::Form::Hide;
    });
    mutate_and_expect_refusal("mislabeled_archetype", &|obs| {
        obs.structure
            .insert("archetype".into(), "bovine_leather".into());
    });

    // 4. Non-synthetic mock physical trio sets all_real_specimen_qualified=true, fit_claim=false.
    let phys_dir = work.join("phys_inputs");
    for arch in ["woven_linen", "bovine_leather", "performance_knit"] {
        let sub = phys_dir.join(arch);
        std::fs::create_dir_all(&sub).unwrap();
        let obs = make_synthetic_observations(arch, false);
        std::fs::write(
            sub.join("observations.json"),
            serde_json::to_vec_pretty(&obs).unwrap(),
        )
        .unwrap();
    }
    let out_phys = work.join("out_phys");
    let phys_run = Command::new(ftx_materials_bin())
        .args([
            "bench-ingest-trio",
            phys_dir.to_str().unwrap(),
            "--pattern",
            pat_path.to_str().unwrap(),
            "--measurements",
            meas_path.to_str().unwrap(),
            "--out",
            out_phys.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        phys_run.status.success(),
        "ftx-materials bench-ingest-trio failed: {}",
        String::from_utf8_lossy(&phys_run.stderr)
    );
    let phys_val: Value = serde_json::from_slice(&phys_run.stdout).unwrap();
    assert_eq!(phys_val["all_real_specimen_qualified"], true);
    assert_eq!(phys_val["any_synthetic_lab_only"], false);
    assert_eq!(phys_val["fit_claim"], false);
    assert_eq!(phys_val["empirical_validation_claim"], false);
}
