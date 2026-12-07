//! Fingerprinted performance benchmark comparing FrankenTextiles nonlinear solvers:
//! - `ProjectedNewton` (sparse LDLT)
//! - `AdaptiveIlu` (SPD-shifted ILU(0)-PCG)
//! - `Nedo(ProjectedNewton, iters=4, Dat)` (NeDO warm-start + exact Newton polish)
//! - `Nedo(FixedIterations, iters=4, Dat)` (fixed-budget penetration-free neural rollout)
//! - `Nedo(FixedIterations, iters=8, Dat)` (fixed-budget penetration-free neural rollout)
//!
//! Usage:
//! `FTX_NEDO_WEIGHTS=/path/to/nedo-2026-12-05.ftxnedo cargo bench -p ftx-drape --bench nedo_vs_newton`
//!
//! Four-Claims honesty:
//! - Performance numbers apply strictly to the printed hardware, build profile, mesh sizes,
//!   and weight SHA-256.
//! - Fixed-iteration NeDO rows publish exact final residual and are NOT Newton-tolerance
//!   equilibrium certificates or physical garment fit claims.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ftx_core::{Vec2, Vec3};
use ftx_drape::cloth::{ClothModel, Solver, grid};
use ftx_drape::contact::{Body, Contact};
use ftx_drape::elements::Membrane;
use ftx_drape::nedo::{
    AxisFrame, MeshGraph, NedoHistory, NedoScratch, NedoUpstreamProvenance, NedoWeights,
    expected_param_count, forward_step,
};
use ftx_drape::run::DrapeOptions;
use ftx_drape::{NedoPolish, NedoTruncation, NewtonStrategy};

fn load_bench_weights() -> (Arc<NedoWeights>, String) {
    if let Ok(path) = std::env::var("FTX_NEDO_WEIGHTS")
        && !path.trim().is_empty()
    {
        let p = PathBuf::from(&path);
        let w = NedoWeights::from_file(&p).expect("load FTX_NEDO_WEIGHTS");
        let label = format!("file:{path} (payload_sha256={})", w.payload_sha256());
        return (Arc::new(w), label);
    }
    let n = expected_param_count(96, 1);
    let mut state = 0x5eed_2026_u64;
    let mut params = Vec::with_capacity(n);
    for _ in 0..n {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let u = ((state >> 40) as f32) / ((1u32 << 24) as f32);
        params.push((u - 0.5) * 0.04);
    }
    let w = NedoWeights::from_raw_params(
        96,
        1,
        1e-4,
        1e-5,
        params,
        NedoUpstreamProvenance {
            repo: "synthetic-fallback".into(),
            commit: "synthetic".into(),
            checkpoint: "fallback-w96-d1".into(),
            checkpoint_sha256: "0".repeat(64),
            license: "Apache-2.0".into(),
        },
    )
    .expect("build fallback weights");
    let label = format!(
        "SYNTHETIC_FALLBACK_W96_D1 (set FTX_NEDO_WEIGHTS for real 2026-12-05.pt; payload_sha256={})",
        w.payload_sha256()
    );
    (Arc::new(w), label)
}

struct BenchRow {
    scenario: &'static str,
    strategy_name: &'static str,
    verts: usize,
    tris: usize,
    median_ms_per_step: f64,
    min_ms_per_step: f64,
    max_ms_per_step: f64,
    newton_iters: usize,
    nedo_iters: usize,
    factorizations: usize,
    final_residual_n: f64,
    intersections: usize,
    fixed_budget: bool,
}

fn build_solver(
    nx: usize,
    ny: usize,
    with_contact: bool,
    strategy: NewtonStrategy,
    weights: &Arc<NedoWeights>,
) -> Solver {
    let (rest, tris) = grid(0.25, 0.25, nx, ny, Vec2::ZERO);
    let z0 = if with_contact { 0.014 } else { 0.30 };
    let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, z0)).collect();
    let mut fixed = vec![[false; 3]; x0.len()];
    if !with_contact {
        for f in fixed.iter_mut().take(nx + 1) {
            *f = [true; 3];
        }
    }
    let model = ClothModel::new(
        rest,
        &tris,
        Membrane::orthotropic(200.0, 200.0, 0.25, 80.0, 1.0),
        2e-5,
        0.20,
    )
    .unwrap();
    let mut solver = Solver::new(model, x0.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81));
    if with_contact {
        let body = Body::new(
            vec![
                Vec3::new(-0.2, -0.2, 0.0),
                Vec3::new(0.5, -0.2, 0.0),
                Vec3::new(0.5, 0.5, 0.0),
                Vec3::new(-0.2, 0.5, 0.0),
            ],
            vec![[0, 1, 2], [0, 2, 3]],
            0.05,
        )
        .unwrap();
        let cp = DrapeOptions::default().contact;
        solver.contact = Some(Contact::new(body, cp, tris, |a, b| (x0[a] - x0[b]).norm()));
    }
    if matches!(strategy, NewtonStrategy::Nedo { .. }) {
        solver.set_nedo_weights(Arc::clone(weights));
    }
    solver.newton_strategy = strategy;
    solver
}

#[allow(clippy::too_many_arguments)]
fn run_case(
    scenario: &'static str,
    nx: usize,
    ny: usize,
    with_contact: bool,
    steps: usize,
    trials: usize,
    strategy_name: &'static str,
    strategy: NewtonStrategy,
    weights: &Arc<NedoWeights>,
) -> BenchRow {
    let mut trial_ms = Vec::with_capacity(trials);
    let mut last_newton = 0;
    let mut last_nedo = 0;
    let mut last_fact = 0;
    let mut last_res = 0.0;
    let mut last_intersections = 0;
    let mut fixed_budget = false;
    let mut verts = 0;
    let mut tris = 0;

    for _ in 0..trials {
        let mut solver = build_solver(nx, ny, with_contact, strategy, weights);
        verts = solver.x.len();
        tris = solver.model.membranes.len();
        let t0 = Instant::now();
        let mut newton_iters = 0;
        let mut nedo_iters = 0;
        let mut factorizations = 0;
        let mut final_res = 0.0;
        let mut intersections = 0;
        for _ in 0..steps {
            let rep = solver.step(1.0 / 24.0).expect("bench step converged");
            newton_iters += rep.iterations;
            nedo_iters += rep.nedo_iterations;
            factorizations += rep.factorizations;
            final_res = rep.residual;
            fixed_budget |= rep.nedo_fixed_budget;
            if let Some(c) = &solver.contact
                && c.first_intersection(&solver.x).is_some()
            {
                intersections += 1;
            }
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        trial_ms.push(elapsed_ms / (steps as f64));
        last_newton = newton_iters;
        last_nedo = nedo_iters;
        last_fact = factorizations;
        last_res = final_res;
        last_intersections = intersections;
    }

    trial_ms.sort_by(f64::total_cmp);
    BenchRow {
        scenario,
        strategy_name,
        verts,
        tris,
        median_ms_per_step: trial_ms[trial_ms.len() / 2],
        min_ms_per_step: trial_ms[0],
        max_ms_per_step: *trial_ms.last().unwrap(),
        newton_iters: last_newton,
        nedo_iters: last_nedo,
        factorizations: last_fact,
        final_residual_n: last_res,
        intersections: last_intersections,
        fixed_budget,
    }
}

fn bench_forward_kernel(weights: &NedoWeights) {
    println!(
        "--- Pure forward_step neural kernel throughput (W={}, D={}) ---",
        weights.width(),
        weights.depth()
    );
    for (nx, ny, iters) in [
        (10usize, 10usize, 80usize),
        (20, 20, 60),
        (30, 30, 40),
        (49, 49, 20),
    ] {
        let (rest, tris) = grid(0.25, 0.25, nx, ny, Vec2::ZERO);
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(200.0, 200.0, 0.25, 80.0, 1.0),
            2e-5,
            0.20,
        )
        .unwrap();
        let graph = MeshGraph::from_cloth_model(&model).unwrap();
        let n = graph.num_verts();
        let mut free = vec![[true; 3]; n];
        for slot in free.iter_mut().take(nx + 1) {
            *slot = [false; 3];
        }
        let grad: Vec<Vec3> = (0..n)
            .map(|i| {
                Vec3::new(
                    ((i * 17) % 97) as f64 * 0.01 - 0.5,
                    ((i * 31) % 89) as f64 * 0.01 - 0.4,
                    -9.81 * 0.002,
                )
            })
            .collect();
        let mut history = NedoHistory::zeros(n, weights.initial_scale());
        let mut scratch = NedoScratch::default();
        // Warmup
        for _ in 0..5 {
            let _ = forward_step(
                weights,
                &graph,
                &grad,
                &free,
                AxisFrame::YUpCanonical,
                &mut history,
                &mut scratch,
            )
            .unwrap();
        }
        let mut trials = Vec::with_capacity(5);
        let mut checksum = 0.0_f64;
        for _ in 0..5 {
            let t0 = Instant::now();
            for _ in 0..iters {
                let upd = forward_step(
                    weights,
                    &graph,
                    &grad,
                    &free,
                    AxisFrame::YUpCanonical,
                    &mut history,
                    &mut scratch,
                )
                .unwrap();
                checksum += upd[n / 2].z;
            }
            trials.push(t0.elapsed().as_secs_f64() * 1000.0 / (iters as f64));
        }
        trials.sort_by(f64::total_cmp);
        println!(
            "  N={:>5} ({}x{}): median={:.3} ms/iter  [min={:.3}..max={:.3}]  (sink={:.3e})",
            n,
            nx + 1,
            ny + 1,
            trials[2],
            trials[0],
            trials[4],
            checksum
        );
    }
}

fn main() {
    let (weights, weights_label) = load_bench_weights();
    let parallel = cfg!(feature = "parallel");
    let frankentorch = cfg!(feature = "frankentorch");
    let debug = cfg!(debug_assertions);
    println!("=== FrankenTextiles NeDO vs Newton Fingerprinted Benchmark ===");
    println!(
        "arch={} os={} debug_assertions={} parallel_feature={} frankentorch_feature={}",
        std::env::consts::ARCH,
        std::env::consts::OS,
        debug,
        parallel,
        frankentorch
    );
    println!("weights={weights_label}");
    println!(
        "width={} depth={} params={}",
        weights.width(),
        weights.depth(),
        weights.param_count()
    );
    bench_forward_kernel(&weights);
    if std::env::var("FTX_NEDO_BENCH_NN_ONLY").is_ok_and(|v| v == "1") {
        return;
    }
    println!(
        "{:<16} {:<22} {:>6} {:>6} {:>9} {:>17} {:>6} {:>5} {:>5} {:>10} {:>5} {:>5}",
        "scenario",
        "strategy",
        "verts",
        "tris",
        "med_ms/st",
        "[min..max]_ms/st",
        "newt",
        "nedo",
        "fact",
        "final_res",
        "xsec",
        "fixed"
    );

    let strategies: [(&'static str, NewtonStrategy); 5] = [
        ("ProjectedNewton", NewtonStrategy::ProjectedNewton),
        ("AdaptiveIlu", NewtonStrategy::adaptive_ilu_default()),
        (
            "Nedo(PN,k=4,DAT)",
            NewtonStrategy::Nedo {
                iterations: 4,
                polish: NedoPolish::ProjectedNewton,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
        ),
        (
            "Nedo(Fixed,k=4,DAT)",
            NewtonStrategy::Nedo {
                iterations: 4,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
        ),
        (
            "Nedo(Fixed,k=8,DAT)",
            NewtonStrategy::Nedo {
                iterations: 8,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
        ),
    ];

    let scenarios: [(&'static str, usize, usize, bool, usize, usize); 5] = [
        ("hang_10x10", 10, 10, false, 8, 3),
        ("contact_10x10", 10, 10, true, 8, 3),
        ("hang_20x20", 20, 20, false, 6, 3),
        ("contact_20x20", 20, 20, true, 6, 3),
        ("hang_30x30", 30, 30, false, 4, 3),
    ];

    for (name, nx, ny, contact, steps, trials) in scenarios {
        for (sname, strat) in strategies {
            let r = run_case(name, nx, ny, contact, steps, trials, sname, strat, &weights);
            println!(
                "{:<16} {:<22} {:>6} {:>6} {:>9.3} [{:>6.3}..{:>6.3}] {:>6} {:>5} {:>5} {:>10.2e} {:>5} {:>5}",
                r.scenario,
                r.strategy_name,
                r.verts,
                r.tris,
                r.median_ms_per_step,
                r.min_ms_per_step,
                r.max_ms_per_step,
                r.newton_iters,
                r.nedo_iters,
                r.factorizations,
                r.final_residual_n,
                r.intersections,
                r.fixed_budget
            );
        }
    }
    println!(
        "Note: fixed=true rows certify penetration-free DAT/ACCD + constitutive domain only, not Newton-tolerance equilibrium or physical fit."
    );
}
