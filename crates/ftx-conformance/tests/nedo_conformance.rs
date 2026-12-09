//! NeDO (Neural Deformable Optimizer, Zhou et al. 2026) conformance, known-answer physics,
//! and determinism test suite.
//!
//! Four-Claims boundaries:
//! - **Parity:** Verified against pinned PyTorch `zhojyu/nedo` (`ef77a7c9`) oracle fixtures:
//!   - `tests/fixtures/oracle/nedo/nedo-synthetic-v1.json` (unconditional).
//!   - `tests/fixtures/oracle/nedo/nedo-2026-12-05-reference.json` (`#[ignore]`; run with
//!     `FTX_NEDO_WEIGHTS=/path/to/nedo-2026-12-05.ftxnedo cargo test -p ftx-conformance --test nedo_conformance -- --include-ignored`).
//! - **Physics:** Known-answer tests (free fall, hanging cloth equilibrium, body+self contact
//!   with thickness gap, DiscreteShells crease branch safety, multi-component history isolation).
//! - **Fit:** Never claimed.
//! - **Performance:** Measured separately in `crates/ftx-drape/benches/nedo_vs_newton.rs`.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

use ftx_conformance::fixture_dir;
use ftx_core::receipt::Sha256;
use ftx_core::{Vec2, Vec3};
use ftx_drape::cloth::{ClothModel, Solver, grid};
use ftx_drape::contact::{Body, Contact};
use ftx_drape::elements::Membrane;
use ftx_drape::nedo::dat::{ee_division_plane, plane_truncation_t, vt_division_plane};
use ftx_drape::nedo::{
    AxisFrame, MeshGraph, NedoHistory, NedoScratch, NedoUpstreamProvenance, NedoWeights,
    expected_param_count, forward_step,
};
use ftx_drape::run::DrapeOptions;
use ftx_drape::{BendingModel, NedoPolish, NedoTruncation, NewtonStrategy};
use serde_json::Value;

fn read_nedo_fixture(name: &str) -> Value {
    let path = fixture_dir().join("nedo").join(name);
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn synthetic_test_weights(width: usize, depth: usize, seed: u64) -> Arc<NedoWeights> {
    let n = expected_param_count(width, depth);
    let mut state = seed | 1;
    let mut params = Vec::with_capacity(n);
    for _ in 0..n {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let u = ((state >> 40) as f32) / ((1u32 << 24) as f32);
        params.push((u - 0.5) * 0.08);
    }
    let w = NedoWeights::from_raw_params(
        width,
        depth,
        1e-4,
        1e-5,
        params,
        NedoUpstreamProvenance {
            repo: "conformance-synthetic".into(),
            commit: "synthetic".into(),
            checkpoint: format!("synth-w{width}-d{depth}-s{seed}"),
            checkpoint_sha256: "0".repeat(64),
            license: "Apache-2.0".into(),
        },
    )
    .expect("build synthetic weights");
    let bytes = w.to_ftxnedo_bytes(true).expect("encode synthetic weights");
    Arc::new(NedoWeights::from_ftxnedo_bytes(&bytes).expect("decode synthetic weights"))
}

fn v3(v: &Value) -> Vec3 {
    Vec3::new(
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
    )
}

fn parse_vec3_list(v: &Value) -> Vec<Vec3> {
    v.as_array().expect("vec3 array").iter().map(v3).collect()
}

fn parse_edges(v: &Value) -> Vec<[usize; 2]> {
    v.as_array()
        .expect("edge array")
        .iter()
        .map(|e| {
            [
                e[0].as_u64().unwrap() as usize,
                e[1].as_u64().unwrap() as usize,
            ]
        })
        .collect()
}

fn assert_nedo_cases_match(cases: &[Value], weights: &NedoWeights, nn_tol: f64, label: &str) {
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let n = case["num_verts"].as_u64().unwrap() as usize;
        let edges = parse_edges(&case["edges"]);
        let pinned: Vec<bool> = case["pinned"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_bool().unwrap())
            .collect();
        let free: Vec<[bool; 3]> = pinned.iter().map(|&p| [!p; 3]).collect();
        let graph = MeshGraph::from_edges(n, &edges).expect("build graph");
        let mut history = NedoHistory::zeros(n, weights.initial_scale());
        let mut scratch = NedoScratch::default();

        for (step_idx, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let grad = parse_vec3_list(&step["gradient"]);
            let expected_raw = parse_vec3_list(&step["expected_update"]);
            let expected_applied = parse_vec3_list(&step["expected_applied_update"]);
            let expected_log_scale: [f64; 3] = [
                step["expected_log_scale"][0].as_f64().unwrap(),
                step["expected_log_scale"][1].as_f64().unwrap(),
                step["expected_log_scale"][2].as_f64().unwrap(),
            ];

            let upd = forward_step(
                weights,
                &graph,
                &grad,
                &free,
                AxisFrame::Identity,
                &mut history,
                &mut scratch,
            )
            .expect("forward_step");

            let mut max_raw_err = 0.0_f64;
            for (u, exp) in upd.iter().zip(&expected_raw) {
                max_raw_err = max_raw_err
                    .max((u.x - exp.x).abs())
                    .max((u.y - exp.y).abs())
                    .max((u.z - exp.z).abs());
            }
            assert!(
                max_raw_err <= nn_tol,
                "{label}/{name}[{step_idx}]: raw update max err {max_raw_err:.3e} > {nn_tol:.3e}"
            );
            for k in 0..3 {
                let ls_err = (history.log_scale[0][k] - expected_log_scale[k]).abs();
                assert!(
                    ls_err <= nn_tol,
                    "{label}/{name}[{step_idx}] log_scale[{k}]: err {ls_err:.3e} > {nn_tol:.3e}"
                );
            }

            if let Some(trunc_arr) = step["truncation_factors"].as_array() {
                let applied: Vec<Vec3> = upd
                    .iter()
                    .enumerate()
                    .map(|(i, &u)| {
                        if pinned[i] {
                            Vec3::ZERO
                        } else {
                            u * trunc_arr[i].as_f64().unwrap()
                        }
                    })
                    .collect();
                for (i, (a, exp)) in applied.iter().zip(&expected_applied).enumerate() {
                    let err = (*a - *exp).norm();
                    assert!(
                        err <= nn_tol,
                        "{label}/{name}[{step_idx}] v{i}: applied err {err:.3e} > {nn_tol:.3e}"
                    );
                }
                history
                    .record_applied_update(&applied, AxisFrame::Identity)
                    .expect("record applied update");
            }
        }
    }
}

#[test]
fn synthetic_pytorch_oracle_parity_and_dat_exactness() {
    let doc: Value = read_nedo_fixture("nedo-synthetic-v1.json");
    assert_eq!(doc["schema"], "ftx-nedo-oracle/1");

    for model in doc["models"].as_array().unwrap() {
        let id = model["id"].as_str().unwrap();
        let width = model["width"].as_u64().unwrap() as usize;
        let depth = model["depth"].as_u64().unwrap() as usize;
        let initial_scale = model["initial_scale"].as_f64().unwrap();
        let eps = model["layer_norm_eps"].as_f64().unwrap();
        let params: Vec<f32> = model["weights_f32"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        let weights = NedoWeights::from_raw_params(
            width,
            depth,
            initial_scale,
            eps,
            params,
            NedoUpstreamProvenance {
                repo: "zhojyu/nedo".into(),
                commit: doc["upstream_commit"].as_str().unwrap().into(),
                checkpoint: id.into(),
                checkpoint_sha256: "0".repeat(64),
                license: "Apache-2.0".into(),
            },
        )
        .unwrap();
        assert_eq!(
            weights.payload_sha256(),
            model["weights_sha256"].as_str().unwrap()
        );
        assert_nedo_cases_match(model["cases"].as_array().unwrap(), &weights, 1e-5, id);
    }

    // Verify exact DAT VT & EE separator oracle parity against PyTorch (<= 1e-12).
    for c in doc["dat_vt_cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let gamma = c["gamma"].as_f64().unwrap();
        let thickness = c["thickness"].as_f64().unwrap();
        let dp = vt_division_plane(
            v3(&c["v"]),
            v3(&c["dv"]),
            [v3(&c["t0"]), v3(&c["t1"]), v3(&c["t2"])],
            [v3(&c["dt0"]), v3(&c["dt1"]), v3(&c["dt2"])],
            thickness,
        );
        let exp = &c["expected"];
        assert_eq!(dp.is_some(), exp["valid"].as_bool().unwrap(), "{name}");
        let dp = dp.expect("valid VT plane");
        assert!((dp.normal - v3(&exp["normal"])).norm() <= 1e-12, "{name}");
        assert!((dp.plane - v3(&exp["plane"])).norm() <= 1e-12, "{name}");
        assert!(
            (dp.gap - exp["gap"].as_f64().unwrap()).abs() <= 1e-12,
            "{name}"
        );
        assert!(
            (dp.margin - exp["margin"].as_f64().unwrap()).abs() <= 1e-12,
            "{name}"
        );
        let fracs = [
            plane_truncation_t(
                v3(&c["v"]),
                v3(&c["dv"]),
                dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
            plane_truncation_t(
                v3(&c["t0"]),
                v3(&c["dt0"]),
                -dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
            plane_truncation_t(
                v3(&c["t1"]),
                v3(&c["dt1"]),
                -dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
            plane_truncation_t(
                v3(&c["t2"]),
                v3(&c["dt2"]),
                -dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
        ];
        for (i, (got, exp_f)) in fracs
            .iter()
            .zip(exp["fractions"].as_array().unwrap())
            .enumerate()
        {
            assert!(
                (got - exp_f.as_f64().unwrap()).abs() <= 1e-12,
                "{name} frac[{i}]: {got} vs {}",
                exp_f
            );
        }
    }

    for c in doc["dat_ee_cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let gamma = c["gamma"].as_f64().unwrap();
        let thickness = c["thickness"].as_f64().unwrap();
        let dp = ee_division_plane(
            [v3(&c["a0"]), v3(&c["a1"])],
            [v3(&c["da0"]), v3(&c["da1"])],
            [v3(&c["b0"]), v3(&c["b1"])],
            [v3(&c["db0"]), v3(&c["db1"])],
            thickness,
        );
        let exp = &c["expected"];
        assert_eq!(dp.is_some(), exp["valid"].as_bool().unwrap(), "{name}");
        let dp = dp.expect("valid EE plane");
        assert!((dp.normal - v3(&exp["normal"])).norm() <= 1e-12, "{name}");
        assert!((dp.plane - v3(&exp["plane"])).norm() <= 1e-12, "{name}");
        assert!(
            (dp.gap - exp["gap"].as_f64().unwrap()).abs() <= 1e-12,
            "{name}"
        );
        assert!(
            (dp.margin - exp["margin"].as_f64().unwrap()).abs() <= 1e-12,
            "{name}"
        );
        let fracs = [
            plane_truncation_t(
                v3(&c["a0"]),
                v3(&c["da0"]),
                dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
            plane_truncation_t(
                v3(&c["a1"]),
                v3(&c["da1"]),
                dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
            plane_truncation_t(
                v3(&c["b0"]),
                v3(&c["db0"]),
                -dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
            plane_truncation_t(
                v3(&c["b1"]),
                v3(&c["db1"]),
                -dp.normal,
                dp.plane,
                gamma,
                dp.margin,
            ),
        ];
        for (i, (got, exp_f)) in fracs
            .iter()
            .zip(exp["fractions"].as_array().unwrap())
            .enumerate()
        {
            assert!(
                (got - exp_f.as_f64().unwrap()).abs() <= 1e-12,
                "{name} frac[{i}]: {got} vs {}",
                exp_f
            );
        }
    }
}

/// Real pinned `checkpoints/2026-12-05.pt` parity and descent test against
/// `tests/fixtures/oracle/nedo/nedo-2026-12-05-reference.json`.
///
/// Run after converting the pinned checkpoint with `tools/nedo/convert_nedo.py`:
/// `FTX_NEDO_WEIGHTS=/path/to/nedo-2026-12-05.ftxnedo cargo test -p ftx-conformance --test nedo_conformance -- --include-ignored`
#[test]
#[ignore = "requires converted pinned checkpoints/2026-12-05.pt via FTX_NEDO_WEIGHTS"]
fn pinned_2026_12_05_checkpoint_matches_upstream_pytorch_oracle() {
    let weights_path = std::env::var("FTX_NEDO_WEIGHTS")
        .map(PathBuf::from)
        .expect("set FTX_NEDO_WEIGHTS to converted checkpoints/2026-12-05.ftxnedo");
    let doc: Value = read_nedo_fixture("nedo-2026-12-05-reference.json");
    assert_eq!(doc["schema"], "ftx-nedo-reference/1");

    let weights = Arc::new(NedoWeights::from_file(&weights_path).expect("load pinned .ftxnedo"));
    assert_eq!(weights.width(), 96);
    assert_eq!(weights.depth(), 1);
    assert_eq!(weights.param_count(), 113_574);
    assert_eq!(
        weights.payload_sha256(),
        doc["payload_sha256"].as_str().unwrap(),
        "loaded .ftxnedo payload SHA-256 does not match pinned checkpoints/2026-12-05.pt"
    );

    assert_nedo_cases_match(
        doc["cases"].as_array().unwrap(),
        &weights,
        1e-5,
        "2026-12-05.pt",
    );

    // Also verify the real trained 113,574-param checkpoint runs cleanly on a real FrankenTextiles
    // hanging cloth mesh (z-up -> SO(3) YUpCanonical frame) in both FixedIterations and Polished modes!
    let (rest, tris) = grid(0.15, 0.15, 6, 6, Vec2::ZERO);
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.25)).collect();
    let mut fixed = vec![[false; 3]; x0.len()];
    for f in fixed.iter_mut().take(7) {
        *f = [true; 3];
    }
    let model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(200.0, 200.0, 0.25, 80.0, 1.0),
        2e-5,
        0.20,
    )
    .unwrap();
    let mut s_nedo = Solver::new(
        model.clone(),
        x0.clone(),
        &fixed,
        Vec3::new(0.0, 0.0, -9.81),
    );
    s_nedo.set_nedo_weights(Arc::clone(&weights));
    s_nedo.newton_strategy = NewtonStrategy::Nedo {
        iterations: 8,
        polish: NedoPolish::FixedIterations,
        truncation: NedoTruncation::Dat,
        inertial_predictor: true,
        monotone_guard: true,
    };

    let mut s_pn = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.81));
    let h = 1.0 / 24.0;
    let r_nedo = s_nedo.step(h).expect("real 2026-12-05 fixed-budget step");
    let r_pn = s_pn.step(h).expect("projected newton step");
    assert!(r_nedo.converged);
    assert!(r_nedo.nedo_fixed_budget);
    assert_eq!(r_nedo.nedo_iterations, 8);
    assert!(r_nedo.residual.is_finite());
    assert!(r_pn.converged);

    // Warm-started polish with real 2026-12-05 weights must match exact ProjectedNewton equilibrium.
    let mut s_polish = Solver::new(
        s_pn.model.clone(),
        s_pn.x.clone(),
        &fixed,
        Vec3::new(0.0, 0.0, -9.81),
    );
    s_polish.v = s_pn.v.clone();
    s_polish.set_nedo_weights(weights);
    s_polish.newton_strategy = NewtonStrategy::nedo_default();
    let r_polish = s_polish.step(h).expect("real 2026-12-05 polished step");
    let r_pn2 = s_pn.step(h).expect("pn step 2");
    assert!(r_polish.converged && !r_polish.nedo_fixed_budget);
    assert!(r_pn2.converged);
    let max_diff = s_polish
        .x
        .iter()
        .zip(&s_pn.x)
        .map(|(a, b)| (*a - *b).norm())
        .fold(0.0_f64, f64::max);
    assert!(
        max_diff <= 1e-6,
        "real 2026-12-05 polished step disagreed with ProjectedNewton by {max_diff:.3e} m"
    );
}

#[test]
fn nedo_kat_free_fall_analytic_trajectory() {
    let rest = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(0.05, 0.0),
        Vec2::new(0.0, 0.05),
    ];
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 1.0)).collect();
    let fixed = [[false; 3]; 3];
    let g = Vec3::new(0.0, 0.0, -9.81);
    let model = ClothModel::new(
        rest,
        &[[0, 1, 2]],
        Membrane::orthotropic(100.0, 100.0, 0.2, 40.0, 1.0),
        1e-5,
        0.2,
    )
    .unwrap();

    let mut s = Solver::new(model, x0, &fixed, g);
    s.set_nedo_weights(synthetic_test_weights(16, 1, 42));
    s.newton_strategy = NewtonStrategy::nedo_default();

    let h = 1.0 / 24.0;
    let mut z_expected = 1.0_f64;
    let mut vz_expected = 0.0_f64;
    for step in 0..6 {
        let rep = s.step(h).expect("free-fall step");
        assert!(rep.converged, "step {step} failed");
        vz_expected += g.z * h;
        z_expected += vz_expected * h;
        for (vi, p) in s.x.iter().enumerate() {
            assert!(
                (p.z - z_expected).abs() <= 1e-9,
                "step {step} v{vi}: z={} expected {z_expected}",
                p.z
            );
        }
    }
}

#[test]
fn nedo_kat_hanging_cloth_equilibrium_matches_projected_newton() {
    let (rest, tris) = grid(0.125, 0.125, 5, 5, Vec2::ZERO);
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.30)).collect();
    let mut fixed = vec![[false; 3]; x0.len()];
    for f in fixed.iter_mut().take(6) {
        *f = [true; 3];
    }
    let model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(150.0, 150.0, 0.25, 60.0, 1.0),
        2e-5,
        0.2,
    )
    .unwrap();
    let g = Vec3::new(0.0, 0.0, -9.81);

    let mut s_pn = Solver::new(model.clone(), x0.clone(), &fixed, g);
    let mut s_nedo = Solver::new(model, x0, &fixed, g);
    s_nedo.set_nedo_weights(synthetic_test_weights(16, 1, 99));
    s_nedo.newton_strategy = NewtonStrategy::nedo_default();

    let h = 1.0 / 24.0;
    for step in 0..8 {
        assert!(s_pn.step(h).unwrap().converged);
        let rn = s_nedo.step(h).unwrap();
        assert!(rn.converged && rn.nedo_iterations > 0 && !rn.nedo_fixed_budget);
        let max_err = s_pn
            .x
            .iter()
            .zip(&s_nedo.x)
            .map(|(a, b)| (*a - *b).norm())
            .fold(0.0_f64, f64::max);
        assert!(
            max_err <= 1e-5,
            "step {step}: Nedo(ProjectedNewton) vs ProjectedNewton max pos err {max_err:.3e} m"
        );
    }
}

#[test]
fn nedo_kat_contact_drape_with_thickness_and_self_contact_is_penetration_free() {
    let (rest, tris) = grid(0.10, 0.10, 4, 4, Vec2::ZERO);
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.012)).collect();
    let fixed = vec![[false; 3]; x0.len()];
    let model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(120.0, 120.0, 0.25, 48.0, 1.0),
        2e-5,
        0.18,
    )
    .unwrap();

    // Rigid horizontal plate at z = 0 with outward +z normal.
    let body_verts = vec![
        Vec3::new(-0.2, -0.2, 0.0),
        Vec3::new(0.4, -0.2, 0.0),
        Vec3::new(0.4, 0.4, 0.0),
        Vec3::new(-0.2, 0.4, 0.0),
    ];
    let body_tris = vec![[0, 1, 2], [0, 2, 3]];
    let body = Body::new(body_verts, body_tris, 0.05).unwrap();
    let mut cp = DrapeOptions::default().contact;
    cp.thickness = 0.0015;
    cp.dhat = 0.005;
    let mut sp = cp;
    sp.thickness = 0.002;

    let weights = synthetic_test_weights(16, 1, 777);
    for (label, strategy) in [
        ("nedo_polished", NewtonStrategy::nedo_default()),
        ("nedo_fixed_dat", NewtonStrategy::nedo_fixed_default()),
    ] {
        let contact = Contact::new(body.clone(), cp, tris.clone(), |a, b| {
            (x0[a] - x0[b]).norm()
        })
        .with_self_contact(&x0, sp)
        .expect("self contact init");
        let mut solver = Solver::new(
            model.clone(),
            x0.clone(),
            &fixed,
            Vec3::new(0.0, 0.0, -9.81),
        );
        solver.contact = Some(contact);
        solver.set_nedo_weights(Arc::clone(&weights));
        solver.newton_strategy = strategy;

        for step in 0..8 {
            let rep = solver.step(1.0 / 24.0).expect(label);
            assert!(rep.converged, "{label} step {step}");
            let c = solver.contact.as_ref().unwrap();
            assert!(
                c.first_intersection(&solver.x).is_none(),
                "{label} step {step}: intersection detected"
            );
            let min_z = solver.x.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
            assert!(
                min_z > cp.thickness,
                "{label} step {step}: min_z={min_z:.6} violated body thickness {:.6}",
                cp.thickness
            );
        }
    }
}

#[test]
fn nedo_kat_discrete_shells_crease_stays_on_valid_branch() {
    let rest = vec![
        Vec2::ZERO,
        Vec2::new(0.04, 0.0),
        Vec2::new(0.02, 0.04),
        Vec2::new(0.02, -0.04),
    ];
    let tris = vec![[0, 1, 2], [1, 0, 3]];
    let x0 = vec![
        Vec3::new(0.0, 0.0, 0.1),
        Vec3::new(0.04, 0.0, 0.1),
        Vec3::new(0.02, 0.04, 0.1),
        Vec3::new(0.02, -0.04, 0.1),
    ];
    let fixed = [[true; 3], [true; 3], [true; 3], [false; 3]];
    let mut model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(120.0, 120.0, 0.25, 48.0, 1.0),
        5e-4,
        0.2,
    )
    .unwrap();
    model.bending_model = BendingModel::DiscreteShells;
    model
        .set_hinge_rest_angles(&[60.0_f64.to_radians()])
        .unwrap();

    let mut s_pn = Solver::new(model.clone(), x0.clone(), &fixed, Vec3::ZERO);
    let mut s_nedo = Solver::new(model, x0, &fixed, Vec3::ZERO);
    s_nedo.set_nedo_weights(synthetic_test_weights(16, 1, 314));
    s_nedo.newton_strategy = NewtonStrategy::nedo_default();

    for step in 0..6 {
        assert!(s_pn.step(1.0 / 24.0).unwrap().converged);
        assert!(s_nedo.step(1.0 / 24.0).unwrap().converged);
        let max_err = s_pn
            .x
            .iter()
            .zip(&s_nedo.x)
            .map(|(a, b)| (*a - *b).norm())
            .fold(0.0_f64, f64::max);
        assert!(
            max_err <= 1e-6,
            "DiscreteShells crease step {step}: max err {max_err:.3e} m"
        );
    }
}

#[test]
fn nedo_kat_multi_component_history_independence() {
    // Two disconnected triangles (component A: 0..3, component B: 3..6).
    // Perturbing component B heavily must NOT change component A's NeDO trajectory bit-for-bit
    // when component_ranges = [0..3, 3..6] (Paper Algorithm 1 multi-component isolation).
    let weights = synthetic_test_weights(16, 1, 2718);
    let rest = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(0.05, 0.0),
        Vec2::new(0.0, 0.05),
        Vec2::new(1.0, 0.0),
        Vec2::new(1.05, 0.0),
        Vec2::new(1.0, 0.05),
    ];
    let tris = vec![[0, 1, 2], [3, 4, 5]];
    let fixed = [
        [true; 3], [false; 3], [false; 3], [true; 3], [false; 3], [false; 3],
    ];
    let x_base: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.2)).collect();
    let mut x_stretched_b = x_base.clone();
    x_stretched_b[4].x += 0.04;
    x_stretched_b[5].y += 0.04;

    let model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(200.0, 200.0, 0.25, 80.0, 1.0),
        1e-5,
        0.2,
    )
    .unwrap();
    let mut s1 = Solver::new(model.clone(), x_base, &fixed, Vec3::new(0.0, 0.0, -9.81));
    let mut s2 = Solver::new(model, x_stretched_b, &fixed, Vec3::new(0.0, 0.0, -9.81));
    for s in [&mut s1, &mut s2] {
        s.set_nedo_weights(Arc::clone(&weights));
        s.set_nedo_component_ranges(Some(vec![0..3, 3..6])).unwrap();
        // Pure Paper Algorithm 1 multi-component neural rollout (without global scalar energy
        // coupling from inertial_predictor or monotone_guard) must keep components bit-isolated.
        s.newton_strategy = NewtonStrategy::Nedo {
            iterations: 8,
            polish: NedoPolish::FixedIterations,
            truncation: NedoTruncation::Dat,
            inertial_predictor: false,
            monotone_guard: false,
        };
    }

    for step in 0..4 {
        s1.step(1.0 / 24.0).unwrap();
        s2.step(1.0 / 24.0).unwrap();
        for v in 0..3 {
            assert_eq!(
                s1.x[v].x.to_bits(),
                s2.x[v].x.to_bits(),
                "step {step} v{v}.x leaked across component boundary"
            );
            assert_eq!(
                s1.x[v].y.to_bits(),
                s2.x[v].y.to_bits(),
                "step {step} v{v}.y leaked across component boundary"
            );
            assert_eq!(
                s1.x[v].z.to_bits(),
                s2.x[v].z.to_bits(),
                "step {step} v{v}.z leaked across component boundary"
            );
        }
    }
}

#[test]
fn nedo_determinism_digest_is_bit_identical_across_repeated_runs() {
    let run_once = || -> [u8; 32] {
        let (rest, tris) = grid(0.125, 0.125, 5, 5, Vec2::ZERO);
        let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.015)).collect();
        let fixed = vec![[false; 3]; x0.len()];
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(150.0, 150.0, 0.25, 60.0, 1.0),
            2e-5,
            0.2,
        )
        .unwrap();
        let body = Body::new(
            vec![
                Vec3::new(-0.2, -0.2, 0.0),
                Vec3::new(0.4, -0.2, 0.0),
                Vec3::new(0.4, 0.4, 0.0),
                Vec3::new(-0.2, 0.4, 0.0),
            ],
            vec![[0, 1, 2], [0, 2, 3]],
            0.05,
        )
        .unwrap();
        let cp = DrapeOptions::default().contact;
        let contact = Contact::new(body, cp, tris, |a, b| (x0[a] - x0[b]).norm());
        let mut solver = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.81));
        solver.contact = Some(contact);
        solver.set_nedo_weights(synthetic_test_weights(32, 1, 2026));
        solver.newton_strategy = NewtonStrategy::nedo_default();

        let mut h = Sha256::new();
        for _ in 0..6 {
            let rep = solver.step(1.0 / 24.0).unwrap();
            assert!(rep.converged);
            for p in &solver.x {
                h.update(&p.x.to_bits().to_le_bytes());
                h.update(&p.y.to_bits().to_le_bytes());
                h.update(&p.z.to_bits().to_le_bytes());
            }
            h.update(&rep.residual.to_bits().to_le_bytes());
            h.update(&(rep.nedo_iterations as u64).to_le_bytes());
            h.update(&(rep.iterations as u64).to_le_bytes());
        }
        h.finalize()
    };

    let d1 = run_once();
    let d2 = run_once();
    assert_eq!(
        d1, d2,
        "NeDO trajectory digest must be bit-identical across runs"
    );
}

#[test]
fn nedo_shared_native_wasm_determinism_digest_is_reproducible() {
    let d1 = ftx_drape::nedo::determinism_digest_json(None).expect("synthetic digest 1");
    let d2 = ftx_drape::nedo::determinism_digest_json(None).expect("synthetic digest 2");
    assert_eq!(d1, d2, "shared determinism digest must be bit-identical");
    for key in [
        "nedo_polished",
        "nedo_fixed_k4",
        "nedo_whitened_fixed_k4",
        "subspace_vbd_polished",
    ] {
        let hex = d1[key]["digest"].as_str().expect("digest hex");
        assert_eq!(hex.len(), 64, "{key} digest must be 64 hex chars");
    }

    // If pinned weights are provided via FTX_NEDO_WEIGHTS, verify reproducibility on them too.
    if let Ok(path) = std::env::var("FTX_NEDO_WEIGHTS")
        && !path.trim().is_empty()
    {
        let bytes = std::fs::read(&path).expect("read FTX_NEDO_WEIGHTS");
        let r1 = ftx_drape::nedo::determinism_digest_json(Some(&bytes)).expect("pinned digest 1");
        let r2 = ftx_drape::nedo::determinism_digest_json(Some(&bytes)).expect("pinned digest 2");
        assert_eq!(r1, r2, "pinned checkpoint digest must be bit-identical");
        assert_eq!(r1["weights_kind"], "provided");
    }
}

#[test]
fn nedo_kat_characterized_nonlinear_membrane_never_exits_strain_domain() {
    use ftx_core::RefusalCode;
    use ftx_pattern::material_catalog::Selection;
    use ftx_pattern::materials::{CATALOG_SCHEMA, Catalog, Material};

    // Build a characterized tabulated nonlinear membrane with a tight strain domain:
    // warp/weft in [-0.05, 0.05], shear in [-0.05, 0.05].
    let nl_json = serde_json::json!({
        "id": "synthetic-tight-domain-nonlinear",
        "name": "Synthetic tight-domain nonlinear sheet for NeDO OutOfRange KAT",
        "form": "woven",
        "properties": {
            "areal_density": {"value": 0.2, "unit": "kg/m2", "evidence": "estimate", "source": "test", "method": "KAT"},
            "bending_rigidity": {"value": 0.00003, "unit": "N*m", "evidence": "estimate", "source": "test", "method": "KAT"},
            "thickness": {"value": 0.0006, "unit": "m", "evidence": "estimate", "source": "test", "method": "KAT"},
            "friction_skin": {"value": 0.3, "unit": "1", "evidence": "estimate", "source": "test", "method": "KAT"},
            "friction_self": {"value": 0.4, "unit": "1", "evidence": "estimate", "source": "test", "method": "KAT"}
        },
        "membrane_response": {
            "model": "tabulated_green_strain/1",
            "warp": {
                "points": [[-0.05, -10.0], [-0.01, -2.0], [0.0, 0.0], [0.02, 5.0], [0.05, 25.0]],
                "source": "test", "evidence": "estimate", "method": "KAT"
            },
            "weft": {
                "points": [[-0.05, -8.0], [-0.01, -1.6], [0.0, 0.0], [0.02, 4.0], [0.05, 20.0]],
                "source": "test", "evidence": "estimate", "method": "KAT"
            },
            "shear": {
                "points": [[-0.05, -4.0], [-0.01, -0.8], [0.0, 0.0], [0.01, 0.8], [0.05, 4.0]],
                "source": "test", "evidence": "estimate", "method": "KAT"
            },
            "coupling": {"value": 5.0, "unit": "N/m", "evidence": "estimate", "source": "test", "method": "KAT"}
        },
        "sources": {
            "test": {"reference": "test:nedo-tight-domain", "accessed_on": "2026-12-09", "note": "Synthetic KAT"}
        }
    });
    let nl_record: Material = serde_json::from_value(nl_json).expect("parse nonlinear material");
    let sel = Selection {
        id: nl_record.id.clone(),
        record: Some(nl_record),
        overrides: Default::default(),
        sources: Default::default(),
        allow_estimates: true,
        expected_sha256: None,
    };
    let snap = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: Vec::new(),
    }
    .resolve(&sel)
    .expect("resolve nonlinear material");
    let compiled = snap
        .membrane_response()
        .expect("compile response")
        .expect("compiled nonlinear membrane");
    let strain_bounds = compiled.strain_range();

    let (rest, tris) = grid(0.08, 0.08, 2, 2, Vec2::ZERO);
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.2)).collect();
    let mut fixed = vec![[false; 3]; x0.len()];
    for f in fixed.iter_mut().take(3) {
        *f = [true; 3];
    }
    let mut model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(250.0, 200.0, 0.0, 80.0, 1.0),
        3e-5,
        0.2,
    )
    .unwrap();
    model
        .set_membrane_responses(&vec![Some(compiled); tris.len()])
        .expect("bind nonlinear membrane responses");

    // Deliberately aggressive initial_scale = 0.05 m (exceeds 0.05 Green strain on a 40 mm edge!)
    // so raw NeDO proposals shoot outside the characterized domain and MUST be halved back in.
    let n_params = expected_param_count(16, 1);
    let mut state = 9001_u64;
    let mut params = Vec::with_capacity(n_params);
    for _ in 0..n_params {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let u = ((state >> 40) as f32) / ((1u32 << 24) as f32);
        params.push((u - 0.5) * 0.25);
    }
    let aggressive_weights = Arc::new(
        NedoWeights::from_raw_params(
            16,
            1,
            0.05,
            1e-5,
            params,
            NedoUpstreamProvenance {
                repo: "conformance-synthetic".into(),
                commit: "synthetic".into(),
                checkpoint: "aggressive-domain-test".into(),
                checkpoint_sha256: "0".repeat(64),
                license: "Apache-2.0".into(),
            },
        )
        .expect("aggressive weights"),
    );

    for (label, strategy) in [
        (
            "nedo_fixed_aggressive",
            NewtonStrategy::Nedo {
                iterations: 6,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: false,
                monotone_guard: true,
            },
        ),
        (
            "nedo_polished_aggressive",
            NewtonStrategy::Nedo {
                iterations: 6,
                polish: NedoPolish::ProjectedNewton,
                truncation: NedoTruncation::Dat,
                inertial_predictor: false,
                monotone_guard: true,
            },
        ),
        (
            "subspace_vbd_polished",
            NewtonStrategy::SubspaceVbd {
                cycles: 2,
                vbd_sweeps: 2,
                coarse_blocks: 4,
                polish: NedoPolish::ProjectedNewton,
            },
        ),
    ] {
        let mut solver = Solver::new(
            model.clone(),
            x0.clone(),
            &fixed,
            Vec3::new(0.0, 0.0, -9.81),
        );
        if matches!(strategy, NewtonStrategy::Nedo { .. }) {
            solver.set_nedo_weights(Arc::clone(&aggressive_weights));
        }
        solver.newton_strategy = strategy;
        let mut total_halvings = 0usize;
        for step in 0..4 {
            let rep = solver
                .step(1.0 / 60.0)
                .unwrap_or_else(|e| panic!("{label} step {step} failed: {e}"));
            assert!(rep.converged, "{label} step {step}");
            total_halvings += rep.halvings;
            // Every accepted state must stay finite and strictly inside the characterized strain domain!
            assert!(
                solver.x.iter().all(|p| p.is_finite()),
                "{label} step {step} produced non-finite position"
            );
            let forces = solver
                .checked_elastic_forces()
                .unwrap_or_else(|e| panic!("{label} step {step} left strain domain: {e}"));
            assert!(forces.iter().all(|f| f.is_finite()));
            for (ei, elem) in solver.model.membranes.iter().enumerate() {
                let s = elem.strain(&solver.x);
                let comps = [s[0], s[1], s[2]];
                for axis in 0..3 {
                    assert!(
                        comps[axis] >= strain_bounds[axis][0] - 1e-12
                            && comps[axis] <= strain_bounds[axis][1] + 1e-12,
                        "{label} step {step} tri {ei} axis {axis} strain {} outside [{}, {}]",
                        comps[axis],
                        strain_bounds[axis][0],
                        strain_bounds[axis][1]
                    );
                }
            }
        }
        if label.starts_with("nedo_") {
            assert!(
                total_halvings > 0,
                "{label}: aggressive initial_scale=0.05 should actively trigger OutOfRange domain halving"
            );
        }
    }

    // Adversarial impossible state outside strain domain must refuse cleanly with
    // RefusalCode::OutOfRange and leave solver.x completely unmodified (transactional rollback).
    let mut out_of_domain = x0;
    for p in out_of_domain.iter_mut().skip(3) {
        p.y += 0.25; // > 300% strain, far outside [-0.05, 0.05]
    }
    let mut s_refuse = Solver::new(
        model,
        out_of_domain.clone(),
        &fixed,
        Vec3::new(0.0, 0.0, -9.81),
    );
    s_refuse.set_nedo_weights(aggressive_weights);
    s_refuse.newton_strategy = NewtonStrategy::nedo_default();
    let err = s_refuse
        .step(1.0 / 60.0)
        .expect_err("out-of-domain state must refuse");
    assert_eq!(err.code, RefusalCode::OutOfRange, "unexpected error: {err}");
    assert_eq!(
        s_refuse.x, out_of_domain,
        "RefusalCode::OutOfRange must leave solver.x untouched"
    );
}

#[test]
fn subspace_vbd_kat_stiff_cloth_equilibrium_and_zero_penetration_contact() {
    // 1. Stiff 10,000 N/m wool sheet hanging under gravity: SubspaceVbd(ProjectedNewton) must
    //    match ProjectedNewton equilibrium within 1e-5 m and SubspaceVbd(Fixed) must descend
    //    energy monotonically with zero blowup.
    let (rest, tris) = grid(0.20, 0.20, 6, 6, Vec2::ZERO);
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.30)).collect();
    let mut fixed = vec![[false; 3]; x0.len()];
    for f in fixed.iter_mut().take(7) {
        *f = [true; 3];
    }
    let model = ClothModel::new(
        rest.clone(),
        &tris,
        Membrane::orthotropic(10_000.0, 10_000.0, 0.25, 4_000.0, 1.0),
        1e-4,
        0.28,
    )
    .unwrap();

    let mut s_pn = Solver::new(
        model.clone(),
        x0.clone(),
        &fixed,
        Vec3::new(0.0, 0.0, -9.81),
    );
    let mut s_vbd = Solver::new(
        model.clone(),
        x0.clone(),
        &fixed,
        Vec3::new(0.0, 0.0, -9.81),
    );
    s_vbd.newton_strategy = NewtonStrategy::subspace_vbd_default();
    let mut s_vbd_fixed = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.81));
    s_vbd_fixed.newton_strategy = NewtonStrategy::subspace_vbd_fixed_default();

    for step in 0..5 {
        let r_pn = s_pn.step(1.0 / 60.0).expect("PN stiff step");
        let r_vbd = s_vbd
            .step(1.0 / 60.0)
            .expect("SubspaceVbd polished stiff step");
        let r_fix = s_vbd_fixed
            .step(1.0 / 60.0)
            .expect("SubspaceVbd fixed stiff step");
        assert!(r_pn.converged && r_vbd.converged && r_fix.converged);
        assert!(r_fix.nedo_fixed_budget);
        assert!(
            r_fix.energy_end <= r_fix.energy_start + 1e-10,
            "step {step}: SubspaceVbd(Fixed) must descend energy monotonically ({} -> {})",
            r_fix.energy_start,
            r_fix.energy_end
        );
        let max_err = s_pn
            .x
            .iter()
            .zip(&s_vbd.x)
            .map(|(a, b)| (*a - *b).norm())
            .fold(0.0_f64, f64::max);
        assert!(
            max_err <= 1e-5,
            "stiff wool step {step}: SubspaceVbd(PN) vs PN max err {max_err:.3e} m"
        );
    }

    // 2. Contact + thickness offset: zero intersections and min_z > thickness on every step.
    let x0_c: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.015)).collect();
    let fixed_c = vec![[false; 3]; x0_c.len()];
    let model_c = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(10_000.0, 10_000.0, 0.25, 4_000.0, 1.0),
        1e-4,
        0.28,
    )
    .unwrap();
    let body = Body::new(
        vec![
            Vec3::new(-0.2, -0.2, 0.0),
            Vec3::new(0.4, -0.2, 0.0),
            Vec3::new(0.4, 0.4, 0.0),
            Vec3::new(-0.2, 0.4, 0.0),
        ],
        vec![[0, 1, 2], [0, 2, 3]],
        0.05,
    )
    .unwrap();
    let mut cp = DrapeOptions::default().contact;
    cp.thickness = 0.0015;
    let contact = Contact::new(body, cp, tris, |a, b| (x0_c[a] - x0_c[b]).norm());
    let mut s_c = Solver::new(model_c, x0_c, &fixed_c, Vec3::new(0.0, 0.0, -9.81));
    s_c.contact = Some(contact);
    s_c.newton_strategy = NewtonStrategy::SubspaceVbd {
        cycles: 3,
        vbd_sweeps: 2,
        coarse_blocks: 8,
        polish: NedoPolish::FixedIterations,
    };
    for step in 0..6 {
        let rep = s_c.step(1.0 / 30.0).expect("SubspaceVbd contact step");
        assert!(rep.converged);
        assert!(
            s_c.contact
                .as_ref()
                .unwrap()
                .first_intersection(&s_c.x)
                .is_none(),
            "SubspaceVbd contact step {step}: intersection detected"
        );
        let min_z = s_c.x.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        assert!(
            min_z > cp.thickness,
            "SubspaceVbd contact step {step}: min_z={min_z:.6} violated thickness"
        );
    }
}
