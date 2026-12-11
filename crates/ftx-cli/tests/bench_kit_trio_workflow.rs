//! E2E and negative-control tests for the turnkey Plan §25.1 3-archetype physical bench-kit
//! lab binder (`--preset plan-25-trio`) and fixed-pattern replay (`bench-ingest-trio`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use ftx_pattern::material_bench_kit::{
    BENCH_OBSERVATIONS_SCHEMA, BenchObservations, ConditioningMetadata, InclinedPlaneSeries,
    MassObservations, MembraneStripObservations, PeirceBendingObservations, PeirceSample,
    StripStation, ThicknessObservations, WeightedStripRecord, plan_25_trio_specs,
};
use ftx_pattern::material_calibration::Partition;
use ftx_pattern::materials::Evidence;
use serde_json::Value;

fn ftx_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ftx")
}

fn ftx_materials_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ftx-materials")
}

fn fresh_temp_dir(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "ftx_bench_trio_{tag}_{}",
        std::process::id()
    ));
    let mut candidate = base.clone();
    let mut n = 0usize;
    while candidate.exists() {
        n += 1;
        candidate = std::env::temp_dir().join(format!(
            "ftx_bench_trio_{tag}_{}_{n}",
            std::process::id()
        ));
    }
    candidate
}

fn make_synthetic_observations(
    archetype: &str,
    synthetic_lab_only: bool,
) -> BenchObservations {
    let spec = plan_25_trio_specs()
        .into_iter()
        .find(|s| s.archetype == archetype)
        .expect("plan-25 archetype exists");
    let [e1, e2, nu12, g12] = spec.planning_nominal_membrane;
    let e45 = 4.0 / (1.0 / e1 + 1.0 / e2 + 1.0 / g12 - 2.0 * nu12 / e1);
    let w = 0.050;
    let g = 0.150;
    let station = |e: f64, eps: f64, with_nu: Option<f64>| StripStation {
        load_n: e * w * eps,
        extension: eps * g * 1000.0,
        mid_width_after: with_nu.map(|nu| w * (1.0 - nu * eps) * 1000.0),
    };
    let (mass_g_m2, stack_4_mm, overhang_mm, skin_deg, self_deg) = match archetype {
        "woven_linen" => (210.0, 1.92, 60.0, 22.8, 29.2),
        "bovine_leather" => (850.0, 5.20, 88.0, 25.6, 31.8),
        "performance_knit" => (240.0, 2.40, 38.0, 19.3, 23.7),
        _ => unreachable!(),
    };
    let s0 = spec.recommended_strain_stations[0];
    let s1 = spec.recommended_strain_stations[1];
    let s_mid = 0.5 * (s0 + s1);
    BenchObservations {
        schema: BENCH_OBSERVATIONS_SCHEMA.into(),
        material_id: spec.request.material_id,
        name: spec.request.name,
        form: spec.request.form,
        composition: spec.request.composition,
        composition_complete: spec.request.composition_complete,
        structure: spec.request.structure,
        conditioning: ConditioningMetadata {
            relative_humidity_pct: 64.5,
            temperature_c: 20.5,
            conditioning_hours: 24.0,
            lot_id: format!("SYNTH-LAB-{archetype}"),
            supplier_id: "SYNTHETIC-BENCH-LOT-A".into(),
            test_date: "2026-12-10".into(),
            operator_uncertainty_rel: 0.02,
            notes: BTreeMap::new(),
        },
        mass: MassObservations {
            unit: "g/m2".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.8,
            fit_values: vec![
                mass_g_m2 - 0.8,
                mass_g_m2 + 0.4,
                mass_g_m2 + 0.9,
                mass_g_m2 - 0.5,
                mass_g_m2,
            ],
            check_values: vec![mass_g_m2 + 0.2, mass_g_m2 - 0.3],
            max_check_rel_residual: 0.05,
        },
        thickness: ThicknessObservations {
            acquisition_mode: "unloaded_stack_caliper".into(),
            applied_pressure_kpa: Some(0.0),
            unit: "mm".into(),
            plies: 4,
            evidence: Evidence::Measured,
            instrument_sigma: 0.04,
            fit_stack_values: vec![
                stack_4_mm - 0.02,
                stack_4_mm + 0.01,
                stack_4_mm,
                stack_4_mm - 0.01,
                stack_4_mm + 0.02,
            ],
            check_stack_values: vec![stack_4_mm],
            max_check_rel_residual: 0.05,
        },
        bending: PeirceBendingObservations {
            incline_angle_deg: 41.5,
            overhang_unit: "mm".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 1.0,
            samples: vec![
                PeirceSample {
                    id: "w1".into(),
                    direction_deg: 0.0,
                    overhang: overhang_mm + 2.0,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "w2".into(),
                    direction_deg: 0.0,
                    overhang: overhang_mm + 2.5,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "f1".into(),
                    direction_deg: 90.0,
                    overhang: overhang_mm - 2.0,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "f2".into(),
                    direction_deg: 90.0,
                    overhang: overhang_mm - 2.4,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "b1".into(),
                    direction_deg: 45.0,
                    overhang: overhang_mm,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "wc".into(),
                    direction_deg: 0.0,
                    overhang: overhang_mm + 2.2,
                    partition: Partition::Check,
                },
                PeirceSample {
                    id: "fc".into(),
                    direction_deg: 90.0,
                    overhang: overhang_mm - 2.1,
                    partition: Partition::Check,
                },
            ],
            max_check_rel_residual: 0.08,
        },
        friction_skin: InclinedPlaneSeries {
            counterface: "silicone_body_surrogate_or_forearm_skin".into(),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: vec![
                skin_deg - 0.3,
                skin_deg,
                skin_deg + 0.4,
                skin_deg - 0.1,
                skin_deg + 0.2,
            ],
            check_angles: vec![skin_deg + 0.1, skin_deg - 0.1],
            max_check_abs_mu: 0.05,
        },
        friction_self: InclinedPlaneSeries {
            counterface: format!("self:{archetype}"),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: vec![
                self_deg - 0.3,
                self_deg + 0.1,
                self_deg + 0.3,
                self_deg - 0.2,
                self_deg,
            ],
            check_angles: vec![self_deg + 0.1],
            max_check_abs_mu: 0.05,
        },
        unlike_friction: Vec::new(),
        membrane_strips: MembraneStripObservations {
            length_unit: "mm".into(),
            evidence: Evidence::Measured,
            force_sigma_n: 0.05,
            length_sigma: 0.15,
            strips: vec![
                WeightedStripRecord {
                    id: "axis_0_fit".into(),
                    orientation_deg: 0.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        station(e1, s0, Some(nu12)),
                        station(e1, s_mid, Some(nu12)),
                        station(e1, s1, Some(nu12)),
                    ],
                },
                WeightedStripRecord {
                    id: "axis_90_fit".into(),
                    orientation_deg: 90.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        station(e2, s0, None),
                        station(e2, s_mid, None),
                        station(e2, s1, None),
                    ],
                },
                WeightedStripRecord {
                    id: "bias_45_fit".into(),
                    orientation_deg: 45.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![station(e45, s0, None), station(e45, s1, None)],
                },
                WeightedStripRecord {
                    id: "bias_45_check".into(),
                    orientation_deg: 45.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Check,
                    stations: vec![station(e45, s_mid, None)],
                },
            ],
            max_check_rel_residual: 0.05,
        },
        allow_estimate_output: false,
        synthetic_lab_only,
    }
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
    assert!(!overwrite.status.success(), "existing --out dir must refuse");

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
fn bench_ingest_trio_runs_fixed_jacket_replay_and_enforces_all_negative_controls() {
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
    let rows = res["archetypes"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_ne!(rows[0]["material_sha256"], rows[1]["material_sha256"]);
    assert_ne!(rows[1]["material_sha256"], rows[2]["material_sha256"]);
    for row in rows {
        assert_eq!(row["real_specimen_qualified"], false);
        assert_eq!(row["simulation_ready"], true);
        assert_eq!(row["geometry_changed"], false);
    }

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
