//! Shape-reuse CLI against a tiny closed synthetic Anny-format model.
//! Includes the real image-fit producer; no production-body or real-wearer accuracy claim.

#[path = "accepted_body_workflow/adaptive.rs"]
mod adaptive;
#[path = "support/bench_observations.rs"]
mod bench_observations;
#[path = "accepted_body_workflow/consumer_adaptive.rs"]
mod consumer_adaptive;
#[path = "accepted_body_workflow/drafting.rs"]
mod drafting;
#[path = "accepted_body_workflow/knit_drafting.rs"]
mod knit_drafting;
#[path = "accepted_body_workflow/knit_draping.rs"]
mod knit_draping;
#[path = "accepted_body_workflow/outfit.rs"]
mod outfit;
#[path = "accepted_body_workflow/surface_water.rs"]
mod surface_water;
#[path = "accepted_body_workflow/thermal_bridges.rs"]
mod thermal_bridges;

#[test]
fn finite_grid_linked_vertex_moves_reach_native_and_portable_selected_body_workflows() {
    adaptive::linked_vertex_workflow(false);
}

use ftx_core::receipt::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

fn model_bytes() -> Vec<u8> {
    model_bytes_with_rig(false)
}

#[test]
fn leg_postures_reach_native_portable_and_continuing_cloth_without_refitting() {
    use ftx_body::{Legs, Phenotype, Pose, clothing_skin, joint_rotations, pose_deltas};
    use ftx_drape::study::{
        fitted::{BodyRequest, FittedBody},
        motion,
    };

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let accepted = receipt(&digest);
    let params = model.params(Phenotype {
        gender: 1.0,
        age: ftx_body::age_parameter_for_years(2.5),
        height: 0.6,
        ..Phenotype::default()
    });
    let rest = model.rest(&params).unwrap();
    let standing_rotations = joint_rotations(&model, &rest, &Pose::drape()).unwrap();
    let standing = model
        .pose(
            &rest,
            &pose_deltas(&model, &rest, &Pose::drape(), 1.0).unwrap(),
        )
        .unwrap();
    // The fixture has real upper-leg weights. Check the authored hip/knee/ankle angles independently,
    // actual moved skin and unchanged arm transforms, rather than accepting posture metadata alone.
    for legs in [Legs::Seated, Legs::Squat] {
        for fraction in [0.0, 0.25, 1.0] {
            let mut pose = Pose::drape();
            pose.legs = legs;
            pose.leg_fraction = fraction;
            let rotations = joint_rotations(&model, &rest, &pose).unwrap();
            assert_eq!(
                &rotations[..standing_rotations.len()],
                standing_rotations.as_slice()
            );
            for side in ["L", "R"] {
                let angles = if legs == Legs::Seated {
                    [
                        -std::f64::consts::FRAC_PI_2,
                        std::f64::consts::FRAC_PI_2,
                        0.0,
                    ]
                } else {
                    [
                        -5.0 * std::f64::consts::PI / 9.0,
                        11.0 * std::f64::consts::PI / 18.0,
                        -std::f64::consts::PI / 18.0,
                    ]
                };
                for (name, angle) in ["upperleg01", "lowerleg01", "foot"].into_iter().zip(angles) {
                    let bone = model.bone_index(&format!("{name}.{side}")).unwrap();
                    let actual = rotations
                        .iter()
                        .find(|rotation| rotation.bone == bone)
                        .map_or(0.0, |rotation| rotation.angle);
                    assert!((actual - angle * fraction).abs() < 1e-15);
                }
            }
            let posed = model
                .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
                .unwrap();
            for bone in 1..=8 {
                assert_eq!(posed.transforms[bone], standing.transforms[bone]);
            }
            for (i, &bone) in model.data().vertex_bone_indices.iter().enumerate() {
                if [9, 12].contains(&bone) && fraction > 0.0 {
                    assert!((posed.vertices[i] - standing.vertices[i]).norm() > 1e-6);
                } else {
                    assert_eq!(posed.vertices[i], standing.vertices[i]);
                }
            }
        }
    }
    for fraction in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
        let mut pose = Pose::drape();
        pose.legs = Legs::Seated;
        pose.leg_fraction = fraction;
        assert!(pose.validate().is_err());
    }

    let measurements = json!({"wearer":{"stature_mm":1111.0}});
    let body_input = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":accepted,
        "measurements":measurements,"arm_abduction_deg":35.0,"legs":"seated","leg_fraction":0.001});
    let selected =
        FittedBody::prepare(&model, &digest, &BodyRequest::read(&body_input).unwrap()).unwrap();
    assert_eq!(
        selected.report["shape_parameters"],
        accepted["solution"]["anny_parameters"]
    );
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    let study = json!({"schema":"ftx-material-study/1","variants":[
        {"key":"baseline","changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
        "cutting":{"copies":1,"gap_mm":1.0,"edge_margin_mm":0.0,"end_margin_mm":0.0}});
    let scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000,
        "motion":{"schema":"ftx-drape-motion/1","keyframes":[
            {"time_s":0.002,"arm_abduction_deg":35.0,
                "arm_pose":{"left_abduction_deg":35.001,"right_abduction_deg":34.999},
                "leg_pose":{"posture":"seated","fraction":0.002}},
            {"time_s":0.004,"arm_abduction_deg":35.0,
                "arm_pose":{"left_abduction_deg":34.998,"right_abduction_deg":35.002},
                "leg_pose":{"posture":"squat","fraction":0.003}},
            {"time_s":0.006,"arm_abduction_deg":35.003,
                "leg_pose":{"posture":"squat","fraction":0.003}}],
            "source_pose_sampling":{"max_step_s":0.001,"max_segments":6},
            "max_step_s":0.001,"max_trials":16,"max_pairs":100000,"max_sample_vertices":10000}});
    let motion_request: motion::Request =
        serde_json::from_value(scenario["motion"].clone()).unwrap();
    let portable: Value = serde_json::from_str(
        &ftx_wasm::materials::scenario::on_model(
            &model,
            &digest,
            &pattern.to_string(),
            &study.to_string(),
            &scenario.to_string(),
            &body_input.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(portable["scenario"]["body_fit"]["source_fit"], accepted);
    assert_eq!(
        portable["scenario"]["body_fit"]["shape_sha256"],
        selected.report["shape_sha256"]
    );
    assert_eq!(
        portable["scenario"]["body_fit"]["residuals"][0]["residual_mm"],
        189.0
    );
    assert_eq!(portable["scenario"]["body_fit"]["pose"]["legs"], "seated");
    let simulation = &portable["simulations"][0]["evaluation"];
    assert_eq!(simulation["status"], "available", "{simulation}");
    let moving = &simulation["result"]["motion"];
    assert_eq!(moving["status"], "available", "{moving}");
    let moving = &moving["result"];
    assert_eq!(
        moving["initial_sample"]["body_positions_m"],
        json!(selected.body().collision.0)
    );
    assert_ne!(
        moving["final_positions_sha256"],
        moving["initial_positions_sha256"]
    );
    assert_eq!(moving["source_pose_sampling"]["generated_segments"], 6);
    assert_eq!(
        moving["path_sha256"],
        selected
            .motion_path(&model, &digest, &motion_request)
            .unwrap()
            .sha256()
    );
    let source_samples = moving["source_pose_sampling"]["source_times_s"]
        .as_array()
        .unwrap()
        .iter()
        .map(|time| {
            let sample = moving["samples"]
                .as_array()
                .unwrap()
                .iter()
                .find(|sample| sample["time_s"] == *time)
                .unwrap();
            serde_json::from_value(sample["body_positions_m"].clone()).unwrap()
        })
        .collect();
    let retained_path =
        motion::Path::new(&motion_request, selected.body().collision, source_samples).unwrap();
    assert_eq!(moving["path_sha256"], retained_path.sha256());
    for (i, (legs, fraction)) in [
        (Legs::Seated, 0.002),
        (Legs::Squat, 0.003),
        (Legs::Squat, 0.003),
    ]
    .into_iter()
    .enumerate()
    {
        let endpoint = &moving["keyframes"][i];
        assert_eq!(endpoint["leg_pose"]["posture"], json!(legs));
        assert_eq!(endpoint["leg_pose"]["fraction"], fraction);
        let key = &motion_request.keyframes[i];
        assert_eq!(endpoint["arm_abduction_deg"], key.arm_abduction_deg);
        if let Some(arms) = key.arm_pose {
            assert_eq!(endpoint["arm_pose"], json!(arms));
            assert_ne!(arms.left_abduction_deg, arms.right_abduction_deg);
        } else {
            assert!(endpoint.get("arm_pose").is_none());
        }
        let mut pose = Pose::drape();
        pose.arm_abduction_deg = Some(key.arm_abduction_deg);
        pose.arm_pose = key.arm_pose;
        pose.legs = legs;
        pose.leg_fraction = fraction;
        let posed = model
            .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
            .unwrap();
        let skin = clothing_skin(&model, &posed.vertices).unwrap();
        let sample = &moving["samples"][endpoint["sample_index"].as_u64().unwrap() as usize];
        assert_eq!(sample["body_positions_m"], json!(skin.vertices));
        assert_eq!(
            endpoint["body_collision_sha256"],
            sha256_hex(
                &serde_json::to_vec(&(&skin.vertices, selected.body().collision.1)).unwrap()
            )
        );
        assert_ne!(
            sample["body_positions_m"],
            moving["initial_sample"]["body_positions_m"]
        );
        if i == 2 {
            // An omitted pair restores this endpoint's scalar on both arms. Retaining the
            // previous asymmetric pair would move the fixture's actual weighted arm vertices.
            pose.arm_pose = motion_request.keyframes[1].arm_pose;
            let stale = model
                .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
                .unwrap();
            assert_ne!(
                skin.vertices,
                clothing_skin(&model, &stale.vertices).unwrap().vertices
            );
        }
    }
    assert_eq!(moving["physical_validation_claim"], false);
    let dir = setup();
    eprintln!("leg-posture replay artifacts: {}", dir.display());
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    for (name, value) in [
        ("pattern.json", &pattern),
        ("study.json", &study),
        ("scenario.json", &scenario),
        ("body-input.json", &body_input),
        ("accepted.json", &accepted),
        ("m.json", &measurements),
        ("leg-motion-report.json", &portable),
    ] {
        save(&dir.join(name), value);
    }
    for (binary, prefix) in [
        (
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials", "scenario-study"][..],
        ),
        (env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"][..]),
    ] {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "scenario.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.get("result").unwrap_or(&report), &portable);
    }

    // The ordinary native and configured portable folds share the same pose and bounded settling
    // options. An extra gravity cap is not a claim that these two steps make the garment settle.
    let raw = serde_json::to_string_pretty(&accepted).unwrap();
    let settings = ftx_wasm::fold::FoldSettings {
        legs: Legs::Seated,
        leg_fraction: 0.001,
        max_settle_steps: Some(2),
        time_subdivision: Some(ftx_drape::stepping::SubdivisionOptions {
            max_halvings: 3,
            max_trials: 200,
        }),
        static_equilibrium: Some(ftx_drape::run::StaticEquilibriumOptions {
            correction_tolerance_m: 1e-15,
            max_newton_iterations: 1,
        }),
        ..ftx_wasm::fold::FoldSettings::default()
    };
    let source = ftx_wasm::fold::BodyFitSource {
        model_sha256: &digest,
        report: &raw,
        arm_deg: 35.0,
    };
    let folded = ftx_wasm::fold::fold_up_configured(
        &model,
        &pattern,
        &measurements,
        &json!({"points":[]}),
        settings,
        Some(&source),
        |_| {},
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(&dir)
        .args([
            "drape",
            "pattern.json",
            "--body-fit",
            "accepted.json",
            "--measurements",
            "m.json",
            "--model",
            "model.ftxbody",
            "--legs",
            "seated",
            "--leg-fraction",
            "0.001",
            "--max-settle-steps",
            "2",
            "--time-subdivision",
            "--subdivision-max-halvings",
            "3",
            "--subdivision-max-trials",
            "200",
            "--static-equilibrium",
            "--static-tol-mm",
            "0.000000000001",
            "--static-max-newton",
            "1",
            "--out",
            "leg-fold",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 2)),
        "{} / {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut native = read(&dir.join("leg-fold/sim_report.json"));
    assert!(native["qualification_basis"].is_object());
    assert_eq!(
        native["qualification_basis"],
        folded.report["qualification_basis"]
    );
    assert_eq!(folded.report["tightness_qualified"], false);
    assert_eq!(folded.report["collider_tightness_qualified"], false);
    for field in ["pattern", "wall_s", "measurements_sha256"] {
        native.as_object_mut().unwrap().remove(field);
    }
    let mut folded_report = folded.report.clone();
    for field in ["tightness_qualified", "collider_tightness_qualified"] {
        folded_report.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(native, folded_report);
    assert_eq!(native["body"]["legs"], "seated");
    assert_eq!(native["body"]["leg_fraction"], 0.001);
    assert_eq!(native["numerical"]["settling"]["max_steps"], 2);
    assert_eq!(native["static_equilibrium"]["status"], "refused");
    assert_eq!(native["static_equilibrium"]["friction_included"], false);
    assert_eq!(
        native["static_equilibrium"]["advances_simulated_time"],
        false
    );
    assert_eq!(
        native["static_equilibrium"]["changes_dynamic_trajectory"],
        false
    );
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        envelope["result"]["static_equilibrium"],
        native["static_equilibrium"]
    );
    assert!(!dir.join("leg-fold/static_equilibrium.obj").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("leg-fold/fold_viewer.html")).unwrap(),
        folded.viewer
    );
}

#[test]
fn nappy_occupancy_preserves_bare_evidence_and_drives_native_portable_and_motion_geometry() {
    use ftx_body::{Pose, Wearer, fit_tape, nappy_occupancy, pose_deltas, tape_targets};
    use ftx_drape::study::{
        fitted::{BodyRequest, FittedBody},
        motion,
    };
    use ftx_pattern::validate::BodyMeasure;

    let mut labels = ftx_body::FREE[ftx_body::N_PHENOTYPE..].to_vec();
    labels.extend(["buttocks-volume-incr", "hip-scale-depth-incr"]);
    let bytes = model_bytes_with_locals(true, &labels);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let bare_seat = 3200.0 * ftx_core::det::sin_cos(std::f64::consts::PI / 16.0).0;
    let target = bare_seat + 60.0;
    let mut measurements = json!({"wearer":{"age_months":30,"sex":"F","stature_mm":1300.0},
        "fused":{"waist":{"value_mm":bare_seat,"sigma_mm":10.0},
            "seat_over_nappy":{"value_mm":target,"sigma_mm":40.0,"unit":"mm",
                "primary_provenance":"CHART_PRIOR","flags":["PRIOR_ONLY"],
                "sources":[{"provenance":"CHART_PRIOR","used":true,"method":"synthetic occupancy target"}]}}});
    let wearer = Wearer::from_measurements(&measurements).unwrap();
    let fit = fit_tape(
        &model,
        &wearer,
        &tape_targets(&measurements).unwrap(),
        &Pose::drape(),
    )
    .unwrap();
    let original_params = fit.params.clone();
    assert!(
        nappy_occupancy(&model, &fit.params, &measurements)
            .unwrap()
            .is_none()
    );
    measurements["wearer"]["nappies"] = json!(true);
    let occupied = nappy_occupancy(&model, &fit.params, &measurements)
        .unwrap()
        .unwrap();
    let receipt = &occupied.description;
    assert_eq!(fit.params, original_params);
    assert!((occupied.seat_over_nappy_mm - target).abs() < 1e-8);
    let size = receipt["size_parameter"].as_f64().unwrap();
    // The fixture's independent radial law is R(s) = R(0) * (1 + 0.15 s).
    assert!((size - 60.0 / (0.15 * bare_seat)).abs() < 1e-8);
    assert_eq!(
        receipt["target_source"],
        measurements["fused"]["seat_over_nappy"]
    );
    assert_eq!(receipt["sigma_mm"], 40.0);
    assert_eq!(receipt["provenance"], "MODEL_FIT");
    assert_eq!(receipt["physical_validation_claim"], false);
    for (i, name) in labels.iter().enumerate() {
        let delta = match *name {
            "buttocks-volume-incr" => size,
            "hip-scale-depth-incr" => size / 2.0,
            _ => 0.0,
        };
        assert_eq!(
            occupied.params.local_changes[i],
            fit.params.local_changes[i] + delta
        );
    }

    let text = measurements.to_string();
    let portable = ftx_wasm::fold::inspect_body(&model, &digest, &text, None).unwrap();
    assert_eq!(portable["body"]["nappy_occupancy"], *receipt);
    assert_eq!(portable["body"]["mass_kg"], fit.mass_kg);
    assert_eq!(
        portable["body"]["readings_mm"]["waist"],
        fit.readings[2].unwrap()
    );
    assert_eq!(
        portable["body"]["readings_mm"]["hip"],
        fit.readings[3].unwrap()
    );
    assert_eq!(
        portable["body"]["readings_mm"]["seat_over_nappy"],
        occupied.seat_over_nappy_mm
    );

    let request = BodyRequest::read(&json!({"schema":"ftx-scenario-body/1",
        "measurements":measurements,"arm_abduction_deg":50.0}))
    .unwrap();
    let mut study = FittedBody::prepare(&model, &digest, &request).unwrap();
    assert_eq!(study.report["nappy_occupancy"], *receipt);
    assert_eq!(
        study.report["shape_parameters"]["local_changes"],
        json!(fit.params.local_changes)
    );
    assert_eq!(study.report["body_mass_kg"], fit.mass_kg);
    assert_ne!(
        study.report["shape_sha256"],
        study.report["occupied_shape_sha256"]
    );
    let flat = study.flat_fit_body(&model, &digest).unwrap();
    assert!((flat.value("waist").unwrap() - bare_seat).abs() < 1e-8);
    assert!((flat.value("hip").unwrap() - bare_seat).abs() < 1e-8);
    assert_eq!(
        flat.value("seat_over_nappy").unwrap(),
        occupied.seat_over_nappy_mm
    );
    assert_eq!(flat.sigma("seat_over_nappy"), None);
    let flat_identity = flat.identity().clone();
    let rest = model.rest(&occupied.params).unwrap();
    let mut pose = Pose::drape();
    pose.arm_abduction_deg = Some(50.0);
    let posed = model
        .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
        .unwrap();
    let displayed = ftx_body::skin_mesh(&posed.vertices, &model.data().faces).unwrap();
    assert_eq!(study.body().display.0, displayed.vertices);
    assert_eq!(study.body().display.1, displayed.triangles);
    let motion: motion::Request = serde_json::from_value(json!({"schema":"ftx-drape-motion/1",
        "keyframes":[{"time_s":0.01,"arm_abduction_deg":51.0,
            "leg_pose":{"posture":"seated","fraction":0.001}},
            {"time_s":0.02,"arm_abduction_deg":52.0,
            "leg_pose":{"posture":"squat","fraction":0.002}}],
        "max_step_s":0.01,"max_trials":16,"max_pairs":10000,"max_sample_vertices":10000}))
    .unwrap();
    let mut endpoints = Vec::new();
    for key in &motion.keyframes {
        pose.arm_abduction_deg = Some(key.arm_abduction_deg);
        let legs = key.leg_pose.unwrap();
        pose.legs = match legs.posture {
            motion::LegPosture::Seated => ftx_body::Legs::Seated,
            motion::LegPosture::Squat => ftx_body::Legs::Squat,
        };
        pose.leg_fraction = legs.fraction;
        let posed = model
            .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
            .unwrap();
        endpoints.push(
            ftx_body::clothing_skin(&model, &posed.vertices)
                .unwrap()
                .vertices,
        );
    }
    let expected = motion::Path::new(&motion, study.body().collision, endpoints).unwrap();
    assert_eq!(
        study
            .motion_path(&model, &digest, &motion)
            .unwrap()
            .sha256(),
        expected.sha256()
    );
    study.report["nappy_occupancy"] = json!({"achieved_seat_mm":1.0,"target_source":"tampered"});
    study.report["occupied_shape_sha256"] = json!("tampered");
    assert_eq!(
        study.flat_fit_body(&model, &digest).unwrap().identity(),
        &flat_identity
    );
    assert_eq!(
        study
            .motion_path(&model, &digest, &motion)
            .unwrap()
            .sha256(),
        expected.sha256()
    );

    let dir = setup();
    std::fs::write(dir.join("nappy.ftxbody"), &bytes).unwrap();
    save(&dir.join("nappy.json"), &measurements);
    let out = invoke(
        &dir,
        &[
            "body",
            "--measurements",
            "nappy.json",
            "--model",
            "nappy.ftxbody",
            "--pose",
            "seated",
            "--out",
            "nappy-body",
        ],
        0,
    );
    let out: Value = serde_json::from_slice(&out.stdout).unwrap();
    let doc = &out["result"]["body"];
    assert_eq!(doc["nappy_occupancy"], *receipt); // Export pose does not recalibrate the proxy.
    assert_eq!(doc["mass_kg"], (fit.mass_kg * 100.0).round() / 100.0);
    assert_eq!(doc["phenotype"]["height"], fit.params.phenotype.height);
    assert!(doc["local_changes"].get("buttocks-volume-incr").is_none());
    let mesh = ftx_drape::render::read_obj(
        &std::fs::read_to_string(dir.join("nappy-body/body.obj")).unwrap(),
    )
    .unwrap();
    let pose = Pose::seated();
    let expected = model
        .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
        .unwrap();
    let expected = ftx_body::skin_mesh(&expected.vertices, &model.data().faces).unwrap();
    assert_eq!(mesh.vertices.len(), expected.vertices.len());
    assert_eq!(mesh.triangles, expected.triangles);
    for (a, b) in mesh.vertices.iter().zip(&expected.vertices) {
        assert!((*a - *b).norm() < 1e-7);
    }

    // Accepted evidence remains exact; occupancy is an additional operational geometry.
    let mut accepted = self::receipt(&digest);
    accepted["solution"]["anny_parameters"]["local_changes"] = json!(vec![0.0; labels.len()]);
    save(&dir.join("nappy-fit.json"), &accepted);
    let accepted_bytes = std::fs::read(dir.join("nappy-fit.json")).unwrap();
    let out = invoke(
        &dir,
        &[
            "body",
            "--body-fit",
            "nappy-fit.json",
            "--measurements",
            "nappy.json",
            "--model",
            "nappy.ftxbody",
            "--pose",
            "rest",
            "--out",
            "accepted-nappy",
        ],
        0,
    );
    let out: Value = serde_json::from_slice(&out.stdout).unwrap();
    let doc = &out["result"]["body"];
    assert_eq!(doc["source_fit"], accepted);
    assert_eq!(doc["phenotype"]["height"], 0.6);
    assert!(doc["local_changes"].get("buttocks-volume-incr").is_none());
    assert_eq!(
        std::fs::read(dir.join("accepted-nappy/body_fit.json")).unwrap(),
        accepted_bytes
    );
    let portable = ftx_wasm::fold::inspect_body(
        &model,
        &digest,
        &text,
        Some(std::str::from_utf8(&accepted_bytes).unwrap()),
    )
    .unwrap();
    assert_eq!(portable["body"]["nappy_occupancy"], doc["nappy_occupancy"]);
    assert_eq!(portable["body"]["source_fit"], accepted);
    let mut current = measurements.clone();
    current["schema"] = json!("fabric-measurements/1");
    current["records"] = json!([ftx_measure::make_record(
        "seat_over_nappy",
        target,
        40.0,
        "MEASURED_TAPE",
        "synthetic target freshness check",
        None,
        ""
    )
    .unwrap()]);
    current["fused"]["seat_over_nappy"]["value_mm"] = json!(1.0); // Deliberately stale cache.
    let freshly_fused = ftx_measure::fuse(&current, true).unwrap();
    let checked = ftx_wasm::fold::inspect_body(
        &model,
        &digest,
        &current.to_string(),
        Some(std::str::from_utf8(&accepted_bytes).unwrap()),
    )
    .unwrap();
    assert_eq!(
        checked["body"]["nappy_occupancy"]["target_source"],
        freshly_fused["fused"]["seat_over_nappy"]
    );
    assert_eq!(checked["body"]["source_fit"], accepted);
    let mut request = request;
    request.accepted_body_fit = Some(accepted);
    let reused = FittedBody::prepare(&model, &digest, &request).unwrap();
    assert_eq!(reused.report["nappy_occupancy"], doc["nappy_occupancy"]);
    assert_eq!(
        reused.report["shape_parameters"]["phenotype"]["height"],
        0.6
    );
    assert_eq!(
        reused.report["shape_parameters"]["local_changes"],
        json!(vec![0.0; labels.len()])
    );
    assert!(
        (reused
            .flat_fit_body(&model, &digest)
            .unwrap()
            .value("seat_over_nappy")
            .unwrap()
            - target)
            .abs()
            < 1e-8
    );

    // Exercise the actual cloth entry points, including the explicit schema-tagged fused-only
    // input supported by the tape path. The viewer and exported collider must use occupied skin.
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    let mut fold_measurements = measurements.clone();
    fold_measurements["schema"] = json!("fabric-measurements/1");
    let portable = ftx_wasm::fold::fold_up(
        &model,
        &pattern,
        &fold_measurements,
        &json!({"points":[]}),
        0.0,
        false,
        |_| {},
    )
    .unwrap();
    assert_eq!(portable.report["body"]["nappy_occupancy"], *receipt);
    save(&dir.join("fold-measurements.json"), &fold_measurements);
    save(&dir.join("pattern.json"), &pattern);
    let out = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(&dir)
        .args([
            "drape",
            "pattern.json",
            "--measurements",
            "fold-measurements.json",
            "--model",
            "nappy.ftxbody",
            // The short portable entry keeps the fixed schedule.
            "--max-settle-steps",
            "0",
            "--out",
            "nappy-fold",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 2)),
        "{} / {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut native = read(&dir.join("nappy-fold/sim_report.json"));
    assert_eq!(native["body"]["nappy_occupancy"], *receipt);
    // Native tape summaries retain their documented display rounding; cloth state is exact.
    assert!(native["qualification_basis"].is_object());
    assert_eq!(
        native["qualification_basis"],
        portable.report["qualification_basis"]
    );
    assert_eq!(portable.report["tightness_qualified"], false);
    assert_eq!(portable.report["collider_tightness_qualified"], false);
    for field in ["pattern", "wall_s", "measurements_sha256", "body"] {
        native.as_object_mut().unwrap().remove(field);
    }
    let mut portable_report = portable.report;
    for field in [
        "body",
        "tightness_qualified",
        "collider_tightness_qualified",
    ] {
        portable_report.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(native, portable_report);
    assert_eq!(
        std::fs::read_to_string(dir.join("nappy-fold/fold_viewer.html")).unwrap(),
        portable.viewer
    );
    let mesh = ftx_drape::render::read_obj(
        &std::fs::read_to_string(dir.join("nappy-fold/body.obj")).unwrap(),
    )
    .unwrap();
    let pose = Pose::drape();
    let expected = model
        .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
        .unwrap();
    let expected = ftx_body::skin_mesh(&expected.vertices, &model.data().faces).unwrap();
    assert_eq!(mesh.vertices.len(), expected.vertices.len());
    assert_eq!(mesh.triangles, expected.triangles);
    for (a, b) in mesh.vertices.iter().zip(&expected.vertices) {
        assert!((*a - *b).norm() < 1e-7);
    }
}

#[test]
fn requested_nappy_occupancy_refuses_missing_invalid_and_unreachable_targets() {
    let mut labels = ftx_body::FREE[ftx_body::N_PHENOTYPE..].to_vec();
    labels.extend(["buttocks-volume-incr", "hip-scale-depth-incr"]);
    let bytes = model_bytes_with_locals(true, &labels);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let params = model.params(ftx_body::Phenotype {
        height: 0.6,
        ..Default::default()
    });
    let bare = 3200.0 * ftx_core::det::sin_cos(std::f64::consts::PI / 16.0).0;
    let base = json!({"wearer":{"age_months":30,"stature_mm":1300.0,"nappies":true},
        "fused":{"waist":{"value_mm":bare}}});
    for value in [
        Value::Null,
        json!({"value_mm":0.0}),
        json!({"value_mm":-1.0}),
        json!({"value_mm":"700"}),
        json!({"value_mm":bare+50.0,"sigma_mm":0.0}),
        json!({"value_mm":bare+50.0,"sigma_mm":null}),
        json!({"value_mm":bare+50.0,"unit":"cm"}),
    ] {
        let mut data = base.clone();
        data["fused"]["seat_over_nappy"] = value;
        let error = ftx_body::nappy_occupancy(&model, &params, &data).unwrap_err();
        assert_eq!(error.code, ftx_core::RefusalCode::InvalidDocument);
        assert!(error.message.contains("seat_over_nappy"));
        data["wearer"]["nappies"] = json!(false);
        assert!(
            ftx_body::nappy_occupancy(&model, &params, &data)
                .unwrap()
                .is_none()
        );
    }
    for target in [bare - 1.0, bare * 2.0] {
        let mut data = base.clone();
        data["fused"]["seat_over_nappy"] = json!({"value_mm":target});
        assert_eq!(
            ftx_body::nappy_occupancy(&model, &params, &data)
                .unwrap_err()
                .code,
            ftx_core::RefusalCode::OutOfRange
        );
    }
    let mut valid = base.clone();
    valid["fused"]["seat_over_nappy"] = json!({"value_mm":bare+50.0});
    let unqualified = ftx_wasm::fold::load_body(&model_bytes_with_locals(
        true,
        &ftx_body::FREE[ftx_body::N_PHENOTYPE..],
    ))
    .unwrap();
    let error =
        ftx_body::nappy_occupancy(&unqualified, &unqualified.params(params.phenotype), &valid)
            .unwrap_err();
    assert!(error.message.contains("buttocks-volume-incr"));
    let occupied = ftx_body::nappy_occupancy(&model, &params, &valid)
        .unwrap()
        .unwrap();
    assert!(occupied.description.get("sigma_mm").is_none());
    assert!(
        ftx_wasm::fold::inspect_body(&model, &digest, &base.to_string(), None)
            .unwrap_err()
            .contains("seat_over_nappy")
    );
    let request = ftx_drape::study::fitted::BodyRequest::read(
        &json!({"schema":"ftx-scenario-body/1","measurements":base}),
    )
    .unwrap();
    assert!(
        ftx_drape::study::fitted::FittedBody::prepare(&model, &digest, &request)
            .err()
            .unwrap()
            .message
            .contains("seat_over_nappy")
    );
    let dir = setup();
    std::fs::write(dir.join("nappy.ftxbody"), bytes).unwrap();
    save(&dir.join("missing-seat.json"), &base);
    invoke(
        &dir,
        &[
            "body",
            "--measurements",
            "missing-seat.json",
            "--model",
            "nappy.ftxbody",
            "--out",
            "missing-nappy",
        ],
        3,
    );
    assert!(!dir.join("missing-nappy/body.obj").exists());
    assert!(!dir.join("missing-nappy/body.json").exists());
}

#[test]
fn multi_frame_fit_keeps_requested_tape_targets_when_other_sections_are_unavailable() {
    use ftx_body::{
        BodyFrames, Phenotype, Pose, partial_tape_readings, pose_deltas, tape_readings,
    };

    let bytes = model_bytes_with_locals(true, &ftx_body::FREE[ftx_body::N_PHENOTYPE..]);
    let hash = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let rest = model
        .rest(&model.params(Phenotype {
            height: 0.6,
            ..Phenotype::default()
        }))
        .unwrap();
    let posed = model
        .pose(
            &rest,
            &pose_deltas(&model, &rest, &Pose::a_pose(35.0), 1.0).unwrap(),
        )
        .unwrap();
    let frames = BodyFrames::new(&model, &posed).unwrap();
    let faces: Vec<_> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    let waist_m = 3.2 * ftx_core::det::sin_cos(std::f64::consts::PI / 16.0).0;
    let readings = partial_tape_readings(&faces, 1.3, &posed, &frames);
    assert!((readings[2].unwrap() / 1000.0 - waist_m).abs() < 1e-12);
    assert!(
        readings[16].is_none(),
        "the synthetic prism has no head surface"
    );
    assert!(
        tape_readings(&faces, 1.3, &posed, &frames).is_none(),
        "the former all-or-nothing adapter path rejects this otherwise usable evidence"
    );

    // Independently projected vertices on the two root-weighted rings. Fitted output supplies
    // neither these pixels nor the regular-polygon tape circumference above.
    let frame = |i: usize| json!({"stream":"synthetic-partial-tape","timestamp_us":9_007_199_254_740_995_u64+i as u64*100_000});
    let mut observed_frames = Vec::new();
    let mut targets = BTreeMap::new();
    for (f, offset) in [0.04, 0.11].into_iter().enumerate() {
        let mut points = Vec::new();
        for (ring, z) in [(1, 0.52), (2, 1.04)] {
            for i in [0_u32, 4, 8, 12] {
                let (s, c) = ftx_core::det::sin_cos(f64::from(i) * std::f64::consts::TAU / 16.0);
                let (x, y) = (0.1 * c, 0.1 * s);
                let name = format!("p{}", ring * 16 + i);
                targets.insert(name.clone(), json!({"kind":"vertex","index":ring*16+i}));
                points.push(json!({"name":name,
                    "pixel_px":[640.0+1000.0*x/(y+4.0),480.0-1000.0*(z+offset-0.7)/(y+4.0)],
                    "sigma_px":0.5,"partition":if ring==2 && i==12 {"held_out"}else{"fit"}}));
            }
        }
        observed_frames.push(json!({"frame":frame(f),"image_size_px":[1280,960],"rotation_cw_deg":0,
            "camera":{"intrinsics":{"focal_px":[1000,1000],"principal_px":[640,480]},
            "world_to_camera":{"rows":[[1,0,0],[0,0,-1],[0,1,0]]},"center_m":[0,-4,0.7]},"keypoints":points}));
    }
    let starts: Vec<_> = [0.4, 0.8]
        .into_iter()
        .map(|height| {
            json!({"shape":[height],
        "poses":[{"frame":frame(0),"values":[0.0]},{"frame":frame(1),"values":[0.2]}]})
        })
        .collect();
    let mut request = json!({"schema":"ftx-anny-body-fit-input/1",
        "model":{"model_sha256":hash,"age_years":2.5,"gender":1.0,
            "shape_parameters":[{"name":"height","lower":0.0,"upper":1.0}],
            "pose_parameters":[{"name":"root_z_m","lower":-1.0,"upper":1.0}],
            "keypoints":targets,"measurements":["waist","stature"]},
        "fit":{"schema":"ftx-body-fit-input/1","metric_scale_source":"analytic metre camera",
            "observation_evidence":"synthetic regular-prism ring vertices","frames":observed_frames,"starts":starts,
            "measurements":[{"name":"waist","value_m":waist_m,"sigma_m":0.003,"evidence":"analytic 16-gon perimeter","partition":"fit"},
                {"name":"stature","value_m":1.3,"sigma_m":0.002,"evidence":"analytic prism height","partition":"held_out"}]}});
    let dir = setup();
    std::fs::write(dir.join("partial.ftxbody"), &bytes).unwrap();
    save(&dir.join("partial-input.json"), &request);
    let output = invoke(
        &dir,
        &[
            "measure",
            "fit-body",
            "partial-input.json",
            "--model",
            "partial.ftxbody",
            "--mesh-out",
            "partial-photo-review",
        ],
        0,
    );
    let output: Value = serde_json::from_slice(&output.stdout).unwrap();
    let result = &output["result"];
    assert_eq!(result["status"], "ACCEPTED", "{result}");
    assert_eq!(
        result["input_sha256"],
        sha256_hex(&std::fs::read(dir.join("partial-input.json")).unwrap())
    );
    // The report saves the decoded configuration; input_sha256 binds the original omitted fields.
    let mut expected_configuration = request["model"].clone();
    expected_configuration["fixed_shape"] = json!({});
    expected_configuration["root_translation_m"] = json!([0.0, 0.0, 0.0]);
    expected_configuration["root_rotation_rad"] = json!([0.0, 0.0, 0.0]);
    expected_configuration["joints"] = json!({});
    assert_eq!(result["anny_configuration"], expected_configuration);
    assert_eq!(result["model"]["measurements"], json!(["waist", "stature"]));
    assert!((result["solution"]["shape"][0].as_f64().unwrap() - 0.6).abs() < 1e-7);
    let predicted = result["solution"]["predicted_measurements_m"]
        .as_array()
        .unwrap();
    assert_eq!(predicted.len(), 2);
    assert!((predicted[0].as_f64().unwrap() - waist_m).abs() < 1e-12);
    assert!((predicted[1].as_f64().unwrap() - 1.3).abs() < 1e-7);
    assert_eq!(
        result["solution"]["anny_parameters"]["provenance"],
        "MODEL_FIT"
    );
    for attempt in result["attempts"].as_array().unwrap() {
        assert_eq!(attempt["status"], "CONVERGED");
        assert_eq!(attempt["checks"].as_array().unwrap().len(), 18);
        assert!(
            attempt["checks"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["passed"] == true)
        );
    }
    assert!(dir.join("partial-photo-review/fit.json").is_file());

    // Explicitly requesting the absent field must still reject every start and publish no mesh.
    request["model"]["measurements"] = json!(["waist", "stature", "head"]);
    request["fit"]["measurements"].as_array_mut().unwrap().push(json!({
        "name":"head","value_m":0.5,"sigma_m":0.005,"evidence":"deliberate unavailable target","partition":"fit"}));
    save(&dir.join("missing-input.json"), &request);
    let output = invoke(
        &dir,
        &[
            "measure",
            "fit-body",
            "missing-input.json",
            "--model",
            "partial.ftxbody",
            "--mesh-out",
            "missing-photo-review",
        ],
        2,
    );
    let output: Value = serde_json::from_slice(&output.stdout).unwrap();
    let refused = &output["result"];
    // A model callback refusal prevents convergence; REJECTED denotes failed residual checks.
    assert_eq!(refused["status"], "NOT_CONVERGED");
    assert!(refused["solution"].is_null());
    let attempts = refused["attempts"].as_array().unwrap();
    assert_eq!(
        attempts.len(),
        request["fit"]["starts"].as_array().unwrap().len()
    );
    for attempt in attempts {
        assert_eq!(attempt["status"], "NOT_CONVERGED");
        assert_eq!(attempt["cost_history"], json!([]));
        assert_eq!(attempt["checks"], json!([]));
        assert!(
            attempt["flags"]
                .as_array()
                .unwrap()
                .iter()
                .any(|flag| flag.as_str().unwrap().contains("'head' is unavailable"))
        );
    }
    assert!(!dir.join("missing-photo-review").exists());
}

#[test]
fn partial_tape_targets_reach_native_portable_and_study_workflows() {
    use ftx_body::{Pose, Wearer, fit_tape, tape_targets};
    use ftx_drape::study::fitted::{BodyRequest, FittedBody};
    use ftx_pattern::validate::BodyMeasure;

    let bytes = model_bytes_with_locals(true, &ftx_body::FREE[ftx_body::N_PHENOTYPE..]);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    // Independent analytic circumference of the regular 16-gon prism (100 mm radius).
    let waist_mm = 3200.0 * ftx_core::det::sin_cos(std::f64::consts::PI / 16.0).0;
    let mut measurements = json!({"wearer":{"age_months":30,"stature_mm":1300.0},
        "fused":{"waist":{"value_mm":waist_mm,"sigma_mm":10.0}}});
    let wearer = Wearer::from_measurements(&measurements).unwrap();
    let fit = fit_tape(
        &model,
        &wearer,
        &tape_targets(&measurements).unwrap(),
        &Pose::drape(),
    )
    .unwrap();
    assert!((fit.readings[0].unwrap() - 1300.0).abs() < 0.01);
    assert!((fit.readings[2].unwrap() - waist_mm).abs() < 1e-8);
    assert_eq!(fit.readings[16], None, "the prism has no head surface");
    assert_eq!(fit.residuals.len(), 2);
    assert_eq!(fit.residuals[1].name, "waist");
    assert_eq!(fit.residuals[1].sigma_mm, Some(10.0));
    let unavailable = fit.unavailable_fields();

    let check =
        ftx_wasm::fold::inspect_body(&model, &digest, &measurements.to_string(), None).unwrap();
    let portable = &check["body"];
    assert_eq!(check["cloth_simulated"], false);
    assert_eq!(portable["tape_evaluation"]["status"], "PARTIAL");
    assert_eq!(
        portable["tape_evaluation"]["unavailable_fields"],
        json!(unavailable)
    );
    assert_eq!(portable["fit"]["tape"].as_object().unwrap().len(), 2);
    assert_eq!(portable["readings_mm"]["waist"], fit.readings[2].unwrap());
    for name in &unavailable {
        assert!(portable["readings_mm"].get(name).is_none());
        assert!(portable["fit"]["tape"].get(name).is_none());
    }

    let dir = setup();
    std::fs::write(dir.join("partial.ftxbody"), &bytes).unwrap();
    save(&dir.join("m.json"), &measurements);
    let native = invoke(
        &dir,
        &[
            "body",
            "--measurements",
            "m.json",
            "--model",
            "partial.ftxbody",
            "--pose",
            "rest",
            "--out",
            "partial-body",
        ],
        0,
    );
    let native: Value = serde_json::from_slice(&native.stdout).unwrap();
    let body = &native["result"]["body"];
    assert_eq!(body["tape_evaluation"], portable["tape_evaluation"]);
    assert_eq!(body["fit"]["tape"]["waist"]["sigma_mm"], 10.0);
    assert_eq!(
        body["readings_mm"]["waist"],
        (waist_mm * 10.0).round() / 10.0
    );
    assert!(dir.join("partial-body/body.obj").is_file());
    assert_eq!(read(&dir.join("partial-body/body.json")), *body);
    let saved = ["body.obj", "body.json"].map(|name| {
        (
            name,
            std::fs::read(dir.join("partial-body").join(name)).unwrap(),
        )
    });
    let refused = invoke(
        &dir,
        &[
            "body",
            "--measurements",
            "m.json",
            "--model",
            "partial.ftxbody",
            "--pose",
            "rest",
            "--out",
            "partial-body",
        ],
        3,
    );
    let refused: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("body output already exists")
    );
    for (name, bytes) in saved {
        let path = dir.join("partial-body").join(name);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
    for name in &unavailable {
        assert!(body["readings_mm"].get(name).is_none());
        assert!(
            body["model_fit"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["name"] != *name)
        );
    }

    let request = BodyRequest::read(&json!({"schema":"ftx-scenario-body/1",
        "measurements":measurements,"arm_abduction_deg":50.0}))
    .unwrap();
    let study = FittedBody::prepare(&model, &digest, &request).unwrap();
    assert_eq!(study.report["tape_evaluation"], portable["tape_evaluation"]);
    assert_eq!(study.report["readings_mm"], portable["readings_mm"]);
    assert_eq!(study.report["residuals"].as_array().unwrap().len(), 2);
    let flat = study.flat_fit_body(&model, &digest).unwrap();
    assert!((flat.value("waist").unwrap() - waist_mm).abs() < 1e-8);
    assert!(flat.value("head").is_err());
    assert_eq!(flat.identity()["complete_tape_sections"], false);

    // Asking for the missing section must refuse every fitting entry point, without publishing
    // a body or converting the target into a fabricated model prediction.
    measurements["fused"]["head"] = json!({"value_mm":500.0,"sigma_mm":5.0});
    let error = fit_tape(
        &model,
        &wearer,
        &tape_targets(&measurements).unwrap(),
        &Pose::drape(),
    )
    .unwrap_err();
    assert_eq!(error.code, ftx_core::RefusalCode::DegenerateGeometry);
    assert!(error.message.contains("head"));
    assert!(
        ftx_wasm::fold::inspect_body(&model, &digest, &measurements.to_string(), None)
            .unwrap_err()
            .contains("head")
    );
    let mut request = request;
    request.measurements = measurements.clone();
    assert!(
        FittedBody::prepare(&model, &digest, &request)
            .err()
            .unwrap()
            .message
            .contains("head")
    );
    save(&dir.join("unavailable.json"), &measurements);
    let refused = invoke(
        &dir,
        &[
            "body",
            "--measurements",
            "unavailable.json",
            "--model",
            "partial.ftxbody",
            "--out",
            "unavailable-body",
        ],
        3,
    );
    let refused: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(refused["refusal"]["code"], "degenerate_geometry");
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("head")
    );
    assert!(!dir.join("unavailable-body/body.json").exists());
    assert!(!dir.join("unavailable-body/body.obj").exists());
}

#[test]
fn fit_driven_design_grid_uses_one_selected_reference_body_in_native_and_portable_scenarios() {
    use ftx_drape::study::fitted::{BodyRequest, FittedBody};
    use ftx_wasm::materials::scenario::{on_body, on_model};

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
            .unwrap();
    // The accepted synthetic shape is 1300 mm tall. Conflicting new tape stature is retained
    // as a residual; it must never replace the already selected model's flat-fit target.
    let body_input = json!({"schema":"ftx-scenario-body/1",
        "accepted_body_fit":receipt(&digest),"arm_abduction_deg":50.0,
        "measurements":{"wearer":{"stature_mm":1111.0}}});
    let fitted =
        FittedBody::prepare(&model, &digest, &BodyRequest::read(&body_input).unwrap()).unwrap();
    let reference = fitted.flat_fit_body(&model, &digest).unwrap();
    let pattern = include_str!("../../../tests/fixtures/materials/synthetic-sewing-pattern.json");
    let mut request: Value =
        serde_json::from_str(include_str!("../../../examples/design-study.json")).unwrap();
    request.as_object_mut().unwrap().remove("designs");
    request.as_object_mut().unwrap().remove("sewing");
    request["variants"].as_array_mut().unwrap().truncate(1);
    request["design_grid"] = json!({"variables":[{"key":"length","values_mm":[0.0,30.0,40.0],
        "sites":[{"piece":"front","axis":"y","at_mm":50.0,"multiplier":1.0},
            {"piece":"back","axis":"y","at_mm":50.0,"multiplier":1.0}]}],"max_designs":3});
    request["design_fit"] = json!({"fit_spec":{"schema":"fabric-fit/1",
        "seam_tol_mm":3.0,"truing_tol_deg":8.0,"points":[{
            "id":"synthetic_scaled_stature","kind":"vertical","instance":"front",
            "from":"a","to":"d","body":"stature","body_scale":0.1,
            "target_mm":[-0.1,0.0,0.1]}]}});
    request["comparison"] = json!({"basis":"nominal",
        "objectives":[{"metric":"stock_mass_kg","direction":"minimize"}]});
    let scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000});
    let portable = |scenario: &Value, body_input: &Value| -> Value {
        serde_json::from_str(
            &on_model(
                &model,
                &digest,
                pattern,
                &request.to_string(),
                &scenario.to_string(),
                &body_input.to_string(),
                |_| {},
            )
            .unwrap(),
        )
        .unwrap()
    };
    let single = portable(&scenario, &body_input);
    let winner = json!(serde_json::to_string(&("grid:0001", "light-sheet")).unwrap());
    assert_eq!(
        single["comparison"]["frontier"],
        json!([winner]),
        "{single}"
    );
    assert_eq!(single["scenario"]["design_fit_body"], *reference.identity());
    assert_eq!(
        single["scenario"]["design_fit_body"]["measurement_pose"],
        "a_pose_35"
    );
    assert_eq!(
        single["scenario"]["body_fit"]["pose"]["arm_abduction_deg"],
        50.0
    );
    for row in single["manufacturing"]["alternatives"].as_array().unwrap() {
        let fit = &row["design"]["fit"]["result"];
        let passed = row["design"]["key"] == "grid:0001";
        assert_eq!(fit["body_identity"], *reference.identity());
        assert_eq!(fit["validation"]["points"][0]["body_mm"], 130.0);
        assert_eq!(fit["passed"], passed);
        assert_eq!(
            row["binding"]["status"],
            if passed { "available" } else { "refused" }
        );
        assert_eq!(
            row["cutting"]["status"],
            if passed { "available" } else { "refused" }
        );
    }
    let matrix = json!({"schema":"ftx-drape-scenario-matrix/1","max_evaluations":8,
        "cases":[{"key":"first","scenario":scenario},{"key":"second","scenario":scenario}]});
    let combined = portable(&matrix, &body_input);
    assert_eq!(combined["planned_evaluations"], 8);
    assert_eq!(combined["evaluations"], 2);
    assert_eq!(combined["comparison"]["frontier"], json!([winner]));
    assert_eq!(
        combined["manufacturing"]["alternatives"],
        single["manufacturing"]["alternatives"]
    );
    for case in combined["cases"].as_array().unwrap() {
        assert_eq!(case["scenario"]["design_fit_body"], *reference.identity());
        assert_eq!(case["comparison"]["frontier"], json!([winner]));
    }

    let dir = setup();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    std::fs::write(dir.join("pattern.json"), pattern).unwrap();
    save(&dir.join("study.json"), &request);
    save(&dir.join("body-input.json"), &body_input);
    for (scenario, expected) in [(&scenario, &single), (&matrix, &combined)] {
        save(&dir.join("scenario.json"), scenario);
        for (binary, prefix) in [
            (
                env!("CARGO_BIN_EXE_ftx"),
                &["--json", "materials", "scenario-study"][..],
            ),
            (env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"][..]),
        ] {
            let output = Command::new(binary)
                .current_dir(&dir)
                .args(prefix)
                .args([
                    "pattern.json",
                    "study.json",
                    "scenario.json",
                    "body-input.json",
                    "model.ftxbody",
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{} / {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let result: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(result.get("result").unwrap_or(&result), expected);
        }
    }

    // A raw collision/placement body does not carry a selected shape measurement authority.
    let raw: Value = serde_json::from_str(
        &on_body(
            &fitted.body(),
            pattern,
            &request.to_string(),
            &matrix.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(raw["evaluations"], 0);
    assert_eq!(raw["comparison"]["frontier"], json!([]));
    assert!(raw["cases"][0]["scenario"]["design_fit_setup_refusal"]["message"].is_string());
    assert!(
        raw["manufacturing"]["alternatives"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["design"]["fit"]["status"] == "refused"
                && row["binding"]["status"] == "refused")
    );
    let mut invalid_body = body_input;
    invalid_body["accepted_body_fit"]["status"] = json!("REJECTED");
    let refused = portable(&scenario, &invalid_body);
    assert!(refused["scenario"]["design_fit_setup_refusal"]["message"].is_string());
    assert!(refused["scenario"]["design_fit_body"].is_null());
    assert_eq!(refused["comparison"]["frontier"], json!([]));
    assert!(
        refused["simulations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["evaluation"]["status"] == "refused")
    );
}

#[test]
fn fit_screening_reaches_a_late_feasible_design_with_one_downstream_slot() {
    use ftx_drape::study::fitted::{BodyRequest, FittedBody};
    use ftx_wasm::materials::scenario::on_model;

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
            .unwrap();
    let body_input = json!({"schema":"ftx-scenario-body/1",
        "accepted_body_fit":receipt(&digest),"arm_abduction_deg":50.0,
        "measurements":{"wearer":{"stature_mm":1111.0}}});
    let fitted =
        FittedBody::prepare(&model, &digest, &BodyRequest::read(&body_input).unwrap()).unwrap();
    let reference = fitted.flat_fit_body(&model, &digest).unwrap();
    let pattern = include_str!("../../../tests/fixtures/materials/synthetic-sewing-pattern.json");
    let mut request: Value =
        serde_json::from_str(include_str!("../../../examples/design-study.json")).unwrap();
    request.as_object_mut().unwrap().remove("designs");
    request.as_object_mut().unwrap().remove("sewing");
    request["variants"].as_array_mut().unwrap().truncate(1);
    // This test must reach the actual drape, so use the existing complete synthetic mechanics
    // selection rather than the manufacturing-only material supplied by the design example.
    let mechanical_pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    request["variants"][0]["changes"]["default"] = mechanical_pattern["fabric"]["material"].clone();
    let mut placed_pattern: Value = serde_json::from_str(pattern).unwrap();
    // Place the two synthetic strips on adjoining arcs outside the tiny model's torso.
    // Manufacturing examples deliberately carry no simulation placement or fit claim.
    for (index, piece) in placed_pattern["pieces"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        piece["placement"] = json!({"part":"torso","radius_mm":180.0,
            "x0":if index == 0 {10.0} else {-10.0}});
    }
    let placed_json = serde_json::to_string(&placed_pattern).unwrap();
    let pattern = placed_json.as_str();
    request["design_grid"] = json!({"variables":[{"key":"length",
        "values_mm":[0.0,5.0,10.0,15.0,20.0,25.0,30.0,35.0,40.0],
        "sites":[{"piece":"front","axis":"y","at_mm":50.0,"multiplier":1.0},
            {"piece":"back","axis":"y","at_mm":50.0,"multiplier":1.0}]}],
        "max_designs":1,"fit_screening":{"max_candidates":9}});
    request["design_fit"] = json!({"fit_spec":{"schema":"fabric-fit/1",
        "seam_tol_mm":3.0,"truing_tol_deg":8.0,"points":[{
            "id":"synthetic_scaled_stature","kind":"vertical","instance":"front",
            "from":"a","to":"d","body":"stature","body_scale":0.1,
            "target_mm":[-0.1,0.0,0.1]}]}});
    request["comparison"] = json!({"basis":"nominal",
        "objectives":[{"metric":"stock_mass_kg","direction":"minimize"}]});
    let scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000});
    let matrix = json!({"schema":"ftx-drape-scenario-matrix/1","max_evaluations":4,
        "cases":[{"key":"first","scenario":scenario},{"key":"second","scenario":scenario}]});
    let dir = setup();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    std::fs::write(dir.join("pattern.json"), pattern).unwrap();
    save(&dir.join("study.json"), &request);
    save(&dir.join("body-input.json"), &body_input);
    let export = std::env::var_os("FTX_DESIGN_SCREENING_REPLAY").map(PathBuf::from);
    if let Some(export) = &export {
        std::fs::create_dir_all(export).unwrap();
        std::fs::write(export.join("model.ftxbody"), &bytes).unwrap();
        std::fs::write(export.join("pattern.json"), pattern).unwrap();
        save(&export.join("study.json"), &request);
        save(&export.join("body-input.json"), &body_input);
    }
    let winner = json!(serde_json::to_string(&("grid:0006", "light-sheet")).unwrap());
    let manufacturing: Value = serde_json::from_str(
        &ftx_wasm::materials::scenario::manufacturing_on_model(
            &model,
            &digest,
            pattern,
            &request.to_string(),
            &body_input.to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(manufacturing["comparison"]["frontier"], json!([winner]));
    assert!(manufacturing.get("simulations").is_none());
    assert!(manufacturing.get("scenario").is_none());
    for (binary, prefix) in [
        (
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials", "study-on-body"][..],
        ),
        (env!("CARGO_BIN_EXE_ftx-materials"), &["study-on-body"][..]),
    ] {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let native: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(native.get("result").unwrap_or(&native), &manufacturing);
    }
    if let Some(export) = &export {
        save(&export.join("manufacturing-report.json"), &manufacturing);
    }
    let evaluate = |request: &Value, body: &Value, digest: &str| {
        ftx_wasm::materials::scenario::manufacturing_on_model(
            &model,
            digest,
            pattern,
            &request.to_string(),
            &body.to_string(),
        )
    };
    let mut missing = request.clone();
    missing.as_object_mut().unwrap().remove("design_fit");
    assert!(evaluate(&missing, &body_input, &digest).is_err());
    assert!(evaluate(&request, &body_input, &"c".repeat(64)).is_err());
    let mut rejected = body_input.clone();
    rejected["accepted_body_fit"]["status"] = json!("REJECTED");
    assert!(evaluate(&request, &rejected, &digest).is_err());
    let mut excessive = request.clone();
    excessive["design_grid"]["fit_screening"]["max_candidates"] = json!(257);
    assert!(evaluate(&excessive, &body_input, &digest).is_err());
    let mut requires_drape = request.clone();
    requires_drape["comparison"]["required_consumers"] = json!(["drape"]);
    assert!(evaluate(&requires_drape, &body_input, &digest).is_err());
    let mut changed = body_input.clone();
    changed["accepted_body_fit"]["solution"]["shape"][0] = json!(0.61);
    changed["accepted_body_fit"]["solution"]["anny_parameters"]["phenotype"]["height"] =
        json!(0.61);
    let different: Value =
        serde_json::from_str(&evaluate(&request, &changed, &digest).unwrap()).unwrap();
    assert_ne!(different["request_sha256"], manufacturing["request_sha256"]);
    assert_eq!(
        different["design_search"]["fit_screening"]["qualified_designs"],
        0
    );
    assert_eq!(different["comparison"]["frontier"], json!([]));
    for scenario in [&scenario, &matrix] {
        let actual: Value = serde_json::from_str(
            &on_model(
                &model,
                &digest,
                pattern,
                &request.to_string(),
                &scenario.to_string(),
                &body_input.to_string(),
                |_| {},
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(actual["comparison"]["frontier"], json!([winner]));
        let manufacturing = &actual["manufacturing"];
        let mut direct: Value =
            serde_json::from_str(&evaluate(&request, &body_input, &digest).unwrap()).unwrap();
        // Scenario comparison lives in the outer report. Every manufacturing/source/fit field
        // still matches; the complete standalone report is separately equal to both CLIs above.
        assert!(manufacturing.get("comparison").is_none());
        assert!(
            direct
                .as_object_mut()
                .unwrap()
                .remove("comparison")
                .is_some()
        );
        assert_eq!(manufacturing, &direct);
        assert_eq!(manufacturing["alternatives"].as_array().unwrap().len(), 2);
        let screening = &manufacturing["design_search"]["fit_screening"];
        assert_eq!(screening["screened_designs"], 9);
        assert_eq!(screening["qualified_designs"], 1);
        assert_eq!(screening["selected_designs"], 1);
        assert_eq!(screening["rejected_designs"], 8);
        assert_eq!(screening["unvisited_designs"], 0);
        for row in screening["rows"].as_array().unwrap() {
            assert_eq!(
                row["design"]["fit"]["result"]["body_identity"],
                *reference.identity()
            );
            assert_eq!(row["selected"], row["design"]["key"] == "grid:0006");
        }
        let selected = manufacturing["alternatives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == winner)
            .unwrap();
        assert_eq!(selected["cutting"]["status"], "available");
        assert_eq!(selected["design"]["variables_mm"]["length"], 30.0);
        if actual["cases"].is_array() {
            assert_eq!(actual["planned_evaluations"], 4);
            assert_eq!(actual["evaluations"], 2);
        } else {
            let simulated = actual["simulations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["key"] == winner)
                .unwrap();
            assert_eq!(
                simulated["evaluation"]["status"], "available",
                "{simulated}"
            );
        }
        save(&dir.join("scenario.json"), scenario);
        for (binary, prefix) in [
            (
                env!("CARGO_BIN_EXE_ftx"),
                &["--json", "materials", "scenario-study"][..],
            ),
            (env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"][..]),
        ] {
            let output = Command::new(binary)
                .current_dir(&dir)
                .args(prefix)
                .args([
                    "pattern.json",
                    "study.json",
                    "scenario.json",
                    "body-input.json",
                    "model.ftxbody",
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let native: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(native.get("result").unwrap_or(&native), &actual);
        }
        if let Some(export) = &export {
            let name = if actual["cases"].is_array() {
                "matrix"
            } else {
                "single"
            };
            save(&export.join(format!("{name}-scenario.json")), scenario);
            save(&export.join(format!("{name}-report.json")), &actual);
        }
    }
}

#[test]
fn finite_body_water_objectives_use_actual_motion_in_native_and_portable_scenarios() {
    for integration in ["right_endpoint", "composite_trapezoid"] {
        finite_body_water_for_quadrature(integration);
    }
}

fn finite_body_water_for_quadrature(integration: &str) {
    use ftx_drape::study::fitted::{BodyRequest, FittedBody};
    use ftx_wasm::materials::scenario::on_model;

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
            .unwrap();
    let body_request = json!({"schema":"ftx-scenario-body/1",
        "accepted_body_fit":receipt(&digest),"arm_abduction_deg":35.0});
    let fitted =
        FittedBody::prepare(&model, &digest, &BodyRequest::read(&body_request).unwrap()).unwrap();
    let body = fitted.body();
    // Select a genuine vertical face of this synthetic prism and cover its entire height.
    // The small original band covers only part of a tall body triangle, which cannot qualify
    // complete-coverage objectives. The domain has no anatomical interpretation.
    let (body_triangle, triangle) = body
        .collision
        .1
        .iter()
        .enumerate()
        .find(|(_, t)| {
            let [a, b, c] = t.map(|i| body.collision.0[i]);
            let normal = (b - a).cross(c - a);
            normal.z.abs() < 0.1 * normal.norm()
        })
        .unwrap();
    let frame = body.frames.frame("torso").unwrap();
    let heights = triangle.map(|i| (body.collision.0[i] * 1000.0 - frame.origin).dot(frame.up));
    let low = heights.into_iter().fold(f64::INFINITY, f64::min) - 50.0;
    let high = heights.into_iter().fold(f64::NEG_INFINITY, f64::max) + 50.0;
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = 180.0 * std::f64::consts::TAU;
    let piece = &mut pattern["pieces"][0];
    piece["vertices"]["b"][0] = json!(width);
    piece["vertices"]["c"] = json!([width, high - low]);
    piece["vertices"]["d"][1] = json!(high - low);
    piece["placement"]["radius_mm"] = json!(180.0);
    piece["placement"]["x0"] = json!(width / 2.0);
    piece["placement"]["y0"] = json!(body.frames.landmark_h("torso", "waist").unwrap() - low);
    let mut fast = pattern["fabric"]["material"].clone();
    fast["record"]["properties"]["vapor_resistance"] = json!({
        "value":7.0,"unit":"m2*Pa/W","source":"test","evidence":"estimate",
        "method":"Synthetic constant Ret for finite-body-water comparison",
        "conditions":{"conditioning":"synthetic dry coupon"}});
    let mut slow = fast.clone();
    slow["record"]["properties"]["vapor_resistance"]["value"] = json!(17.0);
    let mut study = json!({"schema":"ftx-material-study/1","variants":[
        {"key":"a-fast","changes":{"schema":"ftx-material-bindings/1","default":fast}},
        {"key":"b-slow","changes":{"schema":"ftx-material-bindings/1","default":slow}}],
        "cutting":{"copies":1,"gap_mm":1.0,"edge_margin_mm":0.0,
            "end_margin_mm":0.0,"seam_allowance_mm":0.0}});
    let mut scenario: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario.json"
    ))
    .unwrap();
    scenario.as_object_mut().unwrap().remove("coverage");
    // Relax the sewn wrap before comparing motion; the original 0.12 s schedule still drifts.
    scenario["options"] = json!({"spacing":100.0,"sew_steps":120,"drape_steps":0,"step":0.04});
    scenario["vapor_coverage"] = json!({"body_triangle_ids":[body_triangle],
        "instance_layers":{"band":"shell"},
        "settings":{"max_distance_m":0.2,"min_normal_cosine":0.1,
            "separation_tolerance_m":0.00001,"interfaces":[]},
        "conditions":{"boundaries":[{"inside_vapor_pressure_pa":2000.0,
            "outside_vapor_pressure_pa":1000.0,"inside_film_resistance_m2_pa_w":1.0,
            "outside_film_resistance_m2_pa_w":2.0,"latent_heat_j_kg":2_500_000.0}]}});
    scenario["motion"] = json!({"schema":"ftx-drape-motion/1",
        "keyframes":[{"time_s":0.002,"arm_abduction_deg":35.1},
            {"time_s":0.004,"arm_abduction_deg":35.2}],"max_step_s":0.001,
        "max_trials":16,"max_pairs":100000,"max_sample_vertices":10000,
        "vapor_coverage_history":{"schema":"ftx-motion-vapor-coverage/1",
            "integration":integration,"max_geometry_operations":1_000_000}});
    let portable = |request: &Value, scenarios: &Value| -> Value {
        serde_json::from_str(
            &on_model(
                &model,
                &digest,
                &pattern.to_string(),
                &request.to_string(),
                &scenarios.to_string(),
                &body_request.to_string(),
                |_| {},
            )
            .unwrap(),
        )
        .unwrap()
    };
    let initial = portable(&study, &scenario);
    let initial_simulation = &initial["simulations"][0]["evaluation"]["result"];
    assert_eq!(
        initial_simulation["metrics"]["simulation_gating_clear"], true,
        "{initial_simulation}"
    );
    assert_eq!(initial_simulation["motion"]["status"], "available");
    assert_eq!(
        initial_simulation["drape"]["settled"],
        true,
        "drift fraction {}, p99 mm/frame {}",
        initial_simulation["drape"]["drift_frac"],
        initial_simulation["drape"]["drift_p99_mm_per_frame"]
    );
    let initial_coverage = &initial_simulation["vapor_coverage"]["result"];
    let raw_uncovered = initial_coverage["coverage"]["uncovered_area_m2"]
        .as_f64()
        .unwrap();
    let raw_area = initial_coverage["coverage"]["body_area_m2"]
        .as_f64()
        .unwrap();
    assert!(
        raw_uncovered >= 0.0 && raw_uncovered / raw_area <= 1e-9,
        "{initial_coverage}"
    );
    // A horizontal end cap is genuinely uncovered by the vertical wrap. Include it in the
    // declared domain and require the real producer/comparator to retain and reject that hole.
    let cap = body
        .collision
        .1
        .iter()
        .position(|t| {
            let [a, b, c] = t.map(|i| body.collision.0[i]);
            let normal = (b - a).cross(c - a);
            normal.z.abs() > 0.9 * normal.norm()
        })
        .unwrap();
    let mut partial_scenario = scenario.clone();
    partial_scenario.as_object_mut().unwrap().remove("motion");
    partial_scenario["vapor_coverage"]["body_triangle_ids"] = json!([body_triangle, cap]);
    let mut partial_study = study.clone();
    partial_study["comparison"] = json!({"basis":"nominal",
        "required_consumers":["vapor_coverage"],
        "objectives":[{"metric":"covered_vapor_potential_heat_flow_w","direction":"maximize"}]});
    let partial = portable(&partial_study, &partial_scenario);
    assert_eq!(partial["comparison"]["frontier"], json!([]));
    for simulation in partial["simulations"].as_array().unwrap() {
        let result = &simulation["evaluation"]["result"];
        assert_eq!(result["drape"]["settled"], true);
        assert_eq!(result["metrics"]["simulation_gating_clear"], true);
        assert_eq!(result["vapor_coverage"]["status"], "available");
        let coverage = &result["vapor_coverage"]["result"]["coverage"];
        assert!(
            coverage["uncovered_area_m2"].as_f64().unwrap()
                / coverage["body_area_m2"].as_f64().unwrap()
                > 1e-4
        );
    }
    let film = json!({"schema":"ftx-body-wet-film/1",
        "body_mesh_sha256":initial_coverage["body_mesh_sha256"],
        "source":"test:explicit-body-water",
        "basis":"Synthetic initial film and constant body supply; no inferred wearer physiology",
        "initial_liquid_mass_kg":[0.0],"supply_rate_kg_s":[0.0]});
    scenario["motion"]["vapor_coverage_history"]["wet_film"] = film;
    let policy = |maximum| {
        json!({"basis":"nominal",
        "required_consumers":["motion_wet_film"],
        "objectives":[{"metric":"motion_wet_film_evaporated_mass_kg","direction":"maximize"}],
        "constraints":[{"metric":"motion_wet_film_evaporated_mass_kg","minimum":0.0,"maximum":maximum},
            {"metric":"motion_wet_film_remaining_liquid_mass_kg","minimum":0.0,"maximum":0.0},
            {"metric":"motion_wet_film_unmet_demand_mass_kg","minimum":0.0},
            {"metric":"motion_wet_film_supplied_mass_kg","minimum":0.0,"maximum":5e-13},
            {"metric":"motion_wet_film_body_reservoir_latent_energy_j","minimum":0.0,"maximum":5e-6}]})
    };
    study["comparison"] = policy(2e-12);
    let mut supplied = scenario.clone();
    supplied["motion"]["vapor_coverage_history"]["wet_film"]["initial_liquid_mass_kg"] =
        json!([1e-12]);
    supplied["motion"]["vapor_coverage_history"]["wet_film"]["supply_rate_kg_s"] = json!([1e-10]);
    let matrix = json!({"schema":"ftx-drape-scenario-matrix/1","max_evaluations":4,
        "cases":[{"key":"dry-body","scenario":scenario,"comparison":policy(0.0)},
            {"key":"supply-limited","scenario":supplied}]});
    let result = portable(&study, &matrix);
    assert_eq!(
        result["comparison"]["frontier"],
        json!(["a-fast", "b-slow"]),
        "{:?}",
        result["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| (&case["key"], &case["comparison"]))
            .collect::<Vec<_>>()
    );
    for (index, case) in result["cases"].as_array().unwrap().iter().enumerate() {
        assert_eq!(case["comparison"]["frontier"], json!(["a-fast", "b-slow"]));
        let mut potentials = Vec::new();
        let mut evaporation = Vec::new();
        for (candidate, simulation) in case["comparison"]["alternatives"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["simulations"].as_array().unwrap())
        {
            assert_eq!(candidate["eligible"], true, "{candidate}");
            let current = &simulation["evaluation"]["result"];
            let motion = &current["motion"]["result"];
            assert_eq!(current["metrics"]["simulation_gating_clear"], true);
            assert_eq!(
                motion["samples"],
                initial_simulation["motion"]["result"]["samples"]
            );
            let history = &motion["vapor_coverage_history"]["result"];
            let water = &history["wet_film"]["totals"];
            for (metric, field, unit) in [
                (
                    "motion_wet_film_evaporated_mass_kg",
                    "evaporated_mass_kg",
                    "kg",
                ),
                (
                    "motion_wet_film_remaining_liquid_mass_kg",
                    "remaining_liquid_mass_kg",
                    "kg",
                ),
                (
                    "motion_wet_film_unmet_demand_mass_kg",
                    "unmet_demand_mass_kg",
                    "kg",
                ),
                ("motion_wet_film_supplied_mass_kg", "supplied_mass_kg", "kg"),
                (
                    "motion_wet_film_body_reservoir_latent_energy_j",
                    "body_reservoir_latent_energy_j",
                    "J",
                ),
            ] {
                let reading = &candidate["readings"][metric];
                assert_eq!(reading["value"], water[field]);
                assert_eq!(reading["unit"], unit);
                assert_eq!(reading["consumer"], "motion_wet_film");
            }
            let actual = water["evaporated_mass_kg"].as_f64().unwrap();
            let expected = if index == 0 {
                0.0
            } else {
                1e-12 + 1e-10 * 0.004
            };
            assert!((actual - expected).abs() < 1e-25);
            assert_eq!(water["remaining_liquid_mass_kg"], 0.0);
            assert!(
                (water["body_reservoir_latent_energy_j"].as_f64().unwrap() - actual * 2_500_000.0)
                    .abs()
                    < 1e-18
            );
            assert!(water["mass_balance_error_kg"].as_f64().unwrap().abs() < 1e-25);
            potentials.push(history["totals"]["potential_mass_kg"].as_f64().unwrap());
            evaporation.push(actual);
            let replay: ftx_drape::vapor::coverage::history::Request =
                serde_json::from_str(history["replay_request_json"].as_str().unwrap()).unwrap();
            assert_eq!(replay.evaluate().unwrap(), *history);
        }
        assert!(potentials[0] > potentials[1] && potentials[1] > 2e-12);
        assert_eq!(evaporation[0], evaporation[1]);
    }

    // Both executable boundaries and the file-free browser boundary consume the same real
    // model, source materials, sewn geometry and continuing motion; no callback report is forged.
    let dir = setup();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    for (name, value) in [
        ("pattern.json", &pattern),
        ("study.json", &study),
        ("scenario.json", &matrix),
        ("body-input.json", &body_request),
    ] {
        save(&dir.join(name), value);
    }
    for (binary, prefix) in [
        (env!("CARGO_BIN_EXE_ftx-materials"), vec!["scenario-study"]),
        (
            env!("CARGO_BIN_EXE_ftx"),
            vec!["--json", "materials", "scenario-study"],
        ),
    ] {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "scenario.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let document: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(document.get("result").unwrap_or(&document), &result);
    }
    let mut frozen = study.clone();
    for (variant, row) in frozen["variants"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(result["manufacturing"]["alternatives"].as_array().unwrap())
    {
        variant["changes"] = row["frozen_changes"].clone();
    }
    let replay = portable(&frozen, &matrix);
    for index in 0..2 {
        assert_eq!(
            replay["cases"][index]["simulations"],
            result["cases"][index]["simulations"]
        );
        assert_eq!(
            replay["cases"][index]["comparison"]["frontier"],
            result["cases"][index]["comparison"]["frontier"]
        );
    }
    for invalid in [Value::Null, json!("stale")] {
        let mut bad = matrix.clone();
        let wet = &mut bad["cases"][1]["scenario"]["motion"]["vapor_coverage_history"]["wet_film"];
        if invalid.is_null() {
            *wet = Value::Null;
        } else {
            wet["body_mesh_sha256"] = json!("0".repeat(64));
        }
        let refused = portable(&study, &bad);
        assert_eq!(refused["comparison"]["frontier"], json!([]));
        assert_eq!(
            refused["cases"][0]["comparison"]["frontier"],
            json!(["a-fast", "b-slow"])
        );
        assert_eq!(refused["cases"][1]["comparison"]["frontier"], json!([]));
        for simulation in refused["cases"][1]["simulations"].as_array().unwrap() {
            let motion = &simulation["evaluation"]["result"]["motion"];
            assert_eq!(motion["status"], "available");
            for endpoint in motion["result"]["keyframes"].as_array().unwrap() {
                assert_eq!(endpoint["vapor_coverage"]["status"], "available");
                assert_eq!(endpoint["surface"]["status"], "available");
            }
        }
        for row in refused["manufacturing"]["alternatives"].as_array().unwrap() {
            assert_eq!(row["cutting"]["status"], "available");
        }
    }
}

fn model_bytes_with_rig(articulated: bool) -> Vec<u8> {
    model_bytes_with_locals(articulated, &[])
}

fn model_bytes_with_locals(articulated: bool, local_changes: &[&str]) -> Vec<u8> {
    model_bytes_with_elbows(articulated, local_changes, false)
}

fn model_bytes_with_elbows(articulated: bool, local_changes: &[&str], elbows: bool) -> Vec<u8> {
    // The placement case is an articulated closed prism; the original image-fit case is a box.
    // Both are synthetic analytic geometry, never a stand-in for anatomical acceptance.
    let synthetic_head = local_changes.contains(&"synthetic-head-radius");
    let mut bones = vec!["root"];
    let mut parents = vec![-1];
    let mut heads = vec![0.0; 3];
    let mut tails = vec![0.0, 0.0, 0.1];
    if articulated {
        bones.extend([
            "upperarm01.R",
            "upperarm02.R",
            "lowerarm01.R",
            "wrist.R",
            "upperarm01.L",
            "upperarm02.L",
            "lowerarm01.L",
            "wrist.L",
            "upperleg01.R",
            "lowerleg01.R",
            "foot.R",
            "upperleg01.L",
            "lowerleg01.L",
            "foot.L",
            "neck01",
            "head",
        ]);
        parents.extend([0, 1, 2, 3, 0, 5, 6, 7, 0, 9, 10, 0, 12, 13, 0, 15]);
        for sign in [1.0, -1.0] {
            for j in 0..4 {
                let x = sign * (0.12 + 0.05 * f64::from(j));
                let z = 0.9 - 0.06 * f64::from(j);
                heads.extend([x, 0.0, z]);
                let bend_y = if elbows && j == 2 { -0.00001 } else { 0.0 };
                tails.extend([x + sign * 0.05, bend_y, z - 0.06]);
            }
        }
        for sign in [1.0, -1.0] {
            for z in [0.6, 0.3, 0.05] {
                heads.extend([sign * 0.06, 0.0, z]);
                tails.extend([sign * 0.06, 0.0, z - 0.05]);
            }
        }
        // The tape-fitting control deliberately has no neck/head surface. Its valid waist and
        // stature must remain usable; the empty local targets only provide the ordinary model API.
        let neck_z = if local_changes.is_empty() || synthetic_head {
            0.9
        } else {
            2.0
        };
        heads.extend([0.0, 0.0, neck_z, 0.0, 0.0, neck_z + 0.1]);
        tails.extend([0.0, 0.0, neck_z + 0.1, 0.0, 0.0, neck_z + 0.2]);
    }
    let bone_count = bones.len();
    let mut arrays = BTreeMap::new();
    let mut data = Vec::new();
    let mut add = |name: &str, dtype: &str, shape: Vec<usize>, bytes: Vec<u8>| {
        arrays.insert(name.to_string(),json!({"dtype":dtype,"shape":shape,"offset":data.len(),"nbytes":bytes.len(),"sha256":sha256_hex(&bytes)}));
        data.extend(bytes);
    };
    let f64s = |a: Vec<f64>| a.into_iter().flat_map(f64::to_le_bytes).collect::<Vec<_>>();
    let u32s = |a: Vec<u32>| a.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
    let mut vertices = Vec::new();
    let mut influences = Vec::new();
    let mut faces = Vec::new();
    if articulated {
        // Keep the drafting fixture's upper two rings independent of arm articulation, so its
        // head section is an exact regular polygon with a separately controlled radius.
        let arm_ring = if synthetic_head { 1 } else { 3 };
        // It also has shoulders, just below its neck joint once the height is applied: a tape round the
        // base of a neck needs a place where the neck turns into them.
        let rings: &[(f64, f64)] = if synthetic_head {
            &[
                (0.1, 0.0),
                (0.1, 0.4),
                (0.1, 0.65),
                (0.16, 0.66),
                (0.1, 0.67),
                (0.1, 0.8),
                (0.1, 1.0),
            ]
        } else {
            &[(0.1, 0.0), (0.1, 0.4), (0.1, 0.8), (0.1, 1.0)]
        };
        let top = 16 * (rings.len() as u32 - 1);
        for (r, &(radius, z)) in rings.iter().enumerate() {
            for i in 0..16 {
                let (s, c) = ftx_core::det::sin_cos(f64::from(i) * std::f64::consts::TAU / 16.0);
                vertices.extend([radius * c, radius * s, z]);
                influences.push(if r == arm_ring && [15, 0, 1].contains(&i) {
                    if elbows && i == 0 { 3 } else { 1 }
                } else if r == arm_ring && [7, 8, 9].contains(&i) {
                    if elbows && i == 8 { 7 } else { 5 }
                } else if r == 0 && c > 0.5 {
                    9
                } else if r == 0 && c < -0.5 {
                    12
                } else {
                    0
                });
            }
        }
        vertices.extend([0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        influences.extend([0, 0]);
        for i in 0..16 {
            let j = (i + 1) % 16;
            faces.extend([top + 16, j, i, top + 17, top + i, top + j]);
            for ring in (0..top).step_by(16) {
                let a = ring + i;
                let b = ring + j;
                faces.extend([a, b, b + 16, a, b + 16, a + 16]);
            }
        }
    } else {
        for z in [0.0, 1.0] {
            for y in [-0.1, 0.1] {
                for x in [-0.1, 0.1] {
                    vertices.extend([x, y, z]);
                }
            }
        }
        influences = vec![0; 8];
        faces = vec![
            0, 2, 3, 0, 3, 1, 4, 5, 7, 4, 7, 6, 0, 1, 5, 0, 5, 4, 2, 6, 7, 2, 7, 3, 0, 4, 6, 0, 6,
            2, 1, 3, 7, 1, 7, 5,
        ];
    }
    let n = vertices.len() / 3;
    let nfaces = faces.len() / 3;
    let nblend = 1 + 2 * local_changes.len();
    let mut delta: Vec<f64> = vertices
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|v| [0.0, 0.0, 0.5 * v[2]])
        .collect();
    let mut blend_vertices: Vec<u32> = (0..n as u32).collect();
    let mut blend_rows = vec![0, n as u32];
    for name in local_changes {
        for sign in [1.0, -1.0] {
            if ["buttocks-volume-incr", "hip-scale-depth-incr"].contains(name) {
                // Independent synthetic law: each nappy coordinate expands the lower prism's
                // radius by 10%. With coefficients s and s/2 its seat grows by exactly 15% * s.
                for (i, vertex) in vertices.as_chunks::<3>().0.iter().enumerate() {
                    if vertex[2] <= 0.4 {
                        blend_vertices.push(i as u32);
                        delta.extend([sign * 0.1 * vertex[0], sign * 0.1 * vertex[1], 0.0]);
                    }
                }
            } else if *name == "synthetic-head-radius" {
                for (i, vertex) in vertices.as_chunks::<3>().0.iter().enumerate() {
                    if vertex[2] >= 0.8 {
                        blend_vertices.push(i as u32);
                        delta.extend([sign * 0.1 * vertex[0], sign * 0.1 * vertex[1], 0.0]);
                    }
                }
            }
            blend_rows.push(blend_vertices.len() as u32);
        }
    }
    let blend_count = blend_vertices.len();
    add("template_vertices", "f64", vec![n, 3], f64s(vertices));
    add("faces", "u32", vec![nfaces, 3], u32s(faces));
    add(
        "blendshape_row_ptr",
        "u32",
        vec![nblend + 1],
        u32s(blend_rows),
    );
    add(
        "blendshape_vertex",
        "u32",
        vec![blend_count],
        u32s(blend_vertices),
    );
    add("blendshape_delta", "f64", vec![blend_count, 3], f64s(delta));
    let mut mask = vec![0; 26];
    mask[1] = 1;
    add("phenotype_mask", "u8", vec![1, 26], mask);
    add(
        "template_bone_heads",
        "f64",
        vec![bone_count, 3],
        f64s(heads),
    );
    add(
        "template_bone_tails",
        "f64",
        vec![bone_count, 3],
        f64s(tails),
    );
    add(
        "bone_heads_blendshapes",
        "f64",
        vec![nblend, bone_count, 3],
        f64s(vec![0.0; nblend * 3 * bone_count]),
    );
    add(
        "bone_tails_blendshapes",
        "f64",
        vec![nblend, bone_count, 3],
        f64s(vec![0.0; nblend * 3 * bone_count]),
    );
    add(
        "bone_rolls",
        "f64",
        vec![bone_count, 3, 3],
        f64s([1., 0., 0., 0., 1., 0., 0., 0., 1.].repeat(bone_count)),
    );
    add("vertex_bone_indices", "u32", vec![n, 1], u32s(influences));
    add("vertex_bone_weights", "f64", vec![n, 1], f64s(vec![1.0; n]));
    add(
        "base_mesh_vertex_indices",
        "u32",
        vec![n],
        u32s((0..n as u32).collect()),
    );
    let mut components = vec![json!(["height", "low"]), json!(["height", "high"])];
    components.extend((0..24).map(|i| json!(["race", format!("r{i}")])));
    let waist_loop: Vec<usize> = if articulated {
        (16..32).collect()
    } else {
        vec![]
    };
    let blendshape_names: Vec<_> = std::iter::once("height-high".to_string())
        .chain(
            local_changes
                .iter()
                .flat_map(|name| [format!("{name}-incr"), format!("{name}-decr")]),
        )
        .collect();
    let header = json!({"schema":"ftxbody/1","model":"anny","anny_version":"0.6.1","configuration":"synthetic interchange test",
        "licence":"synthetic","package_sha256":{},"counts":{"vertices":n,"faces":nfaces,"bones":bone_count,"blendshapes":nblend,"phenotype_blendshapes":1,"local_changes":local_changes.len(),"influences":1},
        "phenotype":{"features":["height","race"],"components":components,"anchors":{"height":[0,1]},"exposed":["height"],"fixed_value":0.5},
        "y_axis":[0,1,0],"degenerate_rotation":[[1,0,0],[0,1,0],[0,0,1]],"labels":{"blendshapes":blendshape_names,"bones":bones,"bone_parents":parents,"local_changes":local_changes},"waist_loop_final":waist_loop,"arrays":arrays});
    let mut h = serde_json::to_vec(&header).unwrap();
    while !h.len().is_multiple_of(8) {
        h.push(b' ');
    }
    let mut out = b"FTXBODY\0".to_vec();
    out.extend(1u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((h.len() as u64).to_le_bytes());
    out.extend(h);
    out.extend(data);
    out
}

fn receipt(hash: &str) -> Value {
    let parameter = json!([{"name":"height","lower":0.0,"upper":1.0}]);
    let attempt = json!({"status":"CONVERGED","flags":[],"checks":[{"name":"p0","unit":"px","residual":0.25,"limit":3.0,"passed":true}]});
    json!({"schema":"ftx-body-fit/1","status":"ACCEPTED","input_sha256":"b".repeat(64),
        "input":{"starts":[{},{}],"frames":[{},{}]},"attempts":[attempt,attempt],
        "options":{"max_shape_spread_fraction":0.01},"shape_spread_fraction":[0.0],
        "model":{"model_id":format!("anny/0.6.1/sha256:{hash}"),"shape":parameter},
        "anny_configuration":{"model_sha256":hash,"age_years":2.5,"gender":1.0,"fixed_shape":{},"shape_parameters":parameter},
        "solution":{"shape":[0.6],"poses":[{"values":[5000,1000,1000]}],"anny_parameters":{"provenance":"MODEL_FIT",
            "phenotype":{"gender":1.0,"age":ftx_body::age_parameter_for_years(2.5),"height":0.6,"weight":0.5,"muscle":0.5,"proportions":0.5},"local_changes":[]}},
        "advisories":["Synthetic interchange receipt; not a physical fit"],"no_claim":"Synthetic test"})
}

fn save(path: &Path, value: &Value) {
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}
fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}
fn setup() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ftx-shape-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    let bytes = model_bytes();
    save(&dir.join("fit.json"), &receipt(&sha256_hex(&bytes)));
    std::fs::write(dir.join("model.ftxbody"), bytes).unwrap();
    dir
}
fn invoke(dir: &Path, args: &[&str], expected: i32) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(expected),
        "{args:?}: {} / {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}
fn body(dir: &Path, extra: &[&str], expected: i32) -> Value {
    let mut args = vec![
        "body",
        "--body-fit",
        "fit.json",
        "--model",
        "model.ftxbody",
        "--pose",
        "rest",
    ];
    args.extend(extra);
    serde_json::from_slice(&invoke(dir, &args, expected).stdout).unwrap()
}

#[test]
fn body_reuses_exact_shape_not_image_pose_or_new_stature() {
    let dir = setup();
    save(
        &dir.join("measurements.json"),
        &json!({"schema":"fabric-measurements/1",
            "wearer":{"age_months":30,"sex":"F","stature_mm":1111},
            "fused":{"stature":{"value_mm":1111,"sigma_mm":5}}}),
    );
    let before = std::fs::read(dir.join("fit.json")).unwrap();
    let value = body(
        &dir,
        &["--out", "first", "--measurements", "measurements.json"],
        0,
    );
    let doc = &value["result"]["body"];
    assert_eq!(doc["schema"], "ftx-body/1");
    assert_eq!(doc["readings_mm"]["stature"], 1300.0);
    assert_eq!(doc["shape_source"]["refitted"], false);
    assert_eq!(doc["shape_source"]["image_poses_reused"], false);
    assert_eq!(doc["phenotype"]["height"], 0.6);
    assert_eq!(doc["model_fit"], json!([]));
    assert_eq!(doc["tape_evaluation"]["status"], "UNAVAILABLE");
    assert_eq!(doc["source_fit"], read(&dir.join("fit.json")));
    assert_eq!(doc["measurement_comparison"][0]["residual_mm"], 189.0);
    assert_eq!(
        read(&dir.join("first/body_fit.json")),
        read(&dir.join("fit.json"))
    );
    assert_eq!(
        std::fs::read(dir.join("first/body_fit.json")).unwrap(),
        before
    );
    let mesh =
        ftx_drape::render::read_obj(&std::fs::read_to_string(dir.join("first/body.obj")).unwrap())
            .unwrap();
    assert_eq!(mesh.vertices.len(), 8);
    assert_eq!(mesh.triangles.len(), 12);
    assert_eq!(mesh.vertices.iter().map(|p| p.z).fold(0.0, f64::max), 1.3);
    body(&dir, &["--out", "second"], 0);
    assert_eq!(
        std::fs::read(dir.join("first/body.obj")).unwrap(),
        std::fs::read(dir.join("second/body.obj")).unwrap()
    );
    assert_eq!(std::fs::read(dir.join("fit.json")).unwrap(), before);
    // Explicit targets do not relax evidence handling when a records key is present.
    let mut invalid_records = read(&dir.join("measurements.json"));
    invalid_records["records"] = Value::Null;
    save(&dir.join("invalid-records.json"), &invalid_records);
    let refused = body(
        &dir,
        &[
            "--out",
            "invalid-record-output",
            "--measurements",
            "invalid-records.json",
        ],
        3,
    );
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("records must be a list")
    );
    assert!(!dir.join("invalid-record-output").exists());
    for (name, data) in [("array-targets", json!([])), ("null-targets", Value::Null)] {
        let path = format!("{name}.json");
        save(&dir.join(&path), &data);
        let refused = body(&dir, &["--out", name, "--measurements", &path], 3);
        assert_eq!(
            refused["refusal"]["message"],
            "measurements must be an object"
        );
        assert!(!dir.join(name).exists());
    }
}

#[test]
fn actual_image_fit_report_round_trips_to_the_same_closed_body() {
    let dir = setup();
    let frame = |i| json!({"stream":"synthetic","timestamp_us":i * 100000});
    let mut frames = Vec::new();
    for (i, offset) in [0.04, 0.11].into_iter().enumerate() {
        // Independent analytic pinhole observations of the known 1.3 m cuboid, translated
        // separately in each image. No candidate fitter output supplies these pixels.
        let mut points = Vec::new();
        for z in [0.0, 1.3] {
            for y in [-0.1, 0.1] {
                for x in [-0.1, 0.1] {
                    points.push(json!({"name":format!("p{}",points.len()),
                        "pixel_px":[640.0+1000.0*x/(y+4.0),480.0-1000.0*(z+offset-0.7)/(y+4.0)],
                        "sigma_px":0.5,"partition":if points.len()==7 {"held_out"}else{"fit"}}));
                }
            }
        }
        frames.push(
            json!({"frame":frame(i),"image_size_px":[1280,960],"rotation_cw_deg":0,
            "camera":{"intrinsics":{"focal_px":[1000,1000],"principal_px":[640,480]},
            "world_to_camera":{"rows":[[1,0,0],[0,0,-1],[0,1,0]]},"center_m":[0,-4,0.7]},
            "keypoints":points}),
        );
    }
    let targets: BTreeMap<_, _> = (0..8)
        .map(|i| (format!("p{i}"), json!({"kind":"vertex","index":i})))
        .collect();
    let starts: Vec<_> = [0.4, 0.8]
        .into_iter()
        .map(|height| {
            json!({"shape":[height],"poses":[{"frame":frame(0),"values":[0.0]},
            {"frame":frame(1),"values":[0.2]}]})
        })
        .collect();
    let request = json!({"schema":"ftx-anny-body-fit-input/1",
        "model":{"model_sha256":sha256_hex(&model_bytes()),"age_years":2.5,"gender":1.0,
            "shape_parameters":[{"name":"height","lower":0.0,"upper":1.0}],
            "pose_parameters":[{"name":"root_z_m","lower":-1.0,"upper":1.0}],
            "keypoints":targets,"measurements":["stature"]},
        "fit":{"schema":"ftx-body-fit-input/1","metric_scale_source":"analytic metre camera",
            "observation_evidence":"synthetic cuboid corners","frames":frames,"measurements":[],"starts":starts}});
    save(&dir.join("observations.json"), &request);
    invoke(
        &dir,
        &[
            "measure",
            "fit-body",
            "observations.json",
            "--model",
            "model.ftxbody",
            "--out",
            "producer.json",
        ],
        0,
    );
    let source = read(&dir.join("producer.json"));
    assert_eq!(source["status"], "ACCEPTED");
    assert!((source["solution"]["shape"][0].as_f64().unwrap() - 0.6).abs() < 1e-7);
    let output = invoke(
        &dir,
        &[
            "body",
            "--body-fit",
            "producer.json",
            "--model",
            "model.ftxbody",
            "--pose",
            "rest",
            "--out",
            "reused",
        ],
        0,
    );
    let output: Value = serde_json::from_slice(&output.stdout).unwrap();
    let doc = &output["result"]["body"];
    assert_eq!(doc["source_fit"], source);
    assert_eq!(doc["phenotype"]["height"], source["solution"]["shape"][0]);
    assert!((doc["readings_mm"]["stature"].as_f64().unwrap() - 1300.0).abs() < 1e-4);
    let mesh =
        ftx_drape::render::read_obj(&std::fs::read_to_string(dir.join("reused/body.obj")).unwrap())
            .unwrap();
    assert!(
        mesh.vertices
            .iter()
            .map(|p| p.z)
            .fold(f64::INFINITY, f64::min)
            .abs()
            < 1e-12
    );
    assert_eq!(
        std::fs::read(dir.join("reused/body_fit.json")).unwrap(),
        std::fs::read(dir.join("producer.json")).unwrap()
    );
}

#[test]
fn malformed_rejected_and_wrong_model_reports_publish_nothing() {
    for mutation in [
        "status",
        "parameters",
        "model",
        "age",
        "expanded",
        "damaged_model",
    ] {
        let dir = setup();
        let mut v = read(&dir.join("fit.json"));
        match mutation {
            "status" => v["status"] = json!("AMBIGUOUS"),
            "parameters" => v["solution"]["shape"][0] = json!(0.7),
            "model" => v["anny_configuration"]["model_sha256"] = json!("c".repeat(64)),
            "age" => v["anny_configuration"]["age_years"] = json!(5.0),
            "expanded" => v["solution"]["anny_parameters"]["local_changes"] = json!([0.0]),
            _ => std::fs::write(dir.join("model.ftxbody"), b"broken").unwrap(),
        }
        save(&dir.join("fit.json"), &v);
        body(&dir, &["--out", "nested/body"], 3);
        assert!(!dir.join("nested").exists(), "{mutation}");
    }
}

#[test]
fn demographic_conflicts_and_unknown_options_refuse_before_publication() {
    for wearer in [
        json!({"age_months":31,"sex":"F"}),
        json!({"age_months":30,"sex":"M"}),
    ] {
        let dir = setup();
        save(&dir.join("m.json"), &json!({"wearer":wearer}));
        body(&dir, &["--out", "body", "--measurements", "m.json"], 3);
        assert!(!dir.join("body").exists());
    }
    let dir = setup();
    body(&dir, &["--out", "body", "--typo", "x"], 3);
    assert!(!dir.join("body").exists());
}

#[test]
fn reused_shapes_never_overwrite_evidence_or_completed_outputs() {
    let dir = setup();
    let before = std::fs::read(dir.join("fit.json")).unwrap();
    body(&dir, &["--out", "fit.json"], 3);
    assert_eq!(std::fs::read(dir.join("fit.json")).unwrap(), before);
    body(&dir, &["--out", "body"], 0);
    let output = std::fs::read(dir.join("body/body.json")).unwrap();
    body(&dir, &["--out", "body"], 3);
    assert_eq!(std::fs::read(dir.join("body/body.json")).unwrap(), output);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        symlink(dir.join("body"), dir.join("alias")).unwrap();
        body(&dir, &["--out", "alias"], 3);
        for f in ["body.obj", "body.json", "body_fit.json"] {
            assert_eq!(
                std::fs::metadata(dir.join("body").join(f))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }
}

#[test]
fn drape_and_round_reach_shape_reuse_without_falling_back_to_tape() {
    let dir = setup();
    let pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    save(&dir.join("pattern.json"), &pattern);
    save(&dir.join("m.json"), &json!({}));
    let mut report = read(&dir.join("fit.json"));
    report["status"] = json!("REJECTED");
    save(&dir.join("fit.json"), &report);
    let out = invoke(
        &dir,
        &[
            "drape",
            "pattern.json",
            "--measurements",
            "m.json",
            "--body-fit",
            "fit.json",
            "--model",
            "model.ftxbody",
            "--out",
            "sim",
        ],
        3,
    );
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        result["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("ACCEPTED")
    );
    assert!(!dir.join("sim/sim_report.json").exists());
    invoke(&dir, &["round", "ws", "--body-fit", "fit.json"], 3);
    assert!(!dir.join("ws").exists());
}

#[test]
fn standalone_body_check_reuses_the_exact_shape_without_a_garment_or_tape_fallback() {
    let bytes = model_bytes_with_rig(true);
    let hash = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let source = serde_json::to_string_pretty(&receipt(&hash)).unwrap() + "\n";
    let measurements = json!({"wearer":{"age_months":30,"sex":"F","stature_mm":1111}});
    let text = format!("\n{measurements}\n");
    let check = ftx_wasm::fold::inspect_body(&model, &hash, &text, Some(&source)).unwrap();
    let (_, expected) =
        ftx_body::accepted_shape::prepare(&model, &hash, source.as_bytes(), Some(&measurements))
            .unwrap();
    assert_eq!(check["body"], Value::Object(expected));
    assert_eq!(check["body"]["readings_mm"]["stature"], 1300.0);
    assert_eq!(
        check["body"]["measurement_comparison"][0]["residual_mm"],
        189.0
    );
    assert_eq!(check["body"]["shape_source"]["refitted"], false);
    assert_eq!(check["measurements_sha256"], sha256_hex(text.as_bytes()));
    assert_eq!(check["cloth_simulated"], false);
    // This model has no tape-fitting local changes: an accidental fallback cannot pass.
    assert!(ftx_wasm::fold::inspect_body(&model, &hash, &text, None).is_err());
    for (digest, raw, data) in [
        ("c".repeat(64), source.clone(), text.clone()),
        (
            hash.clone(),
            source.replace("ACCEPTED", "REJECTED"),
            text.clone(),
        ),
        (hash.clone(), source.clone(), text.replace("30", "31")),
        (hash.clone(), " ".repeat(16 * 1024 * 1024 + 1), text.clone()),
        (
            hash.clone(),
            source.clone(),
            " ".repeat(16 * 1024 * 1024 + 1),
        ),
        (hash.clone(), source.clone(), "[]".into()),
    ] {
        assert!(ftx_wasm::fold::inspect_body(&model, &digest, &data, Some(&raw)).is_err());
    }
    let input = json!({"schema":"fabric-measurements/1", "wearer":measurements["wearer"],
        "records":[ftx_measure::make_record("stature",1111.0,1.0,"MEASURED_TAPE",
            "synthetic independent target",None,"").unwrap()],"fused":{"stature":{"value_mm":9999}}});
    let request = json!({"body":{"mode":"file","measurements":input},"program":"fez"});
    let round =
        ftx_wasm::page::run(&request.to_string(), "2026-10-13", "2026-10-13T12:00").unwrap();
    let saved = &round
        .files
        .iter()
        .find(|(name, _)| name == "measurements.json")
        .unwrap()
        .1;
    let saved_text = std::str::from_utf8(saved).unwrap();
    let check = ftx_wasm::fold::inspect_body(&model, &hash, saved_text, Some(&source)).unwrap();
    let saved_data: Value = serde_json::from_slice(saved).unwrap();
    let (_, expected) =
        ftx_body::accepted_shape::prepare(&model, &hash, source.as_bytes(), Some(&saved_data))
            .unwrap();
    assert_eq!(check["body"], Value::Object(expected));
    assert!(
        check["body"]["measurement_comparison"][0]["target_mm"]
            .as_f64()
            .unwrap()
            < 1200.0
    );
    if let Some(dir) = std::env::var_os("FTX_BODY_CHECK_CAPTURE_DIR") {
        use std::io::Write;
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, data) in [
            ("model.ftxbody", bytes),
            ("accepted_fit.json", source.into_bytes()),
            ("request.json", request.to_string().into_bytes()),
            ("measurements.json", saved.clone()),
            ("body_check.json", serde_json::to_vec(&check).unwrap()),
        ] {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(name))
                .unwrap();
            file.write_all(&data).unwrap();
        }
    }
}

#[test]
fn browser_fold_replays_the_native_accepted_shape_and_independent_arms_without_tape_refitting() {
    let dir = setup();
    eprintln!("browser fold replay artifacts: {}", dir.display());
    let bytes = model_bytes_with_rig(true);
    let hash = sha256_hex(&bytes);
    let raw = serde_json::to_string_pretty(&receipt(&hash)).unwrap();
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    // Deliberately conflicts with the accepted 1300mm shape; must remain only a signed residual.
    let measurements = json!({"wearer":{"age_months":30,"sex":"F","stature_mm":1111}});
    let source = ftx_wasm::fold::BodyFitSource {
        model_sha256: &hash,
        report: &raw,
        arm_deg: 50.0,
    };
    let arms = ftx_body::drape::ArmPose {
        left_abduction_deg: 45.0,
        right_abduction_deg: 55.0,
    };
    let portable = ftx_wasm::fold::fold_up_configured(
        &model,
        &pattern,
        &measurements,
        &json!({}),
        ftx_wasm::fold::FoldSettings {
            self_contact_mm: 2.0,
            two_start: false,
            arm_abduction_deg: 50.0,
            arm_pose: Some(arms),
            ..ftx_wasm::fold::FoldSettings::default()
        },
        Some(&source),
        |_| {},
    )
    .unwrap();
    assert_eq!(portable.report["body"]["readings_mm"]["stature"], 1300.0);
    assert_eq!(
        portable.report["body"]["measurement_comparison"][0]["residual_mm"],
        189.0
    );
    assert_eq!(portable.report["body"]["shape_source"]["refitted"], false);
    assert_eq!(portable.report["body"]["source_fit"], receipt(&hash));
    assert_eq!(portable.report["arm_pose"], json!(arms));
    assert_eq!(portable.report["body"]["arm_pose"], json!(arms));
    assert!(
        portable.report["body"]["pose"]
            .as_str()
            .unwrap()
            .contains("left arm at 45° and right arm at 55°")
    );
    std::fs::write(dir.join("rig.ftxbody"), &bytes).unwrap();
    std::fs::write(dir.join("accepted.json"), &raw).unwrap();
    save(&dir.join("pattern.json"), &pattern);
    save(&dir.join("m.json"), &measurements);
    let out = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(&dir)
        .args([
            "drape",
            "pattern.json",
            "--measurements",
            "m.json",
            "--body-fit",
            "accepted.json",
            "--model",
            "rig.ftxbody",
            "--arm-deg",
            "50",
            "--left-arm-deg",
            "45",
            "--right-arm-deg",
            "55",
            "--self-contact-mm",
            "2",
            "--out",
            "sim",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 2)),
        "{} / {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut native = read(&dir.join("sim/sim_report.json"));
    assert!(native["qualification_basis"].is_object());
    assert_eq!(
        native["qualification_basis"],
        portable.report["qualification_basis"]
    );
    assert_eq!(portable.report["tightness_qualified"], false);
    assert_eq!(portable.report["collider_tightness_qualified"], false);
    for field in ["pattern", "wall_s", "measurements_sha256"] {
        native.as_object_mut().unwrap().remove(field);
    }
    let mut portable_report = portable.report.clone();
    for field in ["tightness_qualified", "collider_tightness_qualified"] {
        portable_report.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(native, portable_report);
    assert_eq!(
        std::fs::read_to_string(dir.join("sim/fold_viewer.html")).unwrap(),
        portable.viewer
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("sim/body_fit.json")).unwrap(),
        raw
    );
    // Synthetic cloth output is compared exactly even when it carries physical/numerical flags.
    for (report, age, digest, angle) in [
        (raw.replace("ACCEPTED", "REJECTED"), 30, hash.clone(), 50.0),
        (raw.clone(), 31, hash.clone(), 50.0),
        (raw.clone(), 30, "c".repeat(64), 50.0),
        (raw.clone(), 30, hash.clone(), f64::NAN),
    ] {
        let mut m = measurements.clone();
        m["wearer"]["age_months"] = json!(age);
        assert!(
            ftx_wasm::fold::fold_up_with_body_fit(
                &model,
                &pattern,
                &m,
                &json!({}),
                ftx_wasm::fold::FoldOptions {
                    self_contact_mm: 2.0,
                    two_start: false,
                },
                &ftx_wasm::fold::BodyFitSource {
                    model_sha256: &digest,
                    report: &report,
                    arm_deg: angle
                },
                |_| {}
            )
            .is_err()
        );
    }
    let mut damaged = bytes.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(ftx_wasm::fold::load_body(&damaged).is_err());
    assert_eq!(raw, serde_json::to_string_pretty(&receipt(&hash)).unwrap());
}

#[test]
fn report_budget_is_enforced_before_model_or_output_access() {
    let dir = setup();
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("fit.json"))
        .unwrap();
    f.set_len(16 * 1024 * 1024 + 1).unwrap();
    body(&dir, &["--out", "body"], 4);
    assert!(!dir.join("body").exists());
}

#[test]
fn simulated_round_preserves_the_import_refusal_in_its_own_verdict() {
    let dir = setup();
    let fixtures: Value = serde_json::from_slice(include_bytes!(
        "../../../tests/fixtures/oracle/draft/programs.json"
    ))
    .unwrap();
    let case = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "zouave_bolero-920")
        .unwrap();
    save(&dir.join("pattern.json"), &case["output"]["pattern"]);
    save(&dir.join("m.json"), &case["input"]["measurements"]);
    save(&dir.join("fit_spec.json"), &case["output"]["fit_spec"]);
    let mut fit = read(&dir.join("fit.json"));
    fit["status"] = json!("AMBIGUOUS");
    save(&dir.join("fit.json"), &fit);
    let original = std::fs::read(dir.join("fit.json")).unwrap();
    let output = invoke(
        &dir,
        &[
            "round",
            "ws",
            "--pattern",
            "pattern.json",
            "--measurements",
            "m.json",
            "--fit",
            "fit_spec.json",
            "--body-fit",
            "fit.json",
            "--model",
            "model.ftxbody",
            "--sim",
            "--as-of",
            "2026-10-13",
        ],
        2,
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let result = &value["result"];
    assert_eq!(result["status"], "SIM_GATING_FLAGS");
    assert_eq!(result["sim"]["settled"], false);
    assert!(
        result["sim"]["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("ACCEPTED")
    );
    assert_eq!(
        read(&dir.join("ws/rounds/000/sim_failure.json")),
        result["sim"]
    );
    assert!(result["viewer"].is_null());
    assert!(!dir.join("ws/rounds/000/sim/sim_report.json").exists());
    assert_eq!(std::fs::read(dir.join("fit.json")).unwrap(), original);
}

#[test]
fn bench_trio_replays_actual_fixed_body_drapes_and_retains_budget_refusals() {
    let dir = setup();
    let bytes = model_bytes_with_rig(true);
    let accepted = receipt(&sha256_hex(&bytes));
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    let body_input = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":accepted,
        "arm_abduction_deg":35.0,"measurements":{"wearer":{"stature_mm":1111.0}}});
    save(&dir.join("body-input.json"), &body_input);

    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    save(&dir.join("pattern.json"), &pattern);
    let original_pattern = std::fs::read(dir.join("pattern.json")).unwrap();

    let mut scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000});
    save(&dir.join("scenario.json"), &scenario);
    let archetypes = ["woven_linen", "bovine_leather", "performance_knit"];
    let input_dir = dir.join("bench-inputs");
    std::fs::create_dir(&input_dir).unwrap();
    for archetype in archetypes {
        let observations = bench_observations::make_synthetic_observations(archetype, true);
        save(
            &input_dir.join(format!("{archetype}.json")),
            &serde_json::to_value(observations).unwrap(),
        );
    }
    let run = |binary: &str, prefix: &[&str], out_dir: &str| {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "bench-ingest-trio",
                "bench-inputs",
                "--pattern",
                "pattern.json",
                "--measurements",
                "body-input.json",
                "--out",
                out_dir,
                "--scenario",
                "scenario.json",
                "--model",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let raw: Value = serde_json::from_slice(&output.stdout).unwrap();
        raw.get("result").unwrap_or(&raw).clone()
    };

    let mut simulations = Vec::new();
    for (binary, prefix, out_dir) in [
        (
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials"][..],
            "trio-ftx",
        ),
        (
            env!("CARGO_BIN_EXE_ftx-materials"),
            &[][..],
            "trio-companion",
        ),
    ] {
        let summary = run(binary, prefix, out_dir);
        assert_eq!(summary["all_simulation_ready"], true);
        assert_eq!(summary["all_real_specimen_qualified"], false);
        assert_eq!(summary["any_synthetic_lab_only"], true);
        assert_eq!(summary["fit_claim"], false);
        assert_eq!(summary["simulation"]["status"], "available");
        let simulation = &summary["simulation"]["result"];
        assert_eq!(simulation["schema"], "ftx-material-scenario-study/1");
        assert_eq!(simulation["scenario"]["body_input"], body_input);
        assert_eq!(simulation["scenario"]["body_fit"]["source_fit"], accepted);
        assert_eq!(
            simulation["scenario"]["body_fit"]["shape_source"]["refitted"],
            false
        );
        let saved = std::fs::read(dir.join(out_dir).join("scenario_study.json")).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&saved).unwrap(),
            *simulation
        );
        assert_eq!(summary["simulation"]["report_sha256"], sha256_hex(&saved));

        let rows: BTreeMap<_, _> = simulation["simulations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row["key"].as_str().unwrap(), &row["evaluation"]))
            .collect();
        assert_eq!(rows.len(), 4);
        for key in [
            "baseline",
            "woven_linen",
            "bovine_leather",
            "performance_knit",
        ] {
            let row = rows[key];
            assert_eq!(row["status"], "available", "{key}: {row}");
            let result = &row["result"];
            assert_eq!(
                result["body_geometry_sha256"],
                simulation["scenario"]["body_geometry_sha256"]
            );
            assert_eq!(
                result["scenario_sha256"],
                simulation["scenario"]["scenario_sha256"]
            );
            assert!(!result["positions_m"].as_array().unwrap().is_empty());
            assert!(result["charged_vertex_frames"].as_u64().unwrap() > 0);
            assert_eq!(result["physical_validation_claim"], false);
        }
        let baseline_mass = rows["baseline"]["result"]["metrics"]["cloth_mass_kg"]
            .as_f64()
            .unwrap();
        assert!(baseline_mass > 0.0);
        for row in summary["archetypes"].as_array().unwrap() {
            let key = row["archetype"].as_str().unwrap();
            let result = &rows[key]["result"];
            let mass = result["metrics"]["cloth_mass_kg"].as_f64().unwrap();
            let density_ratio = row["mechanics"]["areal_density_g_m2"].as_f64().unwrap() / 200.0;
            assert!(
                (mass / baseline_mass - density_ratio).abs() < 1e-10,
                "{key}"
            );
            assert_ne!(
                mass, baseline_mass,
                "{key} must reach the real inertia model"
            );
            let bound_path = dir
                .join(out_dir)
                .join(row["files"]["bound_pattern_json"].as_str().unwrap());
            let bound_bytes = std::fs::read(bound_path).unwrap();
            assert_eq!(row["bound_pattern_sha256"], sha256_hex(&bound_bytes));
            let bound: Value = serde_json::from_slice(&bound_bytes).unwrap();
            assert_eq!(bound["pieces"], pattern["pieces"]);
            assert_eq!(bound["seams"], pattern["seams"]);
            assert_eq!(
                result["pattern_sha256"],
                sha256_hex(&serde_json::to_vec(&bound).unwrap())
            );
        }
        simulations.push(simulation.clone());
    }
    assert_eq!(simulations[0], simulations[1]);
    assert_eq!(
        std::fs::read(dir.join("pattern.json")).unwrap(),
        original_pattern
    );
    assert_eq!(std::fs::read(dir.join("model.ftxbody")).unwrap(), bytes);
    assert_eq!(read(&dir.join("body-input.json")), body_input);

    // Scalar readiness cannot turn an unrun numerical alternative into a successful drape.
    // This valid but insufficient shared work budget must retain every real production refusal.
    scenario["max_vertex_frames"] = json!(1);
    save(&dir.join("scenario.json"), &scenario);
    let refused = run(
        env!("CARGO_BIN_EXE_ftx-materials"),
        &[],
        "trio-budget-refused",
    );
    assert_eq!(refused["all_simulation_ready"], true);
    let result = &refused["simulation"]["result"];
    assert_eq!(
        result["scenario"]["body_geometry_sha256"],
        simulations[0]["scenario"]["body_geometry_sha256"]
    );
    let rows = result["simulations"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for row in rows {
        let evaluation = &row["evaluation"];
        assert_eq!(evaluation["status"], "refused", "{row}");
        assert!(
            evaluation["refusal"]["message"]
                .as_str()
                .unwrap()
                .contains("vertex-frame")
        );
        assert!(evaluation.get("result").is_none());
    }
    assert_eq!(
        read(&dir.join("trio-budget-refused/scenario_study.json")),
        *result
    );
}

#[test]
fn scenario_binaries_replay_accepted_shape_and_pose_with_real_drape_and_heat() {
    let dir = setup();
    let bytes = model_bytes_with_rig(true);
    let accepted = receipt(&sha256_hex(&bytes));
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    save(&dir.join("accepted.json"), &accepted);
    let mut body_request = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":accepted,
        "arm_abduction_deg":35.0,"measurements":{"wearer":{"stature_mm":1111.0}}});
    save(&dir.join("body-input.json"), &body_request);
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    pattern["fabric"]["material"]["record"]["properties"]["specific_heat"] = json!({
        "value":1000.0,"unit":"J/(kg*K)","source":"test","evidence":"estimate",
        "method":"Synthetic transient-heat integration test; not measured textile data"});
    save(&dir.join("pattern.json"), &pattern);
    let material = pattern["fabric"]["material"].clone();
    let mut transport = material.clone();
    transport["record"]["properties"]["thermal_conductivity"]["value"] = json!(0.1);
    let study = json!({"schema":"ftx-material-study/1","variants":[
        {"key":"baseline","changes":{"schema":"ftx-material-bindings/1","default":material}},
        {"key":"transport","changes":{"schema":"ftx-material-bindings/1","default":transport}}],
        "cutting":{"copies":1,"gap_mm":1.0,"edge_margin_mm":0.0,"end_margin_mm":0.0}});
    save(&dir.join("study.json"), &study);
    let mut scenario: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario.json"
    ))
    .unwrap();
    scenario["options"]["spacing"] = json!(100.0);
    // No unsupported anatomical interpretation of the cylinder fixture's body patch index.
    scenario.as_object_mut().unwrap().remove("coverage");
    save(&dir.join("scenario.json"), &scenario);
    let run_in = |directory: &Path, binary: &str, prefix: &[&str]| {
        let out = Command::new(binary)
            .current_dir(directory)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "scenario.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let raw: Value = serde_json::from_slice(&out.stdout).unwrap();
        raw.get("result").unwrap_or(&raw).clone()
    };
    let run = |binary: &str, prefix: &[&str]| run_in(&dir, binary, prefix);
    let a = run(
        env!("CARGO_BIN_EXE_ftx"),
        &["--json", "materials", "scenario-study"],
    );
    let b = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert_eq!(a, b);
    let fit = &a["scenario"]["body_fit"];
    assert_eq!(fit["shape_source"]["refitted"], false, "{}", a["scenario"]);
    assert_eq!(fit["shape_source"]["image_poses_reused"], false);
    assert_eq!(fit["source_fit"], accepted);
    assert_eq!(fit["residuals"][0]["residual_mm"], 189.0);
    assert_eq!(a["scenario"]["body_input"], body_request);
    let first = &a["simulations"][0]["evaluation"];
    let second = &a["simulations"][1]["evaluation"];
    assert_eq!(first["status"], "available", "{first}");
    assert_eq!(second["status"], "available", "{second}");
    assert_eq!(first["result"]["surface"]["status"], "available");
    assert_eq!(
        first["result"]["positions_sha256"],
        second["result"]["positions_sha256"]
    );
    assert_ne!(
        first["result"]["metrics"]["independent_surface_power_w"],
        second["result"]["metrics"]["independent_surface_power_w"]
    );
    assert_eq!(
        fit["shape_parameters"],
        accepted["solution"]["anny_parameters"]
    );
    body_request["arm_abduction_deg"] = json!(50.0);
    save(&dir.join("body-input.json"), &body_request);
    let posed = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert_eq!(
        posed["scenario"]["body_fit"]["shape_sha256"],
        fit["shape_sha256"]
    );
    assert_ne!(posed["request_sha256"], a["request_sha256"]);
    assert_ne!(
        posed["scenario"]["body_geometry_sha256"],
        a["scenario"]["body_geometry_sha256"]
    );
    assert_eq!(posed["manufacturing"], a["manufacturing"]);

    // Actual model-backed continuation, not independent re-draping of these endpoint poses.
    body_request["arm_abduction_deg"] = json!(35.0);
    save(&dir.join("body-input.json"), &body_request);
    scenario["motion"] = json!({"schema":"ftx-drape-motion/1",
        "keyframes":[{"time_s":0.002,"arm_abduction_deg":35.1},
            {"time_s":0.004,"arm_abduction_deg":35.2}],
        "max_step_s":0.001,"max_trials":16,"max_pairs":100000,"max_sample_vertices":10000});
    let films = json!([
        {"inside_c":40.,"outside_c":5.,"inside_resistance_m2_k_w":0.1,"outside_resistance_m2_k_w":0.2},
        {"inside_c":5.,"outside_c":40.,"inside_resistance_m2_k_w":0.1,"outside_resistance_m2_k_w":0.2}]);
    scenario["motion"]["transient_surface"] = json!({"schema":"ftx-motion-surface-heat/1",
        "initial_temperature_c":15.,"cells_per_layer":2,"boundaries":films,
        "max_step_s":0.0005,"max_cell_steps":100000});
    // An explicit domain on this synthetic prism only; not an anatomical chest-patch convention.
    scenario["motion"]["transient_coverage"] = json!({"schema":"ftx-motion-coverage-heat/1",
        "body_triangle_ids":[4],"instance_layers":{"band":"shell"},
        "settings":{"max_distance_m":0.12,"min_normal_cosine":0.1,
            "separation_tolerance_m":0.00001,"cells_per_layer":2,"interfaces":[]},
        "initial_temperature_c":15.,"boundaries":films,"exposed_boundaries":films,
        "max_step_s":0.0005,"max_cell_steps":100000,"max_geometry_operations":2000000});
    save(&dir.join("scenario.json"), &scenario);
    let moving = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert_eq!(
        moving,
        run(
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials", "scenario-study"]
        )
    );
    assert_eq!(
        moving,
        run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"])
    );
    assert_eq!(moving["manufacturing"], a["manufacturing"]);
    assert_eq!(moving["scenario"]["body_fit"], a["scenario"]["body_fit"]);
    assert_ne!(moving["request_sha256"], a["request_sha256"]);
    let motion = &moving["simulations"][0]["evaluation"]["result"]["motion"];
    let other = &moving["simulations"][1]["evaluation"]["result"]["motion"];
    assert_eq!(motion["status"], "available", "{motion}");
    assert_eq!(other["status"], "available", "{other}");
    let motion = &motion["result"];
    let other = &other["result"];
    assert_eq!(
        motion["path_sha256"],
        moving["scenario"]["motion_path"]["sha256"]
    );
    assert_eq!(
        motion["initial_positions_sha256"],
        first["result"]["positions_sha256"]
    );
    assert_eq!(motion["samples"], other["samples"]);
    assert_ne!(
        motion["keyframes"][1]["surface"]["result"]["steady"]["power_w"],
        other["keyframes"][1]["surface"]["result"]["steady"]["power_w"]
    );
    let samples = motion["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 4);
    assert_eq!(samples.last().unwrap()["time_s"], 0.004);
    assert_ne!(
        samples[0]["body_positions_m"],
        samples[3]["body_positions_m"]
    );
    assert_ne!(samples[3]["positions_m"], first["result"]["positions_m"]);
    assert_eq!(motion["physical_validation_claim"], false);
    for name in ["transient_surface", "transient_coverage"] {
        assert_eq!(motion[name]["status"], "available", "{}", motion[name]);
        assert_eq!(other[name]["status"], "available", "{}", other[name]);
        let h = &motion[name]["result"];
        assert_eq!(h["duration_s"], motion["duration_s"]);
        assert_eq!(h["path_sha256"], motion["path_sha256"]);
        assert_eq!(
            h["initial_positions_sha256"],
            motion["initial_positions_sha256"]
        );
        assert_eq!(h["trace"].as_array().unwrap().len(), samples.len());
        assert!(h["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
        assert_eq!(h["physical_validation_claim"], false);
    }
    assert_ne!(
        motion["transient_surface"]["result"]["final"]["temperature_c"],
        other["transient_surface"]["result"]["final"]["temperature_c"]
    );
    assert_ne!(
        motion["transient_coverage"]["result"]["checkpoint"]["exposed_temperature_c"],
        other["transient_coverage"]["result"]["checkpoint"]["exposed_temperature_c"]
    );
    // Verify final endpoint vertices against the direct source-model pose, not a guessed rig.
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, false).unwrap())
            .unwrap();
    let mut final_request = ftx_drape::study::fitted::BodyRequest::read(&body_request).unwrap();
    final_request.arm_abduction_deg = 35.2;
    let final_body =
        ftx_drape::study::fitted::FittedBody::prepare(&model, &sha256_hex(&bytes), &final_request)
            .unwrap();
    assert_eq!(
        samples[3]["body_positions_m"],
        json!(final_body.body().collision.0)
    );
    // Changed timing is a different scenario, despite having the same endpoint poses and shape.
    scenario["motion"]["keyframes"][0]["time_s"] = json!(0.004);
    scenario["motion"]["keyframes"][1]["time_s"] = json!(0.008);
    save(&dir.join("scenario.json"), &scenario);
    let slower = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert_ne!(slower["request_sha256"], moving["request_sha256"]);
    assert_eq!(
        slower["scenario"]["body_fit"],
        moving["scenario"]["body_fit"]
    );
    let slow_motion = &slower["simulations"][0]["evaluation"]["result"]["motion"];
    assert_eq!(slow_motion["status"], "available", "{slow_motion}");
    assert_ne!(
        slow_motion["result"]["final_velocities_m_s"],
        motion["final_velocities_m_s"]
    );
    assert_ne!(
        slow_motion["result"]["transient_surface"]["result"]["final"]["temperature_c"],
        motion["transient_surface"]["result"]["final"]["temperature_c"]
    );
    // Failed continuation keeps the complete, unmodified initial static result and manufacturing.
    scenario["motion"]["max_sample_vertices"] = json!(1);
    save(&dir.join("scenario.json"), &scenario);
    let exhausted = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    let failed_motion = &exhausted["simulations"][0]["evaluation"]["result"];
    assert_eq!(failed_motion["motion"]["status"], "refused");
    assert!(failed_motion["motion"]["result"].is_null());
    for key in ["drape", "surface", "positions_m"] {
        assert_eq!(failed_motion[key], first["result"][key]);
    }
    assert_eq!(exhausted["manufacturing"], a["manufacturing"]);
    // Keep the successful motion fixture available for independent native/WASM replay checks.
    scenario["motion"]["max_sample_vertices"] = json!(10000);
    save(&dir.join("scenario.json"), &scenario);
    save(&dir.join("motion-report.json"), &slower);
    for bad in [json!("REJECTED"), Value::Null] {
        body_request["accepted_body_fit"]["status"] = bad;
        save(&dir.join("body-input.json"), &body_request);
        let failed = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
        assert_eq!(failed["manufacturing"], a["manufacturing"]);
        let message = failed["scenario"]["body_setup_refusal"]["message"]
            .as_str()
            .unwrap();
        assert!(message.contains("not an accepted Anny shape"), "{message}");
        assert!(!message.contains("age_months") && !message.contains("local change"));
        assert!(
            failed["simulations"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["evaluation"]["status"] == "refused")
        );
    }
    // Leave a valid replay request alongside the synthetic files for independent decoder tests.
    body_request["accepted_body_fit"] = accepted.clone();
    save(&dir.join("body-input.json"), &body_request);
    assert_eq!(read(&dir.join("accepted.json")), accepted);
    assert_eq!(std::fs::read(dir.join("model.ftxbody")).unwrap(), bytes);

    // The short, loose-band run has not physically settled, even though its window means barely
    // drift. Retain it as a negative comparison before constructing a supported positive case.
    let mut compared_study = study.clone();
    compared_study["comparison"] = json!({"basis":"nominal", "objectives":[
        {"metric":"motion_max_absolute_edge_strain_pct","direction":"minimize"},
        {"metric":"transient_surface_inside_energy_j","direction":"minimize"},
        {"metric":"transient_surface_net_boundary_energy_j","direction":"minimize"},
        {"metric":"transient_coverage_net_boundary_energy_j","direction":"minimize"},
        {"metric":"transient_coverage_final_min_temperature_c","direction":"maximize"}],
        "required_consumers":["transient_surface","transient_coverage"]});
    save(&dir.join("study.json"), &compared_study);
    let unsettled = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert!(
        unsettled["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for sim in unsettled["simulations"].as_array().unwrap() {
        assert_eq!(
            sim["evaluation"]["result"]["drape"]["numerical"]["settled"],
            false
        );
        assert_eq!(
            sim["evaluation"]["result"]["metrics"]["simulation_gating_clear"],
            false
        );
    }

    // A slightly stretched band grips the 100 mm radius synthetic cylinder. Give contact and
    // friction explicit physical time to settle; do not relax any numerical acceptance limit.
    let width = std::f64::consts::TAU * 98.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(110.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    scenario["options"] = json!({"spacing":30.0,"sew_steps":12,"drape_steps":96,"step":0.005});
    save(&dir.join("pattern.json"), &pattern);
    save(&dir.join("scenario.json"), &scenario);
    save(&dir.join("study.json"), &study);
    let settled = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    for sim in settled["simulations"].as_array().unwrap() {
        assert_eq!(
            sim["evaluation"]["result"]["drape"]["numerical"]["settled"],
            true,
            "status {}, refusal {}, gates {}, final speed {}",
            sim["evaluation"]["status"],
            sim["evaluation"]["refusal"],
            sim["evaluation"]["result"]["drape"]["gating"],
            sim["evaluation"]["result"]["drape"]["numerical"]["drape"]["max_speed"]
        );
    }
    save(&dir.join("study.json"), &compared_study);
    let compared = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert_eq!(
        compared,
        run(
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials", "scenario-study"]
        )
    );
    assert_eq!(compared["simulations"], settled["simulations"]);
    // The policy changes the canonical study identity, while every manufacturing outcome stays
    // unchanged as parsed JSON. Scenario-only comparison remains top-level.
    let compared_request: ftx_export::material_study::Request =
        serde_json::from_value(compared_study).unwrap();
    let mut expected_manufacturing = settled["manufacturing"].clone();
    expected_manufacturing["request_sha256"] =
        json!(sha256_hex(&serde_json::to_vec(&compared_request).unwrap()));
    assert_ne!(
        expected_manufacturing["request_sha256"],
        settled["manufacturing"]["request_sha256"]
    );
    assert_eq!(compared["manufacturing"], expected_manufacturing);
    assert_ne!(compared["request_sha256"], settled["request_sha256"]);
    assert_eq!(
        compared["comparison"]["alternatives"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        !compared["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        compared["comparison"]["context_sha256"],
        compared["request_sha256"]
    );
    assert_eq!(compared["comparison"]["motion_required"], true);
    for (candidate, evaluated) in compared["comparison"]["alternatives"]
        .as_array()
        .unwrap()
        .iter()
        .zip(compared["simulations"].as_array().unwrap())
    {
        let result = &evaluated["evaluation"]["result"];
        assert_eq!(candidate["key"], evaluated["key"]);
        assert_eq!(result["drape"]["settled"], true);
        assert_eq!(result["metrics"]["simulation_gating_clear"], true);
        assert_eq!(candidate["eligible"], true, "{candidate}");
        assert!(candidate["exclusions"].as_array().unwrap().is_empty());
        let motion = &result["motion"]["result"];
        assert_eq!(
            candidate["readings"]["motion_max_absolute_edge_strain_pct"]["value"],
            motion["metrics"]["max_absolute_edge_strain_pct"]
        );
        assert_eq!(
            candidate["readings"]["transient_surface_inside_energy_j"]["value"],
            motion["transient_surface"]["result"]["inside_energy_j"]
        );
        for name in ["transient_surface", "transient_coverage"] {
            assert_eq!(
                candidate["readings"][format!("{name}_net_boundary_energy_j")]["value"],
                motion[name]["result"]["net_boundary_energy_j"]
            );
        }
        assert_eq!(
            candidate["readings"]["transient_coverage_final_min_temperature_c"]["value"],
            motion["transient_coverage"]["result"]["trace"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["temperature_range_c"][0]
        );
    }
    save(&dir.join("motion-report.json"), &compared);

    // Opt-in export for the existing compiled-WASM parity check, using this exact accepted
    // synthetic model and positive production result. These are replay inputs, not an oracle.
    if let Some(destination) = std::env::var_os("FTX_MOTION_REPLAY") {
        let destination = PathBuf::from(destination);
        std::fs::create_dir_all(&destination).unwrap();
        for name in [
            "model.ftxbody",
            "accepted.json",
            "pattern.json",
            "study.json",
            "scenario.json",
            "body-input.json",
            "motion-report.json",
        ] {
            std::fs::copy(dir.join(name), destination.join(name)).unwrap();
        }
    }

    // A named decision keeps each physical case intact and shares only manufacturing. The
    // first case is the already-qualified motion above; the other is an independent static
    // opposite-temperature boundary. Both binaries must reproduce each standalone case.
    let mut opposite = scenario.clone();
    opposite.as_object_mut().unwrap().remove("motion");
    opposite["surface"]["boundaries"][0]["inside_c"] = json!(10.0);
    opposite["surface"]["boundaries"][0]["outside_c"] = json!(30.0);
    let opposite_policy = json!({"basis":"nominal","objectives":[
        {"metric":"independent_surface_power_w","direction":"minimize"}]});
    let mut opposite_study = serde_json::to_value(&compared_request).unwrap();
    opposite_study["comparison"] = opposite_policy.clone();
    save(&dir.join("scenario.json"), &opposite);
    save(&dir.join("study.json"), &opposite_study);
    let independent_opposite = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    let matrix = json!({"schema":"ftx-drape-scenario-matrix/1","max_evaluations":4,"cases":[
        {"key":"declared-motion","scenario":scenario},
        {"key":"opposite-static-boundary","scenario":opposite,"comparison":opposite_policy}]});
    save(
        &dir.join("study.json"),
        &serde_json::to_value(&compared_request).unwrap(),
    );
    save(&dir.join("scenario.json"), &matrix);
    let combined = run(env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"]);
    assert_eq!(
        combined,
        run(
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials", "scenario-study"]
        )
    );
    assert_eq!(combined["schema"], "ftx-material-scenario-matrix-study/1");
    assert_eq!(combined["manufacturing"], compared["manufacturing"]);
    assert_eq!(combined["planned_evaluations"], 4);
    assert_eq!(combined["evaluations"], 4);
    for (index, independent) in [&compared, &independent_opposite].into_iter().enumerate() {
        for field in ["scenario", "request_sha256", "simulations", "comparison"] {
            assert_eq!(
                combined["cases"][index][field], independent[field],
                "case {index}: {field}"
            );
        }
    }
    assert!(
        combined["comparison"]["alternatives"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["eligible"] == true)
    );
    assert!(
        !combined["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    save(&dir.join("scenario.json"), &scenario);

    // Retain a separate model-backed replay: changing only conversion of accepted plastic work
    // changes independent-sheet and covered/exposed heat, while every accepted trajectory stays identical.
    // The generated native output is an adapter parity input, not an empirical physics oracle.
    let plastic_dir = dir.join("plastic-heat");
    std::fs::create_dir(&plastic_dir).unwrap();
    std::fs::write(plastic_dir.join("model.ftxbody"), &bytes).unwrap();
    save(&plastic_dir.join("body-input.json"), &body_request);
    let mut unconverted: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-membrane-plasticity.json"
    ))
    .unwrap();
    unconverted["record"]["properties"]["specific_heat"]["method"] =
        json!("Synthetic constant storage with separately requested irreversible-yield heating");
    unconverted["record"]["properties"]["membrane_plastic_heat_fraction"] = json!({
        "value":0.,"unit":"1","source":"test","evidence":"estimate",
        "method":"Synthetic irreversible-yield heat conversion; not measured textile data",
        "conditions":{"specimen_id":"artificial-stretch-A","conditioning":"synthetic constant dry state",
            "work_basis":"irreversible_membrane_plastic_dissipation",
            "temperature_min_c":"-20","temperature_max_c":"80"}});
    // Low yield retains accepted irreversible work, while strong hardening keeps the sewn
    // band's permanent circumference below the supporting cylinder. Softening both instead
    // leaves a loose band in free fall; the ordinary gravity/quiet-step gate must still pass.
    // These synthetic coefficients do not describe a measured textile or real garment fit.
    for (kind, scale) in [("yield", 0.01), ("hardening", 1000.)] {
        for axis in ["warp", "weft", "shear"] {
            let value = &mut unconverted["record"]["properties"][format!("membrane_{kind}_{axis}")]
                ["value"];
            *value = json!(value.as_f64().unwrap() * scale);
        }
    }
    let mut converted = unconverted.clone();
    converted["record"]["properties"]["membrane_plastic_heat_fraction"]["value"] = json!(0.8);
    let mut plastic_pattern = pattern.clone();
    plastic_pattern["fabric"]["material"] = unconverted.clone();
    // Placement subtracts y0 from waist height: -600 mm seats the collar at z = 1.12 m,
    // in the articulated upper ring's contact region. The rigid waist cannot load it in motion.
    plastic_pattern["pieces"][0]["placement"]["y0"] = json!(-600.0);
    save(&plastic_dir.join("pattern.json"), &plastic_pattern);
    save(
        &plastic_dir.join("study.json"),
        &json!({
        "schema":"ftx-material-study/1","variants":[
            {"key":"unconverted","changes":{"schema":"ftx-material-bindings/1","default":unconverted}},
            {"key":"converted","changes":{"schema":"ftx-material-bindings/1","default":converted}}],
        "comparison":{"basis":"nominal","objectives":[
            {"metric":"transient_surface_final_max_temperature_c","direction":"minimize"},
            {"metric":"transient_coverage_final_max_temperature_c","direction":"minimize"}]}}),
    );
    let mut plastic_scenario = scenario.clone();
    plastic_scenario["motion"]["keyframes"] = json!([
        {"time_s":0.02,"arm_abduction_deg":35.5},
        {"time_s":0.04,"arm_abduction_deg":36.0}]);
    // The longer explicit path needs forty 1 ms steps; this is a work cap, not a solve tolerance.
    plastic_scenario["motion"]["max_trials"] = json!(64);
    let equilibrium = json!({"inside_c":20.,"outside_c":20.,
        "inside_resistance_m2_k_w":1.,"outside_resistance_m2_k_w":1.});
    plastic_scenario["motion"]["transient_surface"] = json!({
        "schema":"ftx-motion-surface-heat/1","initial_temperature_c":20.,"cells_per_layer":2,
        "boundaries":[equilibrium,equilibrium],"max_step_s":0.0005,"max_cell_steps":5000000,
        "plastic_dissipation_heat":"uniform_reference_thickness"});
    let covered = &mut plastic_scenario["motion"]["transient_coverage"];
    covered["initial_temperature_c"] = json!(20.);
    covered["boundaries"] = json!([equilibrium, equilibrium]);
    covered["exposed_boundaries"] = json!([null, null]);
    covered["max_cell_steps"] = json!(5000000);
    covered["plastic_dissipation_heat"] = json!("uniform_reference_thickness");
    save(&plastic_dir.join("scenario.json"), &plastic_scenario);
    let heated = run_in(
        &plastic_dir,
        env!("CARGO_BIN_EXE_ftx-materials"),
        &["scenario-study"],
    );
    assert_eq!(
        heated,
        run_in(
            &plastic_dir,
            env!("CARGO_BIN_EXE_ftx"),
            &["--json", "materials", "scenario-study"]
        )
    );
    assert_eq!(
        heated["comparison"]["frontier"],
        json!(["unconverted"]),
        "{}",
        heated["comparison"]["alternatives"]
    );
    assert_eq!(heated["comparison"]["incomparable"], json!([]));
    for candidate in heated["comparison"]["alternatives"].as_array().unwrap() {
        assert_eq!(candidate["eligible"], true, "{candidate}");
    }
    let simulations = heated["simulations"].as_array().unwrap();
    assert_eq!(simulations.len(), 2);
    for row in simulations {
        assert_eq!(row["evaluation"]["status"], "available", "{row}");
        let result = &row["evaluation"]["result"];
        assert_eq!(result["drape"]["settled"], true);
        assert_eq!(result["drape"]["numerical"]["settled"], true);
        assert_eq!(result["drape"]["gating"], json!([]));
        assert_eq!(result["metrics"]["simulation_gating_clear"], true);
        let motion = &result["motion"];
        assert_eq!(motion["status"], "available", "{motion}");
        let motion = &motion["result"];
        let heat = &motion["transient_surface"];
        assert_eq!(heat["status"], "available", "{heat}");
        let heat = &heat["result"];
        let work = &heat["plastic_dissipation_heat"];
        let coverage = &motion["transient_coverage"];
        assert_eq!(coverage["status"], "available", "{coverage}");
        let coverage = &coverage["result"];
        assert_eq!(coverage["plastic_dissipation_heat"], *work);
        assert_eq!(work["distribution"], "uniform_reference_thickness");
        assert_eq!(
            work["temporal_distribution"],
            "uniform_over_accepted_interval"
        );
        let initial = work["initial_plastic_dissipation_j"].as_f64().unwrap();
        let dissipated = work["plastic_dissipation_j"].as_f64().unwrap();
        let supplied = work["supplied_heat_j"].as_f64().unwrap();
        assert!(initial > 0. && dissipated > 0., "{work}");
        assert!(
            (initial
                - result["drape"]["membrane_plasticity_history"]["plastic_dissipation_j"]
                    .as_f64()
                    .unwrap())
            .abs()
                < 1e-12
        );
        assert!(
            (initial + dissipated
                - motion["membrane_plasticity_history"]["plastic_dissipation_j"]
                    .as_f64()
                    .unwrap())
            .abs()
                < 1e-12
        );
        let fraction = match row["key"].as_str() {
            Some("unconverted") => 0.,
            Some("converted") => 0.8,
            other => panic!("unexpected plastic heat alternative {other:?}"),
        };
        assert!((supplied - fraction * dissipated).abs() < 1e-12);
        assert_eq!(work["material_fractions"][0]["fraction"], fraction);
        assert!(
            (supplied + work["unconverted_dissipation_j"].as_f64().unwrap() - dissipated).abs()
                < 1e-12
        );
        let balance = heat["stored_change_j"].as_f64().unwrap()
            - heat["net_boundary_energy_j"].as_f64().unwrap()
            - supplied;
        assert!(balance.abs() < 1e-9, "{heat}");
        assert!((balance - heat["balance_error_j"].as_f64().unwrap()).abs() < 1e-12);
        let coverage_balance = coverage["physical_stored_change_j"].as_f64().unwrap()
            - coverage["net_boundary_energy_j"].as_f64().unwrap()
            - supplied;
        assert!(coverage_balance.abs() < 1e-9, "{coverage}");
        assert!((coverage_balance - coverage["balance_error_j"].as_f64().unwrap()).abs() < 1e-12);
        for sample in coverage["trace"].as_array().unwrap() {
            let supplied = sample["plastic_dissipation_heat"]["supplied_heat_j"]
                .as_f64()
                .unwrap();
            let boundary = sample["inside_energy_j"].as_f64().unwrap()
                - sample["outside_energy_j"].as_f64().unwrap();
            assert!((boundary - sample["net_boundary_energy_j"].as_f64().unwrap()).abs() < 1e-12);
            assert!(
                (sample["physical_stored_change_j"].as_f64().unwrap() - boundary - supplied).abs()
                    < 1e-9
            );
        }
        if fraction == 0. {
            assert_eq!(supplied, 0.);
            assert!(
                heat["final"]["temperature_c"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|row| row
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|t| (t.as_f64().unwrap() - 20.).abs() < 1e-10))
            );
        } else {
            assert!(supplied > 0.);
        }
    }
    let by_key: BTreeMap<_, _> = simulations
        .iter()
        .map(|row| (row["key"].as_str().unwrap(), &row["evaluation"]["result"]))
        .collect();
    let cold = by_key["unconverted"];
    let warm = by_key["converted"];
    assert_eq!(cold["positions_m"], warm["positions_m"]);
    assert_eq!(
        cold["motion"]["result"]["samples"],
        warm["motion"]["result"]["samples"]
    );
    assert_ne!(
        cold["motion"]["result"]["transient_surface"]["result"]["final"]["temperature_c"],
        warm["motion"]["result"]["transient_surface"]["result"]["final"]["temperature_c"]
    );
    assert_ne!(
        cold["motion"]["result"]["transient_coverage"]["result"]["checkpoint"]["exposed_temperature_c"],
        warm["motion"]["result"]["transient_coverage"]["result"]["checkpoint"]["exposed_temperature_c"]
    );
    save(&plastic_dir.join("motion-report.json"), &heated);
    eprintln!("plastic heat replay fixture: {}", plastic_dir.display());

    // Coverage alone must request the accepted mechanical work; it cannot depend on the
    // independent-sheet consumer having enabled capture as a side effect.
    let only_dir = plastic_dir.join("coverage-only");
    std::fs::create_dir(&only_dir).unwrap();
    std::fs::write(only_dir.join("model.ftxbody"), &bytes).unwrap();
    save(&only_dir.join("body-input.json"), &body_request);
    save(&only_dir.join("pattern.json"), &plastic_pattern);
    let mut only_scenario = plastic_scenario.clone();
    only_scenario["motion"]
        .as_object_mut()
        .unwrap()
        .remove("transient_surface");
    save(&only_dir.join("scenario.json"), &only_scenario);
    let mut only_study: Value =
        serde_json::from_slice(&std::fs::read(plastic_dir.join("study.json")).unwrap()).unwrap();
    only_study["comparison"]["objectives"] = json!([
        {"metric":"transient_coverage_final_max_temperature_c","direction":"minimize"}]);
    let mut unknown = plastic_pattern["fabric"]["material"].clone();
    unknown["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("membrane_plastic_heat_fraction");
    only_study["variants"]
        .as_array_mut()
        .unwrap()
        .push(json!({"key":"unqualified",
        "changes":{"schema":"ftx-material-bindings/1","default":unknown}}));
    save(&only_dir.join("study.json"), &only_study);
    let only = run_in(
        &only_dir,
        env!("CARGO_BIN_EXE_ftx-materials"),
        &["scenario-study"],
    );
    assert_eq!(only["comparison"]["frontier"], json!(["unconverted"]));
    for row in only["simulations"].as_array().unwrap() {
        let result = &row["evaluation"]["result"];
        assert_eq!(row["evaluation"]["status"], "available", "{row}");
        assert_eq!(result["motion"]["status"], "available", "{result}");
        let motion = &result["motion"]["result"];
        if row["key"] == "unqualified" {
            assert_eq!(
                motion["transient_coverage"]["status"], "refused",
                "{motion}"
            );
            assert!(
                motion["samples"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|s| s["solve"]["converged"] == true)
            );
        } else {
            let reference = &by_key[row["key"].as_str().unwrap()]["motion"]["result"];
            assert_eq!(motion["samples"], reference["samples"]);
            let heat = &motion["transient_coverage"];
            assert_eq!(heat["status"], "available", "{heat}");
            for key in [
                "plastic_dissipation_heat",
                "physical_stored_change_j",
                "net_boundary_energy_j",
                "balance_error_j",
                "checkpoint",
            ] {
                assert_eq!(
                    heat["result"][key],
                    reference["transient_coverage"]["result"][key]
                );
            }
        }
    }
}

#[test]
fn independent_elbow_motion_replays_native_and_portable_on_the_selected_body() {
    use ftx_drape::study::fitted::{BodyRequest, FittedBody};
    use ftx_drape::study::motion;
    use ftx_wasm::materials::scenario::on_model;

    let dir = setup();
    let bytes = model_bytes_with_elbows(true, &[], true);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let accepted = receipt(&digest);
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":accepted,
        "arm_abduction_deg":35.0});
    let fitted = FittedBody::prepare(&model, &digest, &BodyRequest::read(&body).unwrap()).unwrap();
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    let study = json!({"schema":"ftx-material-study/1","variants":[{"key":"baseline",
        "changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
        "cutting":{"copies":1,"gap_mm":1.0,"edge_margin_mm":0.0,"end_margin_mm":0.0}});
    let scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000,
        "motion":{"schema":"ftx-drape-motion/1","keyframes":[
            {"time_s":0.002,"arm_abduction_deg":35.0,
                "elbow_pose":{"left_flexion_deg":0.003,"right_flexion_deg":0.001}},
            {"time_s":0.004,"arm_abduction_deg":35.0}],
            "source_pose_sampling":{"max_step_s":0.001,"max_segments":4},
            "max_step_s":0.001,"max_trials":16,"max_pairs":100000,"max_sample_vertices":10000}});
    let portable: Value = serde_json::from_str(
        &on_model(
            &model,
            &digest,
            &pattern.to_string(),
            &study.to_string(),
            &scenario.to_string(),
            &body.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    let result = &portable["simulations"][0]["evaluation"]["result"]["motion"];
    assert_eq!(result["status"], "available", "{result}");
    let result = &result["result"];
    let request: motion::Request = serde_json::from_value(scenario["motion"].clone()).unwrap();
    assert_eq!(
        result["path_sha256"],
        fitted
            .motion_path(&model, &digest, &request)
            .unwrap()
            .sha256()
    );
    assert_eq!(result["source_pose_sampling"]["generated_segments"], 4);
    assert_eq!(
        result["keyframes"][0]["elbow_pose"],
        scenario["motion"]["keyframes"][0]["elbow_pose"]
    );
    assert!(result["keyframes"][1].get("elbow_pose").is_none());
    let samples = result["samples"].as_array().unwrap();
    let bent = result["keyframes"][0]["sample_index"].as_u64().unwrap() as usize;
    let straight = result["keyframes"][1]["sample_index"].as_u64().unwrap() as usize;
    assert_ne!(
        samples[bent]["body_positions_m"],
        result["initial_sample"]["body_positions_m"]
    );
    assert_eq!(
        samples[straight]["body_positions_m"],
        result["initial_sample"]["body_positions_m"]
    );
    assert_eq!(portable["scenario"]["body_fit"]["source_fit"], accepted);
    assert_eq!(result["continuous_contact_checked"], true);
    assert_eq!(result["fit_claim"], false);

    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    for (name, value) in [
        ("pattern.json", &pattern),
        ("study.json", &study),
        ("scenario.json", &scenario),
        ("body-input.json", &body),
    ] {
        save(&dir.join(name), value);
    }
    for (binary, prefix) in [
        (
            env!("CARGO_BIN_EXE_ftx"),
            vec!["--json", "materials", "scenario-study"],
        ),
        (env!("CARGO_BIN_EXE_ftx-materials"), vec!["scenario-study"]),
    ] {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "scenario.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let native: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(native.get("result").unwrap_or(&native), &portable);
    }
    assert_eq!(read(&dir.join("body-input.json")), body);
}

#[test]
fn independent_leg_joint_motion_replays_native_and_portable_on_the_selected_body() {
    use ftx_drape::study::fitted::{BodyRequest, FittedBody};
    use ftx_drape::study::motion;
    use ftx_wasm::materials::scenario::on_model;

    let dir = setup();
    let bytes = model_bytes_with_elbows(true, &[], true);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let accepted = receipt(&digest);
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":accepted,
        "arm_abduction_deg":35.0});
    let fitted = FittedBody::prepare(&model, &digest, &BodyRequest::read(&body).unwrap()).unwrap();
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    let study = json!({"schema":"ftx-material-study/1","variants":[{"key":"baseline",
        "changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
        "cutting":{"copies":1,"gap_mm":1.0,"edge_margin_mm":0.0,"end_margin_mm":0.0}});
    let scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000,
        "motion":{"schema":"ftx-drape-motion/1","keyframes":[
            {"time_s":0.002,"arm_abduction_deg":35.0,
                "leg_joint_pose":{"left_hip_deg":-0.004,"left_knee_deg":0.006,"left_ankle_deg":-0.002,
                    "right_hip_deg":0.002,"right_knee_deg":0.003,"right_ankle_deg":0.001}},
            {"time_s":0.004,"arm_abduction_deg":35.0}],
            "source_pose_sampling":{"max_step_s":0.001,"max_segments":4},
            "max_step_s":0.001,"max_trials":16,"max_pairs":100000,"max_sample_vertices":10000}});
    let portable: Value = serde_json::from_str(
        &on_model(
            &model,
            &digest,
            &pattern.to_string(),
            &study.to_string(),
            &scenario.to_string(),
            &body.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    let result = &portable["simulations"][0]["evaluation"]["result"]["motion"];
    assert_eq!(result["status"], "available", "{result}");
    let result = &result["result"];
    let request: motion::Request = serde_json::from_value(scenario["motion"].clone()).unwrap();
    assert_eq!(
        result["path_sha256"],
        fitted
            .motion_path(&model, &digest, &request)
            .unwrap()
            .sha256()
    );
    assert_eq!(result["source_pose_sampling"]["generated_segments"], 4);
    assert_eq!(
        result["keyframes"][0]["leg_joint_pose"],
        scenario["motion"]["keyframes"][0]["leg_joint_pose"]
    );
    assert!(result["keyframes"][1].get("leg_joint_pose").is_none());
    let samples = result["samples"].as_array().unwrap();
    let posed = result["keyframes"][0]["sample_index"].as_u64().unwrap() as usize;
    let standing = result["keyframes"][1]["sample_index"].as_u64().unwrap() as usize;
    assert_ne!(
        samples[posed]["body_positions_m"],
        result["initial_sample"]["body_positions_m"]
    );
    assert_eq!(
        samples[standing]["body_positions_m"],
        result["initial_sample"]["body_positions_m"]
    );
    assert_eq!(portable["scenario"]["body_fit"]["source_fit"], accepted);
    assert_eq!(result["continuous_contact_checked"], true);
    assert_eq!(result["fit_claim"], false);

    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    for (name, value) in [
        ("pattern.json", &pattern),
        ("study.json", &study),
        ("scenario.json", &scenario),
        ("body-input.json", &body),
    ] {
        save(&dir.join(name), value);
    }
    for (binary, prefix) in [
        (
            env!("CARGO_BIN_EXE_ftx"),
            vec!["--json", "materials", "scenario-study"],
        ),
        (env!("CARGO_BIN_EXE_ftx-materials"), vec!["scenario-study"]),
    ] {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "scenario.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let native: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(native.get("result").unwrap_or(&native), &portable);
    }
    assert_eq!(read(&dir.join("body-input.json")), body);
}

#[test]
fn translated_seated_and_squat_continuation_replays_native_and_portable_with_occupied_shape() {
    occupied_root_continuation(false);
}

#[test]
fn rotated_seated_and_squat_continuation_replays_native_and_portable_with_occupied_shape() {
    occupied_root_continuation(true);
}

fn occupied_root_continuation(rotate: bool) {
    use ftx_wasm::materials::scenario::on_model;

    let dir = setup();
    let bytes = model_bytes_with_locals(true, &["buttocks-volume-incr", "hip-scale-depth-incr"]);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let mut accepted = receipt(&digest);
    accepted["solution"]["anny_parameters"]["local_changes"] = json!([0.0, 0.0]);
    let bare_seat = 3200.0 * ftx_core::det::sin_cos(std::f64::consts::PI / 16.0).0;
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":accepted,
        "arm_abduction_deg":35.0,"measurements":{"wearer":{"nappies":true},
            "fused":{"seat_over_nappy":{"value_mm":bare_seat + 60.0,"sigma_mm":5.0}}}});
    let mut pattern: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let width = std::f64::consts::TAU * 180.0;
    pattern["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    let study = json!({"schema":"ftx-material-study/1","variants":[{"key":"baseline",
        "changes":{"schema":"ftx-material-bindings/1","default":pattern["fabric"]["material"]}}],
        "cutting":{"copies":1,"gap_mm":1.0,"edge_margin_mm":0.0,"end_margin_mm":0.0}});
    let mut scenario = json!({"schema":"ftx-drape-scenario/1",
        "options":{"spacing":100.0,"sew_steps":3,"drape_steps":3,"step":0.001},
        "fit_spec":{},"max_mesh_points":4096,"max_vertex_frames":1000000,
        "motion":{"schema":"ftx-drape-motion/1","keyframes":[
            {"time_s":0.002,"arm_abduction_deg":35.0,"leg_pose":{"posture":"seated","fraction":0.0001},
                "root_translation_m":[0.00001,-0.00002,0.00003]},
            {"time_s":0.004,"arm_abduction_deg":35.0,"leg_pose":{"posture":"squat","fraction":0.0002},
                "root_translation_m":[0.00002,0.00001,-0.00001]},
            {"time_s":0.006,"arm_abduction_deg":35.0,"root_translation_m":[0.0,0.0,0.0]},
            {"time_s":0.008,"arm_abduction_deg":35.0}],
            "max_step_s":0.001,"max_trials":16,"max_pairs":100000,"max_sample_vertices":10000}});
    if rotate {
        for (i, rotation) in [[0.0, 0.0, 0.0001], [0.0, -0.0001, 0.0], [0.0, 0.0, 0.0]]
            .into_iter()
            .enumerate()
        {
            scenario["motion"]["keyframes"][i]["root_rotation_rad"] = json!(rotation);
        }
    }
    let portable: Value = serde_json::from_str(
        &on_model(
            &model,
            &digest,
            &pattern.to_string(),
            &study.to_string(),
            &scenario.to_string(),
            &body.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    for (name, value) in [
        ("pattern.json", &pattern),
        ("study.json", &study),
        ("scenario.json", &scenario),
        ("body-input.json", &body),
    ] {
        save(&dir.join(name), value);
    }
    for (binary, prefix) in [
        (
            env!("CARGO_BIN_EXE_ftx"),
            vec!["--json", "materials", "scenario-study"],
        ),
        (env!("CARGO_BIN_EXE_ftx-materials"), vec!["scenario-study"]),
    ] {
        let output = Command::new(binary)
            .current_dir(&dir)
            .args(prefix)
            .args([
                "pattern.json",
                "study.json",
                "scenario.json",
                "body-input.json",
                "model.ftxbody",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} / {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let native: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(native.get("result").unwrap_or(&native), &portable);
    }
    let selected = &portable["scenario"]["body_fit"];
    assert_eq!(selected["source_fit"], accepted);
    assert_eq!(
        selected["shape_parameters"],
        accepted["solution"]["anny_parameters"]
    );
    assert!(
        (selected["nappy_occupancy"]["achieved_seat_mm"]
            .as_f64()
            .unwrap()
            - bare_seat
            - 60.0)
            .abs()
            < 1e-8
    );
    assert_ne!(selected["shape_sha256"], selected["occupied_shape_sha256"]);
    let motion = &portable["simulations"][0]["evaluation"]["result"]["motion"];
    assert_eq!(motion["status"], "available", "{motion}");
    let motion = &motion["result"];
    let samples = motion["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 8);
    assert_ne!(
        samples[1]["body_positions_m"],
        motion["initial_sample"]["body_positions_m"]
    );
    assert_ne!(
        samples[1]["body_positions_m"],
        samples[3]["body_positions_m"]
    );
    assert_eq!(
        samples[5]["body_positions_m"],
        motion["initial_sample"]["body_positions_m"]
    );
    assert_eq!(
        samples[7]["body_positions_m"],
        motion["initial_sample"]["body_positions_m"]
    );
    for i in 0..2 {
        assert_eq!(
            motion["keyframes"][i]["leg_pose"],
            scenario["motion"]["keyframes"][i]["leg_pose"]
        );
    }
    for i in 0..3 {
        assert_eq!(
            motion["keyframes"][i]["root_translation_m"],
            scenario["motion"]["keyframes"][i]["root_translation_m"]
        );
    }
    for i in 0..4 {
        assert_eq!(
            motion["keyframes"][i].get("root_rotation_rad"),
            scenario["motion"]["keyframes"][i].get("root_rotation_rad")
        );
    }
    assert!(motion["keyframes"][2].get("leg_pose").is_none());
    assert!(motion["keyframes"][3].get("root_translation_m").is_none());
    assert_eq!(motion["continuous_contact_checked"], true);
    assert_eq!(motion["physical_validation_claim"], false);
    assert_eq!(read(&dir.join("body-input.json")), body);
    assert_eq!(std::fs::read(dir.join("model.ftxbody")).unwrap(), bytes);
}

#[test]
fn portable_fold_and_round_viewer_demote_unqualified_tightness_in_report_and_html() {
    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let accepted = receipt(&digest);
    let accepted_raw = serde_json::to_string_pretty(&accepted).unwrap();
    let params = model.params(ftx_body::Phenotype {
        gender: 1.0,
        age: ftx_body::age_parameter_for_years(2.5),
        height: 0.6,
        ..Default::default()
    });
    let rest = model.rest(&params).unwrap();
    let posed = model
        .pose(
            &rest,
            &ftx_body::pose_deltas(&model, &rest, &ftx_body::Pose::drape(), 1.0).unwrap(),
        )
        .unwrap();
    let skin = ftx_body::clothing_skin(&model, &posed.vertices).unwrap();
    let frames = ftx_body::BodyFrames::new(&model, &posed).unwrap();
    let torso = frames.torso.origin / 1000.0;
    let girth_mm = ftx_body::tape::girth(
        &skin.vertices,
        &skin.triangles,
        torso.z + 0.010,
        [torso.x, torso.y],
    )
    .unwrap()
        * 1000.0;
    let mut tight_pat: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-scenario-pattern.json"
    ))
    .unwrap();
    let band_width = (girth_mm * 0.95).round();
    tight_pat["pieces"][0]["vertices"]["b"][0] = json!(band_width);
    tight_pat["pieces"][0]["vertices"]["c"][0] = json!(band_width);
    tight_pat["pieces"][0]["placement"]["radius_mm"] =
        json!(girth_mm / std::f64::consts::TAU + 5.0);
    tight_pat["pieces"][0]["placement"]["x0"] = json!(band_width / 2.0);
    let fit_spec = json!({
        "schema": "fabric-fit/1",
        "points": [{
            "id": "waist_band",
            "kind": "girth",
            "instances": ["band"],
            "landmark": "waist",
            "body": "waist",
            "target_mm": [-50, 0, 50]
        }]
    });
    let measurements = json!({
        "schema": "fabric-measurements/1",
        "wearer": {"age_months": 30, "sex": "F", "stature_mm": 1300.0},
        "taken_on": "2026-10-01",
        "records": [
            {"name": "stature", "value_mm": 1300.0, "sigma_mm": 5.0, "provenance": "MEASURED_TAPE"},
            {"name": "chest", "value_mm": girth_mm, "sigma_mm": 2.0, "provenance": "MEASURED_TAPE"},
            {"name": "waist", "value_mm": girth_mm, "sigma_mm": 2.0, "provenance": "MEASURED_TAPE"}
        ],
        "fused": {
            "stature": {"value_mm": 1300.0, "sigma_mm": 5.0},
            "chest": {"value_mm": girth_mm, "sigma_mm": 2.0},
            "waist": {"value_mm": girth_mm, "sigma_mm": 2.0}
        }
    });
    let source = ftx_wasm::fold::BodyFitSource {
        model_sha256: &digest,
        report: &accepted_raw,
        arm_deg: 35.0,
    };
    let portable = ftx_wasm::fold::fold_up_configured(
        &model,
        &tight_pat,
        &measurements,
        &fit_spec,
        ftx_wasm::fold::FoldSettings::default(),
        Some(&source),
        |_| {},
    )
    .unwrap();
    let tight_flags = portable.report["tightness_gating"].as_array().unwrap();
    assert!(
        !tight_flags.is_empty(),
        "tight band should emit tightness_gating: {}",
        portable.report
    );
    let tight_flag = tight_flags[0].as_str().unwrap();
    assert_eq!(portable.report["tightness_qualified"], false);
    assert_eq!(portable.report["collider_tightness_qualified"], false);
    assert!(
        !portable.report["gating"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(tight_flag)),
        "browser fold-up must demote unqualified tightness from gating: {}",
        portable.report
    );
    let viewer_payload = |html: &str| -> Value {
        let (_, rest) = html.split_once("\nconst D = ").unwrap();
        let (escaped, _) = rest.split_once(";\nconst $ = ").unwrap();
        serde_json::from_str(&escaped.replace("<\\/", "</")).unwrap()
    };
    let p_view = viewer_payload(&portable.viewer);
    assert_eq!(p_view["report"]["gating"], portable.report["gating"]);
    assert!(
        p_view["report"]["advisory"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(tight_flag)),
        "browser fold_viewer.html must list demoted tightness in advisory: {}",
        p_view["report"]
    );

    // Native round without qualify.json must also sync rounds/001/sim/fold_viewer.html with sim_report.json.
    let dir = setup();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    save(&dir.join("accepted.json"), &accepted);
    save(&dir.join("tight.json"), &tight_pat);
    save(&dir.join("fit.json"), &fit_spec);
    save(&dir.join("m.json"), &measurements);
    let round = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(&dir)
        .args([
            "round",
            "ws",
            "--measurements",
            "m.json",
            "--pattern",
            "tight.json",
            "--fit",
            "fit.json",
            "--sim",
            "--body-fit",
            "accepted.json",
            "--model",
            "model.ftxbody",
            "--as-of",
            "2026-10-15",
            "--json",
        ])
        .output()
        .unwrap();
    let round_out = String::from_utf8_lossy(&round.stdout);
    assert!(
        matches!(round.status.code(), Some(0 | 2)),
        "{}\n{}",
        String::from_utf8_lossy(&round.stderr),
        round_out
    );
    let r0 = read(&dir.join("ws/rounds/000/sim/sim_report.json"));
    assert_eq!(r0["tightness_qualified"], false);
    assert!(
        !r0["gating"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(tight_flag))
    );
    assert!(
        r0["advisory"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(tight_flag))
    );
    let r0_html = std::fs::read_to_string(dir.join("ws/rounds/000/sim/fold_viewer.html")).unwrap();
    let r0_view = viewer_payload(&r0_html);
    assert_eq!(r0_view["report"]["gating"], r0["gating"]);
    assert_eq!(r0_view["report"]["advisory"], r0["advisory"]);
}
