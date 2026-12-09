//! `Exp-1` (`FTX-K09` / `GK3`) benchmark driver calling the shared `ftx_drape::knit::exp1`
//! workloads (identical meshes, laws, and SHA-256 digests as the `wasm32` benchmark).
//!
//! Four-Claims honesty: software timing and solver telemetry only
//! (`hardware_execution_authorized: false`, `physical_knitting_validated: false`,
//! `physical_dyeing_validated: false`, `fit_claimed: false`).

#![forbid(unsafe_code)]

use std::time::Instant;

use ftx_drape::knit::exp1::{run_bolero_baseline, run_bolero_knit, run_rve_4_stitch};
use serde_json::{Value, json};

fn zouave_bolero_pattern() -> Value {
    let drafts: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/oracle/pattern/drafts.json"
    ))
    .expect("parse drafts.json");
    let case = drafts["cases"]
        .as_array()
        .expect("cases array")
        .iter()
        .find(|c| c["id"] == "zouave_bolero-920")
        .expect("zouave_bolero-920 case");
    case["input"]["pattern"].clone()
}

fn main() {
    let repeats: usize = std::env::var("EXP1_REPEATS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n >= 1)
        .unwrap_or(1);
    let pattern = zouave_bolero_pattern();
    if repeats > 1 {
        let _ = run_rve_4_stitch().expect("warmup RVE");
    }
    let mut rve_times = Vec::with_capacity(repeats);
    let mut base_times = Vec::with_capacity(repeats);
    let mut knit_times = Vec::with_capacity(repeats);
    let mut last_rve = None;
    let mut last_base = None;
    let mut last_knit = None;
    for _ in 0..repeats {
        let t0 = Instant::now();
        let rve = run_rve_4_stitch().expect("4-stitch RVE");
        rve_times.push(t0.elapsed().as_secs_f64() * 1000.0);

        let t1 = Instant::now();
        let base = run_bolero_baseline(pattern.clone()).expect("bolero baseline");
        base_times.push(t1.elapsed().as_secs_f64() * 1000.0);

        let t2 = Instant::now();
        let knit = run_bolero_knit(pattern.clone()).expect("bolero knit");
        knit_times.push(t2.elapsed().as_secs_f64() * 1000.0);

        last_rve = Some(rve);
        last_base = Some(base);
        last_knit = Some(knit);
    }
    rve_times.sort_by(f64::total_cmp);
    base_times.sort_by(f64::total_cmp);
    knit_times.sort_by(f64::total_cmp);
    let med = |xs: &[f64]| xs[xs.len() / 2];
    let p95 = |xs: &[f64]| xs[(xs.len() * 95 / 100).min(xs.len() - 1)];
    let rve = last_rve.expect("at least one repeat");
    let base = last_base.expect("at least one repeat");
    let knit = last_knit.expect("at least one repeat");
    let rve_med = med(&rve_times);
    let base_med = med(&base_times);
    let knit_med = med(&knit_times);
    let ratio = if base_med > 0.0 {
        knit_med / base_med
    } else {
        1.0
    };
    println!(
        "EXP1_RVE_4ST repeats={} dofs={} isotopy_valid={} min_clearance_mm={:.3} bishop_normals={} wall_ms_med={:.2} wall_ms_min={:.2} wall_ms_p95={:.2} iters={} psd_proj={} fact={} pcg={} fallbacks={} poincloux_pts={} flags={} digest={}",
        repeats,
        rve.dofs,
        rve.isotopy_valid,
        rve.min_clearance_m * 1000.0,
        rve.bishop_normals,
        rve_med,
        rve_times[0],
        p95(&rve_times),
        rve.iterations,
        rve.projected_iterations,
        rve.factorizations,
        rve.pcg_iterations,
        rve.fallbacks,
        rve.poincloux_points,
        rve.gating_flags,
        rve.digest
    );
    println!(
        "EXP1_BOLERO repeats={} verts={} tris={} base_ms_med={:.2} base_ms_min={:.2} base_ms_p95={:.2} knit_ms_med={:.2} knit_ms_min={:.2} knit_ms_p95={:.2} ratio={:.3} base_iters={} knit_iters={} base_psd_proj={} knit_psd_proj={} base_fact={} knit_fact={} knit_pcg={} knit_fallbacks={} base_res={:.3e} knit_res={:.3e} flags={} base_digest={} knit_digest={}",
        repeats,
        base.vertices,
        base.triangles,
        base_med,
        base_times[0],
        p95(&base_times),
        knit_med,
        knit_times[0],
        p95(&knit_times),
        ratio,
        base.iterations,
        knit.iterations,
        base.projected_iterations,
        knit.projected_iterations,
        base.factorizations,
        knit.factorizations,
        knit.pcg_iterations,
        knit.fallbacks,
        base.final_residual,
        knit.final_residual,
        knit.gating_flags,
        base.digest,
        knit.digest
    );
    println!(
        "EXP1_BOLERO_PROFILE base_asm_ms={:.2} base_factor_ms={:.2} base_ls_ms={:.2} base_l_nnz={} knit_asm_ms={:.2} knit_factor_ms={:.2} knit_hv_ms={:.2} knit_precond_solve_ms={:.2} knit_ls_ms={:.2} knit_l_nnz={}",
        base.timing.assemble_ms,
        base.timing.factor_ms,
        base.timing.line_search_ms,
        base.timing.last_l_nnz,
        knit.timing.assemble_ms,
        knit.timing.factor_ms,
        knit.timing.hv_ms,
        knit.timing.precond_solve_ms,
        knit.timing.line_search_ms,
        knit.timing.last_l_nnz
    );
    let telemetry = json!({
        "schema": "ftx-exp1-telemetry/1",
        "target": "native",
        "repeats": repeats,
        "rve_4st": {
            "dofs": rve.dofs,
            "wall_ms_med": rve_med,
            "wall_ms_min": rve_times[0],
            "wall_ms_p95": p95(&rve_times),
            "wall_ms_max": rve_times[rve_times.len() - 1],
            "newton_iters": rve.iterations,
            "psd_projections": rve.projected_iterations,
            "factorizations": rve.factorizations,
            "krylov_iters": rve.pcg_iterations,
            "fallbacks": rve.fallbacks,
            "precond_factor_ms": rve.timing.factor_ms,
            "hv_ms": rve.timing.hv_ms,
            "final_residual_inf": rve.final_residual,
            "native_digest": rve.digest,
        },
        "bolero": {
            "verts": base.vertices,
            "tris": base.triangles,
            "base_ms_med": base_med,
            "base_ms_min": base_times[0],
            "base_ms_p95": p95(&base_times),
            "base_ms_max": base_times[base_times.len() - 1],
            "knit_ms_med": knit_med,
            "knit_ms_min": knit_times[0],
            "knit_ms_p95": p95(&knit_times),
            "knit_ms_max": knit_times[knit_times.len() - 1],
            "ratio": ratio,
            "base_iters": base.iterations,
            "knit_iters": knit.iterations,
            "psd_projections": knit.projected_iterations,
            "base_factorizations": base.factorizations,
            "knit_factorizations": knit.factorizations,
            "krylov_iters": knit.pcg_iterations,
            "fallbacks": knit.fallbacks,
            "precond_factor_ms": knit.timing.factor_ms,
            "hv_ms": knit.timing.hv_ms,
            "precond_solve_ms": knit.timing.precond_solve_ms,
            "assemble_ms": knit.timing.assemble_ms,
            "line_search_ms": knit.timing.line_search_ms,
            "base_l_nnz": base.timing.last_l_nnz,
            "knit_l_nnz": knit.timing.last_l_nnz,
            "final_residual_inf": knit.final_residual,
            "base_native_digest": base.digest,
            "knit_native_digest": knit.digest,
        },
        "honesty": {
            "hardware_execution_authorized": false,
            "physical_knitting_validated": false,
            "physical_dyeing_validated": false,
            "fit_claimed": false,
        }
    });
    println!("EXP1_JSON {telemetry}");
    println!(
        "EXP1_HONESTY hardware_execution_authorized=false physical_knitting_validated=false physical_dyeing_validated=false fit_claimed=false"
    );
}
