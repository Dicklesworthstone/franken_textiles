//! Hardware-independent deterministic solver-work roofline ledger (`ftx-ohfx` / `ftx-gkyg`).
//!
//! Wall-clock timings depend on CPU, frequency scaling, and host load; solver-work counters
//! (`iterations`, `factorizations`, `ccd_limited`, `halvings`, `line_search_failures`, `residual`,
//! sparse `LDLᵀ` `nnz_l`, `fill_ratio`, `flops`) are deterministic functions of the algorithm and
//! catch algorithmic regressions (fill-in blowups, line-search stalls, CCD chatter, non-determinism)
//! on any CI or workstation host without conflating work counters with a Performance claim.

#![forbid(unsafe_code)]

use ftx_core::{Vec2, Vec3};
use ftx_drape::cloth::{ClothModel, SolveReport, Solver, grid, hex_grid};
use ftx_drape::contact::{Body, ContactParams};
use ftx_drape::elements::Membrane;
use ftx_drape::sparse::{Coo, DirectOrdering, LdltOptions, SymbolicLdlt};

#[derive(Clone, Copy, Debug, PartialEq)]
struct StepWorkTotals {
    steps: usize,
    iterations: usize,
    factorizations: usize,
    projected_iterations: usize,
    ccd_limited: usize,
    halvings: usize,
    line_search_failures: usize,
    max_residual: f64,
    all_converged: bool,
}

#[derive(Clone, Copy, Debug)]
struct StepWorkBudget {
    max_iterations: usize,
    max_factorizations: usize,
    max_ccd_limited: usize,
    max_halvings: usize,
    max_line_search_failures: usize,
    max_residual: f64,
}

fn summarize_reports(reports: &[SolveReport]) -> StepWorkTotals {
    let mut totals = StepWorkTotals {
        steps: reports.len(),
        iterations: 0,
        factorizations: 0,
        projected_iterations: 0,
        ccd_limited: 0,
        halvings: 0,
        line_search_failures: 0,
        max_residual: 0.0,
        all_converged: !reports.is_empty(),
    };
    for r in reports {
        totals.iterations += r.iterations;
        totals.factorizations += r.factorizations;
        totals.projected_iterations += r.projected_iterations;
        totals.ccd_limited += r.ccd_limited;
        totals.halvings += r.halvings;
        totals.line_search_failures += r.line_search_failures;
        totals.max_residual = totals.max_residual.max(r.residual);
        totals.all_converged &= r.converged;
    }
    totals
}

fn check_step_work_budget(
    scenario: &str,
    totals: &StepWorkTotals,
    budget: &StepWorkBudget,
) -> Result<(), String> {
    if totals.steps == 0 {
        return Err(format!("{scenario}: zero solver steps executed"));
    }
    if !totals.all_converged {
        return Err(format!("{scenario}: one or more steps did not converge"));
    }
    if totals.iterations > budget.max_iterations {
        return Err(format!(
            "{scenario}: Newton iterations {} exceeded roofline {}",
            totals.iterations, budget.max_iterations
        ));
    }
    if totals.factorizations > budget.max_factorizations {
        return Err(format!(
            "{scenario}: LDL^T factorizations {} exceeded roofline {}",
            totals.factorizations, budget.max_factorizations
        ));
    }
    if totals.ccd_limited > budget.max_ccd_limited {
        return Err(format!(
            "{scenario}: CCD-limited steps {} exceeded roofline {}",
            totals.ccd_limited, budget.max_ccd_limited
        ));
    }
    if totals.halvings > budget.max_halvings {
        return Err(format!(
            "{scenario}: line-search halvings {} exceeded roofline {}",
            totals.halvings, budget.max_halvings
        ));
    }
    if totals.line_search_failures > budget.max_line_search_failures {
        return Err(format!(
            "{scenario}: line-search failures {} exceeded roofline {}",
            totals.line_search_failures, budget.max_line_search_failures
        ));
    }
    if !totals.max_residual.is_finite() || totals.max_residual > budget.max_residual {
        return Err(format!(
            "{scenario}: max residual {:e} exceeded roofline {:e}",
            totals.max_residual, budget.max_residual
        ));
    }
    Ok(())
}

fn assert_vec3_bit_exact(label: &str, a: &[Vec3], b: &[Vec3]) {
    assert_eq!(a.len(), b.len(), "{label}: length mismatch");
    for (i, (va, vb)) in a.iter().zip(b.iter()).enumerate() {
        assert_eq!(
            [va.x.to_bits(), va.y.to_bits(), va.z.to_bits()],
            [vb.x.to_bits(), vb.y.to_bits(), vb.z.to_bits()],
            "{label}: vertex {i} drifted ({va:?} vs {vb:?})"
        );
    }
}

fn run_hanging_sheet_ledger() -> (Vec<SolveReport>, Vec<Vec3>, Vec<Vec3>) {
    let (rest, tris) = hex_grid(0.24, 0.24, 0.04, Vec2::ZERO);
    let membrane = Membrane::orthotropic(1_200.0, 900.0, 0.25, 220.0, 0.15);
    let model = ClothModel::new(rest.clone(), &tris, membrane, 4.0e-5, 0.18).unwrap();
    let max_y = rest.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, 0.0, p.y)).collect();
    let fixed: Vec<[bool; 3]> = rest
        .iter()
        .map(|p| {
            let pin = (p.y - max_y).abs() < 1e-9;
            [pin, pin, pin]
        })
        .collect();
    let mut solver = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.80665));
    let mut reports = Vec::with_capacity(5);
    for _ in 0..5 {
        reports.push(solver.step(0.01).unwrap());
    }
    (reports, solver.x, solver.v)
}

fn run_contact_table_ledger() -> (Vec<SolveReport>, Vec<Vec3>, Vec<Vec3>) {
    let (rest, tris) = grid(0.20, 0.20, 5, 5, Vec2::new(-0.10, -0.10));
    let membrane = Membrane::orthotropic(1_000.0, 800.0, 0.22, 180.0, 0.10);
    let model = ClothModel::new(rest.clone(), &tris, membrane, 3.0e-5, 0.16).unwrap();
    // Drop a horizontal square swatch onto a rigid plane at z = 0 from z = 0.006 m.
    let x0: Vec<Vec3> = rest
        .iter()
        .map(|p| Vec3::new(p.x, p.y, 0.006 + 0.02 * (p.x * p.x + p.y * p.y)))
        .collect();
    let fixed = vec![[false; 3]; rest.len()];
    let table_verts = vec![
        Vec3::new(-0.40, -0.40, 0.0),
        Vec3::new(0.40, -0.40, 0.0),
        Vec3::new(0.40, 0.40, 0.0),
        Vec3::new(-0.40, 0.40, 0.0),
    ];
    let table_tris = vec![[0, 1, 2], [0, 2, 3]];
    let body = Body::new(table_verts, table_tris, 0.05).unwrap();
    let params = ContactParams {
        dhat: 2.0e-3,
        thickness: 5.0e-4,
        kappa: 1.0e4,
        mu: 0.4,
        eps_v: 1.0e-3,
    };
    let mut solver = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.80665))
        .with_contact(body, params)
        .unwrap();
    let mut reports = Vec::with_capacity(6);
    for _ in 0..6 {
        reports.push(solver.step(0.008).unwrap());
    }
    (reports, solver.x, solver.v)
}

#[test]
fn hanging_sheet_solver_work_roofline_and_bit_determinism() {
    let (rep_a, x_a, v_a) = run_hanging_sheet_ledger();
    let (rep_b, x_b, v_b) = run_hanging_sheet_ledger();

    assert_eq!(
        rep_a, rep_b,
        "hanging-sheet SolveReport drifted across runs"
    );
    assert_vec3_bit_exact("hanging-sheet x", &x_a, &x_b);
    assert_vec3_bit_exact("hanging-sheet v", &v_a, &v_b);

    let totals = summarize_reports(&rep_a);
    let budget = StepWorkBudget {
        max_iterations: 60,
        max_factorizations: 75,
        max_ccd_limited: 0,
        max_halvings: 40,
        max_line_search_failures: 0,
        max_residual: 1e-3,
    };
    check_step_work_budget("hanging_sheet_5x10ms", &totals, &budget)
        .unwrap_or_else(|e| panic!("{e}; totals={totals:?}"));
    assert!(
        totals.iterations >= 5 && totals.factorizations >= 5,
        "ledger must prove real Newton/LDL^T work occurred: {totals:?}"
    );
}

#[test]
fn ipc_contact_table_solver_work_roofline_and_non_penetration() {
    let (rep_a, x_a, v_a) = run_contact_table_ledger();
    let (rep_b, x_b, v_b) = run_contact_table_ledger();

    assert_eq!(
        rep_a, rep_b,
        "contact-table SolveReport drifted across runs"
    );
    assert_vec3_bit_exact("contact-table x", &x_a, &x_b);
    assert_vec3_bit_exact("contact-table v", &v_a, &v_b);

    let min_z = x_a.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    assert!(
        min_z >= 5.0e-4 - 1e-6,
        "IPC contact violated cloth thickness offset: min_z={min_z:.6} m"
    );

    let totals = summarize_reports(&rep_a);
    let budget = StepWorkBudget {
        max_iterations: 160,
        max_factorizations: 200,
        max_ccd_limited: 40,
        max_halvings: 120,
        max_line_search_failures: 0,
        max_residual: 1e-2,
    };
    check_step_work_budget("ipc_contact_table_6x8ms", &totals, &budget)
        .unwrap_or_else(|e| panic!("{e}; totals={totals:?}"));
}

#[test]
fn sparse_ldlt_amd_fill_and_flop_roofline_is_deterministic() {
    // Assemble a 3-DOF-per-vertex SPD stiffness matrix on a 12x12 triangle mesh (169 verts = 507 DOFs),
    // mirroring the cloth solver's exact 3x3 block graph sparsity.
    let (rest, tris) = grid(0.30, 0.30, 12, 12, Vec2::ZERO);
    let n_verts = rest.len();
    let n_dofs = 3 * n_verts;
    let mut coo = Coo::new(n_dofs, n_dofs);
    for v in 0..n_verts {
        for c in 0..3 {
            coo.push(3 * v + c, 3 * v + c, 20.0);
        }
    }
    for tri in &tris {
        for a in 0..3 {
            for b in (a + 1)..3 {
                let u = tri[a];
                let v = tri[b];
                for ci in 0..3 {
                    for cj in 0..3 {
                        let coupling = if ci == cj { -1.0 } else { -0.15 };
                        coo.push(3 * u + ci, 3 * v + cj, coupling);
                        coo.push(3 * v + cj, 3 * u + ci, coupling);
                        coo.push(3 * u + ci, 3 * u + cj, if ci == cj { 1.0 } else { 0.15 });
                        coo.push(3 * v + ci, 3 * v + cj, if ci == cj { 1.0 } else { 0.15 });
                    }
                }
            }
        }
    }
    let a = coo.assemble();
    let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
    let opts = LdltOptions::default();
    let f1 = sym.factor(&a, &opts).unwrap();
    let f2 = sym.factor(&a, &opts).unwrap();
    let s1 = *f1.stats();
    let s2 = *f2.stats();

    assert_eq!(s1.n, n_dofs);
    assert_eq!(s1.nnz_l, s2.nnz_l);
    assert_eq!(s1.flops, s2.flops);
    assert_eq!(s1.fill_ratio.to_bits(), s2.fill_ratio.to_bits());
    assert_eq!(s1.pivots_2x2, 0, "SPD matrix must not need 2x2 pivots");
    assert_eq!(s1.pivots_delayed, 0, "SPD matrix must not delay pivots");
    assert!(
        s1.fill_ratio <= 8.0,
        "AMD fill_ratio regressed: {:.2} (nnz_a={}, nnz_l={})",
        s1.fill_ratio,
        s1.nnz_a,
        s1.nnz_l
    );
    assert!(
        s1.flops <= 6_000_000,
        "AMD numeric flops regressed: {} (n={})",
        s1.flops,
        s1.n
    );

    // Solve Ax = b and verify accuracy + bit-identity.
    let b: Vec<f64> = (0..n_dofs)
        .map(|i| ((i % 17) as f64 - 8.0) * 0.25)
        .collect();
    let x1 = f1.solve(&b);
    let x2 = f2.solve(&b);
    for (i, (u, v)) in x1.iter().zip(x2.iter()).enumerate() {
        assert_eq!(u.to_bits(), v.to_bits(), "LDL^T solve drifted at dof {i}");
    }
    let mut ax = vec![0.0; n_dofs];
    a.spmv(&x1, &mut ax);
    let max_err = ax
        .iter()
        .zip(b.iter())
        .map(|(y, rhs)| (y - rhs).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_err < 1e-11,
        "LDL^T solve residual too large: {max_err:e}"
    );
}

#[test]
fn work_roofline_gate_refuses_budget_violations_fail_closed() {
    let regressed = StepWorkTotals {
        steps: 5,
        iterations: 120,
        factorizations: 150,
        projected_iterations: 40,
        ccd_limited: 12,
        halvings: 50,
        line_search_failures: 1,
        max_residual: 2e-3,
        all_converged: true,
    };
    let tight = StepWorkBudget {
        max_iterations: 60,
        max_factorizations: 75,
        max_ccd_limited: 5,
        max_halvings: 40,
        max_line_search_failures: 0,
        max_residual: 1e-3,
    };
    let err = check_step_work_budget("negative_control", &regressed, &tight).unwrap_err();
    assert!(err.contains("exceeded roofline"), "unexpected error: {err}");

    let zero_steps = StepWorkTotals {
        steps: 0,
        iterations: 0,
        factorizations: 0,
        projected_iterations: 0,
        ccd_limited: 0,
        halvings: 0,
        line_search_failures: 0,
        max_residual: 0.0,
        all_converged: false,
    };
    assert!(check_step_work_budget("zero_steps", &zero_steps, &tight).is_err());
}
