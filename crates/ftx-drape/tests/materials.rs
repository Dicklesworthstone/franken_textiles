//! Synthetic characterization tests: arithmetic/causal integration, not measured fabric validation.

use ftx_core::{Vec2, Vec3};
use ftx_drape::material::{Fabric, resolve};
use ftx_drape::run::{DrapeBody, DrapeOptions, StaticEquilibriumOptions, drape};
use ftx_drape::scene::PartFrames;
use ftx_drape::{AdaptiveBarrierPolicy, Body, ClothModel, MembraneElement, PartFrame};
use ftx_pattern::Pattern;
use serde_json::{Value, json};

fn record(scale: f64) -> Value {
    let mut properties = serde_json::Map::new();
    for (name, value, unit) in [
        ("areal_density", 200.0 * scale, "g/m2"),
        ("thickness", 0.6 * scale, "mm"),
        ("warp_stiffness", 100.0 * scale * scale, "N/m"),
        ("weft_stiffness", 50.0 * scale * scale, "N/m"),
        ("shear_stiffness", 10.0 * scale * scale, "N/m"),
        ("poisson_warp_weft", 0.2, "1"),
        ("bending_rigidity", 3e-5 * scale, "N*m"),
        ("friction_skin", 0.2 * scale, "1"),
        ("friction_self", 0.3 * scale, "1"),
        ("thermal_conductivity", 0.04, "W/(m*K)"),
    ] {
        properties.insert(
            name.into(),
            json!({"value":value,"unit":unit,"source":"test",
            "evidence":"estimate","method":"Synthetic test declaration, not an actual textile"}),
        );
    }
    json!({"id":"synthetic", "allow_estimates":true, "record":{
        "id":"synthetic","name":"Synthetic characterization","form":"woven",
        "properties":properties,
        "sources":{"test":{"reference":"test:materials","note":"Independent synthetic inputs","accessed_on":"2026-10-13"}}}})
}

fn band(fabric: Value) -> Pattern {
    let w = 40.0 * std::f64::consts::TAU;
    Pattern::new(
        json!({"schema":"fabric-pattern/1","units":"mm","fabric":fabric,
        "pieces":[{"id":"band","cut":{"qty":1},
            "vertices":{"a":[0,0],"b":[w,0],"c":[w,20],"d":[0,20]},
            "edges":[{"id":"bottom","from":"a","to":"b"},{"id":"right","from":"b","to":"c"},
                {"id":"top","from":"c","to":"d"},{"id":"left","from":"d","to":"a"}],
            "notches":[],"grain":[[0,0],[0,20]],
            "placement":{"part":"torso","radius_mm":40,"x0":w/2.0}}],
        "seams":[{"id":"join","a":"band/right","b":"band/left"}]}),
    )
}

struct Form;
impl PartFrames for Form {
    fn frame(&self, _: &str) -> Option<PartFrame> {
        Some(PartFrame {
            origin: Vec3::ZERO,
            up: Vec3::new(0., 0., 1.),
            front: Vec3::new(0., -1., 0.),
            lat: Vec3::new(1., 0., 0.),
        })
    }
    fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
        Some(20.0)
    }
    fn section_radius(&self, _: &str, _: f64) -> f64 {
        30.0
    }
}

fn body() -> Body {
    let mut vertices = Vec::new();
    for z in [-0.02, 0.12] {
        for i in 0..16 {
            let (s, c) = ftx_core::det::sin_cos(i as f64 * std::f64::consts::TAU / 16.0);
            vertices.push(Vec3::new(0.03 * c, 0.03 * s, z));
        }
    }
    let mut tris = Vec::new();
    for i in 0..16 {
        let j = (i + 1) % 16;
        tris.extend([[i, j, j + 16], [i, j + 16, i + 16]]);
    }
    Body::new(vertices, tris, 0.01).unwrap()
}

#[test]
fn gravity_only_drape_counts_the_first_step_when_a_band_slides() {
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let opts = DrapeOptions {
        spacing: 24.,
        sew_steps: 0,
        drape_steps: 6,
        step: 0.0154,
        ..DrapeOptions::default()
    };
    let fit =
        json!({"points":[{"id":"waist","kind":"girth","instances":["band"],"landmark":"waist"}]});
    let run = drape(
        &band(json!({"material":record(1.)})),
        &fit,
        &body,
        &opts,
        |_| {},
    )
    .unwrap();

    // The loose band deforms as it falls. Both a median over corners and a mean over a ring
    // must lie within the actual vertex travels from the start to the six-frame mean.
    let first = run.fold.fold + run.fold.zip;
    let start = &run.fold.frames[first - 1];
    let gravity = &run.fold.frames[first..];
    let mut travel = start
        .iter()
        .enumerate()
        .map(|(v, p)| {
            1000. * gravity.iter().map(|frame| frame[v].z - p.z).sum::<f64>() / gravity.len() as f64
        })
        .collect::<Vec<_>>();
    travel.sort_by(f64::total_cmp);
    let lo = travel[0] - 0.05;
    let hi = travel[travel.len() - 1] + 0.05;
    assert!(
        hi < -20.,
        "every vertex should cross the slide threshold: {lo}..{hi}"
    );
    for measured in [
        &run.report["pieces"]["band"]["corner_drop_median_mm"],
        &run.report["landmarks"]["waist"]["ring_shift_mm"],
    ] {
        let measured = measured.as_f64().unwrap();
        assert!(
            (lo..=hi).contains(&measured),
            "measured {measured} mm outside the vertex travel range {lo}..{hi}"
        );
    }
    assert!(run.gating().iter().any(|g| g.contains("band slid")));
}

#[test]
fn invalid_wrap_inputs_refuse_before_relaxation_or_stepping() {
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    for (key, value, message) in [
        ("radius_mm", json!(0), "wrap radius"),
        ("radius", json!(-1), "wrap radius"),
        ("radius_mm", json!("40mm"), "radius_mm"),
        ("clearance", json!(-30), "wrap radius"),
        ("clearance_mm", Value::Null, "clearance_mm"),
        ("theta_deg", json!([0]), "theta_deg"),
        ("x0", json!("0"), "x0"),
        ("y0", Value::Null, "y0"),
        ("radius_mm", json!(1e-200), "non-finite wrapped position"),
    ] {
        let mut raw = band(json!({})).raw().clone();
        let placement = &mut raw["pieces"][0]["placement"];
        placement.as_object_mut().unwrap().remove("radius_mm");
        placement[key] = value;
        let refusal = drape(
            &Pattern::new(raw),
            &json!({}),
            &body,
            &DrapeOptions::default(),
            |_| panic!("invalid {key} reached stepping"),
        )
        .err()
        .expect("invalid placement");
        assert!(
            refusal.message.contains("band") && refusal.message.contains(message),
            "{refusal}"
        );
        assert!(!refusal.repairs.is_empty());
    }
}

#[test]
fn ordinary_subdivision_preserves_sewn_frames_and_shares_trials_with_settling() {
    use ftx_drape::stepping::SubdivisionOptions;
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let pattern = band(json!({"material":record(1.)}));
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 3,
        drape_steps: 3,
        max_settle_steps: 2,
        step: 0.001,
        ..DrapeOptions::default()
    };
    let baseline = drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap();
    let selected = DrapeOptions {
        time_subdivision: Some(SubdivisionOptions {
            max_halvings: 8,
            max_trials: 8,
        }),
        ..options
    };
    let run = drape(&pattern, &json!({}), &body, &selected, |_| {}).unwrap();
    assert_eq!(run.fold.frames, baseline.fold.frames);
    assert_eq!(
        format!("{:?}", run.scene.solver),
        format!("{:?}", baseline.scene.solver)
    );
    assert_eq!(
        run.drape.steps, 5,
        "falling fixture must use both settling intervals"
    );
    assert_eq!(run.report["numerical"]["time_subdivision"]["trials"], 8);
    assert_eq!(
        run.report["numerical"]["time_subdivision"]["accepted_substeps"],
        8
    );
    assert_eq!(
        run.report["numerical"]["time_subdivision"]["subdivided_nominal_intervals"],
        0
    );
    assert_eq!(run.report["contact_diagnostics"]["accepted_samples"], 8);
    let mut report = run.report;
    report["numerical"]
        .as_object_mut()
        .unwrap()
        .remove("time_subdivision");
    for phase in ["sew", "drape"] {
        for sample in report["numerical"][phase]["samples"]
            .as_array_mut()
            .unwrap()
        {
            let receipt = sample
                .as_object_mut()
                .unwrap()
                .remove("time_subdivision")
                .unwrap();
            assert_eq!(receipt["duration_s"], options.step);
            assert_eq!(receipt["trials"], 1);
            assert_eq!(receipt["accepted"][0]["step_s"], options.step);
            assert_eq!(receipt["accepted"][0]["end_s"], options.step);
        }
    }
    report["contact_diagnostics"]["basis"] =
        baseline.report["contact_diagnostics"]["basis"].clone();
    assert_eq!(
        report, baseline.report,
        "all original numeric/material/gating fields remain exact"
    );
    let refused = drape(
        &pattern,
        &json!({}),
        &body,
        &DrapeOptions {
            time_subdivision: Some(SubdivisionOptions {
                max_trials: 6,
                ..selected.time_subdivision.unwrap()
            }),
            ..selected
        },
        |_| {},
    );
    assert_eq!(
        refused.err().unwrap().code,
        ftx_core::RefusalCode::BudgetExceeded
    );
}

#[test]
fn qualification_identity_tracks_the_actual_body_and_hidden_material_properties() {
    use ftx_drape::qualify::{fabric_key, qualification_basis};
    let surface = body();
    let mut body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let pattern = band(json!({"material":record(1.0)}));
    let options = DrapeOptions::default();
    let material = resolve(&pattern, &options).unwrap();
    let first = qualification_basis(&body, &material).unwrap();
    assert_eq!(first, qualification_basis(&body, &material).unwrap());
    let mut changed = pattern.raw().clone();
    changed["fabric"]["material"]["record"]["properties"]["friction_skin"]["value"] = json!(0.8);
    assert_eq!(
        fabric_key(changed.get("fabric")),
        fabric_key(pattern.raw().get("fabric"))
    );
    let next = resolve(&Pattern::new(changed), &options).unwrap();
    let second = qualification_basis(&body, &next).unwrap();
    assert_eq!(first["body_sha256"], second["body_sha256"]);
    assert_ne!(first["material_sha256"], second["material_sha256"]);
    body.arm_deg = 45.0;
    assert_ne!(
        first["body_sha256"],
        qualification_basis(&body, &material).unwrap()["body_sha256"]
    );
    body.arm_deg = 35.0;
    let mut vertices = surface.vertices.clone();
    vertices[0].x += 0.001;
    body.collision = (&vertices, &surface.triangles);
    assert_ne!(
        first["body_sha256"],
        qualification_basis(&body, &material).unwrap()["body_sha256"]
    );
    let mut per_piece = pattern.raw().clone();
    per_piece["pieces"][0]["fabric"] = json!({"material":record(1.0)});
    let mut second_piece = per_piece["pieces"][0].clone();
    second_piece["id"] = json!("band_2");
    second_piece["fabric"] = json!({"material":record(1.25)});
    per_piece["pieces"]
        .as_array_mut()
        .unwrap()
        .push(second_piece);
    let material_pp = resolve(&Pattern::new(per_piece.clone()), &options).unwrap();
    let pp_basis = qualification_basis(&body, &material_pp).unwrap();
    assert!(pp_basis["material_sha256"].is_null());
    let u1 = qualification_basis(
        &body,
        &resolve(&band(json!({"material":record(1.0)})), &options).unwrap(),
    )
    .unwrap()["material_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let u2 = qualification_basis(
        &body,
        &resolve(&band(json!({"material":record(1.25)})), &options).unwrap(),
    )
    .unwrap()["material_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let mut expected_shas = vec![u1.clone(), u2.clone()];
    expected_shas.sort_unstable();
    assert_eq!(pp_basis["piece_material_sha256s"], json!(expected_shas));

    let mut mutated_pp = per_piece.clone();
    mutated_pp["pieces"][1]["fabric"]["material"]["record"]["properties"]["friction_skin"]["value"] =
        json!(0.75);
    let mutated_basis = qualification_basis(
        &body,
        &resolve(&Pattern::new(mutated_pp), &options).unwrap(),
    )
    .unwrap();
    assert_ne!(
        pp_basis["piece_material_sha256s"],
        mutated_basis["piece_material_sha256s"]
    );
}

#[test]
fn bounded_settling_leaves_the_schedule_alone_and_slows_friction_creep_only_in_the_tail() {
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let pattern = band(json!({"material":record(1.)}));
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 3,
        drape_steps: 3,
        max_settle_steps: 4,
        step: 0.001,
        ..DrapeOptions::default()
    };
    let limited = drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap();
    // This loose band is still falling, so the tail must not qualify it.
    assert_eq!(limited.report["numerical"]["settled"], false);
    assert_eq!(limited.report["numerical"]["settling"]["steps"], 4);
    assert_eq!(
        limited.report["numerical"]["settling"]["cap_exhausted"],
        true
    );
    assert_eq!(
        limited.report["numerical"]["settling"]["stop_reason"],
        "step_limit"
    );
    assert_eq!(limited.report["numerical"]["settling"]["duration_s"], 0.004);
    assert_eq!(
        limited.report["numerical"]["settling"]["gravity_duration_s"],
        0.007
    );
    assert!(!limited.gating().is_empty());
    let fixed = drape(
        &pattern,
        &json!({}),
        &body,
        &DrapeOptions {
            max_settle_steps: 0,
            ..options
        },
        |_| {},
    )
    .unwrap();
    let schedule = fixed.fold.frames.len();
    assert_eq!(limited.fold.frames.len(), schedule + 4);
    assert_eq!(limited.fold.frames[..schedule], fixed.fold.frames[..]);
    assert_eq!(limited.fold.drape, 7);
    assert_eq!(limited.report["frames"]["drape"], 7);
    assert_eq!(limited.drape.samples.len(), 7);
    assert_eq!(limited.report["material"], fixed.report["material"]);
    assert_eq!(
        limited.scene.solver.model.mass,
        fixed.scene.solver.model.mass
    );
    // The tail says what it changed, and hands the scene on with the schedule's own values (`ftx-jn89`).
    let settling = &limited.report["numerical"]["settling"];
    assert_eq!(settling["friction_smoothing_speed_m_s"], 1e-3 / 8.);
    assert_eq!(
        settling["newton_correction_speed_tolerance_m_s"],
        1e-3 / 64.
    );
    let solver = &limited.scene.solver;
    assert_eq!(solver.tol, options.tol);
    let contact = solver.contact.as_ref().unwrap();
    assert_eq!(contact.params.eps_v, options.contact.eps_v);
    assert_eq!(
        contact.self_contact_params().map(|p| p.eps_v),
        options.self_contact.map(|p| p.eps_v)
    );
}

#[test]
fn bounded_settling_stops_as_soon_as_the_report_calls_the_garment_settled() {
    let mut surface = body();
    for (i, point) in surface.vertices.iter_mut().enumerate() {
        let (radius, z) = if i < 16 { (0.06, -0.2) } else { (0.02, 0.12) };
        point.x *= radius / 0.03;
        point.y *= radius / 0.03;
        point.z = z;
    }
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let pattern = band(json!({"material":record(1.)}));
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 6,
        drape_steps: 0,
        max_settle_steps: 128,
        step: 0.04,
        ..DrapeOptions::default()
    };
    let run = drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap();
    assert_eq!(
        run.report["numerical"]["settled"], true,
        "{}",
        run.report["numerical"]
    );
    assert_eq!(
        run.report["numerical"]["settling"]["stop_reason"],
        "quiet_window"
    );
    assert_eq!(run.report["numerical"]["settling"]["cap_exhausted"], false);
    assert!(run.drape.steps >= 3 && run.drape.steps < options.max_settle_steps);
    assert!(
        run.drape.samples[run.drape.steps - 3..]
            .iter()
            .all(|sample| { sample.solve.converged && sample.max_speed_m_s <= 1e-3 })
    );
    // The report's own drift rule agrees (`ftx-ttyd`), and one step earlier it or the quiet window did not.
    assert_eq!(run.report["settled"], true);
    let earlier = DrapeOptions {
        max_settle_steps: run.drape.steps - 1,
        ..options
    };
    let earlier = drape(&pattern, &json!({}), &body, &earlier, |_| {}).unwrap();
    assert!(
        earlier.report["settled"] == false || earlier.report["numerical"]["settled"] == false,
        "{}",
        earlier.report["numerical"]
    );
    assert_eq!(
        earlier.fold.frames[..],
        run.fold.frames[..earlier.fold.frames.len()]
    );
    // A schedule that ends at rest has to show it for at least three more steps, at the tail's own friction and
    // tolerance.
    let fixed_options = DrapeOptions {
        drape_steps: 64,
        max_settle_steps: 0,
        ..options
    };
    let fixed = drape(&pattern, &json!({}), &body, &fixed_options, |_| {}).unwrap();
    assert_eq!(fixed.report["settled"], true);
    assert_eq!(fixed.report["numerical"]["settled"], true);
    let already_quiet = drape(
        &pattern,
        &json!({}),
        &body,
        &DrapeOptions {
            max_settle_steps: 16,
            ..fixed_options
        },
        |_| {},
    )
    .unwrap();
    let settling = &already_quiet.report["numerical"]["settling"];
    assert!((3..16).contains(&settling["steps"].as_u64().unwrap()));
    assert_eq!(settling["stop_reason"], "quiet_window");
    assert_eq!(settling["friction_smoothing_speed_m_s"], 1e-3 / 8.);
    let schedule = fixed.fold.frames.len();
    assert_eq!(already_quiet.fold.frames[..schedule], fixed.fold.frames[..]);

    // A solver too coarse to see any move holds the band where it starts and calls that settled. The tail lets it
    // fall to where the cone holds it (`ftx-ghzk`).
    let coarse = |max_settle_steps| {
        let options = DrapeOptions {
            sew_steps: 0,
            drape_steps: 8,
            tol: 10.,
            max_settle_steps,
            ..options
        };
        drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap()
    };
    let (held, freed) = (coarse(0), coarse(128));
    assert_eq!(held.report["numerical"]["settled"], true);
    assert_eq!(held.drape.max_speed, 0.);
    assert_eq!(freed.report["numerical"]["settled"], true);
    let height = |run: &ftx_drape::run::DrapeRun| {
        let last = run.fold.frames.last().unwrap();
        last.iter().map(|p| p.z).sum::<f64>() / last.len() as f64
    };
    assert!(height(&freed) < height(&held) - 0.01);
}

#[test]
fn bounded_settling_finishes_the_body_offset_even_when_the_garment_is_quiet() {
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    // A loose synthetic band has room for this declared offset. The short explicit time step
    // keeps its endpoint speeds quiet while the bounded offset continuation is still running.
    let pattern = band(json!({}));
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-12,
        contact: ftx_drape::ContactParams {
            thickness: 8e-3,
            ..DrapeOptions::default().contact
        },
        ..DrapeOptions::default()
    };
    let simulate = |options| drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap();
    let baseline = simulate(options);
    assert_eq!(baseline.report["numerical"]["settled"], true);
    assert!(baseline.drape.thickness < options.contact.thickness);

    let limited = simulate(DrapeOptions {
        max_settle_steps: 1,
        ..options
    });
    assert_eq!(limited.report["numerical"]["settled"], true);
    assert_eq!(limited.report["numerical"]["settling"]["steps"], 1);
    assert_eq!(
        limited.report["numerical"]["settling"]["stop_reason"],
        "step_limit"
    );
    assert_eq!(
        limited.report["numerical"]["settling"]["cap_exhausted"],
        true
    );
    assert!(limited.drape.thickness < options.contact.thickness);
    assert!(
        limited
            .gating()
            .iter()
            .any(|flag| flag == "body thickness ramp did not reach its target")
    );

    let completed = simulate(DrapeOptions {
        max_settle_steps: 64,
        ..options
    });
    assert_eq!(completed.drape.thickness, options.contact.thickness);
    assert_eq!(completed.report["numerical"]["settled"], true);
    assert_eq!(
        completed.report["numerical"]["settling"]["stop_reason"],
        "quiet_window"
    );
    assert_eq!(
        completed.report["numerical"]["settling"]["cap_exhausted"],
        false
    );
    assert!(completed.drape.steps > options.drape_steps + 1);
    assert!(completed.drape.steps < options.drape_steps + 64);
    assert!(
        !completed
            .gating()
            .iter()
            .any(|flag| flag == "body thickness ramp did not reach its target")
    );

    for run in [&limited, &completed] {
        let fixed = simulate(DrapeOptions {
            drape_steps: run.drape.steps,
            ..options
        });
        assert_eq!(fixed.fold.frames, run.fold.frames);
        assert_eq!(fixed.scene.solver.x, run.scene.solver.x);
        assert_eq!(fixed.scene.solver.v, run.scene.solver.v);
        let mut report = run.report.clone();
        report["numerical"]
            .as_object_mut()
            .unwrap()
            .remove("settling");
        // The tail's contact policy is its own, with slower friction creep. That also shows, in the last digits, in the
        // friction energy that every solve's diagnostics include.
        let mut schedule = fixed.report.clone();
        let policy = "/contact_diagnostics/final_reactions/result/active_policy_sha256";
        assert_ne!(report.pointer(policy), schedule.pointer(policy));
        for report in [&mut report, &mut schedule] {
            report.pointer_mut(policy).unwrap().take();
            for step in report["numerical"]["drape"]["samples"]
                .as_array_mut()
                .unwrap()
            {
                step["solve"].take();
            }
        }
        assert_eq!(report, schedule);
    }
}

/// The body, wider towards the floor, so a band that slides down it is held.
fn cone() -> Body {
    let mut surface = body();
    for (i, point) in surface.vertices.iter_mut().enumerate() {
        let (radius, z) = if i < 16 { (0.06, -0.2) } else { (0.02, 0.12) };
        point.x *= radius / 0.03;
        point.y *= radius / 0.03;
        point.z = z;
    }
    surface
}

/// A solver too coarse to see any move leaves the band where it starts, so the body offset stops where it meets
/// the cloth. The tail has to notice, and solve finely enough for the cloth to make room (`ftx-jn89`).
#[test]
fn bounded_settling_frees_a_body_offset_that_waits_for_unmoved_cloth() {
    let surface = cone();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let pattern = band(json!({}));
    let run = |thickness, max_settle_steps, adaptive_barrier| {
        let options = DrapeOptions {
            spacing: 24.,
            sew_steps: 0,
            drape_steps: 100,
            tol: 10.,
            max_settle_steps,
            contact: ftx_drape::ContactParams {
                thickness,
                ..DrapeOptions::default().contact
            },
            adaptive_barrier,
            ..DrapeOptions::default()
        };
        drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap()
    };
    let short = |run: &ftx_drape::run::DrapeRun| {
        run.gating()
            .iter()
            .any(|flag| flag == "body thickness ramp did not reach its target")
    };
    let met = run(0.02, 0, None).drape.thickness;
    let target = met + 5e-4;
    let stuck = run(target, 0, None);
    assert_eq!(stuck.drape.max_speed, 0.);
    assert!(stuck.drape.thickness < target);
    let freed = run(target, 64, None);
    assert_eq!(freed.drape.thickness, target);
    assert!(!short(&freed));

    // Further out the band has to stretch. A barrier kept at 100 N/m then holds it micrometres off the skin, and the
    // offset can only creep out by part of that gap a step. The tail stiffens the barrier instead.
    let soft = AdaptiveBarrierPolicy {
        kappa_min: 100.,
        kappa_max: 100.,
        growth_factor: 1.,
        ..AdaptiveBarrierPolicy::default()
    };
    for more in [1e-3, 1.5e-3, 2e-3, 3e-3, 5e-3] {
        for (name, policy) in [("soft", Some(soft)), ("tail", None)] {
            let r = run(met + more, 64, policy);
            eprintln!(
                "TRY {more} {name}: {} of {} settling {}",
                r.drape.thickness - met,
                more,
                r.report["numerical"]["settling"]
            );
        }
    }
    let target = met + 5e-3;
    assert!(short(&run(target, 64, Some(soft))));
    let stretched = run(target, 64, None);
    assert_eq!(stretched.drape.thickness, target);
    assert!(!short(&stretched));
    let barrier = &stretched.report["numerical"]["settling"]["body_barrier_n_m"];
    assert!(barrier.as_f64().unwrap() > 100., "{barrier}");
}

#[test]
fn independent_static_equilibrium_preserves_the_dynamic_garment_and_continuation() {
    let surface = cone();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let pattern = band(json!({"material":record(1.)}));
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 3,
        drape_steps: 3,
        step: 0.001,
        ..DrapeOptions::default()
    };
    let baseline = drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap();
    assert!(baseline.report.get("static_equilibrium").is_none());
    let policy = StaticEquilibriumOptions {
        correction_tolerance_m: 1e-5,
        max_newton_iterations: 1000,
    };
    let mut checked = drape(
        &pattern,
        &json!({}),
        &body,
        &DrapeOptions {
            static_equilibrium: Some(policy),
            ..options
        },
        |_| {},
    )
    .unwrap();
    let comparison = checked.report["static_equilibrium"].clone();
    assert_eq!(comparison["status"], "available", "{comparison}");
    assert_eq!(comparison["friction_included"], false);
    assert_eq!(comparison["advances_simulated_time"], false);
    assert_eq!(comparison["changes_dynamic_trajectory"], false);
    assert_eq!(comparison["physical_validation_claim"], false);
    assert_eq!(comparison["request"], json!(policy));
    assert_eq!(
        comparison["result"]["initial_positions_m"],
        json!(baseline.scene.solver.x)
    );
    assert_eq!(
        comparison["result"]["mesh_vertex_to_solver"],
        json!(baseline.scene.weld)
    );
    assert_eq!(comparison["result"]["solve"]["converged"], true);
    assert!(
        comparison["result"]["solve"]["last_step"].as_f64().unwrap()
            < policy.correction_tolerance_m
    );
    assert!(comparison["result"]["max_displacement_m"].as_f64().unwrap() > 0.0);

    let mut direct = baseline.scene.solver.clone();
    direct.tol = policy.correction_tolerance_m;
    direct.max_newton = policy.max_newton_iterations;
    let solve = direct.static_solve().unwrap();
    assert_eq!(comparison["result"]["positions_m"], json!(direct.x));
    assert_eq!(comparison["result"]["solve"], json!(solve));
    assert_eq!(checked.fold.frames, baseline.fold.frames);
    assert_eq!(json!(checked.sew), json!(baseline.sew));
    assert_eq!(json!(checked.drape), json!(baseline.drape));
    assert_eq!(
        format!("{:?}", checked.scene.solver),
        format!("{:?}", baseline.scene.solver)
    );
    checked
        .report
        .as_object_mut()
        .unwrap()
        .remove("static_equilibrium");
    assert_eq!(checked.report, baseline.report);
    let mut continued = baseline.scene.solver.clone();
    assert_eq!(
        checked.scene.solver.step(0.001).unwrap(),
        continued.step(0.001).unwrap()
    );
    assert_eq!(checked.scene.solver.x, continued.x);
    assert_eq!(checked.scene.solver.v, continued.v);
}

#[test]
fn refused_static_equilibrium_publishes_no_trial_and_keeps_the_complete_dynamic_run() {
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let pattern = band(json!({"material":record(1.)}));
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 3,
        drape_steps: 3,
        step: 0.001,
        ..DrapeOptions::default()
    };
    let baseline = drape(&pattern, &json!({}), &body, &options, |_| {}).unwrap();
    let mut checked = drape(
        &pattern,
        &json!({}),
        &body,
        &DrapeOptions {
            static_equilibrium: Some(StaticEquilibriumOptions {
                correction_tolerance_m: 1e-15,
                max_newton_iterations: 1,
            }),
            ..options
        },
        |_| {},
    )
    .unwrap();
    let comparison = &checked.report["static_equilibrium"];
    assert_eq!(comparison["status"], "refused");
    assert_eq!(comparison["refusal"]["code"], "not_converged");
    assert!(comparison.get("result").is_none());
    assert_eq!(checked.fold.frames, baseline.fold.frames);
    assert_eq!(
        format!("{:?}", checked.scene.solver),
        format!("{:?}", baseline.scene.solver)
    );
    checked
        .report
        .as_object_mut()
        .unwrap()
        .remove("static_equilibrium");
    assert_eq!(checked.report, baseline.report);
}

#[test]
fn static_drape_refuses_invalid_colliders_before_placement_or_solver_work() {
    struct NoPlacement;
    impl PartFrames for NoPlacement {
        fn frame(&self, _: &str) -> Option<PartFrame> {
            panic!("invalid collider must be refused before placement")
        }
        fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
            panic!("invalid collider must be refused before landmarks")
        }
        fn section_radius(&self, _: &str, _: f64) -> f64 {
            panic!("invalid collider must be refused before section queries")
        }
    }
    let valid = body();
    let options = DrapeOptions {
        spacing: 24.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-3,
        ..DrapeOptions::default()
    };
    // These patches are far from the band. Neither cloth/body intersection checks nor a
    // plausible display mesh can substitute for admission of the actual collision surface.
    let first = [
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(2.0, 2.0, 0.0),
    ];
    for second in [
        first,
        [
            Vec3::new(2.5, 0.5, -1.0),
            Vec3::new(2.5, 0.5, 1.0),
            Vec3::new(2.5, 1.0, 0.0),
        ],
    ] {
        let mut vertices = valid.vertices.clone();
        let mut triangles = valid.triangles.clone();
        let base = vertices.len();
        vertices.extend(first);
        vertices.extend(second);
        triangles.extend([[base, base + 1, base + 2], [base + 3, base + 4, base + 5]]);
        let original = (vertices.clone(), triangles.clone());
        let subject = DrapeBody {
            frames: &NoPlacement,
            collision: (&vertices, &triangles),
            display: (&valid.vertices, &valid.triangles),
            arm_deg: 35.0,
            arm_pose: None,
        };
        for fabric in [json!({}), json!({"material":record(1.0)})] {
            let pattern = band(fabric);
            let source = pattern.raw().clone();
            let mut progress = Vec::new();
            let refusal = drape(&pattern, &json!({}), &subject, &options, |s| {
                progress.push(s.to_string());
            })
            .err()
            .expect("static drape must refuse a self-intersecting collider");
            assert_eq!(refusal.code, ftx_core::RefusalCode::IntersectingStart);
            assert!(refusal.message.contains("body triangles 32 and 33"));
            assert!(progress.is_empty());
            assert_eq!(pattern.raw(), &source);
        }
        assert_eq!((vertices, triangles), original);
    }
}

#[test]
fn uniform_scene_keeps_valid_open_body_geometry_without_repair() {
    let surface = body();
    assert!(!surface.closed);
    let pattern = band(json!({}));
    let options = DrapeOptions::default();
    let mesh = ftx_drape::garment::build_garment(&pattern, 24.0).unwrap();
    let scene = ftx_drape::scene::build_scene(
        &pattern,
        mesh,
        &Form,
        &surface.vertices,
        &surface.triangles,
        Fabric::default(),
        options.compression,
        options.contact,
        None,
    )
    .unwrap();
    let admitted = &scene.solver.contact.as_ref().unwrap().body;
    assert_eq!(admitted.vertices, surface.vertices);
    assert_eq!(admitted.triangles, surface.triangles);
    assert!(!admitted.closed);
}

#[test]
fn material_controls_membrane_mass_bending_and_both_contacts() {
    let p = band(json!({"material":record(1.0)}));
    let opts = DrapeOptions {
        self_contact: Some(DrapeOptions::default().contact),
        ..DrapeOptions::default()
    };
    let m = resolve(&p, &opts).unwrap();
    assert_eq!(m.options.contact.thickness, 0.0003);
    assert_eq!(m.options.contact.mu, 0.2);
    assert_eq!(m.options.self_contact.unwrap().thickness, 0.0006);
    assert_eq!(m.options.self_contact.unwrap().mu, 0.3);
    assert_eq!(m.options.contact.dhat, opts.contact.dhat);
    assert_eq!(m.options.contact.kappa, opts.contact.kappa);
    assert_eq!(m.options.contact.eps_v, opts.contact.eps_v);
    let rest = vec![Vec2::ZERO, Vec2::new(1., 0.), Vec2::new(0., 1.)];
    let model = ClothModel::new(
        rest.clone(),
        &[[0, 1, 2]],
        m.fabric.membrane(1.0),
        m.fabric.bending_nm,
        m.fabric.areal_kg_m2,
    )
    .unwrap();
    assert!((model.mass.iter().sum::<f64>() - 0.1).abs() < 1e-15);
    assert_eq!(model.bending, 3e-5);
    let element = MembraneElement::new([0, 1, 2], [rest[0], rest[1], rest[2]]).unwrap();
    let warp = [Vec3::ZERO, Vec3::new(1.01, 0., 0.), Vec3::new(0., 1., 0.)];
    let weft = [Vec3::ZERO, Vec3::new(1., 0., 0.), Vec3::new(0., 1.01, 0.)];
    assert!(
        (element.energy(&warp, &model.membrane) / element.energy(&weft, &model.membrane) - 2.)
            .abs()
            < 1e-12
    );
    assert_eq!(
        m.report["thermal_basis"],
        "dry_slab_thickness_over_conductivity"
    );
    assert!((m.report["dry_material_resistance_m2_k_w"].as_f64().unwrap() - 0.015).abs() < 1e-15);
}

#[test]
fn body_only_drape_does_not_invent_or_require_self_friction() {
    let complete = band(json!({"material":record(1.0)}));
    let mut selection = record(1.0);
    selection["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("friction_self");
    let resolved = ftx_pattern::textile_import::resolve_fabric(&json!({"material":selection}))
        .unwrap()
        .unwrap();
    assert!(resolved.mechanics().is_err());
    let partial = band(json!({"material":resolved.frozen_selection()}));
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let opts = DrapeOptions {
        spacing: 24.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-3,
        ..DrapeOptions::default()
    };
    let reference = drape(&complete, &json!({}), &body, &opts, |_| {}).unwrap();
    let actual = drape(&partial, &json!({}), &body, &opts, |_| {}).unwrap();
    assert_eq!(
        actual.scene.solver.model.mass,
        reference.scene.solver.model.mass
    );
    assert_eq!(actual.scene.solver.x, reference.scene.solver.x);
    assert_eq!(actual.scene.solver.v, reference.scene.solver.v);
    assert_eq!(actual.fold.frames, reference.fold.frames);
    assert!(actual.report["material"]["mechanics"]["friction_self"].is_null());
    assert_eq!(actual.report["material"]["self_contact_enabled"], false);
    assert_eq!(
        actual.report["material"]["record_sha256"],
        resolved.sha256()
    );
    assert!(
        actual.report["material"]["record"]["authored"]["properties"]
            .get("friction_self")
            .is_none()
    );
    let enabled = DrapeOptions {
        self_contact: Some(opts.contact),
        ..opts
    };
    let failure = resolve(&partial, &enabled).err().unwrap();
    assert!(failure.message.contains("friction_self"));
}

#[test]
fn the_real_drape_changes_when_only_material_observations_change() {
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let opts = DrapeOptions {
        spacing: 24.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-3,
        ..DrapeOptions::default()
    };
    let a = band(json!({"material":record(1.0)}));
    let b = band(json!({"material":record(2.0)}));
    assert_eq!(a.raw()["pieces"], b.raw()["pieces"]);
    let a = drape(&a, &json!({}), &body, &opts, |_| {}).unwrap();
    let b = drape(&b, &json!({}), &body, &opts, |_| {}).unwrap();
    assert_eq!(a.scene.mesh.verts2d, b.scene.mesh.verts2d);
    assert_eq!(a.scene.weld, b.scene.weld);
    let ma: f64 = a.scene.solver.model.mass.iter().sum();
    let mb: f64 = b.scene.solver.model.mass.iter().sum();
    assert!((mb / ma - 2.0).abs() < 1e-12);
    assert_eq!(
        b.scene.solver.model.bending,
        2.0 * a.scene.solver.model.bending
    );
    assert_ne!(a.scene.solver.x, b.scene.solver.x);
    assert_ne!(
        a.report["material"]["record_sha256"],
        b.report["material"]["record_sha256"]
    );
    assert_eq!(a.report["mass_kg"], ma);
    assert_eq!(a.report["material"]["fit_claim"], false);
    for run in [&a, &b] {
        assert_eq!(run.sew.samples.len(), opts.sew_steps);
        assert_eq!(run.drape.samples.len(), opts.drape_steps);
        for sample in run.sew.samples.iter().chain(&run.drape.samples) {
            assert!(sample.solve.converged);
            assert!(sample.solve.residual.is_finite());
            assert!(sample.solve.last_step / opts.step < opts.tol);
            assert!(sample.contact.as_ref().unwrap().body.is_some());
            assert!(sample.contact.as_ref().unwrap().self_contact.is_none());
        }
        let reactions = &run.report["contact_diagnostics"]["final_reactions"];
        assert_eq!(reactions["status"], "available");
        assert_eq!(
            reactions["result"]["positions_m"],
            json!(run.scene.solver.x)
        );
        assert!(reactions["result"]["pressure_pa"].is_null());
        assert_eq!(
            run.report["contact_diagnostics"]["accepted_samples"],
            opts.sew_steps + opts.drape_steps
        );
        assert_eq!(
            reactions["result"]["material_report_sha256"],
            ftx_core::receipt::sha256_hex(&serde_json::to_vec(&run.report["material"]).unwrap())
        );
        let speed = run
            .scene
            .solver
            .v
            .iter()
            .map(|v| v.norm())
            .fold(0.0, f64::max);
        assert_eq!(run.drape.samples.last().unwrap().max_speed_m_s, speed);
        assert_eq!(run.report["numerical"]["drape"]["max_speed"], speed);
        assert_eq!(run.report["numerical"]["settled"], false);
        assert!(
            run.gating()
                .iter()
                .any(|s| s.starts_with("not numerically settled"))
        );
    }

    let mut scene = a.scene;
    scene.solver.max_newton = 0;
    scene.solver.contact.as_mut().unwrap().params.thickness = 0.0;
    let accepted = format!("{:?}", scene.solver);
    let mut frames = 0;
    let failure = ftx_drape::scene::run_phase(&mut scene, 1, opts.step, 9.81, |_, _| frames += 1)
        .unwrap_err();
    assert_eq!(failure.code, ftx_core::RefusalCode::NotConverged);
    assert_eq!(frames, 0);
    assert_eq!(format!("{:?}", scene.solver), accepted);
}

#[test]
fn identity_and_marketing_do_not_choose_hidden_physics() {
    let p = band(json!({"material":record(1.0)}));
    let a = resolve(&p, &DrapeOptions::default()).unwrap();
    let mut raw = p.raw().clone();
    raw["fabric"]["material"]["record"]["name"] = json!("Totally different marketing name");
    let b = resolve(&Pattern::new(raw), &DrapeOptions::default()).unwrap();
    assert_eq!(a.fabric, b.fabric);
    assert_eq!(a.options, b.options);
    assert_ne!(a.report["record_sha256"], b.report["record_sha256"]);
}

#[test]
fn missing_or_malformed_material_refuses_before_geometry() {
    let opts = DrapeOptions::default();
    let p = Pattern::new(json!({"fabric":{"material_id":"fs_il019_natural"}}));
    assert!(
        resolve(&p, &opts)
            .err()
            .unwrap()
            .message
            .contains("missing textile property")
    );
    for f in [
        json!(3),
        json!({"tensile_N_m":"fast"}),
        json!({"bending_Nm":-1}),
        json!({"material_id":"absent"}),
    ] {
        assert!(resolve(&band(f), &opts).is_err());
    }
    let mut p = band(json!({})).raw().clone();
    p["pieces"][0]["material_id"] = json!("fs_il019_natural");
    assert!(resolve(&Pattern::new(p), &opts).is_err());
}

#[test]
fn legacy_coefficients_and_options_remain_exact() {
    let opts = DrapeOptions::default();
    let p = band(json!({}));
    let m = resolve(&p, &opts).unwrap();
    assert_eq!(m.fabric, Fabric::default());
    assert_eq!(m.options, opts);
    assert_eq!(
        m.fabric.membrane(1.0).q,
        [[8000., 0., 0.], [0., 8000., 0.], [0., 0., 1600.]]
    );
    assert_eq!(m.report["basis"], "legacy_uncertain");
    assert!(Fabric::of(&band(json!({"material":record(1.0)}))).is_err());
}

#[test]
fn explicit_estimate_consent_is_enforced_in_the_real_drape_boundary() {
    let mut selection = record(1.0);
    selection["allow_estimates"] = json!(false);
    let error = resolve(
        &band(json!({"material":selection})),
        &DrapeOptions::default(),
    )
    .err()
    .unwrap();
    assert!(error.message.contains("explicit opt-in"));
}

/// A piece's `material` string is a cutting label (the skill's rounds put one on every piece, the exporters
/// print it), so it drapes in pattern.fabric as the reference does; a characterized selection in its place
/// (an object, or `material_id`) is refused and pointed at `piece.fabric`.
#[test]
fn piece_material_labels_drape_and_misplaced_selections_are_refused() {
    let opts = DrapeOptions::default();
    let labelled = |piece: Value| {
        let mut p = band(json!({"id":"shell","tensile_N_m":8000.0}))
            .raw()
            .clone();
        let band = p["pieces"][0].as_object_mut().unwrap();
        for (k, v) in piece.as_object().unwrap() {
            band.insert(k.clone(), v.clone());
        }
        Pattern::new(p)
    };
    assert!(resolve(&labelled(json!({"material":"shell"})), &opts).is_ok());
    assert!(resolve(&labelled(json!({"material":"lining"})), &opts).is_ok());
    for piece in [
        json!({"material":record(1.0)}),
        json!({"material_id":"fs_il019_natural"}),
    ] {
        let e = resolve(&labelled(piece.clone()), &opts).err().unwrap();
        assert!(
            e.message.contains("piece.fabric.material"),
            "{piece}: {}",
            e.message
        );
    }
}

#[test]
fn swatch_identification_reaches_real_sewn_band_dynamics_without_pattern_edits() {
    use ftx_pattern::material_calibration::{Input, calibrate};
    use ftx_pattern::material_catalog::Selection;
    use ftx_pattern::textile_import::catalog;

    let input: Input = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-swatch.json"
    ))
    .unwrap();
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let opts = DrapeOptions {
        spacing: 24.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-3,
        ..DrapeOptions::default()
    };
    let solve = |scale: f64| {
        let mut input = input.clone();
        for s in &mut input.samples {
            for p in s.nominal_n_m.iter_mut().flatten().flatten() {
                *p *= scale;
            }
        }
        let identified = calibrate(&input).unwrap();
        let selected = catalog()
            .unwrap()
            .resolve(&Selection {
                id: identified.material.id.clone(),
                record: Some(identified.material),
                allow_estimates: true,
                ..Selection::default()
            })
            .unwrap();
        let pattern = band(json!({"material":selected.frozen_selection()}));
        let run = drape(&pattern, &json!({}), &body, &opts, |_| {}).unwrap();
        let domain = resolve(&pattern, &opts)
            .unwrap()
            .fabric
            .strain_domain()
            .unwrap();
        assert_eq!(
            run.report["material"]["fitted_strain_range"],
            json!(domain.ranges())
        );
        for (i, element) in run.scene.solver.model.membranes.iter().enumerate() {
            assert_eq!(run.scene.solver.model.membrane_domain(i), Some(domain));
            assert!(domain.contains(element.strain(&run.scene.solver.x)));
        }
        (pattern, run)
    };
    let (pa, a) = solve(1.0);
    let (pb, b) = solve(0.25);
    assert_eq!(pa.raw()["pieces"], pb.raw()["pieces"]);
    assert_eq!(pa.raw()["seams"], pb.raw()["seams"]);
    assert_eq!(a.scene.mesh.verts2d, b.scene.mesh.verts2d);
    assert_eq!(a.scene.weld, b.scene.weld);
    assert_eq!(a.scene.solver.model.mass, b.scene.solver.model.mass);
    assert_eq!(a.scene.solver.model.bending, b.scene.solver.model.bending);
    for (qa, qb) in a
        .scene
        .solver
        .model
        .membrane
        .q
        .iter()
        .flatten()
        .zip(b.scene.solver.model.membrane.q.iter().flatten())
    {
        assert!((qb - qa * 0.25).abs() < 1e-8);
    }
    assert_ne!(a.scene.solver.x, b.scene.solver.x);
    assert_ne!(
        a.report["material"]["record_sha256"],
        b.report["material"]["record_sha256"]
    );
}

#[test]
fn narrow_swatch_cannot_silently_extrapolate_during_sewn_scene_construction() {
    use ftx_pattern::material_calibration::{Input, calibrate};
    let mut input: Input = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-swatch.json"
    ))
    .unwrap();
    // Preserve the original acquisition's three FIT states: no negative shear was observed.
    input.samples.truncate(4);
    let identified = calibrate(&input).unwrap();
    assert_eq!(identified.fitted_strain_range[2][0], 0.);
    let pattern = band(json!({"material":{
        "id":identified.material.id,"record":identified.material,"allow_estimates":true
    }}));
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let options = DrapeOptions {
        spacing: 24.,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-3,
        ..DrapeOptions::default()
    };
    let refusal = drape(&pattern, &json!({}), &body, &options, |_| {})
        .err()
        .unwrap();
    assert_eq!(refusal.code, ftx_core::RefusalCode::OutOfRange);
    assert!(
        refusal.message.contains("outside fitted ranges"),
        "{refusal}"
    );
}

#[test]
fn nonlinear_identification_changes_actual_sewn_dynamics_without_geometry_or_mass_edits() {
    use ftx_pattern::material_calibration::nonlinear::{Input, calibrate};
    use ftx_pattern::material_catalog::Selection;

    let input: Input = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-nonlinear-swatch.json"
    ))
    .unwrap();
    let surface = body();
    let body = DrapeBody {
        frames: &Form,
        collision: (&surface.vertices, &surface.triangles),
        display: (&surface.vertices, &surface.triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let opts = DrapeOptions {
        spacing: 24.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 1e-3,
        ..DrapeOptions::default()
    };
    let solve = |scale: f64| {
        let mut input = input.clone();
        for force in input
            .samples
            .iter_mut()
            .flat_map(|s| s.nominal_n_m.iter_mut().flatten().flatten())
        {
            *force *= scale;
        }
        let identified = calibrate(&input).unwrap();
        let selected = ftx_pattern::textile_import::catalog()
            .unwrap()
            .resolve(&Selection {
                id: identified.material.id.clone(),
                record: Some(identified.material),
                allow_estimates: true,
                ..Selection::default()
            })
            .unwrap();
        let pattern = band(json!({"material":selected.frozen_selection()}));
        let run = drape(&pattern, &json!({}), &body, &opts, |_| {}).unwrap();
        (pattern, run)
    };
    let (pa, a) = solve(1.0);
    let (pb, b) = solve(0.25);
    assert_eq!(pa.raw()["pieces"], pb.raw()["pieces"]);
    assert_eq!(pa.raw()["seams"], pb.raw()["seams"]);
    assert_eq!(a.scene.mesh.verts2d, b.scene.mesh.verts2d);
    assert_eq!(a.scene.weld, b.scene.weld);
    assert_eq!(a.scene.solver.model.mass, b.scene.solver.model.mass);
    assert_eq!(a.scene.solver.model.bending, b.scene.solver.model.bending);
    assert_ne!(a.scene.solver.x, b.scene.solver.x);
    assert_ne!(
        a.report["material"]["record_sha256"],
        b.report["material"]["record_sha256"]
    );
    assert!(a.report["material"]["nonlinear_strain_range"].is_array());
}
