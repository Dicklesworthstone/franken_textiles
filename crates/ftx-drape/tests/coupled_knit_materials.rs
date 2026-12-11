//! Explicit synthetic knit records through the ordinary sewn-garment and motion paths.
//! These tests establish software binding and transactional behavior, not physical calibration.
use ftx_core::receipt::sha256_hex;
use ftx_core::{RefusalCode, Vec3};
use ftx_drape::liquid_mass::{Qualification, bind};
use ftx_drape::material::resolve;
use ftx_drape::motion::{MotionOptions, advance_body};
use ftx_drape::run::{DrapeBody, DrapeOptions, DrapeRun, drape};
use ftx_drape::scene::PartFrames;
use ftx_drape::{Body, PartFrame, Solver, TimeIntegrator};
use ftx_pattern::Pattern;
use ftx_pattern::material_bending::NORMAL_MODEL;
use ftx_pattern::material_catalog::Selection;
use ftx_pattern::materials::Form;
use serde_json::{Value, json};

fn selection() -> Selection {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap()
}

fn wet_selection() -> Selection {
    let mut selected = selection();
    let record = selected.record.as_mut().unwrap();
    record.structure.insert(
        "mechanical_mass_model".into(),
        ftx_pattern::material_mass::RETAINED_LIQUID_MODEL.into(),
    );
    let conditions = std::collections::BTreeMap::from([
        ("specimen".into(), "synthetic-knit-coupon".into()),
        ("specimen_id".into(), "synthetic-knit-coupon".into()),
        ("conditioning".into(), "synthetic closed wet state".into()),
        ("retained_liquid_kg_m2".into(), "0.1".into()),
    ]);
    for quantity in record.properties.values_mut() {
        quantity.conditions = conditions.clone();
    }
    let response = record.knit_response.as_mut().unwrap();
    response.membrane.conditions = conditions.clone();
    response.bending.as_mut().unwrap().conditions = conditions.clone();
    response.hysteresis.as_mut().unwrap().conditions = conditions;
    let dry = record.properties.get_mut("areal_density").unwrap();
    dry.conditions.insert(
        "reference_area_basis".into(),
        "dry_textile_reference_area".into(),
    );
    dry.conditions.insert(
        "mass_basis".into(),
        "dry_textile_excluding_retained_liquid".into(),
    );
    dry.bounds = Some([0.19, 0.21]);
    let mut liquid = dry.clone();
    liquid.value = 0.1;
    liquid.bounds = Some([0.09, 0.11]);
    liquid.method = "Independent synthetic retained liquid; no measured wet-knit claim".into();
    liquid
        .conditions
        .insert("mass_basis".into(), "additional_retained_liquid".into());
    liquid.conditions.insert(
        "retention_basis".into(),
        "closed_co_moving_no_exchange".into(),
    );
    liquid.conditions.insert(
        "qualification".into(),
        "Synthetic fixed co-moving liquid retained on reference area".into(),
    );
    record
        .properties
        .insert("retained_liquid_areal_density".into(), liquid);
    selected
}

fn lining() -> Selection {
    let mut selected = selection();
    selected.id = "synthetic-woven-lining".into();
    let record = selected.record.as_mut().unwrap();
    record.id = selected.id.clone();
    record.name = "Synthetic woven lining with ordinary tensor bending".into();
    record.form = Form::Woven;
    record.knit_response = None;
    record
        .structure
        .insert("bending_model".into(), NORMAL_MODEL.into());
    let template = record.properties["bending_rigidity"].clone();
    for (key, value, unit) in [
        ("warp_stiffness", 1000.0, "N/m"),
        ("weft_stiffness", 500.0, "N/m"),
        ("poisson_warp_weft", 0.1, "1"),
        ("shear_stiffness", 200.0, "N/m"),
        ("bending_warp", 0.00004, "N*m"),
        ("bending_weft", 0.00002, "N*m"),
        ("bending_coupling", 0.000004, "N*m"),
        ("bending_twist", 0.00001, "N*m"),
    ] {
        let mut quantity = template.clone();
        quantity.value = value;
        quantity.unit = unit.into();
        quantity.method = "Explicit synthetic lining coefficient, not measured data".into();
        record.properties.insert(key.into(), quantity);
    }
    selected
}

struct SyntheticBody;

impl PartFrames for SyntheticBody {
    fn frame(&self, _: &str) -> Option<PartFrame> {
        Some(PartFrame {
            origin: Vec3::ZERO,
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        })
    }

    fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
        Some(40.0)
    }

    fn section_radius(&self, _: &str, _: f64) -> f64 {
        30.0
    }
}

fn pattern() -> Pattern {
    let width = 40.0 * std::f64::consts::PI;
    let mut pieces: Vec<Value> = ["front", "back"]
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            json!({
                "id": id, "cut": {"qty": 1},
                "vertices": {"a":[0,0], "b":[width,0], "c":[width,40], "d":[0,40]},
                "edges": [
                    {"id":"bottom", "from":"a", "to":"b"},
                    {"id":"right", "from":"b", "to":"c"},
                    {"id":"top", "from":"c", "to":"d"},
                    {"id":"left", "from":"d", "to":"a"}
                ],
                "grain": [[0,0],[0,40]],
                "placement": {
                    "part":"torso", "radius_mm":40, "x0":width/2.0, "theta_deg":180*i
                }
            })
        })
        .collect();
    pieces[1]["fabric"] = json!({"material":lining()});
    Pattern::new(json!({
        "schema":"fabric-pattern/1", "units":"mm",
        "fabric":{"material":selection()},
        "pieces":pieces,
        "seams":[
            {"id":"join1","a":"front/right","b":"back/left"},
            {"id":"join2","a":"back/right","b":"front/left"}
        ]
    }))
}

fn sewn_run() -> DrapeRun {
    sewn_pattern_run(pattern())
}

fn sewn_pattern_run(pattern: Pattern) -> DrapeRun {
    let surface = Body::new(
        vec![
            Vec3::new(-1.0, -1.0, -1.0),
            Vec3::new(1.0, -1.0, -1.0),
            Vec3::new(0.0, 1.0, -1.0),
        ],
        vec![[0, 1, 2]],
        0.1,
    )
    .unwrap();
    let body = DrapeBody {
        frames: &SyntheticBody,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    drape(
        &pattern,
        &json!({}),
        &body,
        &DrapeOptions {
            spacing: 12.0,
            sew_steps: 3,
            drape_steps: 3,
            step: 0.0001,
            ..DrapeOptions::default()
        },
        |_| {},
    )
    .unwrap()
}

fn liquid_qualification(run: &DrapeRun) -> Qualification {
    let bindings: serde_json::Map<String, Value> = run.report["material"]["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|piece| {
            (
                piece["piece_id"].as_str().unwrap().to_owned(),
                json!({
                    "material_sha256":piece["record_sha256"],
                    "maximum_liquid_loading_kg_m2":0.2,"temperature_range_c":[0.0,50.0]
                }),
            )
        })
        .collect();
    serde_json::from_value(json!({
        "schema":"ftx-evaporating-liquid-mechanics/1",
        "model":"co_moving_evaporation_frozen_mechanics/1",
        "material_report_sha256":sha256_hex(&serde_json::to_vec(&run.report["material"]).unwrap()),
        "bindings":bindings,
        "source":{"reference":"test:changing-liquid-knit","accessed_on":"2026-12-11",
            "note":"Synthetic invariant mixed-sheet mechanics, no measured wet-knit claim"},
        "evidence":"estimate","allow_estimates":true,
        "method":"Independent synthetic liquid retention and invariant-law closure",
        "qualification":"Exact membrane, bending, yarn-slip and contact laws apply over [0,0.2] kg/m2 and [0,50] C"
    }))
    .unwrap()
}

#[test]
fn changing_liquid_retains_mixed_knit_mechanics_momentum_and_accepted_history() {
    let mut run = sewn_run();
    let original = run.scene.solver.clone();
    let qualification = liquid_qualification(&run);
    let initial: Vec<_> = original
        .model
        .membranes
        .iter()
        .zip(&run.scene.triangle_owner)
        .map(|(element, &owner)| {
            element.area
                * if run.scene.mesh.instances[owner] == "front" {
                    0.1
                } else {
                    0.05
                }
        })
        .collect();
    let temperatures = vec![vec![20.0]; initial.len()];
    let before_history = original.knit_hysteresis_report().unwrap();
    bind(&mut run, &qualification, &initial, &temperatures).unwrap();
    let solver = &mut run.scene.solver;
    assert_eq!(solver.x, original.x);
    assert_eq!(solver.v, original.v);
    assert_eq!(solver.knit_hysteresis_report().unwrap(), before_history);
    let expected_mass = |water: &[f64]| {
        let mut mass = original.model.mass.clone();
        for (element, water) in original.model.membranes.iter().zip(water) {
            for vertex in element.v {
                mass[vertex] += water / 3.0;
            }
        }
        mass
    };
    assert_eq!(solver.model.mass, expected_mass(&initial));
    let prior_mass = solver.model.mass.clone();
    let remaining: Vec<_> = initial.iter().map(|mass| mass * 0.5).collect();
    let ledger = solver.evaporate_liquid(&remaining, &temperatures).unwrap();
    assert_eq!(solver.model.mass, expected_mass(&remaining));
    assert_eq!(solver.x, original.x);
    assert_eq!(solver.v, original.v);
    assert_eq!(solver.knit_hysteresis_report().unwrap(), before_history);
    let mut exported_momentum = Vec3::ZERO;
    let mut exported_kinetic = 0.0;
    let mut exported_gravitational = 0.0;
    for (vertex, (before, after)) in prior_mass.iter().zip(&solver.model.mass).enumerate() {
        let removed = before - after;
        exported_momentum += original.v[vertex] * removed;
        exported_kinetic += 0.5 * removed * original.v[vertex].norm2();
        exported_gravitational -= removed * original.gravity.dot(original.x[vertex]);
    }
    assert!((ledger.exported_momentum_kg_m_s - exported_momentum).norm() < 1e-15);
    assert!((ledger.exported_kinetic_energy_j - exported_kinetic).abs() < 1e-15);
    assert!((ledger.exported_gravitational_energy_j - exported_gravitational).abs() < 1e-15);
    assert!(ledger.mass_balance_residual_kg.abs() < 1e-15);
    let before = format!("{solver:?}");
    assert!(
        solver
            .evaporate_liquid(&remaining, &vec![vec![51.0]; remaining.len()])
            .is_err()
    );
    assert_eq!(format!("{solver:?}"), before);

    let target = solver.contact.as_ref().unwrap().body.vertices.clone();
    let options = MotionOptions {
        max_step_s: 0.0001,
        ..MotionOptions::default()
    };
    let moved = advance_body(solver, &target, 0.0002, options).unwrap();
    let accepted = solver.knit_hysteresis_report().unwrap().unwrap();
    assert_eq!(
        accepted["accepted_steps"].as_u64().unwrap(),
        before_history.unwrap()["accepted_steps"].as_u64().unwrap() + moved.samples.len() as u64
    );
    for i in 0..original.model.membranes.len() {
        assert_eq!(
            solver.model.coupled_knit_membrane(i),
            original.model.coupled_knit_membrane(i)
        );
    }
    for i in 0..original.model.panel_bending_patches().len() {
        assert_eq!(
            solver.model.panel_knit_bending(i),
            original.model.panel_knit_bending(i)
        );
    }
    solver.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.8 };
    let before = format!("{solver:?}");
    assert!(solver.step(0.0001).is_err());
    assert_eq!(format!("{solver:?}"), before);
    solver.integrator = TimeIntegrator::ImplicitEuler;
    let max_newton = solver.max_newton;
    solver.max_newton = 0;
    let before = format!("{solver:?}");
    assert!(
        advance_body(
            solver,
            &target,
            0.0001,
            MotionOptions {
                max_trials: 1,
                ..options
            }
        )
        .is_err()
    );
    assert_eq!(format!("{solver:?}"), before);
    solver.max_newton = max_newton;
    let mut replay = solver.clone();
    advance_body(solver, &target, 0.0001, options).unwrap();
    advance_body(&mut replay, &target, 0.0001, options).unwrap();
    assert_eq!(solver.x, replay.x);
    assert_eq!(solver.v, replay.v);
    assert_eq!(
        solver.knit_hysteresis_report().unwrap(),
        replay.knit_hysteresis_report().unwrap()
    );
    assert_eq!(
        serde_json::to_value(solver.liquid_mass_report().unwrap()).unwrap(),
        serde_json::to_value(replay.liquid_mass_report().unwrap()).unwrap()
    );

    // Admitting zero water must retain the exact ordinary dry trajectory and play updates.
    run.scene.solver = original.clone();
    bind(
        &mut run,
        &qualification,
        &vec![0.0; initial.len()],
        &temperatures,
    )
    .unwrap();
    let mut dry = original;
    advance_body(&mut dry, &target, 0.0002, options).unwrap();
    advance_body(&mut run.scene.solver, &target, 0.0002, options).unwrap();
    assert_eq!(run.scene.solver.x, dry.x);
    assert_eq!(run.scene.solver.v, dry.v);
    assert_eq!(
        run.scene.solver.knit_hysteresis_report().unwrap(),
        dry.knit_hysteresis_report().unwrap()
    );
}

#[test]
fn changing_liquid_refuses_substituted_knit_sources_and_loading_atomically() {
    let mut run = sewn_run();
    let qualification = liquid_qualification(&run);
    let original = run.scene.solver.clone();
    let n = original.model.membranes.len();
    let initial: Vec<_> = original
        .model
        .membranes
        .iter()
        .map(|element| element.area * 0.1)
        .collect();
    let temperatures = vec![vec![20.0]; n];
    for mutation in 0..7 {
        run.scene.solver = original.clone();
        let solver = &mut run.scene.solver;
        match mutation {
            0 | 1 => {
                let laws: Vec<_> = (0..n)
                    .map(|i| {
                        solver
                            .model
                            .coupled_knit_membrane(i)
                            .copied()
                            .and_then(|mut law| {
                                law.c1111 *= 1.1;
                                (mutation == 0).then_some(law)
                            })
                    })
                    .collect();
                solver.model.set_coupled_knit_membranes(&laws).unwrap();
            }
            2 => solver
                .model
                .apply_knit_panel_zone_multipliers(&vec![1.1; n])
                .unwrap(),
            3 => {
                let domain =
                    ftx_pattern::material_response::StrainDomain::new([[-0.5, 0.5]; 3]).unwrap();
                solver
                    .model
                    .set_membrane_domains(&vec![Some(domain); n])
                    .unwrap();
            }
            4..=6 => {
                let mut fresh = Solver::new(
                    original.model.clone(),
                    original.x.clone(),
                    &vec![[false; 3]; original.x.len()],
                    original.gravity,
                );
                fresh.contact = original.contact.clone();
                if mutation != 4 {
                    let mut bank: ftx_drape::knit::KnitHysteresisBank = serde_json::from_value(
                        json!(selection())["record"]["knit_response"]["hysteresis"]["parameters"]
                            .clone(),
                    )
                    .unwrap();
                    if mutation == 5 {
                        bank.weights[0] *= 1.1;
                    }
                    let laws: Vec<_> = (0..n)
                        .map(|i| {
                            (mutation == 6 || original.model.coupled_knit_membrane(i).is_some())
                                .then(|| bank.clone())
                        })
                        .collect();
                    fresh = fresh.with_knit_hysteresis(&laws).unwrap();
                }
                *solver = fresh;
            }
            _ => unreachable!(),
        }
        let before = format!("{:?}", run.scene.solver);
        assert!(
            bind(&mut run, &qualification, &initial, &temperatures).is_err(),
            "mutation {mutation}"
        );
        assert_eq!(format!("{:?}", run.scene.solver), before);
    }
    run.scene.solver = original;
    let before = format!("{:?}", run.scene.solver);
    for (masses, temperatures) in [
        (
            initial.iter().map(|mass| mass * 3.0).collect::<Vec<_>>(),
            temperatures.clone(),
        ),
        (initial.clone(), vec![vec![51.0]; n]),
    ] {
        assert!(bind(&mut run, &qualification, &masses, &temperatures).is_err());
        assert_eq!(format!("{:?}", run.scene.solver), before);
    }
}

#[test]
fn fixed_liquid_knit_mass_follows_sewn_ownership_gravity_inertia_and_motion() {
    let dry = sewn_run();
    let mut input = pattern().raw().clone();
    input["fabric"]["material"] = json!(wet_selection());
    let wet = sewn_pattern_run(Pattern::new(input));
    assert_eq!(dry.scene.mesh.faces, wet.scene.mesh.faces);
    assert_eq!(dry.scene.weld, wet.scene.weld);
    let mut expected = dry.scene.solver.model.mass.clone();
    for (element, &owner) in wet
        .scene
        .solver
        .model
        .membranes
        .iter()
        .zip(&wet.scene.triangle_owner)
    {
        if wet.scene.mesh.instances[owner] == "front" {
            for vertex in element.v {
                expected[vertex] += 0.1 * element.area / 3.0;
            }
        }
    }
    for (&actual, expected) in wet.scene.solver.model.mass.iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-17);
    }
    let material = wet.report["material"]["records"]
        .as_object()
        .unwrap()
        .values()
        .find(|record| record.get("retained_liquid_mass").is_some())
        .unwrap();
    let mass = &material["retained_liquid_mass"]["mass"];
    assert_eq!(mass["dry_textile_kg_m2"], 0.2);
    assert_eq!(mass["retained_liquid_kg_m2"], 0.1);
    assert_eq!(mass["reported_total_bounds_kg_m2"], json!([0.28, 0.32]));
    assert!(material.get("knit_response").is_some());

    // Identical geometry and law isolate weight from stiffness and history. Internal forces
    // are the same, so the support-reaction change is exactly the added nodal liquid weight.
    let positions = dry.scene.solver.x.clone();
    let fixed = vec![[true; 3]; positions.len()];
    let gravity = Vec3::new(0.0, 0.0, -9.81);
    let dry_static = Solver::new(dry.scene.solver.model, positions.clone(), &fixed, gravity);
    let wet_static = Solver::new(
        wet.scene.solver.model.clone(),
        positions.clone(),
        &fixed,
        gravity,
    );
    for (vertex, (a, b)) in dry_static
        .nodal_reactions()
        .iter()
        .zip(wet_static.nodal_reactions())
        .enumerate()
    {
        let delta = (wet_static.model.mass[vertex] - dry_static.model.mass[vertex]) * 9.81;
        assert!((b.z - a.z - delta).abs() < 1e-12);
    }
    let mut disturbed = positions;
    disturbed[0].z += 0.0002;
    let mut fixed = fixed;
    fixed[0][2] = false;
    let mut dynamic = Solver::new(wet_static.model, disturbed.clone(), &fixed, Vec3::ZERO);
    dynamic.tol = 1e-10;
    dynamic.step(0.001).unwrap();
    let inertia = dynamic.model.mass[0] * (dynamic.x[0].z - disturbed[0].z) / 1e-6;
    assert!((dynamic.checked_elastic_forces().unwrap()[0].z - inertia).abs() < 1e-7);

    let mut moving = wet.scene.solver;
    let mass = moving.model.mass.clone();
    let before = moving.knit_hysteresis_report().unwrap().unwrap();
    let target = moving.contact.as_ref().unwrap().body.vertices.clone();
    let motion = advance_body(
        &mut moving,
        &target,
        0.0002,
        MotionOptions {
            max_step_s: 0.0001,
            ..MotionOptions::default()
        },
    )
    .unwrap();
    assert_eq!(moving.model.mass, mass);
    assert_eq!(
        moving.knit_hysteresis_report().unwrap().unwrap()["accepted_steps"],
        before["accepted_steps"].as_u64().unwrap() + motion.samples.len() as u64
    );
}

#[test]
fn fixed_liquid_knit_refuses_stale_constitutive_and_contact_sources() {
    let resolve_selected = |selection| {
        resolve(
            &Pattern::new(json!({"fabric":{"material":selection}})),
            &DrapeOptions::default(),
        )
    };
    let wet = wet_selection();
    assert!(resolve_selected(wet.clone()).is_ok());
    for component in ["membrane", "bending", "hysteresis", "friction_skin"] {
        let mut stale = wet.clone();
        let record = stale.record.as_mut().unwrap();
        let response = record.knit_response.as_mut().unwrap();
        let conditions = match component {
            "membrane" => &mut response.membrane.conditions,
            "bending" => &mut response.bending.as_mut().unwrap().conditions,
            "hysteresis" => &mut response.hysteresis.as_mut().unwrap().conditions,
            _ => &mut record.properties.get_mut(component).unwrap().conditions,
        };
        conditions.insert("retained_liquid_kg_m2".into(), "0".into());
        let refusal = resolve_selected(stale).err().unwrap();
        assert!(
            refusal.message.contains("wet mechanics"),
            "{component}: {refusal:?}"
        );
    }
    let mut denied = wet;
    denied.allow_estimates = false;
    assert!(resolve_selected(denied).is_err());
}

#[test]
fn ordinary_sewn_scene_preserves_knit_and_woven_triangle_and_patch_ownership() {
    let run = sewn_run();
    let model = &run.scene.solver.model;
    assert_eq!(run.report["material"]["coupled_knit_piece_count"], 1);
    assert_eq!(
        run.report["material"]["asymmetric_knit_bending_piece_count"],
        1
    );
    assert_eq!(run.report["material"]["knit_hysteresis_piece_count"], 1);
    assert_eq!(run.report["material"]["fit_claim"], false);
    let is_knit =
        |triangle: usize| run.scene.mesh.instances[run.scene.triangle_owner[triangle]] == "front";
    let mut knit_count = 0;
    let mut woven_count = 0;
    for triangle in 0..model.membranes.len() {
        assert_eq!(
            model.coupled_knit_membrane(triangle).is_some(),
            is_knit(triangle)
        );
        if is_knit(triangle) {
            knit_count += 1;
        } else {
            woven_count += 1;
        }
    }
    assert!(knit_count > 0 && woven_count > 0);
    assert_eq!(model.panel_bending_patches().len(), model.membranes.len());
    for (patch, &triangle) in model.panel_bending_triangles().iter().enumerate() {
        assert_eq!(model.panel_knit_bending(patch).is_some(), is_knit(triangle));
    }
    assert!(
        model
            .hinges
            .iter()
            .enumerate()
            .any(|(i, _)| model.hinge_rigidity(i) > 0.0),
        "separate scalar seam hinges must remain active"
    );
    let history = run.scene.solver.knit_hysteresis_report().unwrap().unwrap();
    assert_eq!(history["accepted_steps"], 6);
    let elements = history["elements"].as_array().unwrap();
    assert_eq!(elements.len(), knit_count);
    for entry in elements {
        assert!(is_knit(entry["triangle"].as_u64().unwrap() as usize));
    }

    // Exercise the ordinary report consumer on this actual mixed-material sewn state.
    // Missing optical observations must remain unavailable, and model indicators must not
    // become claims of physical knitting, a complete assessment, machine permission or fit.
    let selected: Vec<_> = (0..model.membranes.len()).filter(|&i| is_knit(i)).collect();
    let knit_report = &run.report["knit_shell"];
    assert_eq!(knit_report["material_triangles"], json!(selected));
    assert_eq!(knit_report["asymmetric_bending_patches"], knit_count);
    assert_eq!(knit_report["hysteresis"], history);
    assert_eq!(
        knit_report["unavailable_assessments"],
        json!(["rib_transition_snap", "pore_grin_through"])
    );
    for claim in [
        "complete_knit_assessment",
        "hardware_execution_authorized",
        "physical_knitting_validated",
        "fit_claimed",
    ] {
        assert_eq!(knit_report[claim], false);
    }
    assert_eq!(run.report["panel_bending"]["model"], "per_patch");
    assert_eq!(
        run.report["panel_bending"]["models"],
        json!(["asymmetric_knit", NORMAL_MODEL])
    );
    let minimum_margin = selected.iter().fold(1.0_f64, |margin, &i| {
        let strain = model.membranes[i].strain(&run.scene.solver.x);
        let law = model.coupled_knit_membrane(i).unwrap();
        margin.min(
            1.0 - (strain[0] / law.e1_jam).powi(2)
                - (strain[1] / law.e2_jam).powi(2)
                - (strain[2] / law.gamma_jam).powi(2),
        )
    });
    assert!(
        (knit_report["minimum_physical_jamming_margin"]
            .as_f64()
            .unwrap()
            - minimum_margin)
            .abs()
            < 1e-12
    );
    let curvature_indicator = knit_report["maximum_curvature_indicator_rad"]
        .as_f64()
        .unwrap();
    assert!(curvature_indicator.is_finite() && curvature_indicator >= 0.0);
    let flags = knit_report["flags"].as_array().unwrap();
    for (flag, active) in [
        ("knit_jamming", minimum_margin < 0.05),
        ("knit_edge_curl", curvature_indicator > 0.35),
        (
            "knit_hysteresis_drift",
            history["max_backstrain"].as_f64().unwrap() > 0.02,
        ),
    ] {
        assert_eq!(flags.contains(&json!(flag)), active);
        if active {
            assert!(
                run.report["flags"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(flag))
            );
            assert!(
                run.report["gating"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(flag))
            );
        }
    }
    assert!(flags.iter().all(|flag| {
        matches!(
            flag.as_str(),
            Some("knit_jamming" | "knit_edge_curl" | "knit_hysteresis_drift")
        )
    }));

    // Removing only the actually bound coupled field changes nonlinear energy while preserving
    // the admitted origin tensor, mass, topology and both bending fields.
    let stretched: Vec<_> = run.scene.solver.x.iter().map(|p| *p * 1.1).collect();
    model.check_membrane_domains(&stretched).unwrap();
    let mut linear = model.clone();
    linear
        .set_coupled_knit_membranes(&vec![None; model.membranes.len()])
        .unwrap();
    assert_eq!(linear.mass, model.mass);
    assert!(model.elastic_energy(&stretched) > linear.elastic_energy(&stretched) + 1e-8);
    let jammed: Vec<_> = run.scene.solver.x.iter().map(|p| *p * 4.0).collect();
    assert_eq!(
        model.check_membrane_domains(&jammed).unwrap_err().code,
        RefusalCode::OutOfRange
    );
}

#[test]
fn ordinary_knit_history_continues_through_motion_and_rejected_requests_are_atomic() {
    let mut solver = sewn_run().scene.solver;
    let initial = solver.knit_hysteresis_report().unwrap().unwrap();
    let target = solver.contact.as_ref().unwrap().body.vertices.clone();
    let options = MotionOptions {
        max_step_s: 0.0001,
        max_trials: 16,
        ..MotionOptions::default()
    };
    let moved = advance_body(&mut solver, &target, 0.0002, options).unwrap();
    let accepted = solver.knit_hysteresis_report().unwrap().unwrap();
    assert_eq!(
        accepted["accepted_steps"].as_u64().unwrap(),
        initial["accepted_steps"].as_u64().unwrap() + moved.samples.len() as u64
    );
    assert!(
        accepted["dissipated_work_j"].as_f64().unwrap()
            >= initial["dissipated_work_j"].as_f64().unwrap()
    );

    let max_newton = solver.max_newton;
    solver.max_newton = 0;
    let before = format!("{solver:?}");
    assert!(
        advance_body(
            &mut solver,
            &target,
            0.0001,
            MotionOptions {
                max_trials: 1,
                ..options
            },
        )
        .is_err()
    );
    assert_eq!(format!("{solver:?}"), before);
    assert_eq!(solver.knit_hysteresis_report().unwrap().unwrap(), accepted);
    solver.max_newton = max_newton;
    let mut replay = solver.clone();
    advance_body(&mut solver, &target, 0.0001, options).unwrap();
    advance_body(&mut replay, &target, 0.0001, options).unwrap();
    assert_eq!(solver.x, replay.x);
    assert_eq!(solver.v, replay.v);
    assert_eq!(
        solver.knit_hysteresis_report().unwrap(),
        replay.knit_hysteresis_report().unwrap()
    );
    assert!(solver.static_solve().is_err());

    solver
        .model
        .set_coupled_knit_membranes(&vec![None; solver.model.membranes.len()])
        .unwrap();
    assert!(solver.knit_hysteresis_report().is_err());
    assert!(solver.step(0.0001).is_err());
}

#[test]
fn shared_material_admission_requires_evidence_and_refuses_unsupported_knit_options() {
    let selected = selection();
    let input = |selected: Selection| Pattern::new(json!({"fabric":{"material":selected}}));
    assert!(resolve(&input(selected.clone()), &DrapeOptions::default()).is_ok());
    let mut no_consent = selected.clone();
    no_consent.allow_estimates = false;
    assert!(resolve(&input(no_consent), &DrapeOptions::default()).is_err());
    let mut no_thickness = selected.clone();
    no_thickness
        .record
        .as_mut()
        .unwrap()
        .properties
        .remove("thickness");
    assert!(resolve(&input(no_thickness), &DrapeOptions::default()).is_err());

    let mut no_explicit_model = selected.clone();
    no_explicit_model.record.as_mut().unwrap().knit_response = None;
    assert!(resolve(&input(no_explicit_model), &DrapeOptions::default()).is_err());
    let generalized_alpha = DrapeOptions {
        integrator: TimeIntegrator::GeneralizedAlpha { rho_inf: 0.8 },
        ..DrapeOptions::default()
    };
    assert!(resolve(&input(selected.clone()), &generalized_alpha).is_err());
    let mut no_history = selected.clone();
    no_history
        .record
        .as_mut()
        .unwrap()
        .knit_response
        .as_mut()
        .unwrap()
        .hysteresis = None;
    assert!(resolve(&input(no_history), &generalized_alpha).is_ok());

    let mut damping = DrapeOptions::default();
    damping.damping.rayleigh_bending_s = 0.01;
    assert!(resolve(&input(selected.clone()), &damping).is_err());
    let shells = DrapeOptions {
        bending_model: ftx_drape::BendingModel::DiscreteShells,
        ..DrapeOptions::default()
    };
    assert!(resolve(&input(selected), &shells).is_err());
}
