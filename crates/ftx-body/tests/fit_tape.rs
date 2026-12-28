//! Fitting Anny to tape measurements (plan §9.4, gate G1b): targets drawn from the model itself are
//! recovered within 3 mm (girths) and 2 mm (lengths), and the reference toddler's measurements are fitted
//! with their residuals reported.
//!
//! Needs the converted model, so ignored by default:
//! `cargo test -p ftx-body --release --test fit_tape -- --include-ignored --nocapture`.

use ftx_body::{
    AnnyModel, BodyFrames, FREE, N_PHENOTYPE, N_TAPE, Pose, TAPE_FIELDS, TapeTarget, Wearer,
    default_model_path, fit_sigma, fit_tape, is_girth, pose_deltas, tape_readings,
};

fn model() -> AnnyModel {
    AnnyModel::load(&default_model_path().expect("model path"), false)
        .expect("converted Anny model")
}

fn targets(values: &[f64; N_TAPE]) -> Vec<TapeTarget> {
    TAPE_FIELDS
        .iter()
        .zip(values)
        .map(|(n, v)| TapeTarget {
            name: (*n).to_string(),
            value_mm: *v,
            sigma_mm: None,
            guess: false,
        })
        .collect()
}

#[test]
#[ignore = "needs the converted Anny model"]
fn synthetic_targets_are_recovered() {
    let model = model();
    let faces: Vec<[usize; 3]> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    let pose = Pose::drape();
    // (years, gender, free parameters in FREE order)
    let cases: [(f64, f64, [f64; 23]); 4] = [
        (
            2.5,
            1.0,
            [
                0.40, 0.65, 0.6, 0.4, 0.3, 0.4, -0.2, -0.3, 0.1, 0.2, -0.1, 0.3, -0.2, 0.25, -0.15,
                0.2, -0.1, 0.15, -0.2, 0.2, -0.2, 0.15, 0.15,
            ],
        ),
        (
            4.0,
            0.0,
            [
                0.60, 0.35, 0.3, 0.55, -0.2, -0.3, 0.3, 0.2, -0.2, -0.25, 0.2, -0.1, 0.1, -0.2,
                0.2, -0.15, 0.25, -0.1, 0.2, -0.2, 0.25, -0.1, -0.1,
            ],
        ),
        (
            1.5,
            0.5,
            [
                0.50, 0.50, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ],
        ),
        (
            30.0,
            1.0,
            [
                0.55, 0.60, 0.45, 0.6, 0.4, 0.2, 0.3, -0.2, 0.2, 0.3, 0.1, -0.2, 0.2, 0.15, 0.1,
                -0.2, 0.1, -0.15, 0.1, 0.1, 0.2, -0.15, -0.15,
            ],
        ),
    ];
    let mut fails = Vec::new();
    for (years, gender, th) in cases {
        let age = ftx_body::age_parameter_for_years(years);
        let mut p = model.params(ftx_body::Phenotype {
            gender,
            age,
            height: th[0],
            weight: th[1],
            muscle: th[2],
            proportions: th[3],
        });
        for (j, n) in FREE[N_PHENOTYPE..].iter().enumerate() {
            p.local_changes[model.local_change_index(n).unwrap()] = th[N_PHENOTYPE + j];
        }
        let rest = model.rest(&p).unwrap();
        let height = model.anthropometry(&rest).height;
        let posed = model
            .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
            .unwrap();
        let frames = BodyFrames::new(&model, &posed).unwrap();
        let want = tape_readings(&faces, height, &posed, &frames).expect("sections");
        let mass = model.anthropometry(&rest).mass;
        let fit = fit_tape(
            &model,
            &Wearer {
                years,
                gender,
                stature_mm: want[0],
                weight_kg: Some(mass),
            },
            &targets(&want),
            &pose,
        )
        .unwrap();
        if std::env::var_os("FTX_TAPE_DIAGNOSTICS").is_some() {
            println!("FIT_TAPE_DIAGNOSTICS {fit:?}");
        }
        let dm = fit.mass_kg / mass - 1.0;
        println!(
            "  weight         target {mass:7.2}  body {:7.2}  ({:+.2} %)",
            fit.mass_kg,
            dm * 100.0
        );
        if dm.abs() > 0.01 {
            fails.push(format!("{years} y weight: {:+.2} %", dm * 100.0));
        }
        println!(
            "{years} y, gender {gender}: {} iterations, free {:?}",
            fit.iterations,
            fit.free.map(|x| (x * 1000.0).round() / 1000.0)
        );
        for r in &fit.residuals {
            let tol = if is_girth(&r.name) { 3.0 } else { 2.0 };
            let d = r.body_mm - r.target_mm;
            println!(
                "  {:14} target {:7.1}  body {:7.1}  ({d:+.2})",
                r.name, r.target_mm, r.body_mm
            );
            if d.abs() > tol {
                fails.push(format!("{years} y {}: {d:+.2} mm", r.name));
            }
        }
    }
    assert!(fails.is_empty(), "not recovered: {fails:?}");
}

#[test]
#[ignore = "needs the converted Anny model"]
fn reachable_stature_outside_the_height_only_range_is_fitted() {
    let model = model();
    let years = 2.5;
    let gender = 0.5;
    for (height, local_length) in [(0.0, -0.25), (1.0, 0.25)] {
        let mut params = model.params(ftx_body::Phenotype {
            age: ftx_body::age_parameter_for_years(years),
            gender,
            height,
            ..ftx_body::Phenotype::default()
        });
        params.local_changes[model
            .local_change_index("measure-upperleg-height-incr")
            .unwrap()] = local_length;
        let stature_mm = model.anthropometry(&model.rest(&params).unwrap()).height * 1000.0;
        let wearer = Wearer {
            years,
            gender,
            stature_mm,
            weight_kg: None,
        };
        assert_eq!(
            ftx_body::fit_stature(&model, &wearer).unwrap_err().code,
            ftx_core::RefusalCode::OutOfRange
        );
        let fit = fit_tape(&model, &wearer, &[], &Pose::drape()).unwrap();
        let achieved = fit.readings[0].expect("the requested stature must be available");
        assert!(
            (achieved - stature_mm).abs() < 2.0,
            "height endpoint {height}, requested {stature_mm} mm, achieved {achieved} mm"
        );
        assert_eq!(fit.residuals.len(), 1);
        assert_eq!(fit.residuals[0].target_mm, stature_mm);
        assert_eq!(fit.residuals[0].body_mm, achieved);
        assert!(
            fit.free[..N_PHENOTYPE]
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
        );
        assert!(
            fit.free[N_PHENOTYPE..]
                .iter()
                .all(|v| (-1.0..=1.0).contains(v))
        );
    }
}

#[test]
#[ignore = "needs the converted Anny model"]
fn explicit_stature_target_selects_the_same_fixed_local_regularization() {
    let model = model();
    let wearer = Wearer {
        years: 2.5,
        gender: 0.5,
        stature_mm: 920.0,
        weight_kg: None,
    };
    let waist = TapeTarget {
        name: "waist".into(),
        value_mm: 530.0,
        sigma_mm: None,
        guess: false,
    };
    let fallback = fit_tape(
        &model,
        &wearer,
        std::slice::from_ref(&waist),
        &Pose::drape(),
    )
    .unwrap();
    let explicit = fit_tape(
        &model,
        &Wearer {
            stature_mm: 600.0,
            ..wearer
        },
        &[
            TapeTarget {
                name: "stature".into(),
                value_mm: 920.0,
                sigma_mm: None,
                guess: false,
            },
            waist,
        ],
        &Pose::drape(),
    )
    .unwrap();
    assert_eq!(explicit.free, fallback.free);
    assert_eq!(explicit.readings, fallback.readings);
    assert_eq!(explicit.residuals, fallback.residuals);
    assert_eq!(explicit.iterations, fallback.iterations);
}

#[test]
#[ignore = "needs the converted Anny model"]
fn the_reference_toddler_is_fitted() {
    let model = model();
    let wearer = Wearer {
        years: 2.5,
        gender: 0.5,
        stature_mm: 920.0,
        weight_kg: None,
    };
    // the reference wearer's fused values (Ottobre chart priors at 92 cm), in TAPE_FIELDS order
    let want = [
        920.0, 540.0, 530.0, 580.0, 530.0, 372.5, 288.8, 210.6, 204.5, 146.9, 156.8, 109.8, 320.0,
        231.0, 225.0, 251.2, 483.8, 80.0, 225.7, 396.6, 540.0,
    ];
    let faces: Vec<[usize; 3]> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    let (p, _) = ftx_body::fit_stature(&model, &wearer).unwrap();
    let rest = model.rest(&p).unwrap();
    let posed = model
        .pose(
            &rest,
            &pose_deltas(&model, &rest, &Pose::drape(), 1.0).unwrap(),
        )
        .unwrap();
    let frames = BodyFrames::new(&model, &posed).unwrap();
    let before = tape_readings(&faces, model.anthropometry(&rest).height, &posed, &frames).unwrap();
    println!(
        "stature only: {:?}",
        TAPE_FIELDS
            .iter()
            .zip(before)
            .map(|(n, v)| format!("{n} {v:.1}"))
            .collect::<Vec<_>>()
    );
    let fit = fit_tape(&model, &wearer, &targets(&want), &Pose::drape()).unwrap();
    println!(
        "{} iterations, free {:?}",
        fit.iterations,
        fit.free.map(|x| (x * 1000.0).round() / 1000.0)
    );
    for r in &fit.residuals {
        println!(
            "  {:14} target {:7.1}  body {:7.1}  ({:+.1})",
            r.name,
            r.target_mm,
            r.body_mm,
            r.body_mm - r.target_mm
        );
    }
    // every measurement within 3 mm, the definition-limited lengths within 2σ of the fit (the chart's
    // outseam and shoulder length are not both reachable with its crotch height); the priors keep the
    // shape natural
    for r in &fit.residuals {
        let tol = if fit_sigma(&r.name) > 3.0 {
            2.0 * fit_sigma(&r.name)
        } else {
            3.0
        };
        assert!((r.body_mm - r.target_mm).abs() < tol, "{r:?}");
    }
}

/// The armpit is where a horizontal section stops cutting the arm and the trunk apart, well above the `chest`
/// landmark, on slim and broad bodies of every age.
#[test]
#[ignore = "needs the converted Anny model"]
fn the_armpit_is_where_arm_and_trunk_part() {
    let model = model();
    let faces: Vec<[usize; 3]> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    // (years, gender, stature, [chest, waist, hip]), all invented
    for (years, gender, stature_mm, girths) in [
        (0.4, 0.5, 620.0, [405.0, 400.0, 400.0]),
        (2.5, 0.5, 920.0, [540.0, 530.0, 580.0]),
        (10.0, 1.0, 1400.0, [690.0, 610.0, 760.0]),
        (30.0, 1.0, 1650.0, [920.0, 780.0, 1000.0]),
        (30.0, 1.0, 1600.0, [1120.0, 980.0, 1160.0]),
        (30.0, 0.0, 1780.0, [1040.0, 960.0, 1040.0]),
    ] {
        let wearer = Wearer {
            years,
            gender,
            stature_mm,
            weight_kg: None,
        };
        let tape: Vec<TapeTarget> = ["chest", "waist", "hip"]
            .iter()
            .zip(girths)
            .map(|(n, v)| TapeTarget {
                name: (*n).into(),
                value_mm: v,
                sigma_mm: None,
                guess: false,
            })
            .collect();
        let fit = fit_tape(&model, &wearer, &tape, &Pose::drape()).unwrap();
        let rest = model.rest(&fit.params).unwrap();
        let deltas = pose_deltas(&model, &rest, &Pose::drape(), 1.0).unwrap();
        let posed = model.pose(&rest, &deltas).unwrap();
        let frames = BodyFrames::new(&model, &posed).unwrap();
        let mm: Vec<_> = posed.vertices.iter().map(|v| *v * 1000.0).collect();
        let armpit = ftx_body::tape::armpit_height(&mm, &faces, &frames).unwrap();
        // How far the section round the trunk's middle reaches towards the right arm.
        let reach = |h: f64| {
            ftx_body::tape::section_loops(&mm, &faces, frames.floor_z + h)
                .iter()
                .map(|l| {
                    l.iter().fold((0.0_f64, 0.0_f64), |(lo, hi), p| {
                        (lo.min(p[0]), hi.max(p[0]))
                    })
                })
                .filter(|(lo, hi)| *lo < -20.0 && *hi > 20.0)
                .map(|(lo, _)| -lo)
                .fold(0.0, f64::max)
        };
        let (below, above) = (reach(armpit - 1.0), reach(armpit + 1.0));
        let chest = frames.landmark_h("torso", "chest").unwrap();
        println!(
            "{years} y, chest {}: armpit {armpit:.0}, {:.0} above the chest landmark; section reaches {below:.0} below it, {above:.0} above",
            girths[0],
            armpit - chest
        );
        assert!(above > below + 20.0, "{below} {above}");
        assert!(armpit > chest + 20.0, "{armpit} {chest}");
    }
}

/// A measured belly depth moves the belly to it and little else, and a fit without one does not use the shape.
#[test]
#[ignore = "needs the converted Anny model"]
fn a_measured_belly_depth_shapes_the_belly() {
    let model = model();
    let faces: Vec<[usize; 3]> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    // (name, years, gender, stature, [chest, waist, hip]), all invented
    let people = [
        ("toddler", 2.5, 0.5, 920.0, [540.0, 530.0, 580.0]),
        ("child", 6.0, 0.0, 1160.0, [600.0, 550.0, 630.0]),
        ("woman", 30.0, 1.0, 1650.0, [920.0, 780.0, 1000.0]),
        ("man", 30.0, 0.0, 1780.0, [1040.0, 960.0, 1040.0]),
    ];
    for (name, years, gender, stature_mm, girths) in people {
        let wearer = Wearer {
            years,
            gender,
            stature_mm,
            weight_kg: None,
        };
        let tape: Vec<TapeTarget> = ["chest", "waist", "hip"]
            .iter()
            .zip(girths)
            .map(|(n, v)| TapeTarget {
                name: (*n).into(),
                value_mm: v,
                sigma_mm: None,
                guess: false,
            })
            .collect();
        let depth_of = |params: &ftx_body::BodyParams| {
            let rest = model.rest(params).unwrap();
            let deltas = pose_deltas(&model, &rest, &Pose::drape(), 1.0).unwrap();
            let posed = model.pose(&rest, &deltas).unwrap();
            let frames = BodyFrames::new(&model, &posed).unwrap();
            let mm: Vec<_> = posed.vertices.iter().map(|v| *v * 1000.0).collect();
            ftx_body::tape::belly_depth(&ftx_body::tape::Slicer::new(&mm, &faces, 5.0), &frames)
                .unwrap()
        };
        let plain = fit_tape(&model, &wearer, &tape, &Pose::drape()).unwrap();
        assert_eq!(plain.belly, 0.0);
        let before = depth_of(&plain.params);
        for step in [10.0, 25.0, 40.0] {
            let mut with = tape.clone();
            with.push(TapeTarget {
                name: ftx_body::BELLY_DEPTH.into(),
                value_mm: before + step,
                sigma_mm: Some(10.0),
                guess: false,
            });
            let fit = fit_tape(&model, &wearer, &with, &Pose::drape()).unwrap();
            let misses: Vec<String> = fit
                .residuals
                .iter()
                .map(|r| format!("{} {:+.1}", r.name, r.body_mm - r.target_mm))
                .collect();
            println!(
                "{name} {before:.1} + {step}: belly {:+.3}, {} iterations after {}; {}",
                fit.belly,
                fit.iterations - plain.iterations,
                plain.iterations,
                misses.join(", ")
            );
            let belly = fit.residuals.last().unwrap();
            assert_eq!(belly.name, ftx_body::BELLY_DEPTH);
            assert!((belly.body_mm - depth_of(&fit.params)).abs() < 1e-9);
            assert!((belly.body_mm - belly.target_mm).abs() < 10.0, "{belly:?}");
            for (r, was) in fit.residuals.iter().zip(&plain.residuals) {
                assert_eq!(r.name, was.name);
                assert!(
                    (r.body_mm - was.body_mm).abs() < 3.0,
                    "{name}: {r:?}, {was:?}"
                );
            }
        }
    }
}

/// Builds far from the average the solve starts from, invented and mutually plausible. With an average cup
/// the fuller woman's bust could only come from weight: her arm ended 71 mm short and her neck base 82 mm
/// large. The other two never needed the cup, so theirs must not move.
#[test]
#[ignore = "needs the converted Anny model"]
fn a_full_tape_far_from_the_average_build_is_not_left_stuck() {
    let model = model();
    // (name, years, gender, the readings in TAPE_FIELDS order)
    let people: [(&str, f64, f64, [f64; N_TAPE]); 3] = [
        (
            "fuller woman, 162 cm",
            40.0,
            1.0,
            [
                1620.0, 1120.0, 980.0, 1160.0, 1030.0, 735.0, 660.0, 420.0, 405.0, 245.0, 350.0,
                170.0, 575.0, 440.0, 415.0, 400.0, 560.0, 125.0, 385.0, 790.0, 1030.0,
            ],
        ),
        (
            "woman, 165 cm",
            30.0,
            1.0,
            [
                1650.0, 900.0, 740.0, 970.0, 1030.0, 760.0, 560.0, 365.0, 360.0, 225.0, 280.0,
                155.0, 585.0, 450.0, 405.0, 370.0, 555.0, 122.0, 350.0, 690.0, 1030.0,
            ],
        ),
        (
            "man, 178 cm",
            35.0,
            0.0,
            [
                1780.0, 980.0, 860.0, 990.0, 1070.0, 810.0, 570.0, 385.0, 375.0, 230.0, 320.0,
                175.0, 640.0, 490.0, 445.0, 410.0, 575.0, 155.0, 400.0, 700.0, 1070.0,
            ],
        ),
    ];
    for (name, years, gender, want) in people {
        let wearer = Wearer {
            years,
            gender,
            stature_mm: want[0],
            weight_kg: None,
        };
        for sigma in [None, Some(5.0)] {
            let mut asked = targets(&want);
            for t in &mut asked {
                t.sigma_mm = sigma;
            }
            let fit = fit_tape(&model, &wearer, &asked, &Pose::drape()).unwrap();
            let mut misses: Vec<(f64, &str)> = fit
                .residuals
                .iter()
                .map(|r| (r.body_mm - r.target_mm, r.name.as_str()))
                .collect();
            misses.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
            println!(
                "{name}, sigma {sigma:?}: {} iterations, {:.1} kg, cup {:.3}, {:.1?}",
                fit.iterations,
                fit.mass_kg,
                fit.params.cupsize,
                &misses[..6]
            );
            assert!(misses[0].0.abs() < 30.0, "{name}: {misses:?}");
            assert_eq!(fit.params.cupsize != 0.5, name.starts_with("fuller"));
        }
    }
}

/// The last fit is kept (`ftx-vv3k`): the same request is answered from memory, and another tape, wearer, pose or
/// model never is. The reading is the chest, which moves with the arms.
#[test]
#[ignore = "needs the converted Anny model"]
fn a_repeated_fit_is_remembered_and_a_different_one_is_not_mistaken_for_it() {
    let (model, pose) = (model(), Pose::drape());
    let wearer = Wearer {
        years: 2.5,
        gender: 1.0,
        stature_mm: 920.0,
        weight_kg: None,
    };
    let chest = |value_mm: f64| {
        vec![TapeTarget {
            name: "chest".into(),
            value_mm,
            sigma_mm: None,
            guess: false,
        }]
    };
    let timed = |model: &AnnyModel, wearer: &Wearer, targets: &[TapeTarget], pose: &Pose| {
        let start = std::time::Instant::now();
        let fit = fit_tape(model, wearer, targets, pose).unwrap();
        (fit.params, start.elapsed().as_secs_f64())
    };
    let (first, slow) = timed(&model, &wearer, &chest(530.0), &pose);
    // A model loaded again from the same file is the same model.
    let again = AnnyModel::load(&default_model_path().unwrap(), false).unwrap();
    let (second, quick) = timed(&again, &wearer, &chest(530.0), &pose);
    assert_eq!(first, second);
    assert!(quick < 0.5 * slow, "{quick} s after {slow} s");

    let mut data = model.data().clone();
    for v in &mut data.template_vertices {
        v.x *= 1.01;
    }
    let wider = AnnyModel::from_data(data).unwrap();
    let heavy = Wearer {
        weight_kg: Some(15.0),
        ..wearer
    };
    for (what, (other, _)) in [
        ("tape", timed(&model, &wearer, &chest(550.0), &pose)),
        ("wearer", timed(&model, &heavy, &chest(530.0), &pose)),
        (
            "pose",
            timed(&model, &wearer, &chest(530.0), &Pose::a_pose(45.0)),
        ),
        ("model", timed(&wider, &wearer, &chest(530.0), &pose)),
    ] {
        assert_ne!(first, other, "another {what}");
    }
    assert_eq!(first, timed(&model, &wearer, &chest(530.0), &pose).0);
}

/// Fitting from little (plan §9.4): stature and weight only. Synthetic children and an adult of known
/// stature and mass are reached within 2 mm and 1 %, and a heavier wearer of the same stature gets a
/// heavier body (larger girths), not just a heavier number.
#[test]
#[ignore = "needs the converted Anny model"]
fn stature_and_weight_alone() {
    let model = model();
    let pose = Pose::drape();
    let stature_only = |stature: f64| {
        vec![TapeTarget {
            name: "stature".to_string(),
            value_mm: stature,
            sigma_mm: None,
            guess: false,
        }]
    };
    let mut waists = Vec::new();
    for (years, gender, stature, kg) in [
        (2.5, 0.5, 920.0, 12.0),
        (2.5, 0.5, 920.0, 15.5),
        (6.0, 0.0, 1160.0, 21.0),
        (35.0, 1.0, 1650.0, 62.0),
    ] {
        let fit = fit_tape(
            &model,
            &Wearer {
                years,
                gender,
                stature_mm: stature,
                weight_kg: Some(kg),
            },
            &stature_only(stature),
            &pose,
        )
        .unwrap();
        assert!(fit.readings.iter().all(Option::is_some));
        if std::env::var_os("FTX_TAPE_DIAGNOSTICS").is_some() {
            println!("FIT_TAPE_DIAGNOSTICS {fit:?}");
        }
        println!(
            "{years} y {stature} mm {kg} kg: body {:.1} mm {:.2} kg, waist {:.1} mm, free {:?}",
            fit.readings[0].unwrap(),
            fit.mass_kg,
            fit.readings[2].unwrap(),
            &fit.free[..4]
        );
        assert!(
            (fit.readings[0].unwrap() - stature).abs() < 2.0,
            "{years} y stature"
        );
        assert!((fit.mass_kg / kg - 1.0).abs() < 0.01, "{years} y weight");
        if years == 2.5 {
            waists.push(fit.readings[2].unwrap());
        }
    }
    assert!(
        waists[1] > waists[0] + 20.0,
        "a heavier toddler has a larger waist: {waists:?}"
    );
}

#[test]
#[ignore = "needs the converted Anny model"]
fn stature_and_weight_fit_retains_pose_validation() {
    let model = model();
    let wearer = Wearer {
        years: 2.5,
        gender: 0.5,
        stature_mm: 920.0,
        weight_kg: Some(12.0),
    };
    let refusal = fit_tape(&model, &wearer, &[], &Pose::a_pose(f64::NAN)).unwrap_err();
    assert_eq!(refusal.code, ftx_core::RefusalCode::OutOfRange);
}

#[test]
#[ignore = "needs the converted Anny model"]
fn nappy_is_calibrated_to_seat_over_nappy() {
    let model = model();
    let pose = Pose::drape();
    let wearer = Wearer {
        years: 2.5,
        gender: 0.5,
        stature_mm: 920.0,
        weight_kg: None,
    };
    let (bare_params, _) = ftx_body::fit_stature(&model, &wearer).unwrap();
    let rest = model.rest(&bare_params).unwrap();
    let posed = model
        .pose(&rest, &pose_deltas(&model, &rest, &pose, 1.0).unwrap())
        .unwrap();
    let frames = BodyFrames::new(&model, &posed).unwrap();
    let faces: Vec<[usize; 3]> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    let bare_seat = ftx_body::seat_girth(&faces, &posed, &frames).unwrap();
    let target = bare_seat + 60.0;
    let (_, s, achieved) = ftx_body::calibrate_nappy(&model, &bare_params, &pose, target).unwrap();
    assert!(s > 0.0 && s < ftx_body::MAX_NAPPY_SIZE, "s = {s}");
    assert!(
        (achieved - target).abs() < 0.05,
        "target {target:.2} mm vs achieved {achieved:.2} mm"
    );
    assert!(ftx_body::calibrate_nappy(&model, &bare_params, &pose, bare_seat - 10.0).is_err());
    assert!(ftx_body::calibrate_nappy(&model, &bare_params, &pose, bare_seat + 400.0).is_err());
}
