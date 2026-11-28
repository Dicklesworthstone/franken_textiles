//! Rung-1 Kirchhoff–Love local post-drape yarn-network patch auditor & offline RVE card JSON
//! importer (`FTX-K10`).
//!
//! Bridges Rung-2 macro shell kinematics (`LocalAuditPatchInput`: Green strain `E` and physical
//! curvature `kappa`) down to a coupled 6-DOF Cosserat yarn network solved by the lifted
//! `fs-codim` Newton solver (`crate::cloth::lifted_codim`) and certified collision/isotopy-free
//! by the lifted `fs-tangle` topological certifier (`ftx_pattern::knit::lifted_tangle`).
//!
//! Boundary nodes receive exact Kirchhoff–Love displaced positions
//! `x_bc = x_shell(u, v) + z * n_shell(u, v)` and surface-rotated boundary Cosserat frames
//! `q_KL(u, v)` (eliminating `C^0` pin-jointed kinks), while interior nodes and `SO(3)`
//! stitch-interlock junctions relax freely. Both max interior nodal displacement discrepancy and
//! boundary reaction resultant mismatch `||N_R1 - N_R2|| / max(||N_R2||, 1e-6)` are reported.
//!
//! Four-Claims boundary: Rung-1 local patch audits are numerical constitutive checks
//! (`Evidence::Estimate`, `hardware_execution_authorized: false`,
//! `physical_knitting_validated: false`, `fit_claimed: false`).

use ftx_core::{Refusal, RefusalCode, det};
use ftx_pattern::knit::lifted_tangle::{
    CrossingSign, CrossingSpec, FilamentComplex, FilamentCurve, Periodicity, certify_topology_det,
};
use ftx_pattern::materials::Evidence;
use serde::{Deserialize, Serialize};

use crate::cloth::lifted_codim::FtxDetMath;
use crate::cloth::lifted_codim::cosserat::{CosseratRod, evaluate_cosserat_segment};
use crate::cloth::lifted_codim::junction::{JunctionArm, JunctionNode, RodArmKind};
use crate::cloth::lifted_codim::section_laws::{LinearElasticIsotropic, RodSectionModel};
use crate::cloth::lifted_codim::solver::{
    NoContactBridge, RodNetwork, SolverConfig, solve_network,
};

use super::poincloux::{LocalAuditPatchInput, RveHomogenizedKnitCard};

/// Parses and validates an offline `fs-homog` [`RveHomogenizedKnitCard`] from JSON (`FTX-K10`).
///
/// Refuses fail-closed if `schema != "ftx-knit-rve-card/1"`, `evidence == Evidence::Measured`,
/// `hill_mandel_residual > 1e-5`, or constitutive convexity bounds fail.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`], [`RefusalCode::VerificationMismatch`], or
/// [`RefusalCode::OutOfRange`].
pub fn parse_rve_homogenized_knit_card_json(json: &str) -> Result<RveHomogenizedKnitCard, Refusal> {
    let card: RveHomogenizedKnitCard = serde_json::from_str(json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    card.validate()?;
    Ok(card)
}

/// Configuration for a Rung-1 Kirchhoff–Love local patch audit (`FTX-K10`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rung1PatchAuditSpec {
    /// Flagged garment zone label (e.g. `"cable_center"`, `"free_selvedge"`, `"armhole"`).
    pub zone: String,
    /// If `true`, leaves the `+u` boundary edge traction-free so free selvedges can curl/contract.
    #[serde(default)]
    pub free_selvedge: bool,
    /// Nominal yarn radius `r_y` in metres (`> 0`).
    pub yarn_radius_m: f64,
    /// Undeformed stitch wale pitch in metres (`> 0`).
    pub wale_pitch_m: f64,
}

impl Rung1PatchAuditSpec {
    /// Validates patch audit geometry parameters.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], or [`RefusalCode::OutOfRange`].
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.zone.trim().is_empty() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "Rung1PatchAuditSpec requires a non-empty zone label",
            ));
        }
        Refusal::finite("yarn_radius_m", self.yarn_radius_m)?;
        Refusal::finite("wale_pitch_m", self.wale_pitch_m)?;
        if self.yarn_radius_m <= 0.0 || self.wale_pitch_m <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "yarn_radius_m and wale_pitch_m must be strictly positive",
            ));
        }
        Ok(())
    }
}

/// Complete Rung-1 vs Rung-2 Kirchhoff–Love local post-drape patch audit report (`FTX-K10`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rung1PatchAuditResult {
    /// Audited zone label.
    pub zone: String,
    /// Whether the `+u` boundary edge was relaxed traction-free (selvedge curl mode).
    pub free_selvedge: bool,
    /// True iff `lifted_tangle::certify_topology_det` verified zero penetration and all crossings.
    pub topology_certified: bool,
    /// Minimum pairwise yarn surface clearance after Rung-1 equilibrium, in metres.
    pub min_crossing_clearance_m: f64,
    /// True iff `lifted_codim::solver::solve_network` reached residual tolerance.
    pub rung1_converged: bool,
    /// Newton iterations executed by the Rung-1 Cosserat network solver.
    pub rung1_newton_iters: u32,
    /// Final Euclidean residual norm of the Rung-1 Cosserat equilibrium.
    pub rung1_final_residual_norm: f64,
    /// Maximum interior yarn nodal displacement away from the affine Kirchhoff–Love shell, in metres.
    pub max_nodal_displacement_discrepancy_m: f64,
    /// Converged Rung-1 boundary reaction resultant `[N_11, N_22]` in N/m (First Piola–Kirchhoff).
    pub boundary_resultant_r1_n_m: [f64; 2],
    /// Rung-2 macro membrane nominal resultant `[P_11, P_22]` in N/m (First Piola–Kirchhoff,
    /// projected onto the deformed patch tangents to match `boundary_resultant_r1_n_m`).
    pub boundary_resultant_r2_n_m: [f64; 2],
    /// Dimensionless resultant mismatch `||N_R1 - N_R2|| / max(||N_R2||, 1e-6)`.
    pub resultant_mismatch_ratio: f64,
    /// Rung-2 homogenized membrane + bending energy density, in J/m².
    pub r2_energy_density_j_m2: f64,
    /// Evaluated open-pore grin-through fraction under local macro stretch.
    pub r2_pore_open_fraction: f64,
    /// Remaining jamming margin from `CoupledKnitMembrane` (`< 0.05` confirms jamming risk).
    pub r2_jamming_margin: f64,
    /// Evidence tag inherited from the RVE card (always non-`Measured`).
    pub evidence: Evidence,
    /// Always `false`: software audits never authorize live hardware execution.
    pub hardware_execution_authorized: bool,
    /// Always `false`: software audits never validate physical knitting.
    pub physical_knitting_validated: bool,
    /// Always `false`: software audits never claim wearer fit.
    pub fit_claimed: bool,
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn norm3(a: [f64; 3]) -> f64 {
    det::sqrt(dot3(a, a))
}

#[inline]
fn normalize3(a: [f64; 3]) -> Result<[f64; 3], Refusal> {
    let n = norm3(a);
    if !n.is_finite() || n <= 1e-14 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "Kirchhoff-Love surface tangent/normal collapsed to zero length",
        ));
    }
    Ok([a[0] / n, a[1] / n, a[2] / n])
}

/// Converts a right-handed 3x3 column-basis rotation matrix `[c0, c1, c2]` to unit quaternion
/// `[w, x, y, z]` using Shepperd's singularity-free branch selection.
fn basis_cols_to_quat(c0: [f64; 3], c1: [f64; 3], c2: [f64; 3]) -> [f64; 4] {
    // Matrix entries R[row][col]
    let r00 = c0[0];
    let r10 = c0[1];
    let r20 = c0[2];
    let r01 = c1[0];
    let r11 = c1[1];
    let r21 = c1[2];
    let r02 = c2[0];
    let r12 = c2[1];
    let r22 = c2[2];

    let trace = r00 + r11 + r22;
    let q = if trace > 0.0 {
        let s = 2.0 * det::sqrt(trace + 1.0);
        [0.25 * s, (r21 - r12) / s, (r02 - r20) / s, (r10 - r01) / s]
    } else if r00 > r11 && r00 > r22 {
        let s = 2.0 * det::sqrt(1.0 + r00 - r11 - r22);
        [(r21 - r12) / s, 0.25 * s, (r01 + r10) / s, (r02 + r20) / s]
    } else if r11 > r22 {
        let s = 2.0 * det::sqrt(1.0 + r11 - r00 - r22);
        [(r02 - r20) / s, (r01 + r10) / s, 0.25 * s, (r12 + r21) / s]
    } else {
        let s = 2.0 * det::sqrt(1.0 + r22 - r00 - r11);
        [(r10 - r01) / s, (r02 + r20) / s, (r12 + r21) / s, 0.25 * s]
    };
    let n = det::sqrt(q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]);
    let inv = if n > 1e-15 { 1.0 / n } else { 1.0 };
    let sign = if q[0] < 0.0 { -1.0 } else { 1.0 };
    [
        sign * q[0] * inv,
        sign * q[1] * inv,
        sign * q[2] * inv,
        sign * q[3] * inv,
    ]
}

type SurfaceFrame = ([f64; 3], [f64; 3], [f64; 3], [f64; 3]);

/// Evaluates the smooth quadratic Kirchhoff–Love mid-surface `(x_shell, a1_hat, a2_hat, n_shell)`
/// at patch coordinates `(u, v)`.
#[allow(clippy::too_many_arguments)]
fn eval_kirchhoff_love_surface(
    u: f64,
    v: f64,
    e1: f64,
    e2: f64,
    gamma12: f64,
    k11: f64,
    k22: f64,
    k12: f64,
) -> Result<SurfaceFrame, Refusal> {
    let x = (1.0 + e1) * u + 0.5 * gamma12 * v;
    let y = 0.5 * gamma12 * u + (1.0 + e2) * v;
    let z = 0.5 * (k11 * u * u + 2.0 * k12 * u * v + k22 * v * v);
    let a1 = [1.0 + e1, 0.5 * gamma12, k11 * u + k12 * v];
    let a2 = [0.5 * gamma12, 1.0 + e2, k12 * u + k22 * v];
    let n_shell = normalize3(cross3(a1, a2))?;
    let t1 = normalize3(a1)?;
    let t2 = normalize3(a2)?;
    Ok(([x, y, z], t1, t2, n_shell))
}

/// Audits a flagged garment patch (cable, free selvedge, or high-strain armhole) by building a
/// 4-strand interlocked 6-DOF Cosserat yarn network with Kirchhoff–Love boundary positions and
/// surface-rotated Cosserat frames, relaxing interior DOFs via `lifted_codim`, certifying
/// non-penetrating yarn topology via `lifted_tangle`, and comparing Rung-1 vs Rung-2 boundary
/// reaction resultants (`FTX-K10`).
///
/// # Errors
/// [`RefusalCode::OutOfRange`], [`RefusalCode::NonFinite`], [`RefusalCode::DegenerateGeometry`],
/// or [`RefusalCode::VerificationMismatch`] on invalid inputs, jammed macro strains, or failed
/// Rung-1 convergence/isotopy.
pub fn audit_flagged_knit_patch_rung1(
    card: &RveHomogenizedKnitCard,
    input: &LocalAuditPatchInput,
    spec: &Rung1PatchAuditSpec,
) -> Result<Rung1PatchAuditResult, Refusal> {
    card.validate()?;
    spec.validate()?;
    for (i, &val) in input.macro_strain.iter().enumerate() {
        Refusal::finite(&format!("macro_strain[{i}]"), val)?;
    }
    for (i, &val) in input.macro_curvature.iter().enumerate() {
        Refusal::finite(&format!("macro_curvature[{i}]"), val)?;
    }
    Refusal::finite("patch_span_m", input.patch_span_m)?;
    if input.patch_span_m <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "patch_span_m must be strictly positive",
        ));
    }
    if 1.0 + 2.0 * input.macro_strain[0] <= 0.05 || 1.0 + 2.0 * input.macro_strain[1] <= 0.05 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "macro Green strain compresses patch beyond admissible Kirchhoff-Love stretch domain",
        ));
    }

    // 1. Evaluate Rung-2 homogenized constitutive response at the flagged patch.
    let mem = card.membrane.evaluate(input.macro_strain)?;
    let bend = card.bending.evaluate_from_kappa(input.macro_curvature);
    let r2_energy_density_j_m2 = mem.energy_density + bend.energy_density;
    let r2_pore_open_fraction =
        card.pore_open_fraction(input.macro_strain[0], input.macro_strain[1]);

    // 2. Reconstruct smooth quadratic Kirchhoff-Love surface kinematics.
    let span = input.patch_span_m;
    let half = 0.5 * span;
    let sixth = span / 6.0;
    let seg_len = span / 3.0;
    let strand_spacing = 0.5 * span;
    let z_sep = (1.5 * spec.yarn_radius_m).min(0.12 * seg_len);
    if z_sep <= spec.yarn_radius_m {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "patch_span_m is too small relative to yarn_radius_m to separate interlocked crossings",
        ));
    }

    let e1 = det::sqrt(1.0 + 2.0 * input.macro_strain[0]) - 1.0;
    let e2 = det::sqrt(1.0 + 2.0 * input.macro_strain[1]) - 1.0;
    let gamma12 = input.macro_strain[2];
    let k11 = input.macro_curvature[0];
    let k22 = input.macro_curvature[1];
    let k12 = 0.5 * input.macro_curvature[2];

    // Push Rung-2 Second Piola-Kirchhoff stress S forward via P = F * S at the patch center
    // and project onto the deformed surface tangents (t1, t2) so R2 matches the exact nominal
    // traction basis (spatial force per unit undeformed edge length) of R1.
    let a1_0 = [1.0 + e1, 0.5 * gamma12, 0.0];
    let a2_0 = [0.5 * gamma12, 1.0 + e2, 0.0];
    let t1_0 = normalize3(a1_0)?;
    let t2_0 = normalize3(a2_0)?;
    let p1 = [
        a1_0[0] * mem.stress[0] + a2_0[0] * mem.stress[2],
        a1_0[1] * mem.stress[0] + a2_0[1] * mem.stress[2],
        0.0,
    ];
    let p2 = [
        a1_0[0] * mem.stress[2] + a2_0[0] * mem.stress[1],
        a1_0[1] * mem.stress[2] + a2_0[1] * mem.stress[1],
        0.0,
    ];
    let r2_resultant = [dot3(p1, t1_0), dot3(p2, t2_0)];

    let mean_d11 = 0.5 * (card.bending.d_plus[0] + card.bending.d_minus[0]);
    let mean_d22 = 0.5 * (card.bending.d_plus[1] + card.bending.d_minus[1]);
    let sec_course = RodSectionModel::LinearElasticIsotropic(LinearElasticIsotropic {
        ea: (card.membrane.q11 * strand_spacing).max(1e-3),
        ga: (0.5 * card.membrane.q11 * strand_spacing).max(1e-3),
        gj: (0.5 * mean_d11 * strand_spacing).max(1e-8),
        ei: (mean_d11 * strand_spacing).max(1e-8),
    });
    let sec_wale = RodSectionModel::LinearElasticIsotropic(LinearElasticIsotropic {
        ea: (card.membrane.q22 * strand_spacing).max(1e-3),
        ga: (0.5 * card.membrane.q22 * strand_spacing).max(1e-3),
        gj: (0.5 * mean_d22 * strand_spacing).max(1e-8),
        ei: (mean_d22 * strand_spacing).max(1e-8),
    });

    // Helper mapping (u, v, z_off, is_wale) -> (x_KL, q_KL)
    let kl_node =
        |u: f64, v: f64, z_off: f64, is_wale: bool| -> Result<([f64; 3], [f64; 4]), Refusal> {
            let (x_s, t1, t2, n_s) =
                eval_kirchhoff_love_surface(u, v, e1, e2, gamma12, k11, k22, k12)?;
            let pos = [
                x_s[0] + z_off * n_s[0],
                x_s[1] + z_off * n_s[1],
                x_s[2] + z_off * n_s[2],
            ];
            let t_ax = if is_wale { t2 } else { t1 };
            let b_lat = normalize3(cross3(n_s, t_ax))?;
            let n_ortho = normalize3(cross3(t_ax, b_lat))?;
            let q = basis_cols_to_quat(t_ax, b_lat, n_ortho);
            Ok((pos, q))
        };

    let coord_4 = [-half, -sixth, sixth, half];
    let coord_2 = [-sixth, sixth];

    // 3. Build 2 course (+u, z = +z_sep) + 2 wale (+v, z = -z_sep) 6-DOF Cosserat strands.
    let mut rods = Vec::with_capacity(4);
    let mut kl_interior_targets: Vec<(usize, usize, [f64; 3])> = Vec::with_capacity(8);

    // Course rods (indices 0, 1)
    for (ci, &v) in coord_2.iter().enumerate() {
        let mut rod = CosseratRod::straight(span, 3, sec_course).map_err(|e| {
            Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("cannot build Rung-1 course Cosserat rod: {e}"),
            )
        })?;
        for (ni, &u) in coord_4.iter().enumerate() {
            let (p, q) = kl_node(u, v, z_sep, false)?;
            rod.positions[ni] = p;
            rod.quats[ni] = q;
            if ni == 1 || ni == 2 {
                kl_interior_targets.push((ci, ni, p));
            }
        }
        rods.push(rod);
    }

    // Wale rods (indices 2, 3)
    for (wi, &u) in coord_2.iter().enumerate() {
        let mut rod = CosseratRod::straight(span, 3, sec_wale).map_err(|e| {
            Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("cannot build Rung-1 wale Cosserat rod: {e}"),
            )
        })?;
        for (ni, &v) in coord_4.iter().enumerate() {
            let (p, q) = kl_node(u, v, -z_sep, true)?;
            rod.positions[ni] = p;
            rod.quats[ni] = q;
            if ni == 1 || ni == 2 {
                kl_interior_targets.push((2 + wi, ni, p));
            }
        }
        rods.push(rod);
    }

    // 4. Couple the 4 interior stitch crossings via 6-DOF SO(3) JunctionNodes preserving z-separation.
    let k_trans = (0.25 * (card.membrane.q11 + card.membrane.q22)).max(1.0);
    let k_rot = (0.5 * (mean_d11 + mean_d22)).max(1e-6);
    let q_rot90_z = [
        std::f64::consts::FRAC_1_SQRT_2,
        0.0,
        0.0,
        std::f64::consts::FRAC_1_SQRT_2,
    ];
    let mut junctions = Vec::with_capacity(4);
    for (ci, &v) in coord_2.iter().enumerate() {
        for (wi, &u) in coord_2.iter().enumerate() {
            let (x_s, t1, _, n_s) =
                eval_kirchhoff_love_surface(u, v, e1, e2, gamma12, k11, k22, k12)?;
            let b_lat = normalize3(cross3(n_s, t1))?;
            let n_ortho = normalize3(cross3(t1, b_lat))?;
            let q_j = basis_cols_to_quat(t1, b_lat, n_ortho);
            junctions.push(JunctionNode {
                position: x_s,
                q_wxyz: q_j,
                arms: vec![
                    JunctionArm {
                        kind: RodArmKind::Cosserat {
                            rod_idx: ci,
                            node_idx: wi + 1,
                        },
                        local_offset_m: [0.0, 0.0, z_sep],
                        q_offset_wxyz: [1.0, 0.0, 0.0, 0.0],
                        k_trans_n_m: k_trans,
                        k_rot_nm: k_rot,
                    },
                    JunctionArm {
                        kind: RodArmKind::Cosserat {
                            rod_idx: 2 + wi,
                            node_idx: ci + 1,
                        },
                        local_offset_m: [0.0, 0.0, -z_sep],
                        q_offset_wxyz: q_rot90_z,
                        k_trans_n_m: k_trans,
                        k_rot_nm: k_rot,
                    },
                ],
            });
        }
    }

    let mut net = RodNetwork::new(rods, vec![], junctions);
    let layout = net.layout();
    for (rod_idx, &offset) in layout.cosserat_offsets.iter().enumerate() {
        // Pin start boundary node (u = -L/2 or v = -L/2): all 6 Kirchhoff-Love DOFs (pos + frame).
        for k in 0..6 {
            net.pinned_dofs.insert(offset + k);
        }
        // Pin end boundary node (node 3), except course rods at u = +L/2 in free-selvedge mode.
        let is_free_edge = spec.free_selvedge && rod_idx < 2;
        if !is_free_edge {
            let end_base = offset + 6 * 3;
            for k in 0..6 {
                net.pinned_dofs.insert(end_base + k);
            }
        }
    }

    let solver_cfg = SolverConfig {
        load_steps: 1,
        max_newton_iters: 60,
        max_line_search_iters: 24,
        tol_residual: 1e-9,
        ..SolverConfig::default()
    };
    let mut bridge = NoContactBridge;
    let out = solve_network::<FtxDetMath, _>(&mut net, &mut bridge, &solver_cfg).map_err(|e| {
        Refusal::new(
            RefusalCode::VerificationMismatch,
            format!("Rung-1 local patch Cosserat solve failed: {e}"),
        )
    })?;
    let rung1_converged = out.report.final_residual_norm <= 1e-7;
    if !rung1_converged {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "Rung-1 local patch Cosserat residual {:.3e} exceeded 1e-7 tolerance",
                out.report.final_residual_norm
            ),
        ));
    }

    // 5. Measure max interior yarn displacement discrepancy against the affine Kirchhoff-Love shell.
    let mut max_disp_disc = 0.0_f64;
    for &(rod_idx, node_idx, kl_pos) in &kl_interior_targets {
        let p_r1 = net.cosserat_rods[rod_idx].positions[node_idx];
        max_disp_disc = max_disp_disc.max(norm3(sub3(p_r1, kl_pos)));
    }

    // 6. Compute converged Rung-1 boundary reaction resultant [N_11, N_22] in N/m by projecting
    // both start and end segment nodal reactions onto the local Kirchhoff-Love surface tangents.
    let mut f_course_t = 0.0_f64;
    for (ci, &v) in coord_2.iter().enumerate() {
        let rod = &net.cosserat_rods[ci];
        let (_, t1_start, _, _) =
            eval_kirchhoff_love_surface(-half, v, e1, e2, gamma12, k11, k22, k12)?;
        let (_, t1_end, _, _) =
            eval_kirchhoff_love_surface(half, v, e1, e2, gamma12, k11, k22, k12)?;
        let ev_start = evaluate_cosserat_segment::<FtxDetMath, _>(
            rod.positions[0],
            rod.quats[0],
            rod.positions[1],
            rod.quats[1],
            rod.rest_lengths_m[0],
            rod.rest_gamma[0],
            rod.rest_kappa[0],
            &rod.sections[0],
            &net.cosserat_histories[ci][0],
        )
        .map_err(|e| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("cannot evaluate Rung-1 course start boundary reaction: {e}"),
            )
        })?;
        let ev_end = evaluate_cosserat_segment::<FtxDetMath, _>(
            rod.positions[2],
            rod.quats[2],
            rod.positions[3],
            rod.quats[3],
            rod.rest_lengths_m[2],
            rod.rest_gamma[2],
            rod.rest_kappa[2],
            &rod.sections[2],
            &net.cosserat_histories[ci][2],
        )
        .map_err(|e| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("cannot evaluate Rung-1 course end boundary reaction: {e}"),
            )
        })?;
        // Positive tensile traction pulls outward along -t1 at left (-u) and +t1 at right (+u):
        // f_start = -grad_a, f_end = +grad_b.
        let f_start = [
            -ev_start.grad_12[0],
            -ev_start.grad_12[1],
            -ev_start.grad_12[2],
        ];
        let f_end = [ev_end.grad_12[6], ev_end.grad_12[7], ev_end.grad_12[8]];
        f_course_t += 0.5 * (dot3(f_start, t1_start) + dot3(f_end, t1_end));
    }
    let mut f_wale_t = 0.0_f64;
    for (wi, &u) in coord_2.iter().enumerate() {
        let rod_idx = 2 + wi;
        let rod = &net.cosserat_rods[rod_idx];
        let (_, _, t2_start, _) =
            eval_kirchhoff_love_surface(u, -half, e1, e2, gamma12, k11, k22, k12)?;
        let (_, _, t2_end, _) =
            eval_kirchhoff_love_surface(u, half, e1, e2, gamma12, k11, k22, k12)?;
        let ev_start = evaluate_cosserat_segment::<FtxDetMath, _>(
            rod.positions[0],
            rod.quats[0],
            rod.positions[1],
            rod.quats[1],
            rod.rest_lengths_m[0],
            rod.rest_gamma[0],
            rod.rest_kappa[0],
            &rod.sections[0],
            &net.cosserat_histories[rod_idx][0],
        )
        .map_err(|e| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("cannot evaluate Rung-1 wale start boundary reaction: {e}"),
            )
        })?;
        let ev_end = evaluate_cosserat_segment::<FtxDetMath, _>(
            rod.positions[2],
            rod.quats[2],
            rod.positions[3],
            rod.quats[3],
            rod.rest_lengths_m[2],
            rod.rest_gamma[2],
            rod.rest_kappa[2],
            &rod.sections[2],
            &net.cosserat_histories[rod_idx][2],
        )
        .map_err(|e| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("cannot evaluate Rung-1 wale end boundary reaction: {e}"),
            )
        })?;
        let f_start = [
            -ev_start.grad_12[0],
            -ev_start.grad_12[1],
            -ev_start.grad_12[2],
        ];
        let f_end = [ev_end.grad_12[6], ev_end.grad_12[7], ev_end.grad_12[8]];
        f_wale_t += 0.5 * (dot3(f_start, t2_start) + dot3(f_end, t2_end));
    }
    let boundary_resultant_r1_n_m = [f_course_t / span, f_wale_t / span];
    let diff0 = boundary_resultant_r1_n_m[0] - r2_resultant[0];
    let diff1 = boundary_resultant_r1_n_m[1] - r2_resultant[1];
    let r2_norm = det::sqrt(r2_resultant[0] * r2_resultant[0] + r2_resultant[1] * r2_resultant[1]);
    let resultant_mismatch_ratio = det::sqrt(diff0 * diff0 + diff1 * diff1) / r2_norm.max(1e-6);

    // 7. Certify deformed crossing topology via lifted `fs-tangle::certify_topology_det`.
    let mut positions_m = Vec::with_capacity(4 * 4 * 3);
    let mut curves = Vec::with_capacity(4);
    for (r_idx, rod) in net.cosserat_rods.iter().enumerate() {
        let base_node = r_idx * 4;
        for &p in &rod.positions {
            positions_m.extend_from_slice(&p);
        }
        curves.push(FilamentCurve {
            id: r_idx as u32,
            nodes: vec![base_node, base_node + 1, base_node + 2, base_node + 3],
            closed: false,
            periodic_shift: [0, 0, 0],
            radius_m: spec.yarn_radius_m,
            segment_twist_rad: Vec::new(),
        });
    }
    let (_, _, _, center_normal) =
        eval_kirchhoff_love_surface(0.0, 0.0, e1, e2, gamma12, k11, k22, k12)?;
    let mut crossings = Vec::with_capacity(4);
    for ci in 0..2 {
        for wi in 0..2 {
            crossings.push(CrossingSpec {
                over_curve: ci,
                over_segment: if wi == 0 { 0 } else { 2 },
                under_curve: 2 + wi,
                under_segment: if ci == 0 { 0 } else { 2 },
                under_image_shift: [0, 0, 0],
                view_dir: center_normal,
                expected_sign: CrossingSign::Positive,
            });
        }
    }
    let complex = FilamentComplex {
        periodicity: Periodicity::Bounded,
        positions_m,
        curves,
        crossings,
    };
    let topo = certify_topology_det(&complex).map_err(|e| {
        Refusal::new(
            RefusalCode::VerificationMismatch,
            format!("Rung-1 tangle topology certification failed: {e}"),
        )
    })?;
    if !topo.isotopy_valid {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "Rung-1 tangle isotopy violated after relaxation (min_clearance_m={:.3e})",
                topo.min_clearance_m
            ),
        ));
    }

    Ok(Rung1PatchAuditResult {
        zone: spec.zone.clone(),
        free_selvedge: spec.free_selvedge,
        topology_certified: topo.isotopy_valid,
        min_crossing_clearance_m: topo.min_clearance_m,
        rung1_converged,
        rung1_newton_iters: out.report.newton_iters,
        rung1_final_residual_norm: out.report.final_residual_norm,
        max_nodal_displacement_discrepancy_m: max_disp_disc,
        boundary_resultant_r1_n_m,
        boundary_resultant_r2_n_m: r2_resultant,
        resultant_mismatch_ratio,
        r2_energy_density_j_m2,
        r2_pore_open_fraction,
        r2_jamming_margin: mem.jamming_margin,
        evidence: card.evidence,
        hardware_execution_authorized: false,
        physical_knitting_validated: false,
        fit_claimed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knit::{AsymmetricKnitBending, CoupledKnitMembrane};

    fn test_rve_card() -> RveHomogenizedKnitCard {
        RveHomogenizedKnitCard {
            schema: "ftx-knit-rve-card/1".to_string(),
            id: "test-jersey-rve-v1".to_string(),
            frankensim_rve_sha256: "a".repeat(64),
            evidence: Evidence::Estimate,
            hill_mandel_residual: 2.5e-7,
            membrane: CoupledKnitMembrane::reference_stockinette_estimate(),
            bending: AsymmetricKnitBending::reference_stockinette_estimate(),
            rest_pore_fraction: 0.08,
            pore_strain_slope: 0.35,
        }
    }

    #[test]
    fn rung1_patch_audit_zero_strain_is_exact_equilibrium_and_nonzero_curvature_reports_mismatch() {
        let card = test_rve_card();
        let spec = Rung1PatchAuditSpec {
            zone: "cable_center".to_string(),
            free_selvedge: false,
            yarn_radius_m: 0.0003,
            wale_pitch_m: 0.004,
        };
        // Zero strain & curvature: exact zero-stress equilibrium, zero discrepancy, positive clearance.
        let rest_res = audit_flagged_knit_patch_rung1(
            &card,
            &LocalAuditPatchInput {
                macro_strain: [0.0, 0.0, 0.0],
                macro_curvature: [0.0, 0.0, 0.0],
                patch_span_m: 0.024,
            },
            &spec,
        )
        .unwrap();
        assert!(rest_res.topology_certified);
        assert!(rest_res.min_crossing_clearance_m > 0.0);
        assert!(rest_res.rung1_converged);
        assert!(rest_res.max_nodal_displacement_discrepancy_m < 1e-12);
        assert!(rest_res.boundary_resultant_r1_n_m[0].abs() < 1e-10);
        assert!(rest_res.boundary_resultant_r1_n_m[1].abs() < 1e-10);
        assert!(!rest_res.hardware_execution_authorized);
        assert!(!rest_res.physical_knitting_validated);
        assert!(!rest_res.fit_claimed);

        // Nonzero stretch + curvature + shear: deterministic, converged, positive resultant & clearance.
        let loaded_a = audit_flagged_knit_patch_rung1(
            &card,
            &LocalAuditPatchInput {
                macro_strain: [0.08, 0.05, 0.02],
                macro_curvature: [12.0, -14.0, 2.0],
                patch_span_m: 0.024,
            },
            &spec,
        )
        .unwrap();
        let loaded_b = audit_flagged_knit_patch_rung1(
            &card,
            &LocalAuditPatchInput {
                macro_strain: [0.08, 0.05, 0.02],
                macro_curvature: [12.0, -14.0, 2.0],
                patch_span_m: 0.024,
            },
            &spec,
        )
        .unwrap();
        assert_eq!(
            loaded_a, loaded_b,
            "Rung-1 patch audit must be bit-identical"
        );
        assert!(loaded_a.topology_certified);
        assert!(loaded_a.rung1_converged);
        assert!(loaded_a.boundary_resultant_r1_n_m[0] > 0.0);
        assert!(loaded_a.boundary_resultant_r1_n_m[1] > 0.0);
        assert!(loaded_a.resultant_mismatch_ratio.is_finite());

        // Free-selvedge relaxation drops course resultant on the free edge while staying certified.
        let selvedge_spec = Rung1PatchAuditSpec {
            zone: "free_selvedge".to_string(),
            free_selvedge: true,
            ..spec
        };
        let selv = audit_flagged_knit_patch_rung1(
            &card,
            &LocalAuditPatchInput {
                macro_strain: [0.08, 0.05, 0.0],
                macro_curvature: [10.0, -16.0, 0.0],
                patch_span_m: 0.024,
            },
            &selvedge_spec,
        )
        .unwrap();
        assert!(selv.topology_certified);
        assert!(selv.rung1_converged);
        assert!(
            selv.boundary_resultant_r1_n_m[0].abs() < loaded_a.boundary_resultant_r1_n_m[0],
            "free selvedge must relax course tension compared to clamped patch"
        );
    }

    #[test]
    fn rung2_patch_resultant_uses_first_piola_kirchhoff_scaling_at_finite_stretch() {
        let card = test_rve_card();
        let spec = Rung1PatchAuditSpec {
            zone: "high_stretch".to_string(),
            free_selvedge: false,
            yarn_radius_m: 0.0003,
            wale_pitch_m: 0.004,
        };
        let strain = [0.25, 0.15, 0.0];
        let res = audit_flagged_knit_patch_rung1(
            &card,
            &LocalAuditPatchInput {
                macro_strain: strain,
                macro_curvature: [0.0, 0.0, 0.0],
                patch_span_m: 0.024,
            },
            &spec,
        )
        .unwrap();
        let pk2 = card.membrane.evaluate(strain).unwrap().stress;
        let expected_p11 = det::sqrt(1.0 + 2.0 * strain[0]) * pk2[0];
        let expected_p22 = det::sqrt(1.0 + 2.0 * strain[1]) * pk2[1];
        assert!(
            (res.boundary_resultant_r2_n_m[0] - expected_p11).abs()
                < 1e-10 * expected_p11.abs().max(1.0),
            "r2 course resultant {} != PK1 {}",
            res.boundary_resultant_r2_n_m[0],
            expected_p11
        );
        assert!(
            (res.boundary_resultant_r2_n_m[1] - expected_p22).abs()
                < 1e-10 * expected_p22.abs().max(1.0),
            "r2 wale resultant {} != PK1 {}",
            res.boundary_resultant_r2_n_m[1],
            expected_p22
        );
    }
}
