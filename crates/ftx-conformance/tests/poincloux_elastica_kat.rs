//! `FTX-K10` / `KAT-KNIT-1` Conformance Suite:
//! 1. ~150-LOC exact Poincloux et al. (2018, Phys. Rev. X 8, 021075) planar elastica KAT oracle
//!    verifying lifted Rung-1 `lifted_codim::CosseratRod` stockinette loop equilibrium strictly in
//!    the matching asymptotic regime (`mu = 0`, slender circular yarn `r_y / l_0 <= 0.03`,
//!    mirror-symmetric `z = 0` planar constraint, pre-jamming force error `< 5%`, plus exact
//!    dimensionless `EI / l_0^2` scaling);
//! 2. Offline `fs-homog` RVE card importer (`ftx_pattern::material_catalog::rve_import`) enforcing
//!    `Evidence::Estimate` and refusing `Evidence::Measured` without physical coupon provenance;
//! 3. Kirchhoff–Love Rung-1 local patch auditor (`ftx_drape::cloth::local_patch_audit`) running
//!    deterministically on flagged cable and free-selvedge swatches with logged nodal discrepancy
//!    and boundary reaction resultant mismatch.

#![forbid(unsafe_code)]

use ftx_core::{RefusalCode, Vec2, Vec3, det};
use ftx_drape::cloth::lifted_codim::FtxDetMath;
use ftx_drape::cloth::lifted_codim::cosserat::{CosseratRod, evaluate_cosserat_segment};
use ftx_drape::cloth::lifted_codim::section_laws::{LinearElasticIsotropic, RodSectionModel};
use ftx_drape::cloth::lifted_codim::solver::{
    NoContactBridge, RodNetwork, SolverConfig, solve_network,
};
use ftx_drape::cloth::local_patch_audit::{LocalPatchAuditConfig, audit_solver_flagged_patch};
use ftx_drape::cloth::{ClothModel, Solver, hex_grid};
use ftx_drape::elements::Membrane;
use ftx_drape::knit::CoupledKnitMembrane;
use ftx_pattern::material_catalog::rve_import::{
    RVE_CARD_SCHEMA, RveKnitCard, import_rve_card_json,
};
use ftx_pattern::material_knit::{KnitBendingParameters, KnitMembraneParameters};
use ftx_pattern::materials::Evidence;

// ---------------------------------------------------------------------------
// Poincloux (2018) exact planar elastica KAT oracle (dimensionless s in [0, 1])
// ---------------------------------------------------------------------------
//
// Inextensible planar elastica with bending rigidity B = EI and arc length L:
//   d(theta)/du = kappa
//   d(kappa)/du = fx * sin(theta) - fy * cos(theta)
//   dx/du = cos(theta),  dy/du = sin(theta)
//
// Clamped-clamped S-curve boundary conditions (symmetric quarter-to-quarter
// stockinette stitch leg between adjacent loop crowns):
//   theta(0) = 0, x(0) = 0, y(0) = 0,
//   theta(1) = 0, x(1) = target_x / L, y(1) = target_y / L.
// Dimensionless reactions (fx, fy) scale to physical forces via F = (B / L^2) * f.

#[derive(Clone, Copy, Debug)]
struct ElasticaShot {
    theta_end: f64,
    kappa_end: f64,
    x_end: f64,
    y_end: f64,
    max_abs_theta: f64,
}

fn integrate_planar_elastica_rk4(
    kappa0: f64,
    fx: f64,
    fy: f64,
    u_end: f64,
    steps: usize,
) -> ElasticaShot {
    let h = u_end / (steps as f64);
    let mut theta = 0.0_f64;
    let mut kappa = kappa0;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut max_abs_theta = 0.0_f64;

    let rhs = |th: f64, kp: f64| -> (f64, f64, f64, f64) {
        let (s, c) = det::sin_cos(th);
        (kp, fx * s - fy * c, c, s)
    };

    for _ in 0..steps {
        let (dt1, dk1, dx1, dy1) = rhs(theta, kappa);
        let (dt2, dk2, dx2, dy2) = rhs(theta + 0.5 * h * dt1, kappa + 0.5 * h * dk1);
        let (dt3, dk3, dx3, dy3) = rhs(theta + 0.5 * h * dt2, kappa + 0.5 * h * dk2);
        let (dt4, dk4, dx4, dy4) = rhs(theta + h * dt3, kappa + h * dk3);
        theta += (h / 6.0) * (dt1 + 2.0 * dt2 + 2.0 * dt3 + dt4);
        kappa += (h / 6.0) * (dk1 + 2.0 * dk2 + 2.0 * dk3 + dk4);
        x += (h / 6.0) * (dx1 + 2.0 * dx2 + 2.0 * dx3 + dx4);
        y += (h / 6.0) * (dy1 + 2.0 * dy2 + 2.0 * dy3 + dy4);
        max_abs_theta = max_abs_theta.max(theta.abs());
    }
    ElasticaShot {
        theta_end: theta,
        kappa_end: kappa,
        x_end: x,
        y_end: y,
        max_abs_theta,
    }
}

fn solve_3x3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> [f64; 3] {
    for col in 0..3 {
        let mut piv = col;
        for r in (col + 1)..3 {
            if a[r][col].abs() > a[piv][col].abs() {
                piv = r;
            }
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in (col + 1)..3 {
            let f = a[r][col] / a[col][col];
            for c in col..3 {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        let mut s = b[i];
        for j in (i + 1)..3 {
            s -= a[i][j] * x[j];
        }
        x[i] = s / a[i][i];
    }
    x
}

/// Solves the exact dimensionless Poincloux planar elastica BVP on the fundamental symmetric
/// S-curve branch (`kappa(0.5) = 0`, `theta(1) = 0`, `x(1) = x_bar`, `y(1) = y_bar`,
/// `0 < theta(0.5) < pi`) with damped homotopy continuation, returning `(kappa0, fx, fy)`.
fn solve_poincloux_elastica_bvp(x_bar: f64, y_bar: f64) -> (f64, f64, f64) {
    // Homotopy continuation from the exact small-deflection zero-axial-force S-curve.
    let y0 = 0.05_f64;
    let x0 = 1.0 - 0.6 * y0 * y0;
    let mut q = [6.0 * y0, 0.0, 12.0 * y0];
    let stages = 30usize;
    for stage in 1..=stages {
        let t = (stage as f64) / (stages as f64);
        let cur_x = (1.0 - t) * x0 + t * x_bar;
        let cur_y = (1.0 - t) * y0 + t * y_bar;
        for _ in 0..30 {
            let shot = integrate_planar_elastica_rk4(q[0], q[1], q[2], 0.5, 256);
            let res = [
                shot.kappa_end,
                shot.x_end - 0.5 * cur_x,
                shot.y_end - 0.5 * cur_y,
            ];
            let err = det::sqrt(res[0] * res[0] + res[1] * res[1] + res[2] * res[2]);
            if err < 1e-13 {
                break;
            }
            let eps = 1e-7;
            let mut jac = [[0.0; 3]; 3];
            for col in 0..3 {
                let mut qp = q;
                let mut qm = q;
                qp[col] += eps;
                qm[col] -= eps;
                let sp = integrate_planar_elastica_rk4(qp[0], qp[1], qp[2], 0.5, 256);
                let sm = integrate_planar_elastica_rk4(qm[0], qm[1], qm[2], 0.5, 256);
                jac[0][col] = (sp.kappa_end - sm.kappa_end) / (2.0 * eps);
                jac[1][col] = (sp.x_end - sm.x_end) / (2.0 * eps);
                jac[2][col] = (sp.y_end - sm.y_end) / (2.0 * eps);
            }
            let mut step = solve_3x3(jac, [-res[0], -res[1], -res[2]]);
            let step_norm = det::sqrt(step[0] * step[0] + step[1] * step[1] + step[2] * step[2]);
            if step_norm > 8.0 {
                let s = 8.0 / step_norm;
                for v in &mut step {
                    *v *= s;
                }
            }
            let mut alpha = 1.0_f64;
            while alpha > 1e-5 {
                let qt = [
                    q[0] + alpha * step[0],
                    q[1] + alpha * step[1],
                    q[2] + alpha * step[2],
                ];
                let st = integrate_planar_elastica_rk4(qt[0], qt[1], qt[2], 0.5, 256);
                let rt = [st.kappa_end, st.x_end - 0.5 * cur_x, st.y_end - 0.5 * cur_y];
                let err_t = det::sqrt(rt[0] * rt[0] + rt[1] * rt[1] + rt[2] * rt[2]);
                if st.theta_end > 0.0 && st.max_abs_theta < std::f64::consts::PI && err_t < err {
                    q = qt;
                    break;
                }
                alpha *= 0.5;
            }
        }
    }
    // Polish directly on the full interval [0, 1] starting from the converged fundamental branch
    // so full-interval boundary residuals reach ~1e-14.
    for _ in 0..8 {
        let shot = integrate_planar_elastica_rk4(q[0], q[1], q[2], 1.0, 512);
        let res = [shot.theta_end, shot.x_end - x_bar, shot.y_end - y_bar];
        let err = det::sqrt(res[0] * res[0] + res[1] * res[1] + res[2] * res[2]);
        if err < 1e-13 {
            break;
        }
        let eps = 1e-7;
        let mut jac = [[0.0; 3]; 3];
        for col in 0..3 {
            let mut qp = q;
            let mut qm = q;
            qp[col] += eps;
            qm[col] -= eps;
            let sp = integrate_planar_elastica_rk4(qp[0], qp[1], qp[2], 1.0, 512);
            let sm = integrate_planar_elastica_rk4(qm[0], qm[1], qm[2], 1.0, 512);
            jac[0][col] = (sp.theta_end - sm.theta_end) / (2.0 * eps);
            jac[1][col] = (sp.x_end - sm.x_end) / (2.0 * eps);
            jac[2][col] = (sp.y_end - sm.y_end) / (2.0 * eps);
        }
        let step = solve_3x3(jac, [-res[0], -res[1], -res[2]]);
        for i in 0..3 {
            q[i] += step[i];
        }
    }
    // Independently verify full-interval [0, 1] boundary conditions on the converged branch.
    let check_full = integrate_planar_elastica_rk4(q[0], q[1], q[2], 1.0, 512);
    let final_err = det::sqrt(
        check_full.theta_end * check_full.theta_end
            + (check_full.x_end - x_bar) * (check_full.x_end - x_bar)
            + (check_full.y_end - y_bar) * (check_full.y_end - y_bar),
    );
    assert!(
        check_full.max_abs_theta < std::f64::consts::PI,
        "planar elastica shooting oracle left fundamental branch: max_abs_theta={:.3}",
        check_full.max_abs_theta
    );
    assert!(
        final_err < 1e-10,
        "planar elastica shooting oracle failed full-interval verification: err={final_err:.3e}"
    );
    (q[0], q[1], q[2])
}

/// Solves the Rung-1 `lifted_codim::CosseratRod` equilibrium in the exact Poincloux asymptotic
/// regime (`mu = 0`, slender circular yarn `r_y / l_0`, mirror-symmetric `z = 0` plane) and
/// returns the physical end clamp reaction `(F_x, F_y)` in Newtons.
fn solve_rung1_planar_loop_leg(
    loop_length_m: f64,
    yarn_radius_m: f64,
    ei_nm2: f64,
    x_bar: f64,
    y_bar: f64,
    segments: usize,
) -> (f64, f64) {
    let leg_len = 0.5 * loop_length_m;
    let slenderness = yarn_radius_m / loop_length_m;
    assert!(
        slenderness <= 0.03,
        "KAT-KNIT-1 requires slender yarn r_y / l_0 <= 0.03, got {slenderness}"
    );
    // Exact circular cross-section relation: I / A = r_y^2 / 4 => EA = 4 * EI / r_y^2.
    let ea = 4.0 * ei_nm2 / (yarn_radius_m * yarn_radius_m);
    let nu = 0.35;
    let ga = ea / (2.0 * (1.0 + nu));
    let gj = ei_nm2 / (1.0 + nu);
    let section = RodSectionModel::LinearElasticIsotropic(LinearElasticIsotropic {
        ea,
        ga,
        gj,
        ei: ei_nm2,
    });

    let target_x = x_bar * leg_len;
    let target_y = y_bar * leg_len;
    let l0 = leg_len / (segments as f64);

    // Smooth clamped-clamped cubic S-curve initial guess with matching planar tangent quaternions.
    let mut positions = Vec::with_capacity(segments + 1);
    let mut quats = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let u = (i as f64) / (segments as f64);
        let x = target_x * u;
        let y = target_y * (3.0 * u * u - 2.0 * u * u * u);
        let dx = target_x;
        let dy = target_y * (6.0 * u - 6.0 * u * u);
        let th = det::atan2(dy, dx);
        let (sh, ch) = det::sin_cos(0.5 * th);
        positions.push([x, y, 0.0]);
        quats.push([ch, 0.0, 0.0, sh]);
    }

    let rod = CosseratRod {
        positions,
        quats,
        rest_lengths_m: vec![l0; segments],
        rest_gamma: vec![[0.0; 3]; segments],
        rest_kappa: vec![[0.0; 3]; segments],
        sections: vec![section; segments],
    };
    let mut network = RodNetwork::new(vec![rod], Vec::new(), Vec::new());

    // Mirror-symmetric z = 0 planar constraint on every node (pin z, phi_x, phi_y), plus
    // clamped crown ends at node 0 and node `segments` (pin x, y, phi_z).
    for i in 0..=segments {
        network.pinned_dofs.insert(6 * i + 2); // z = 0
        network.pinned_dofs.insert(6 * i + 3); // phi_x = 0
        network.pinned_dofs.insert(6 * i + 4); // phi_y = 0
    }
    for &end_node in &[0usize, segments] {
        network.pinned_dofs.insert(6 * end_node); // x
        network.pinned_dofs.insert(6 * end_node + 1); // y
        network.pinned_dofs.insert(6 * end_node + 5); // phi_z (theta = 0)
    }

    let mut bridge = NoContactBridge; // mu = 0 frictionless regime
    let cfg = SolverConfig {
        load_steps: 1,
        max_newton_iters: 80,
        tol_residual: 1e-11,
        ..SolverConfig::default()
    };
    let out = solve_network::<FtxDetMath, _>(&mut network, &mut bridge, &cfg)
        .expect("Rung-1 Cosserat planar elastica Newton convergence");
    assert!(
        out.report.final_residual_norm < 1e-10,
        "residual too large: {}",
        out.report.final_residual_norm
    );

    // Exact clamp reaction force at end node from last segment's internal gradient.
    let rod_eq = &network.cosserat_rods[0];
    for p in &rod_eq.positions {
        assert!(p[2].abs() < 1e-14, "mirror symmetry z=0 violated: {}", p[2]);
    }
    let last = segments - 1;
    let seg_eval = evaluate_cosserat_segment::<FtxDetMath, _>(
        rod_eq.positions[last],
        rod_eq.quats[last],
        rod_eq.positions[last + 1],
        rod_eq.quats[last + 1],
        rod_eq.rest_lengths_m[last],
        rod_eq.rest_gamma[last],
        rod_eq.rest_kappa[last],
        &rod_eq.sections[last],
        &network.cosserat_histories[0][last],
    )
    .expect("final Cosserat segment eval");
    (seg_eval.grad_12[6], seg_eval.grad_12[7])
}

#[test]
fn kat_knit_1_rung1_cosserat_matches_poincloux_planar_elastica_and_ei_over_l2_scaling() {
    let loop_length_m = 0.020; // l_0 = 20 mm -> half-loop leg L = 10 mm
    let yarn_radius_m = 0.00020; // r_y / l_0 = 0.01 <= 0.03 (slender elastica limit)
    let ei_nm2 = 1.2e-7;
    let leg_len = 0.5 * loop_length_m;
    let scale = ei_nm2 / (leg_len * leg_len);

    // Sweep multiple pre-jamming stretches in the deep nonlinear planar elastica regime.
    let pre_jamming_cases = [
        (0.86_f64, 0.36_f64), // chord/L = 0.932
        (0.76_f64, 0.50_f64), // chord/L = 0.910
        (0.64_f64, 0.62_f64), // chord/L = 0.891
    ];
    for &(x_bar, y_bar) in &pre_jamming_cases {
        let (_k0, fx_dim, fy_dim) = solve_poincloux_elastica_bvp(x_bar, y_bar);
        let fx_oracle = scale * fx_dim;
        let fy_oracle = scale * fy_dim;
        let f_oracle_norm = det::sqrt(fx_oracle * fx_oracle + fy_oracle * fy_oracle);

        let (fx_r1, fy_r1) =
            solve_rung1_planar_loop_leg(loop_length_m, yarn_radius_m, ei_nm2, x_bar, y_bar, 40);
        let err = det::sqrt(
            (fx_r1 - fx_oracle) * (fx_r1 - fx_oracle) + (fy_r1 - fy_oracle) * (fy_r1 - fy_oracle),
        );
        let rel_err = err / f_oracle_norm;
        assert!(
            rel_err < 0.05,
            "KAT-KNIT-1 force error {rel_err:.4} >= 5% at ({x_bar}, {y_bar}): R1=({fx_r1:.6e}, {fy_r1:.6e}) oracle=({fx_oracle:.6e}, {fy_oracle:.6e})"
        );
    }

    // Exact dimensionless EI / l_0^2 scaling invariance test:
    // (a) Doubling EI at fixed geometry scales force by exact 2.0.
    let (fx_base, fy_base) =
        solve_rung1_planar_loop_leg(loop_length_m, yarn_radius_m, ei_nm2, 0.76, 0.50, 32);
    let (fx_2ei, fy_2ei) =
        solve_rung1_planar_loop_leg(loop_length_m, yarn_radius_m, 2.0 * ei_nm2, 0.76, 0.50, 32);
    let f_base = det::sqrt(fx_base * fx_base + fy_base * fy_base);
    assert!(
        ((fx_2ei - 2.0 * fx_base).abs() + (fy_2ei - 2.0 * fy_base).abs()) < 1e-7 * f_base,
        "force must scale linearly with EI"
    );

    // (b) Scaling lengths (l_0, r_y) by alpha = 1.5 at fixed r_y/l_0 scales force by alpha^-2.
    let alpha = 1.5_f64;
    let inv_a2 = 1.0 / (alpha * alpha);
    let (fx_scaled, fy_scaled) = solve_rung1_planar_loop_leg(
        alpha * loop_length_m,
        alpha * yarn_radius_m,
        ei_nm2,
        0.76,
        0.50,
        32,
    );
    assert!(
        ((fx_scaled - inv_a2 * fx_base).abs() + (fy_scaled - inv_a2 * fy_base).abs())
            < 1e-7 * f_base,
        "force must scale exactly as l_0^-2: got ({fx_scaled:.6e}, {fy_scaled:.6e}) vs expected ({:.6e}, {:.6e})",
        inv_a2 * fx_base,
        inv_a2 * fy_base
    );
}

#[test]
fn ftx_k10_rve_importer_refuses_measured_without_coupon_and_local_patch_audit_is_deterministic() {
    let mut card = RveKnitCard {
        schema: RVE_CARD_SCHEMA.to_string(),
        id: "rve-stockinette-kat-01".to_string(),
        name: Some("Stockinette RVE KAT Card".to_string()),
        frankensim_rve_sha256: "1111111111111111111111111111111111111111111111111111111111111111"
            .to_string(),
        accessed_on: Some("2026-11-28".to_string()),
        specimen: None,
        conditioning: None,
        evidence: Evidence::Measured,
        hill_mandel_residual: 2.5e-7,
        membrane: KnitMembraneParameters {
            q11: 180.0,
            q22: 95.0,
            q12: 32.0,
            q66: 48.0,
            c1111: 900.0,
            c2222: 420.0,
            c1122: 180.0,
            e1_jam: 0.45,
            e2_jam: 0.75,
            gamma_jam: 0.65,
            kappa_jam: 1.5,
        },
        bending: Some(KnitBendingParameters {
            d_plus: [1.4e-5, 1.1e-5],
            d_minus: [0.9e-5, 0.8e-5],
            d12: 2.0e-6,
            d66: 5.0e-6,
            kappa0: [12.0, -8.0, 0.0],
            delta_kappa: 5.0,
        }),
        hysteresis: None,
        rest_pore_fraction: 0.14,
        pore_strain_slope: 0.25,
        areal_density_kg_m2: Some(0.24),
        thickness_m: Some(0.0018),
        coupon_provenance: None,
    };
    let bad_json = serde_json::to_string(&card).unwrap();
    assert_eq!(
        import_rve_card_json(&bad_json).unwrap_err().code,
        RefusalCode::VerificationMismatch
    );

    card.evidence = Evidence::Estimate;
    let ok_json = serde_json::to_string(&card).unwrap();
    let (_parsed, mat) = import_rve_card_json(&ok_json).expect("valid estimate RVE card");
    assert_eq!(
        mat.compiled_knit(false).unwrap_err().code,
        RefusalCode::InvalidDocument
    );
    assert_eq!(
        mat.compiled_knit(true).unwrap().unwrap().evidence(),
        Evidence::Estimate
    );

    // Kirchhoff-Love Rung-1 local patch audit on a curved & stretched flagged swatch.
    let (rest, tris) = hex_grid(0.028, 0.028, 0.005, Vec2::ZERO);
    let mut model = ClothModel::new(
        rest.clone(),
        &tris,
        Membrane::orthotropic(180.0, 95.0, 0.3, 48.0, 0.2),
        1e-5,
        0.25,
    )
    .unwrap();
    let n_tri = model.membranes.len();
    model
        .set_coupled_knit_membranes(&vec![
            Some(
                CoupledKnitMembrane::reference_stockinette_estimate()
            );
            n_tri
        ])
        .unwrap();
    let x: Vec<Vec3> = rest
        .iter()
        .map(|p| {
            let u = p.x * 1.05;
            let v = p.y * 1.02;
            let theta = u / 0.09;
            let (st, ct) = det::sin_cos(theta);
            Vec3::new(0.09 * st, v, 0.09 * (1.0 - ct))
        })
        .collect();
    let fixed = vec![[false; 3]; x.len()];
    let solver = Solver::new(model, x, &fixed, Vec3::ZERO);
    let all_tris: Vec<usize> = (0..n_tri).collect();
    let cfg = LocalPatchAuditConfig::reference_worsted_estimate();

    let cable1 = audit_solver_flagged_patch(
        &solver, &all_tris, "cable", 0.0045, 0.0035, false, true, &cfg,
    )
    .expect("cable patch audit");
    let cable2 = audit_solver_flagged_patch(
        &solver, &all_tris, "cable", 0.0045, 0.0035, false, true, &cfg,
    )
    .expect("cable patch audit replay");
    assert_eq!(cable1, cable2);
    assert!(cable1.pre_relax_isotopy_valid && cable1.post_relax_isotopy_valid);
    assert!(cable1.boundary_resultant_mismatch.is_finite());

    let selvedge = audit_solver_flagged_patch(
        &solver, &all_tris, "selvedge", 0.0045, 0.0035, true, false, &cfg,
    )
    .expect("selvedge patch audit");
    assert!(selvedge.free_selvedge_edge_released);
    assert!(selvedge.pre_relax_isotopy_valid && selvedge.post_relax_isotopy_valid);
    assert!(selvedge.max_nodal_displacement_discrepancy_m.is_finite());
    assert!(selvedge.boundary_resultant_mismatch.is_finite());
}
