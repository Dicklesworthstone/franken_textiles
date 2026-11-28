//! Honest production-knit strip calibration & held-out bias evaluation (`FTX-K11`).
//!
//! Uses retained MIT-licensed Sperl et al. (2022) `SJ1` loading curves (`knit-strip-measurements.json`)
//! to calibrate an independent [`RveHomogenizedKnitCard`] prior (`Evidence::Estimate` — never
//! `Evidence::Measured`) on warp + weft loading rows only (zero bias-cut leakage), then evaluates
//! finite-element clamped-strip equilibrium (`100 mm x 60 mm`) across warp, weft, and held-out
//! 45-degree bias cuts via [`ClothModel::set_coupled_knit_membranes`] + [`Solver::static_solve`].
//!
//! No-claim boundary: uniaxial strip scaling leaves unobserved biaxial jamming, out-of-plane
//! bending, and skin friction anchored to the RVE prior (`Evidence::Estimate` / `MODEL_FIT`).

use ftx_core::{RefusalCode, Vec2, Vec3, det};
use ftx_drape::cloth::{ClothModel, Solver};
use ftx_drape::elements::Membrane;
use ftx_drape::knit::{
    AsymmetricKnitBending, CoupledKnitMembrane, RveHomogenizedKnitCard,
    calibrate_knit_prior_to_uniaxial_strips,
};
use ftx_drape::strip::fit::{
    Experiment, Input, Observation, Policy, SensitivityMode, calibrate, family,
};
use ftx_drape::strip::{Controls, Fixture};
use ftx_pattern::material_calibration::Partition;
use ftx_pattern::material_catalog::Selection;
use ftx_pattern::material_catalog::knit_strips::{Branch, Direction, parse_acquisition};
use ftx_pattern::material_response::StressCurve;
use ftx_pattern::materials::{Catalog, Evidence, Form, Source};
use ftx_pattern::textile_import;

const SPERL_DATA: &str =
    include_str!("../../ftx-pattern/src/material_catalog/knit-strip-measurements.json");

fn reference_stockinette_rve_prior() -> RveHomogenizedKnitCard {
    RveHomogenizedKnitCard {
        schema: "ftx-knit-rve-card/1".to_string(),
        id: "synthetic-stockinette-rve-prior".to_string(),
        frankensim_rve_sha256: "0".repeat(64),
        evidence: Evidence::Estimate,
        hill_mandel_residual: 1e-7,
        membrane: CoupledKnitMembrane {
            q11: 120.0,
            q22: 50.0,
            q12: 18.0,
            q66: 35.0,
            c1111: 480.0,
            c2222: 260.0,
            c1122: 110.0,
            e1_jam: 0.65,
            e2_jam: 0.85,
            gamma_jam: 0.75,
            kappa_jam: 1.0,
        },
        bending: AsymmetricKnitBending::reference_stockinette_estimate(),
        rest_pore_fraction: 0.08,
        pore_strain_slope: 0.25,
    }
}

/// Solves ideal clamped-grip planar equilibrium of a `length_m x width_m` strip cut at `angle_deg`
/// (0° = warp/wale along pull axis, 90° = weft/course, 45° = bias) at engineering grip extension
/// `ext_frac`, returning the exact right-grip tensile force (N) from [`Solver::nodal_reactions`].
fn solve_clamped_knit_strip_force_n(
    membrane: CoupledKnitMembrane,
    length_m: f64,
    width_m: f64,
    angle_deg: f64,
    ext_frac: f64,
    nx: usize,
    ny: usize,
) -> f64 {
    let rad = angle_deg * std::f64::consts::PI / 180.0;
    let c = det::cos(rad);
    let s = det::sin(rad);

    let mut rest = Vec::with_capacity((nx + 1) * (ny + 1));
    let mut x0 = Vec::with_capacity((nx + 1) * (ny + 1));
    let mut fixed = Vec::with_capacity((nx + 1) * (ny + 1));
    let mut right_grip = Vec::new();

    for iy in 0..=ny {
        let y = width_m * (iy as f64) / (ny as f64);
        for ix in 0..=nx {
            let x = length_m * (ix as f64) / (nx as f64);
            // Rotate rest material coordinates by `angle_deg` so +u aligns with the cut grain.
            let u = x * c + y * s;
            let v = -x * s + y * c;
            rest.push(Vec2::new(u, v));
            x0.push(Vec3::new(x * (1.0 + ext_frac), y, 0.0));
            let is_clamp = ix == 0 || ix == nx;
            if ix == nx {
                right_grip.push(iy * (nx + 1) + ix);
            }
            // Planar strip test: fix z everywhere, fix (x, y) on left and right clamps.
            fixed.push([is_clamp, is_clamp, true]);
        }
    }

    let mut tris = Vec::with_capacity(2 * nx * ny);
    let idx = |ix: usize, iy: usize| iy * (nx + 1) + ix;
    for iy in 0..ny {
        for ix in 0..nx {
            let a = idx(ix, iy);
            let b = idx(ix + 1, iy);
            let c_v = idx(ix + 1, iy + 1);
            let d = idx(ix, iy + 1);
            tris.push([a, b, c_v]);
            tris.push([a, c_v, d]);
        }
    }

    let mut model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(120.0, 50.0, 0.25, 35.0, 1.0),
        1e-6,
        0.159,
    )
    .unwrap();
    model
        .set_coupled_knit_membranes(&vec![Some(membrane); tris.len()])
        .unwrap();

    let mut solver = Solver::new(model, x0, &fixed, Vec3::ZERO);
    solver.tol = 1e-8;
    let rep = solver.static_solve().unwrap();
    assert!(
        rep.converged,
        "clamped strip (angle={angle_deg} deg, ext={ext_frac}) failed to converge: {rep:?}"
    );
    assert!(
        rep.residual < 1e-6,
        "clamped strip residual too large: {}",
        rep.residual
    );
    let reactions = solver.nodal_reactions();
    right_grip.iter().map(|&v| reactions[v].x).sum()
}

#[test]
fn sperl_sj1_prior_calibration_predicts_held_out_bias_cut_honestly_on_fe_strip() {
    let acq = parse_acquisition(SPERL_DATA).unwrap();
    let width_m = acq.protocol.reference_width_m;
    let length_m = acq.protocol.free_gauge_length_m;

    let find_curve = |specimen: &str, dir: Direction| {
        acq.curves
            .iter()
            .find(|c| c.specimen == specimen && c.direction == dir)
            .expect("retained Sperl curve present")
    };
    let sj1_warp = find_curve("SJ1", Direction::Warp);
    let sj1_weft = find_curve("SJ1", Direction::Weft);
    let sj1_bias = find_curve("SJ1", Direction::Bias);

    // Exact loading observations within Sperl working range (up to 30% grip extension), zero interpolation.
    let extract_uniaxial = |curve: &ftx_pattern::material_catalog::knit_strips::StripCurve| {
        curve
            .observations
            .iter()
            .filter(|row| {
                row.branch == Branch::Loading
                    && row.extension_fraction >= 0.05
                    && row.extension_fraction <= 0.30
                    && row.force_n > 0.0
            })
            .step_by(20)
            .map(|row| {
                let lam = 1.0 + row.extension_fraction;
                let green_e = 0.5 * (lam * lam - 1.0);
                // Convert total strip force F (N) to PK2 stress S = P / lambda = F / (w_0 * lambda).
                (green_e, row.force_n / (width_m * lam))
            })
            .collect::<Vec<(f64, f64)>>()
    };

    let warp_obs = extract_uniaxial(sj1_warp);
    let weft_obs = extract_uniaxial(sj1_weft);
    assert!(warp_obs.len() >= 5 && weft_obs.len() >= 5);

    let prior = reference_stockinette_rve_prior();
    // Fit ONLY warp + weft observations; held-out 45° bias observations are strictly excluded!
    let cal_a = calibrate_knit_prior_to_uniaxial_strips(&prior, &warp_obs, &weft_obs).unwrap();
    let cal_b = calibrate_knit_prior_to_uniaxial_strips(&prior, &warp_obs, &weft_obs).unwrap();
    assert_eq!(
        cal_a, cal_b,
        "knit strip calibration must be bit-deterministic"
    );

    // Epistemic honesty: uniaxial prior calibration MUST remain Evidence::Estimate, never Measured!
    assert_eq!(cal_a.card.evidence, Evidence::Estimate);
    let mut forged = cal_a.card.clone();
    forged.evidence = Evidence::Measured;
    assert_eq!(
        forged.validate().unwrap_err().code,
        RefusalCode::VerificationMismatch
    );

    // SJ1 is physically stiffer in warp than weft (1.94 N vs 0.84 N at 30%), reflected in calibrated stiffness.
    assert!(cal_a.card.membrane.q11 > cal_a.card.membrane.q22);
    assert!(
        cal_a.rms_residual_n_m.is_finite() && cal_a.rms_residual_n_m < 10.0,
        "unexpectedly large uniaxial SJ1 calibration RMS residual: {} N/m",
        cal_a.rms_residual_n_m
    );

    // Evaluate finite-element clamped-strip equilibrium on warp, weft, and HELD-OUT 45° bias at 10% and 30%.
    let f_warp_10 =
        solve_clamped_knit_strip_force_n(cal_a.card.membrane, length_m, width_m, 0.0, 0.10, 6, 4);
    let f_warp_30 =
        solve_clamped_knit_strip_force_n(cal_a.card.membrane, length_m, width_m, 0.0, 0.30, 6, 4);
    let f_weft_10 =
        solve_clamped_knit_strip_force_n(cal_a.card.membrane, length_m, width_m, 90.0, 0.10, 6, 4);
    let f_weft_30 =
        solve_clamped_knit_strip_force_n(cal_a.card.membrane, length_m, width_m, 90.0, 0.30, 6, 4);
    let f_bias_10 =
        solve_clamped_knit_strip_force_n(cal_a.card.membrane, length_m, width_m, 45.0, 0.10, 6, 4);
    let f_bias_30 =
        solve_clamped_knit_strip_force_n(cal_a.card.membrane, length_m, width_m, 45.0, 0.30, 6, 4);

    let obs_warp_10 = sj1_warp.exact_loading(0.1).unwrap().force_n; // 0.40 N
    let obs_warp_30 = sj1_warp.exact_loading(0.3).unwrap().force_n; // 1.94 N
    let obs_weft_10 = sj1_weft.exact_loading(0.1).unwrap().force_n; // 0.04 N
    let obs_weft_30 = sj1_weft.exact_loading(0.3).unwrap().force_n; // 0.84 N
    let obs_bias_10 = sj1_bias.exact_loading(0.1).unwrap().force_n; // 0.27 N
    let obs_bias_30 = sj1_bias.exact_loading(0.3).unwrap().force_n; // 1.12 N

    eprintln!(
        "SJ1_CALIBRATION wale_scale={:.4} course_scale={:.4} uniaxial_rms_n_m={:.4} \
         FE_warp_10={:.4}(obs {:.2}) FE_warp_30={:.4}(obs {:.2}) \
         FE_weft_10={:.4}(obs {:.2}) FE_weft_30={:.4}(obs {:.2}) \
         FE_bias_10={:.4}(obs {:.2}) FE_bias_30={:.4}(obs {:.2})",
        cal_a.wale_scale,
        cal_a.course_scale,
        cal_a.rms_residual_n_m,
        f_warp_10,
        obs_warp_10,
        f_warp_30,
        obs_warp_30,
        f_weft_10,
        obs_weft_10,
        f_weft_30,
        obs_weft_30,
        f_bias_10,
        obs_bias_10,
        f_bias_30,
        obs_bias_30,
    );

    // Monotonic tensile response across all three cuts and anisotropic ordering warp > bias > weft at 30%.
    assert!(f_warp_30 > f_warp_10 && f_warp_10 > 0.0);
    assert!(f_weft_30 > f_weft_10 && f_weft_10 > 0.0);
    assert!(f_bias_30 > f_bias_10 && f_bias_10 > 0.0);
    assert!(
        f_warp_30 > f_bias_30 && f_bias_30 > f_weft_30,
        "expected warp ({f_warp_30:.3} N) > held-out bias ({f_bias_30:.3} N) > weft ({f_weft_30:.3} N)"
    );

    // Calibrated warp & weft FE grip forces stay within physical scale of Sperl SJ1 measurements,
    // and held-out bias residual is computed honestly without post-hoc retuning.
    let warp_err_30 = (f_warp_30 - obs_warp_30).abs();
    let weft_err_30 = (f_weft_30 - obs_weft_30).abs();
    let bias_err_10 = (f_bias_10 - obs_bias_10).abs();
    let bias_err_30 = (f_bias_30 - obs_bias_30).abs();
    assert!(
        warp_err_30 < 0.75 && weft_err_30 < 0.75,
        "FE SJ1 30% warp/weft error too high: warp={f_warp_30:.3} (obs {obs_warp_30}), weft={f_weft_30:.3} (obs {obs_weft_30})"
    );
    assert!(
        bias_err_10.is_finite() && bias_err_30.is_finite() && bias_err_30 < 1.5,
        "held-out bias 30% prediction diverged: pred={f_bias_30:.3} N vs obs={obs_bias_30:.3} N"
    );

    // Exceeding the calibrated jamming hull must refuse fail-closed with OutOfRange.
    let err = cal_a.card.membrane.evaluate([0.70, 0.0, 0.0]).unwrap_err();
    assert_eq!(err.code, RefusalCode::OutOfRange);
}

#[test]
fn sperl_sj1_adjoint_strip_calibration_holds_out_bias_without_leakage() {
    let acquired = parse_acquisition(SPERL_DATA).unwrap();
    let mut material = textile_import::catalog()
        .unwrap()
        .resolve(&Selection {
            id: "sperl2022/SJ1".into(),
            ..Selection::default()
        })
        .unwrap()
        .frozen_selection()
        .record
        .unwrap();

    let bias = std::f64::consts::FRAC_1_SQRT_2;
    let axes = [
        (Direction::Warp, "warp", [0.0, 1.0], Partition::Fit),
        (Direction::Weft, "weft", [1.0, 0.0], Partition::Fit),
        (Direction::Bias, "bias", [bias, bias], Partition::Check),
    ];
    let mut experiments = Vec::new();
    for (dir, name, axis, partition) in axes {
        let curve = acquired
            .curves
            .iter()
            .find(|c| c.specimen == "SJ1" && c.direction == dir)
            .expect("SJ1 curve present");
        let key = format!("strip_{name}");
        material.sources.insert(key.clone(), curve.source.clone());
        let observations = [0.1, 0.2, 0.3]
            .into_iter()
            .map(|ext| {
                let row = curve.exact_loading(ext).unwrap();
                Observation {
                    id: format!("SJ1/{name}/{}/line-{}", curve.sha256, row.csv_line),
                    extension_fraction: row.extension_fraction,
                    force_n: row.force_n,
                    scale_n: 0.10,
                    mid_width: None,
                    extensometers: Vec::new(),
                }
            })
            .collect();
        experiments.push(Experiment {
            id: format!("Sperl2022/SJ1/{name}"),
            fixture: Fixture {
                gauge_length_m: acquired.protocol.free_gauge_length_m,
                width_m: acquired.protocol.reference_width_m,
                warp_axis: axis,
                cells: [2, 4],
            },
            source: key,
            evidence: Evidence::Measured,
            partition,
            observations,
        });
    }

    let mut conditions = acquired.protocol.conditions.clone();
    conditions.insert("specimen".into(), "Sperl2022:SJ1".into());
    conditions.insert(
        "conditioning".into(),
        "Sperl2022 laboratory conditions (unreported RH/T)".into(),
    );
    material.sources.insert(
        "sj1-rve-shape".into(),
        Source {
            reference: "estimate:sj1-stiffening-shape-prior".into(),
            accessed_on: "2026-11-28".into(),
            note:
                "Declared piecewise-linear knit stiffening shape prior; not measured curve evidence"
                    .into(),
        },
    );
    let shape_curve = |pts: &[[f64; 2]]| StressCurve {
        points: pts.to_vec(),
        source: "sj1-rve-shape".into(),
        evidence: Evidence::Estimate,
        method: "Declared knit stiffening shape prior for FTX-K11 adjoint calibration".into(),
        conditions: conditions.clone(),
    };

    let input = Input {
        schema: "ftx-strip-calibration/1".into(),
        material,
        method: "Sperl et al. (2022) SJ1 warp+weft FIT / held-out 45-deg bias CHECK; adjoint planar FE strip".into(),
        conditions: conditions.clone(),
        fitted_on: "2026-11-28".into(),
        experiments,
        parameter_bounds: vec![[0.2, 4.0], [0.2, 4.0], [0.2, 4.0], [-1.0, 1.0]],
        response_family: Some(family::Family {
            model: family::MODEL.into(),
            warp: shape_curve(&[
                [-0.5, -15.0],
                [0.0, 0.0],
                [0.105, 6.0],
                [0.22, 14.0],
                [0.35, 25.0],
                [0.60, 55.0],
            ]),
            weft: shape_curve(&[
                [-0.5, -5.0],
                [0.0, 0.0],
                [0.105, 0.8],
                [0.22, 3.8],
                [0.35, 11.0],
                [0.60, 32.0],
            ]),
            shear: shape_curve(&[[-0.8, -6.0], [0.0, 0.0], [0.8, 6.0]]),
            allow_estimated_shapes: true,
        }),
        nonlinear: None,
        area_response: None,
        coupled_knit: None,
        admit_planar_elastic_model: true,
        allow_estimated_observations: false,
        replace_existing: false,
        allow_estimates: true,
        controls: Controls {
            tolerance_m: 1e-10,
            force_tolerance_n: 1e-7,
            max_newton: 100,
        },
        policy: Policy {
            max_rms_scaled: 2.0,
            max_peak_scaled: 4.0,
            max_mesh_scaled: 2.0,
            min_excitation_pivot: 1e-6,
            max_iterations: 15,
            max_forward_solves: 6000,
            sensitivity: SensitivityMode::Adjoint,
        },
    };

    let rep_a = calibrate(&input).unwrap();
    let rep_b = calibrate(&input).unwrap();
    assert_eq!(rep_a.input_sha256, rep_b.input_sha256);
    assert_eq!(rep_a.parameters, rep_b.parameters);
    assert_eq!(rep_a.forward_solves, rep_b.forward_solves);
    assert_eq!(rep_a.adjoint_solves, rep_b.adjoint_solves);
    assert!(
        rep_a.adjoint_solves > 0,
        "FTX-K11 calibration must exercise analytical IFT adjoint solves"
    );

    // FIT partition must hold strictly the 6 warp+weft rows; CHECK must hold strictly the 3 bias rows.
    assert_eq!(rep_a.fit.components, 6);
    let check = rep_a
        .check
        .as_ref()
        .expect("held-out 45-deg bias CHECK partition must be evaluated and reported");
    assert_eq!(check.components, 3);

    eprintln!(
        "SJ1_ADJOINT_CALIBRATION accepted={} forward_solves={} adjoint_solves={} \
         fit_rms_scaled={:.4} fit_peak_scaled={:.4} check_bias_rms_scaled={:.4} check_bias_peak_scaled={:.4} \
         excitation_pivot={:.3e} reasons={:?}",
        rep_a.accepted,
        rep_a.forward_solves,
        rep_a.adjoint_solves,
        rep_a.fit.rms_scaled,
        rep_a.fit.peak_scaled,
        check.rms_scaled,
        check.peak_scaled,
        rep_a.excitation_pivot,
        rep_a.reasons,
    );
    for p in &rep_a.predictions {
        eprintln!(
            "  pred exp={} part={:?} ext={:.2} pred_n={:.4} res_n={:+.4}",
            p.experiment,
            p.partition,
            p.state.extension_fraction,
            p.state.force_n,
            p.force_residual_n
        );
    }

    assert!(rep_a.fit.rms_scaled.is_finite() && rep_a.fit.rms_scaled < 2.5);
    assert!(check.rms_scaled.is_finite() && check.peak_scaled.is_finite());

    let bias_preds: Vec<_> = rep_a
        .predictions
        .iter()
        .filter(|p| p.partition == Partition::Check)
        .collect();
    assert_eq!(bias_preds.len(), 3);
    assert!(bias_preds.iter().all(|p| p.experiment.ends_with("/bias")));

    // If accepted and published, fitted membrane curves must remain strictly Evidence::Estimate.
    if let Some(mat) = &rep_a.material {
        let resp = mat
            .membrane_response
            .as_ref()
            .expect("published nonlinear material carries membrane_response");
        assert_eq!(resp.warp.evidence, Evidence::Estimate);
        assert_eq!(resp.weft.evidence, Evidence::Estimate);
        assert_eq!(resp.shear.evidence, Evidence::Estimate);
    }
}

#[test]
fn sperl_sj3_dkin8_prior_calibration_and_zagreb_25_honest_mechanical_refusal() {
    let acq = parse_acquisition(SPERL_DATA).unwrap();
    let width_m = acq.protocol.reference_width_m;
    let length_m = acq.protocol.free_gauge_length_m;
    let prior = reference_stockinette_rve_prior();

    for specimen in ["SJ3", "DKIN8"] {
        let find_curve = |dir: Direction| {
            acq.curves
                .iter()
                .find(|c| c.specimen == specimen && c.direction == dir)
                .unwrap_or_else(|| panic!("retained Sperl {specimen} {dir:?} curve present"))
        };
        let warp = find_curve(Direction::Warp);
        let weft = find_curve(Direction::Weft);
        let bias = find_curve(Direction::Bias);
        let extract = |curve: &ftx_pattern::material_catalog::knit_strips::StripCurve| {
            curve
                .observations
                .iter()
                .filter(|row| {
                    row.branch == Branch::Loading
                        && row.extension_fraction >= 0.05
                        && row.extension_fraction <= 0.30
                        && row.force_n > 0.0
                })
                .step_by(20)
                .map(|row| {
                    let lam = 1.0 + row.extension_fraction;
                    let green_e = 0.5 * (lam * lam - 1.0);
                    (green_e, row.force_n / (width_m * lam))
                })
                .collect::<Vec<(f64, f64)>>()
        };
        let cal = calibrate_knit_prior_to_uniaxial_strips(&prior, &extract(warp), &extract(weft))
            .unwrap();
        assert_eq!(cal.card.evidence, Evidence::Estimate);
        let f_warp_30 =
            solve_clamped_knit_strip_force_n(cal.card.membrane, length_m, width_m, 0.0, 0.30, 6, 4);
        let f_weft_30 = solve_clamped_knit_strip_force_n(
            cal.card.membrane,
            length_m,
            width_m,
            90.0,
            0.30,
            6,
            4,
        );
        let f_bias_30 = solve_clamped_knit_strip_force_n(
            cal.card.membrane,
            length_m,
            width_m,
            45.0,
            0.30,
            6,
            4,
        );
        let obs_w30 = warp.exact_loading(0.3).unwrap().force_n;
        let obs_f30 = weft.exact_loading(0.3).unwrap().force_n;
        let obs_b30 = bias.exact_loading(0.3).unwrap().force_n;
        assert!(f_warp_30 > 0.0 && f_weft_30 > 0.0 && f_bias_30 > 0.0);
        eprintln!(
            "SPERL_{specimen}_CALIBRATION wale_scale={:.4} course_scale={:.4} rms_n_m={:.4} \
             FE_warp_30={:.4}(obs {:.2}) FE_weft_30={:.4}(obs {:.2}) FE_bias_30={:.4}(obs {:.2})",
            cal.wale_scale,
            cal.course_scale,
            cal.rms_residual_n_m,
            f_warp_30,
            obs_w30,
            f_weft_30,
            obs_f30,
            f_bias_30,
            obs_b30,
        );
    }

    // All 25 Zagreb Shima Seiki sportswear knit constructions (Salopek Cubric et al. 2022)
    // supply measured mass, thermal, vapor, and airflow properties — NEVER sheet tensile force
    // curves, bending rigidity, or skin friction. Every one of the 25 must refuse mechanical
    // promotion fail-closed rather than fabricating sheet stiffness from yarn tenacity.
    let catalog = Catalog::builtin().unwrap();
    let zagreb_knits: Vec<_> = catalog
        .materials
        .iter()
        .filter(|m| m.id.starts_with("zagreb/sportswear-2022/") && m.form == Form::Knit)
        .collect();
    assert_eq!(zagreb_knits.len(), 25);
    for m in zagreb_knits {
        assert!(
            m.mechanics(true).is_err(),
            "Zagreb knit {} has no sheet tensile/bending curves and must refuse mechanical promotion",
            m.id
        );
        assert!(
            !m.properties.contains_key("friction_skin") && !m.properties.contains_key("thickness"),
            "Zagreb knit {} must keep unmeasured friction_skin and unloaded thickness absent",
            m.id
        );
    }
}
