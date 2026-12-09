//! Fingerprinted performance benchmark comparing FrankenTextiles nonlinear solvers:
//! - `ProjectedNewton` (sparse LDLT)
//! - `AdaptiveIlu` (SPD-shifted ILU(0)-PCG)
//! - `Nedo(ProjectedNewton, k=4, DAT)` (unwhitened NeDO warm-start + exact Newton polish)
//! - `Nedo(Whitened, PN, k=4, DAT)` (Jacobi 3×3 diagonal-Hessian whitened NeDO + Newton polish)
//! - `Nedo(Fixed, k=4/8, DAT)` & `Nedo(Whitened, Fixed, k=8, DAT)`
//! - `SubspaceVbd(PN, c=2, s=2, k=16)` & `SubspaceVbd(Fixed, c=4, s=2, k=16)` (multilevel
//!   smoothed-aggregation coarse-subspace VBD)
//!
//! Covers both the original `docs/nedo-solver-plan.md` §6 verification ladder (up to `40×40` =
//! `1,681v` and `64×64` = `4,225v`) AND the `ftx-nedo-closure-and-subspace-vbd-ts4g` head-to-head
//! stiff-cloth (`tri_ke = 10,000 N/m` wool) evaluation (`hold`, `1k` bolero scale, `3.6k` trousers
//! scale, and `4.2k` stiff sheet).
//!
//! Usage:
//! `FTX_NEDO_WEIGHTS=/path/to/nedo-2026-12-05.ftxnedo cargo bench -p ftx-drape --bench nedo_vs_newton`
//! Optional filters:
//! - `FTX_NEDO_BENCH_MODE=all|ladder|stiff|nn` (default: `all`)
//!
//! Four-Claims honesty:
//! - Performance numbers apply strictly to the printed hardware, load average, build profile,
//!   mesh sizes, and weight SHA-256.
//! - Fixed-budget rows publish exact final residual and are NOT Newton-tolerance equilibrium
//!   certificates or physical garment fit claims.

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

fn cpu_fingerprint() -> String {
    let model = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split(':').nth(1))
                .map(|v| v.trim().to_owned())
        })
        .unwrap_or_else(|| "unknown-cpu".to_owned());
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let load = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "n/a".to_owned());
    format!("cpu=\"{model}\" threads={cpus} loadavg=[{load}]")
}

fn load_bench_weights() -> (Arc<NedoWeights>, String) {
    if let Ok(path) = std::env::var("FTX_NEDO_WEIGHTS")
        && !path.trim().is_empty()
    {
        let p = PathBuf::from(&path);
        let w = NedoWeights::from_file(&p).expect("load FTX_NEDO_WEIGHTS");
        let label = format!("file:{path} (payload_sha256={})", w.payload_sha256());
        return (Arc::new(w), label);
    }
    let default_live = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../showcase/public/live/nedo-2026-12-05.ftxnedo");
    if default_live.is_file() {
        let w =
            NedoWeights::from_file(&default_live).expect("load showcase nedo-2026-12-05.ftxnedo");
        let label = format!(
            "file:{} (payload_sha256={})",
            default_live.display(),
            w.payload_sha256()
        );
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

#[derive(Clone, Copy)]
struct StrategySpec {
    name: &'static str,
    strategy: NewtonStrategy,
    whitening: bool,
}

struct BenchRow {
    scenario: &'static str,
    strategy_name: &'static str,
    verts: usize,
    tris: usize,
    median_ms_per_step: f64,
    min_ms_per_step: f64,
    p95_ms_per_step: f64,
    newton_iters: usize,
    aux_iters: usize,
    factorizations: usize,
    final_residual_n: f64,
    final_energy_j: f64,
    intersections: usize,
    fixed_budget: bool,
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[allow(clippy::too_many_arguments)]
fn build_solver(
    width_m: f64,
    nx: usize,
    ny: usize,
    stiffness_n_m: f64,
    bending_n_m: f64,
    areal_kg_m2: f64,
    with_contact: bool,
    spec: StrategySpec,
    weights: &Arc<NedoWeights>,
) -> Solver {
    let (rest, tris) = grid(width_m, width_m, nx, ny, Vec2::ZERO);
    let z0 = if with_contact { 0.014 } else { 0.35 };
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
        Membrane::orthotropic(stiffness_n_m, stiffness_n_m, 0.25, 0.4 * stiffness_n_m, 1.0),
        bending_n_m,
        areal_kg_m2,
    )
    .unwrap();
    let mut solver = Solver::new(model, x0.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81));
    if with_contact {
        let body = Body::new(
            vec![
                Vec3::new(-0.2, -0.2, 0.0),
                Vec3::new(width_m + 0.25, -0.2, 0.0),
                Vec3::new(width_m + 0.25, width_m + 0.25, 0.0),
                Vec3::new(-0.2, width_m + 0.25, 0.0),
            ],
            vec![[0, 1, 2], [0, 2, 3]],
            0.05,
        )
        .unwrap();
        let cp = DrapeOptions::default().contact;
        solver.contact = Some(Contact::new(body, cp, tris, |a, b| (x0[a] - x0[b]).norm()));
    }
    if matches!(spec.strategy, NewtonStrategy::Nedo { .. }) {
        solver.set_nedo_weights(Arc::clone(weights));
        solver.set_nedo_diagonal_whitening(spec.whitening);
    }
    solver.newton_strategy = spec.strategy;
    solver
}

#[allow(clippy::too_many_arguments)]
fn run_case(
    scenario: &'static str,
    width_m: f64,
    nx: usize,
    ny: usize,
    stiffness_n_m: f64,
    bending_n_m: f64,
    areal_kg_m2: f64,
    with_contact: bool,
    dt_s: f64,
    steps: usize,
    trials: usize,
    spec: StrategySpec,
    weights: &Arc<NedoWeights>,
) -> BenchRow {
    let mut trial_ms = Vec::with_capacity(trials);
    let mut last_newton = 0;
    let mut last_aux = 0;
    let mut last_fact = 0;
    let mut last_res = 0.0;
    let mut last_energy = 0.0;
    let mut last_intersections = 0;
    let mut fixed_budget = false;
    let mut verts = 0;
    let mut tris = 0;

    for _ in 0..trials {
        let mut solver = build_solver(
            width_m,
            nx,
            ny,
            stiffness_n_m,
            bending_n_m,
            areal_kg_m2,
            with_contact,
            spec,
            weights,
        );
        verts = solver.x.len();
        tris = solver.model.membranes.len();
        let t0 = Instant::now();
        let mut newton_iters = 0;
        let mut aux_iters = 0;
        let mut factorizations = 0;
        let mut final_res = 0.0;
        let mut final_energy = 0.0;
        let mut intersections = 0;
        for _ in 0..steps {
            let rep = solver.step(dt_s).expect("bench step converged");
            newton_iters += rep.iterations;
            aux_iters += rep.nedo_iterations;
            factorizations += rep.factorizations;
            final_res = rep.residual;
            final_energy = rep.energy_end;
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
        last_aux = aux_iters;
        last_fact = factorizations;
        last_res = final_res;
        last_energy = final_energy;
        last_intersections = intersections;
    }

    trial_ms.sort_by(f64::total_cmp);
    BenchRow {
        scenario,
        strategy_name: spec.name,
        verts,
        tris,
        median_ms_per_step: percentile_sorted(&trial_ms, 0.50),
        min_ms_per_step: trial_ms[0],
        p95_ms_per_step: percentile_sorted(&trial_ms, 0.95),
        newton_iters: last_newton,
        aux_iters: last_aux,
        factorizations: last_fact,
        final_residual_n: last_res,
        final_energy_j: last_energy,
        intersections: last_intersections,
        fixed_budget,
    }
}

fn run_stiff_hold_probe(weights: &Arc<NedoWeights>) {
    println!(
        "\n--- Stiff-Cloth Hold-Drift Probe (20x20 = 441v, tri_ke=10,000 N/m wool, dt=1/300 s, 30 steps from exact static equilibrium) ---"
    );
    // Solve exact static equilibrium once with ProjectedNewton so all strategies start at rest.
    let mut base = build_solver(
        0.25,
        20,
        20,
        10_000.0,
        1e-4,
        0.28,
        false,
        StrategySpec {
            name: "ProjectedNewton",
            strategy: NewtonStrategy::ProjectedNewton,
            whitening: false,
        },
        weights,
    );
    base.static_solve().expect("base static equilibrium");
    let x_eq = base.x.clone();

    let specs = [
        StrategySpec {
            name: "ProjectedNewton",
            strategy: NewtonStrategy::ProjectedNewton,
            whitening: false,
        },
        StrategySpec {
            name: "Nedo(Fixed,k=8,noW)",
            strategy: NewtonStrategy::Nedo {
                iterations: 8,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: false,
            },
            whitening: false,
        },
        StrategySpec {
            name: "Nedo(Fixed,k=8,Wht)",
            strategy: NewtonStrategy::Nedo {
                iterations: 8,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: false,
            },
            whitening: true,
        },
        StrategySpec {
            name: "Nedo(Fixed,k=8,W+MG)",
            strategy: NewtonStrategy::Nedo {
                iterations: 8,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
            whitening: true,
        },
        StrategySpec {
            name: "SubspaceVbd(Fix,c=2)",
            strategy: NewtonStrategy::SubspaceVbd {
                cycles: 2,
                vbd_sweeps: 2,
                coarse_blocks: 16,
                polish: NedoPolish::FixedIterations,
            },
            whitening: false,
        },
        StrategySpec {
            name: "SubspaceVbd(PN,c=2)",
            strategy: NewtonStrategy::SubspaceVbd {
                cycles: 2,
                vbd_sweeps: 2,
                coarse_blocks: 16,
                polish: NedoPolish::ProjectedNewton,
            },
            whitening: false,
        },
    ];

    println!(
        "{:<22} {:>10} {:>10} {:>10} {:>10} {:>7} {:>6}",
        "strategy", "ms/step", "rms_mm", "max_mm", "final_res", "newt", "fact"
    );
    for spec in specs {
        let mut s = base.clone();
        s.v.fill(Vec3::ZERO);
        if matches!(spec.strategy, NewtonStrategy::Nedo { .. }) {
            s.set_nedo_weights(Arc::clone(weights));
            s.set_nedo_diagonal_whitening(spec.whitening);
        }
        s.newton_strategy = spec.strategy;
        let t0 = Instant::now();
        let mut newt = 0;
        let mut fact = 0;
        let mut res = 0.0;
        for _ in 0..30 {
            let rep = s.step(1.0 / 300.0).expect("hold step");
            newt += rep.iterations;
            fact += rep.factorizations;
            res = rep.residual;
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / 30.0;
        let mut sum2 = 0.0_f64;
        let mut max_d = 0.0_f64;
        for (a, b) in s.x.iter().zip(&x_eq) {
            let d = (*a - *b).norm();
            sum2 += d * d;
            max_d = max_d.max(d);
        }
        let rms_mm = (sum2 / (x_eq.len() as f64)).sqrt() * 1000.0;
        println!(
            "{:<22} {:>10.3} {:>10.4} {:>10.4} {:>10.2e} {:>7} {:>6}",
            spec.name,
            ms,
            rms_mm,
            max_d * 1000.0,
            res,
            newt,
            fact
        );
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
        (40, 40, 25),
        (64, 64, 12),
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
        for _ in 0..3 {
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
            "  N={:>5} ({}x{}): median={:.3} ms/iter  [min={:.3}..p95={:.3}]  (sink={:.3e})",
            n,
            nx + 1,
            ny + 1,
            percentile_sorted(&trials, 0.50),
            trials[0],
            percentile_sorted(&trials, 0.95),
            checksum
        );
    }
}

fn print_table_header(title: &str) {
    println!("\n--- {title} ---");
    println!(
        "{:<18} {:<24} {:>6} {:>6} {:>9} {:>17} {:>6} {:>5} {:>5} {:>10} {:>10} {:>5} {:>5}",
        "scenario",
        "strategy",
        "verts",
        "tris",
        "med_ms/st",
        "[min..p95]_ms/st",
        "newt",
        "aux",
        "fact",
        "final_res",
        "energy_J",
        "xsec",
        "fixed"
    );
}

fn print_row(r: &BenchRow) {
    println!(
        "{:<18} {:<24} {:>6} {:>6} {:>9.3} [{:>6.3}..{:>6.3}] {:>6} {:>5} {:>5} {:>10.2e} {:>10.4e} {:>5} {:>5}",
        r.scenario,
        r.strategy_name,
        r.verts,
        r.tris,
        r.median_ms_per_step,
        r.min_ms_per_step,
        r.p95_ms_per_step,
        r.newton_iters,
        r.aux_iters,
        r.factorizations,
        r.final_residual_n,
        r.final_energy_j,
        r.intersections,
        r.fixed_budget
    );
}

fn main() {
    let (weights, weights_label) = load_bench_weights();
    let mode = std::env::var("FTX_NEDO_BENCH_MODE").unwrap_or_else(|_| "all".to_owned());
    let parallel = cfg!(feature = "parallel");
    let frankentorch = cfg!(feature = "frankentorch");
    let debug = cfg!(debug_assertions);
    println!("=== FrankenTextiles NeDO vs SubspaceVBD vs Newton Fingerprinted Benchmark ===");
    println!(
        "arch={} os={} debug_assertions={} parallel_feature={} frankentorch_feature={}",
        std::env::consts::ARCH,
        std::env::consts::OS,
        debug,
        parallel,
        frankentorch
    );
    println!("{}", cpu_fingerprint());
    println!("weights={weights_label}");
    println!(
        "width={} depth={} params={}",
        weights.width(),
        weights.depth(),
        weights.param_count()
    );
    bench_forward_kernel(&weights);
    if mode == "nn" || std::env::var("FTX_NEDO_BENCH_NN_ONLY").is_ok_and(|v| v == "1") {
        return;
    }

    let ladder_strategies: [StrategySpec; 6] = [
        StrategySpec {
            name: "ProjectedNewton",
            strategy: NewtonStrategy::ProjectedNewton,
            whitening: false,
        },
        StrategySpec {
            name: "AdaptiveIlu",
            strategy: NewtonStrategy::adaptive_ilu_default(),
            whitening: false,
        },
        StrategySpec {
            name: "Nedo(PN,k=4,DAT)",
            strategy: NewtonStrategy::Nedo {
                iterations: 4,
                polish: NedoPolish::ProjectedNewton,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
            whitening: false,
        },
        StrategySpec {
            name: "Nedo(Fixed,k=8,DAT)",
            strategy: NewtonStrategy::Nedo {
                iterations: 8,
                polish: NedoPolish::FixedIterations,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
            whitening: false,
        },
        StrategySpec {
            name: "SubspaceVbd(PN,c=2)",
            strategy: NewtonStrategy::SubspaceVbd {
                cycles: 2,
                vbd_sweeps: 2,
                coarse_blocks: 16,
                polish: NedoPolish::ProjectedNewton,
            },
            whitening: false,
        },
        StrategySpec {
            name: "SubspaceVbd(Fix,c=4)",
            strategy: NewtonStrategy::SubspaceVbd {
                cycles: 4,
                vbd_sweeps: 2,
                coarse_blocks: 16,
                polish: NedoPolish::FixedIterations,
            },
            whitening: false,
        },
    ];

    if mode == "all" || mode == "ladder" {
        print_table_header("Standard Verification Ladder (200 N/m cloth, up to 1,681v and 4,225v)");
        let scenarios: [(&'static str, usize, usize, bool, usize, usize); 6] = [
            ("hang_20x20_441v", 20, 20, false, 6, 3),
            ("contact_20x20_441v", 20, 20, true, 6, 3),
            ("hang_30x30_961v", 30, 30, false, 4, 3),
            ("hang_40x40_1681v", 40, 40, false, 4, 3),
            ("contact_40x40_1681v", 40, 40, true, 4, 3),
            ("hang_64x64_4225v", 64, 64, false, 3, 3),
        ];
        for (name, nx, ny, contact, steps, trials) in scenarios {
            for spec in ladder_strategies {
                let r = run_case(
                    name,
                    0.25,
                    nx,
                    ny,
                    200.0,
                    2e-5,
                    0.20,
                    contact,
                    1.0 / 24.0,
                    steps,
                    trials,
                    spec,
                    &weights,
                );
                print_row(&r);
            }
        }
    }

    if mode == "all" || mode == "stiff" {
        run_stiff_hold_probe(&weights);
        print_table_header(
            "Stiff-Cloth Head-to-Head (tri_ke=10,000 N/m wool, dt=1/60 s): ProjectedNewton vs Whitened-NeDO vs SubspaceVBD",
        );
        let stiff_strategies: [StrategySpec; 7] = [
            StrategySpec {
                name: "ProjectedNewton",
                strategy: NewtonStrategy::ProjectedNewton,
                whitening: false,
            },
            StrategySpec {
                name: "Nedo(PN,k=4,noW)",
                strategy: NewtonStrategy::Nedo {
                    iterations: 4,
                    polish: NedoPolish::ProjectedNewton,
                    truncation: NedoTruncation::Dat,
                    inertial_predictor: true,
                    monotone_guard: true,
                },
                whitening: false,
            },
            StrategySpec {
                name: "Nedo(PN,k=4,Wht)",
                strategy: NewtonStrategy::Nedo {
                    iterations: 4,
                    polish: NedoPolish::ProjectedNewton,
                    truncation: NedoTruncation::Dat,
                    inertial_predictor: true,
                    monotone_guard: true,
                },
                whitening: true,
            },
            StrategySpec {
                name: "Nedo(Fixed,k=8,noW)",
                strategy: NewtonStrategy::Nedo {
                    iterations: 8,
                    polish: NedoPolish::FixedIterations,
                    truncation: NedoTruncation::Dat,
                    inertial_predictor: true,
                    monotone_guard: true,
                },
                whitening: false,
            },
            StrategySpec {
                name: "Nedo(Fixed,k=8,Wht)",
                strategy: NewtonStrategy::Nedo {
                    iterations: 8,
                    polish: NedoPolish::FixedIterations,
                    truncation: NedoTruncation::Dat,
                    inertial_predictor: true,
                    monotone_guard: true,
                },
                whitening: true,
            },
            StrategySpec {
                name: "SubspaceVbd(PN,c=2)",
                strategy: NewtonStrategy::SubspaceVbd {
                    cycles: 2,
                    vbd_sweeps: 2,
                    coarse_blocks: 16,
                    polish: NedoPolish::ProjectedNewton,
                },
                whitening: false,
            },
            StrategySpec {
                name: "SubspaceVbd(Fix,c=4)",
                strategy: NewtonStrategy::SubspaceVbd {
                    cycles: 4,
                    vbd_sweeps: 2,
                    coarse_blocks: 16,
                    polish: NedoPolish::FixedIterations,
                },
                whitening: false,
            },
        ];
        let stiff_scenarios: [(&'static str, f64, usize, usize, bool, usize, usize); 4] = [
            ("stiff_bolero_1089v", 0.35, 32, 32, false, 4, 3),
            ("stiff_contact_1k", 0.35, 32, 32, true, 4, 3),
            ("stiff_trousers_3.6k", 0.55, 59, 59, false, 3, 3),
            ("stiff_sheet_4225v", 0.60, 64, 64, false, 3, 3),
        ];
        for (name, width_m, nx, ny, contact, steps, trials) in stiff_scenarios {
            for spec in stiff_strategies {
                let r = run_case(
                    name,
                    width_m,
                    nx,
                    ny,
                    10_000.0,
                    1e-4,
                    0.28,
                    contact,
                    1.0 / 60.0,
                    steps,
                    trials,
                    spec,
                    &weights,
                );
                print_row(&r);
            }
        }
    }

    println!(
        "\nNote: fixed=true rows certify penetration-free DAT/ACCD + constitutive domain only, not Newton-tolerance equilibrium or physical fit."
    );
}
