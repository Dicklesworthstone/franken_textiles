//! Shared deterministic `Exp-1` (`FTX-K09` / `GK3`) benchmark kernels shared by the native
//! `exp1_knit_rve_bolero` benchmark and the `ftx-wasm` browser/Node benchmark harness so both
//! targets run the exact same meshes, laws, and SHA-256 vertex digests.
//!
//! Four-Claims honesty: software timing and solver telemetry only
//! (`hardware_execution_authorized = false`, `physical_knitting_validated = false`,
//! `physical_dyeing_validated = false`, `fit_claimed = false`).

use ftx_core::receipt::sha256_hex;
use ftx_core::{Refusal, RefusalCode, Vec2, Vec3, det};
use ftx_pattern::knit::lifted_tangle::{
    CrossingSign, CrossingSpec, FilamentComplex, FilamentCurve, FtxDetMath, Periodicity,
    certify_topology_det, compute_bishop_frames,
};
use ftx_pattern::materials::Evidence;
use ftx_pattern::{Grain, Pattern, truthy};
use serde::Serialize;
use serde_json::Value;

use crate::PartFrame;
use crate::cloth::{ClothModel, Solver, StepTiming, hex_grid};
use crate::contact::{Body, ContactParams};
use crate::elements::Membrane;
use crate::garment::{GarmentMesh, build_garment};
use crate::integrator::TimeIntegrator;
use crate::knit::{
    AsymmetricKnitBending, CoupledKnitMembrane, KnitHysteresisBank, PoinclouxParams,
    poincloux_uniaxial_curve,
};
use crate::material::Fabric;
use crate::scene::{PartFrames, build_scene};

/// Deterministic output of the 4-stitch stockinette RVE workload (`Exp-1` Part A).
#[derive(Clone, Debug, Serialize)]
pub struct Exp1RveResult {
    /// Total free + fixed DOFs (`224..=576`).
    pub dofs: usize,
    /// Certified `Planar2D` isotopy validity.
    pub isotopy_valid: bool,
    /// Minimum filament clearance (m).
    pub min_clearance_m: f64,
    /// Number of parallel-transported Bishop normals.
    pub bishop_normals: usize,
    /// Total Newton iterations across 4 steps.
    pub iterations: usize,
    /// Projected Newton iterations across 4 steps.
    pub projected_iterations: usize,
    /// Sparse LDLᵀ factorizations across 4 steps.
    pub factorizations: usize,
    /// Total matrix-free PCG iterations across 4 steps.
    pub pcg_iterations: usize,
    /// Projected preconditioner fallback count.
    pub fallbacks: usize,
    /// Number of evaluated Poincloux uniaxial curve points.
    pub poincloux_points: usize,
    /// Count of emitted `C011` honesty flags.
    pub gating_flags: usize,
    /// Final equilibrium free gradient infinity norm (N).
    pub final_residual: f64,
    /// SHA-256 digest of final vertex positions (little-endian `f64` triplets).
    pub digest: String,
    /// Non-serialized native stage timing breakdown (always zero on `wasm32`).
    #[serde(skip)]
    pub timing: StepTiming,
}

/// Deterministic output of one `zouave_bolero-920` workload (`Exp-1` Part B baseline or knit).
#[derive(Clone, Debug, Serialize)]
pub struct Exp1BoleroResult {
    /// Welded cloth vertex count.
    pub vertices: usize,
    /// Retained cloth triangle count.
    pub triangles: usize,
    /// Total Newton iterations across 3 steps.
    pub iterations: usize,
    /// Projected Newton iterations across 3 steps.
    pub projected_iterations: usize,
    /// Sparse LDLᵀ factorizations across 3 steps.
    pub factorizations: usize,
    /// Total matrix-free PCG iterations across 3 steps.
    pub pcg_iterations: usize,
    /// Projected preconditioner fallback count.
    pub fallbacks: usize,
    /// Final equilibrium free gradient infinity norm (N).
    pub final_residual: f64,
    /// Count of emitted `C011` honesty flags.
    pub gating_flags: usize,
    /// SHA-256 digest of final vertex positions (little-endian `f64` triplets).
    pub digest: String,
    /// Non-serialized native stage timing breakdown (always zero on `wasm32`).
    #[serde(skip)]
    pub timing: StepTiming,
}

fn vertices_sha256(xs: &[Vec3]) -> String {
    let mut buf = Vec::with_capacity(xs.len() * 24);
    for p in xs {
        buf.extend_from_slice(&p.x.to_le_bytes());
        buf.extend_from_slice(&p.y.to_le_bytes());
        buf.extend_from_slice(&p.z.to_le_bytes());
    }
    sha256_hex(&buf)
}

fn add_timing(dst: &mut StepTiming, src: StepTiming) {
    dst.assemble_ms += src.assemble_ms;
    dst.factor_ms += src.factor_ms;
    dst.hv_ms += src.hv_ms;
    dst.precond_solve_ms += src.precond_solve_ms;
    dst.line_search_ms += src.line_search_ms;
    if src.last_l_nnz > 0 {
        dst.last_l_nnz = src.last_l_nnz;
    }
}

struct SyntheticBoleroFrames;

impl PartFrames for SyntheticBoleroFrames {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        match part {
            "torso" => Some(PartFrame {
                origin: Vec3::ZERO,
                up: Vec3::new(0.0, 0.0, 1.0),
                front: Vec3::new(0.0, -1.0, 0.0),
                lat: Vec3::new(1.0, 0.0, 0.0),
            }),
            "arm_R" => {
                let (s, c) = det::sin_cos(35.0_f64.to_radians());
                let up = Vec3::new(-c, 0.0, s).normalized();
                let front = Vec3::new(0.0, -1.0, 0.0);
                let lat = up.cross(front).normalized();
                let shoulder_tip = Vec3::new(0.132, 0.0, 0.25);
                Some(PartFrame {
                    origin: shoulder_tip - up * 0.25,
                    up,
                    front,
                    lat,
                })
            }
            _ => None,
        }
    }

    fn landmark_h(&self, part: &str, landmark: &str) -> Option<f64> {
        match (part, landmark) {
            ("torso", "waist") => Some(0.0),
            ("arm_R", "shoulder_tip") => Some(250.0),
            _ => None,
        }
    }

    fn section_radius(&self, part: &str, _h: f64) -> f64 {
        match part {
            "torso" => 82.0,
            "arm_R" => 24.0,
            _ => 30.0,
        }
    }
}

fn add_cylinder_mesh(
    vertices: &mut Vec<Vec3>,
    triangles: &mut Vec<[usize; 3]>,
    frame: &PartFrame,
    h_lo_m: f64,
    h_hi_m: f64,
    radius_m: f64,
    segs: usize,
) {
    let base = vertices.len();
    for &h in &[h_lo_m, h_hi_m] {
        for i in 0..segs {
            let theta = 2.0 * std::f64::consts::PI * (i as f64) / (segs as f64);
            let (s, c) = det::sin_cos(theta);
            let radial = frame.lat * (radius_m * c) + frame.front * (radius_m * s);
            vertices.push(frame.origin + frame.up * h + radial);
        }
    }
    for i in 0..segs {
        let j = (i + 1) % segs;
        triangles.push([base + i, base + j, base + segs + j]);
        triangles.push([base + i, base + segs + j, base + segs + i]);
    }
}

fn synthetic_bolero_body(frames: &SyntheticBoleroFrames) -> Result<Body, Refusal> {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let torso = frames
        .frame("torso")
        .ok_or_else(|| Refusal::new(RefusalCode::InvalidDocument, "missing torso frame"))?;
    add_cylinder_mesh(
        &mut vertices,
        &mut triangles,
        &torso,
        -0.05,
        0.38,
        0.082,
        20,
    );
    let arm_r = frames
        .frame("arm_R")
        .ok_or_else(|| Refusal::new(RefusalCode::InvalidDocument, "missing arm_R frame"))?;
    add_cylinder_mesh(
        &mut vertices,
        &mut triangles,
        &arm_r,
        -0.04,
        0.25,
        0.024,
        14,
    );
    let arm_l_up = Vec3::new(-arm_r.up.x, arm_r.up.y, arm_r.up.z);
    let arm_l = PartFrame {
        origin: Vec3::new(-arm_r.origin.x, arm_r.origin.y, arm_r.origin.z),
        up: arm_l_up,
        front: arm_r.front,
        lat: arm_l_up.cross(arm_r.front).normalized(),
    };
    add_cylinder_mesh(
        &mut vertices,
        &mut triangles,
        &arm_l,
        -0.04,
        0.25,
        0.024,
        14,
    );
    Body::new(vertices, triangles, 0.01)
}

fn build_four_stitch_planar_complex() -> FilamentComplex {
    let pitch = 0.012;
    let z_amp = 0.0014;
    let positions_m = vec![
        0.000, 0.003, 0.000, 0.003, 0.003, z_amp, 0.006, 0.003, 0.000, 0.009, 0.003, -z_amp, 0.000,
        0.009, 0.000, 0.003, 0.009, -z_amp, 0.006, 0.009, 0.000, 0.009, 0.009, z_amp, 0.003, 0.000,
        0.000, 0.003, 0.003, -z_amp, 0.003, 0.006, 0.000, 0.003, 0.009, z_amp, 0.009, 0.000, 0.000,
        0.009, 0.003, z_amp, 0.009, 0.006, 0.000, 0.009, 0.009, -z_amp,
    ];
    FilamentComplex {
        periodicity: Periodicity::Planar2D {
            u_vec: [pitch, 0.0, 0.0],
            v_vec: [0.0, pitch, 0.0],
        },
        positions_m,
        curves: vec![
            FilamentCurve {
                id: 1,
                nodes: vec![0, 1, 2, 3],
                closed: true,
                periodic_shift: [1, 0, 0],
                radius_m: 0.00045,
                segment_twist_rad: Vec::new(),
            },
            FilamentCurve {
                id: 2,
                nodes: vec![4, 5, 6, 7],
                closed: true,
                periodic_shift: [1, 0, 0],
                radius_m: 0.00045,
                segment_twist_rad: Vec::new(),
            },
            FilamentCurve {
                id: 3,
                nodes: vec![8, 9, 10, 11],
                closed: true,
                periodic_shift: [0, 1, 0],
                radius_m: 0.00045,
                segment_twist_rad: Vec::new(),
            },
            FilamentCurve {
                id: 4,
                nodes: vec![12, 13, 14, 15],
                closed: true,
                periodic_shift: [0, 1, 0],
                radius_m: 0.00045,
                segment_twist_rad: Vec::new(),
            },
        ],
        crossings: vec![
            CrossingSpec {
                over_curve: 0,
                over_segment: 0,
                under_curve: 2,
                under_segment: 0,
                under_image_shift: [0, 0, 0],
                view_dir: [0.0, 0.0, 1.0],
                expected_sign: CrossingSign::Positive,
            },
            CrossingSpec {
                over_curve: 1,
                over_segment: 2,
                under_curve: 3,
                under_segment: 2,
                under_image_shift: [0, 0, 0],
                view_dir: [0.0, 0.0, 1.0],
                expected_sign: CrossingSign::Positive,
            },
        ],
    }
}

fn grain_rotated_source_rest(pattern: &Pattern, mesh: &GarmentMesh) -> Result<Vec<Vec2>, Refusal> {
    let mut rest = vec![Vec2::ZERO; mesh.verts2d.len()];
    for (k, id) in mesh.instances.iter().enumerate() {
        let inst = pattern.instance(id).ok_or_else(|| {
            Refusal::new(RefusalCode::InvalidDocument, "missing pattern instance")
        })?;
        let piece = &pattern.raw()["pieces"][inst.piece_index];
        let mut d = match piece.get("grain") {
            Some(g) => {
                let g: Grain = serde_json::from_value(g.clone())
                    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
                let pts = g
                    .points()
                    .ok_or_else(|| Refusal::new(RefusalCode::InvalidDocument, "invalid grain"))?;
                pts[1] - pts[0]
            }
            None => Vec2::new(0.0, 1.0),
        };
        if let Some(scale) = piece.get("sim_scale").filter(|v| truthy(v)) {
            let s: Vec2 = serde_json::from_value(scale.clone())
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
            d = Vec2::new(d.x * s.x, d.y * s.y);
        }
        if inst.mirrored {
            d.x = -d.x;
        }
        let (s, c) = if d.norm() > 0.0 {
            det::sin_cos(-det::atan2(d.y, d.x))
        } else {
            (0.0, 1.0)
        };
        let (lo, hi) = mesh.inst_range[k];
        for i in lo..hi {
            let p = mesh.verts2d[i] * 1e-3;
            rest[i] = Vec2::new(c * p.x - s * p.y, s * p.x + c * p.y);
        }
    }
    Ok(rest)
}

/// Runs `Exp-1` Part A (4-stitch stockinette RVE: 282 DOFs, 4 implicit-Euler steps).
///
/// # Errors
/// Topology certification, solver non-convergence, or assessment failure.
pub fn run_rve_4_stitch() -> Result<Exp1RveResult, Refusal> {
    let complex = build_four_stitch_planar_complex();
    let topo = certify_topology_det(&complex)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, format!("RVE topology: {e:?}")))?;
    let frames = compute_bishop_frames::<FtxDetMath>(&complex)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, format!("RVE frames: {e:?}")))?;

    let w = 0.012;
    let h = 0.010;
    let (rest, tris) = hex_grid(w, h, 0.0014, Vec2::ZERO);
    let dofs = rest.len() * 3;

    let mut model = ClothModel::new(
        rest.clone(),
        &tris,
        Membrane::orthotropic(10_000.0, 10_000.0, 0.3, 2_000.0, 0.2),
        1e-4,
        0.25,
    )?;

    let n_tri = model.membranes.len();
    let coupled = vec![Some(CoupledKnitMembrane::reference_stockinette_estimate()); n_tri];
    let bend = vec![Some(AsymmetricKnitBending::reference_stockinette_estimate()); n_tri];
    let hyst = vec![Some(KnitHysteresisBank::reference_jersey_estimate()); n_tri];
    let weld: Vec<usize> = (0..rest.len()).collect();

    model.set_coupled_knit_membranes(&coupled)?;
    model.set_knit_panel_bending(&rest, &tris, &weld, &bend)?;

    let x_init: Vec<Vec3> = rest
        .iter()
        .map(|p| Vec3::new(p.x, p.y * 1.04, 0.0))
        .collect();
    let fixed: Vec<[bool; 3]> = rest
        .iter()
        .map(|p| {
            let bottom = p.y <= 1e-9;
            let top = (p.y - h).abs() <= 1e-9;
            let anchor_x = p.x <= 1e-9 && bottom;
            [anchor_x, bottom || top, bottom || top]
        })
        .collect();

    let mut solver = Solver::new(model, x_init, &fixed, Vec3::new(0.0, 0.0, -9.81))
        .with_knit_hysteresis(&hyst)?;
    solver.damping.rayleigh_bending_s = 0.0;
    solver.integrator = TimeIntegrator::ImplicitEuler;

    let mut total_iters = 0usize;
    let mut total_proj = 0usize;
    let mut total_fact = 0usize;
    let mut total_pcg = 0usize;
    let mut total_fb = 0usize;
    let mut final_res = 0.0_f64;
    let mut timing = StepTiming::default();
    for _ in 0..4 {
        let rep = solver.step(0.01)?;
        if !rep.converged {
            return Err(Refusal::new(
                RefusalCode::NotConverged,
                "4-stitch RVE step did not converge",
            ));
        }
        total_iters += rep.iterations;
        total_proj += rep.projected_iterations;
        total_fact += rep.factorizations;
        total_pcg += rep.pcg_iterations;
        total_fb += rep.knit_precond_fallbacks;
        final_res = rep.residual;
        add_timing(&mut timing, solver.last_step_timing());
    }

    let assess = solver.assess_knit_shell(
        "exp1-rve-4st".to_string(),
        "ref-stockinette-estimate".to_string(),
        None,
        Evidence::Estimate,
    )?;
    let poincloux = poincloux_uniaxial_curve(
        &PoinclouxParams::reference_monofilament(),
        &[0.0, 0.05, 0.15, 0.25],
    )?;

    Ok(Exp1RveResult {
        dofs,
        isotopy_valid: topo.isotopy_valid,
        min_clearance_m: topo.min_clearance_m,
        bishop_normals: frames.normals_u.len(),
        iterations: total_iters,
        projected_iterations: total_proj,
        factorizations: total_fact,
        pcg_iterations: total_pcg,
        fallbacks: total_fb,
        poincloux_points: poincloux.len(),
        gating_flags: assess.flags.len(),
        final_residual: final_res,
        digest: vertices_sha256(&solver.x),
        timing,
    })
}

#[allow(clippy::type_complexity)]
fn prepare_bolero_pattern(
    mut pattern_val: Value,
) -> Result<
    (
        Pattern,
        GarmentMesh,
        Vec<Vec2>,
        SyntheticBoleroFrames,
        Body,
        Fabric,
        ContactParams,
    ),
    Refusal,
> {
    pattern_val["fabric"] = serde_json::json!({
        "id": "knit-benchmark",
        "kind": "knit",
        "areal_g_m2": 320.0,
        "tensile_N_m": 10000.0,
        "bending_Nm": 0.00012
    });
    let pattern = Pattern::new(pattern_val);
    let mesh = build_garment(&pattern, 12.0)?;
    let source_rest = grain_rotated_source_rest(&pattern, &mesh)?;
    let frames = SyntheticBoleroFrames;
    let body = synthetic_bolero_body(&frames)?;
    let fabric = Fabric::of(&pattern)?;
    let contact = ContactParams {
        dhat: 2e-3,
        thickness: 0.0,
        kappa: 1e3,
        mu: 0.0,
        eps_v: 1e-3,
    };
    Ok((pattern, mesh, source_rest, frames, body, fabric, contact))
}

/// Runs `Exp-1` Part B woven baseline on `zouave_bolero-920` (3 implicit-Euler steps, `dt = 0.005 s`).
///
/// # Errors
/// Pattern meshing, scene build, or solver non-convergence.
pub fn run_bolero_baseline(pattern_val: Value) -> Result<Exp1BoleroResult, Refusal> {
    let (pattern, mesh, _source_rest, frames, body, fabric, contact) =
        prepare_bolero_pattern(pattern_val)?;
    let mut base_scene = build_scene(
        &pattern,
        mesh,
        &frames,
        &body.vertices,
        &body.triangles,
        fabric,
        1.0,
        contact,
        None,
    )?;
    base_scene.solver.integrator = TimeIntegrator::ImplicitEuler;
    base_scene.solver.tol = 1e-3;
    base_scene.solver.pcg_iters = 0;

    let vertices = base_scene.solver.x.len();
    let triangles = base_scene.solver.model.membranes.len();
    let mut iterations = 0usize;
    let mut projected_iterations = 0usize;
    let mut factorizations = 0usize;
    let mut pcg_iterations = 0usize;
    let mut final_residual = 0.0_f64;
    let mut timing = StepTiming::default();
    for _ in 0..3 {
        let rep = base_scene.solver.step(0.005)?;
        if !rep.converged {
            return Err(Refusal::new(
                RefusalCode::NotConverged,
                "baseline bolero step did not converge",
            ));
        }
        iterations += rep.iterations;
        projected_iterations += rep.projected_iterations;
        factorizations += rep.factorizations;
        pcg_iterations += rep.pcg_iterations;
        final_residual = rep.residual;
        add_timing(&mut timing, base_scene.solver.last_step_timing());
    }
    Ok(Exp1BoleroResult {
        vertices,
        triangles,
        iterations,
        projected_iterations,
        factorizations,
        pcg_iterations,
        fallbacks: 0,
        final_residual,
        gating_flags: 0,
        digest: vertices_sha256(&base_scene.solver.x),
        timing,
    })
}

/// Runs `Exp-1` Part B coupled knit shell on `zouave_bolero-920` (3 implicit-Euler steps, `dt = 0.005 s`).
///
/// # Errors
/// Pattern meshing, scene build, constitutive binding, or solver non-convergence.
pub fn run_bolero_knit(pattern_val: Value) -> Result<Exp1BoleroResult, Refusal> {
    let (pattern, mesh, source_rest, frames, body, fabric, contact) =
        prepare_bolero_pattern(pattern_val)?;
    let mut knit_scene = build_scene(
        &pattern,
        mesh.clone(),
        &frames,
        &body.vertices,
        &body.triangles,
        fabric,
        1.0,
        contact,
        None,
    )?;
    let vertices = knit_scene.solver.x.len();
    let triangles = knit_scene.solver.model.membranes.len();
    let mut source_triangles = Vec::with_capacity(triangles);
    for f in &mesh.faces {
        let t = f.map(|v| knit_scene.weld[v]);
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            source_triangles.push(*f);
        }
    }
    let mut knit_mem = CoupledKnitMembrane::reference_stockinette_estimate();
    knit_mem.e1_jam = 1.25;
    knit_mem.e2_jam = 1.50;
    knit_mem.gamma_jam = 1.50;
    let coupled_laws = vec![Some(knit_mem); triangles];
    let bend_laws = vec![Some(AsymmetricKnitBending::reference_stockinette_estimate()); triangles];
    let hyst_laws = vec![Some(KnitHysteresisBank::reference_jersey_estimate()); triangles];

    knit_scene
        .solver
        .model
        .set_coupled_knit_membranes(&coupled_laws)?;
    knit_scene.solver.model.set_knit_panel_bending(
        &source_rest,
        &source_triangles,
        &knit_scene.weld,
        &bend_laws,
    )?;

    let mut knit_solver = knit_scene.solver.with_knit_hysteresis(&hyst_laws)?;
    knit_solver.damping.rayleigh_bending_s = 0.0;
    knit_solver.integrator = TimeIntegrator::ImplicitEuler;
    knit_solver.tol = 1e-3;
    knit_solver.pcg_iters = 0;

    let mut iterations = 0usize;
    let mut projected_iterations = 0usize;
    let mut factorizations = 0usize;
    let mut pcg_iterations = 0usize;
    let mut fallbacks = 0usize;
    let mut final_residual = 0.0_f64;
    let mut timing = StepTiming::default();
    for _ in 0..3 {
        let rep = knit_solver.step(0.005)?;
        if !rep.converged {
            return Err(Refusal::new(
                RefusalCode::NotConverged,
                "coupled-knit bolero step did not converge",
            ));
        }
        iterations += rep.iterations;
        projected_iterations += rep.projected_iterations;
        factorizations += rep.factorizations;
        pcg_iterations += rep.pcg_iterations;
        fallbacks += rep.knit_precond_fallbacks;
        final_residual = rep.residual;
        add_timing(&mut timing, knit_solver.last_step_timing());
    }
    let assess = knit_solver.assess_knit_shell(
        "zouave_bolero-920".to_string(),
        "ref-stockinette-estimate".to_string(),
        None,
        Evidence::Estimate,
    )?;

    Ok(Exp1BoleroResult {
        vertices,
        triangles,
        iterations,
        projected_iterations,
        factorizations,
        pcg_iterations,
        fallbacks,
        final_residual,
        gating_flags: assess.flags.len(),
        digest: vertices_sha256(&knit_solver.x),
        timing,
    })
}
