//! Post-drape Rung-1 Kirchhoff–Love local yarn patch auditor (`FTX-K10`).
//!
//! Given a converged Rung-2 continuum drape ([`KnitDrapeResult`] or [`Solver`]) and a flagged
//! zone (`"cable"`, `"selvedge"`, `"boundary"`, or `"all"`), this module:
//! 1. Reconstructs the smooth Rung-2 quadratic patch surface and analytical normal
//!    `(\mathbf{x}_{\text{shell}}(\xi, \eta), \mathbf{n}_{\text{shell}}(\xi, \eta))` from the
//!    converged continuum vertices;
//! 2. Builds an interlaced 1..=16 stitch Rung-1 yarn [`FilamentComplex`] mapped onto the
//!    deformed shell via exact Kirchhoff–Love kinematics
//!    `\mathbf{x}_{\text{KL}} = \mathbf{x}_{\text{shell}}(\xi, \eta) + z \mathbf{n}_{\text{shell}}(\xi, \eta)`
//!    together with surface-rotated boundary Cosserat/Bishop frames (avoiding `C^0` pin-jointed
//!    boundary kinks);
//! 3. Certifies pre-relaxation and post-relaxation filament topology via
//!    `ftx_pattern::knit::lifted_tangle::certify_topology_det`;
//! 4. Relaxes interior 6-DOF Cosserat rod DOFs via [`super::lifted_codim::solver::solve_network`]
//!    (leaving the free selvedge edge unconstrained on `"selvedge"`/`"boundary"` zones); and
//! 5. Reports BOTH maximum interior nodal displacement discrepancy `\delta_{\max}` and
//!    boundary reaction resultant mismatch `\|\bar{\mathbf{N}}_{\text{R1}} - \bar{\mathbf{N}}_{\text{R2}}\| / \|\bar{\mathbf{N}}_{\text{R2}}\|`.
//!
//! Zero platform `libm`: all transcendentals route through `ftx_core::det`.
//! Four-Claims honesty: outputs carry `evidence = Evidence::Estimate`,
//! `hardware_execution_authorized = false`, `physical_knitting_validated = false`,
//! `fit_claimed = false`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ftx_core::{Refusal, RefusalCode, Vec2, Vec3, det};
use ftx_pattern::knit::lifted_tangle::{
    CrossingSign, CrossingSpec, FilamentComplex, FilamentCurve, FtxDetMath as TangleDetMath,
    Periodicity, certify_topology_det, compute_bishop_frames,
};
use ftx_pattern::knit::{KnitDoc, LoopKind};
use ftx_pattern::materials::Evidence;
use serde::{Deserialize, Serialize};

use super::Solver;
use super::lifted_codim::cosserat::{CosseratRod, evaluate_cosserat_segment, segment_strains};
use super::lifted_codim::section_laws::{LinearElasticIsotropic, RodSectionModel};
use super::lifted_codim::solver::{NoContactBridge, RodNetwork, SolverConfig, solve_network};
use super::lifted_codim::{FtxDetMath as CodimDetMath, quat_normalize};
use crate::knit::{KnitDrapeResult, KnitSurfaceMesh, KnitSurfaceSide, KnitSurfaceTopology};

/// Configuration for a Rung-1 Kirchhoff–Love local yarn patch audit (`1..=16` stitches).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalPatchAuditConfig {
    /// Number of knitted courses in the local Rung-1 zoom (`1..=4`, `courses * wales <= 16`).
    pub patch_courses: usize,
    /// Number of knitted wales in the local Rung-1 zoom (`1..=4`, `courses * wales <= 16`).
    pub patch_wales: usize,
    /// Number of Cosserat segments per stitch span along each yarn filament (`>= 4`).
    pub segments_per_stitch: usize,
    /// Yarn cross-section radius `r_y` in metres (`> 0`).
    pub yarn_radius_m: f64,
    /// Yarn axial stiffness `EA` in Newtons (`> 0`).
    pub yarn_ea_n: f64,
    /// Yarn shear stiffness `GA` in Newtons (`> 0`).
    pub yarn_ga_n: f64,
    /// Yarn torsional stiffness `GJ` in N·m² (`> 0`).
    pub yarn_gj_nm2: f64,
    /// Yarn bending stiffness `EI` in N·m² (`> 0`).
    pub yarn_ei_nm2: f64,
    /// Newton residual tolerance for Rung-1 interior relaxation (`> 0`).
    pub newton_tol: f64,
    /// Maximum Newton iterations for Rung-1 interior relaxation (`>= 1`).
    pub max_newton_iters: u32,
}

impl Default for LocalPatchAuditConfig {
    fn default() -> Self {
        Self::reference_worsted_estimate()
    }
}

impl LocalPatchAuditConfig {
    /// Representative yarn-level Cosserat parameters (`Evidence::Estimate` until yarn coupon).
    #[must_use]
    pub const fn reference_worsted_estimate() -> Self {
        Self {
            patch_courses: 2,
            patch_wales: 2,
            segments_per_stitch: 5,
            yarn_radius_m: 0.00045,
            yarn_ea_n: 12.0,
            yarn_ga_n: 4.5,
            yarn_gj_nm2: 1.8e-7,
            yarn_ei_nm2: 2.4e-7,
            newton_tol: 1e-9,
            max_newton_iters: 60,
        }
    }

    /// Validates patch dimensions (`1..=16` stitches) and positive finite yarn mechanics.
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] or [`RefusalCode::NonFinite`].
    pub fn validate(&self) -> Result<(), Refusal> {
        let stitches = self.patch_courses.saturating_mul(self.patch_wales);
        if self.patch_courses == 0
            || self.patch_wales == 0
            || stitches == 0
            || stitches > 16
            || self.segments_per_stitch < 4
            || self.max_newton_iters == 0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "local Rung-1 patch audit requires 1..=16 stitches, segments_per_stitch >= 4, and max_newton_iters >= 1",
            ));
        }
        for (name, val) in [
            ("yarn_radius_m", self.yarn_radius_m),
            ("yarn_ea_n", self.yarn_ea_n),
            ("yarn_ga_n", self.yarn_ga_n),
            ("yarn_gj_nm2", self.yarn_gj_nm2),
            ("yarn_ei_nm2", self.yarn_ei_nm2),
            ("newton_tol", self.newton_tol),
        ] {
            Refusal::finite(name, val)?;
            if val <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{name} must be strictly positive"),
                ));
            }
        }
        Ok(())
    }
}

/// Smooth quadratic Rung-2 patch surface fit `\mathbf{x}_{\text{shell}}(\xi, \eta)` around a
/// selected patch center in material coordinates (m).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuadraticShellPatch {
    /// Center coordinate `(u_0, v_0)` in flat material frame (m).
    pub origin_uv: [f64; 2],
    /// Constant position vector `\mathbf{c}_0` at `(\xi, \eta) = (0, 0)` (m).
    pub c0: [f64; 3],
    /// First derivative `\partial_\xi \mathbf{x}_{\text{shell}}(0, 0)`.
    pub cu: [f64; 3],
    /// First derivative `\partial_\eta \mathbf{x}_{\text{shell}}(0, 0)`.
    pub cv: [f64; 3],
    /// Second derivative `\partial_{\xi\xi} \mathbf{x}_{\text{shell}}(0, 0)` (`1/m`).
    pub cuu: [f64; 3],
    /// Mixed second derivative `\partial_{\xi\eta} \mathbf{x}_{\text{shell}}(0, 0)` (`1/m`).
    pub cuv: [f64; 3],
    /// Second derivative `\partial_{\eta\eta} \mathbf{x}_{\text{shell}}(0, 0)` (`1/m`).
    pub cvv: [f64; 3],
    /// Root-mean-square quadratic surface fit residual over patch vertices (m).
    pub fit_rms_m: f64,
}

impl QuadraticShellPatch {
    /// Evaluates surface position `\mathbf{x}_{\text{shell}}(\xi, \eta)`, tangents
    /// `(\mathbf{a}_1, \mathbf{a}_2)`, and unit surface normal `\mathbf{n}_{\text{shell}}`.
    ///
    /// # Errors
    /// [`RefusalCode::DegenerateGeometry`] if the reconstructed surface normal degenerates.
    pub fn evaluate(&self, xi: f64, eta: f64) -> Result<(Vec3, Vec3, Vec3, Vec3), Refusal> {
        let mut p = [0.0_f64; 3];
        let mut a1 = [0.0_f64; 3];
        let mut a2 = [0.0_f64; 3];
        for k in 0..3 {
            p[k] = self.c0[k]
                + self.cu[k] * xi
                + self.cv[k] * eta
                + 0.5 * self.cuu[k] * xi * xi
                + self.cuv[k] * xi * eta
                + 0.5 * self.cvv[k] * eta * eta;
            a1[k] = self.cu[k] + self.cuu[k] * xi + self.cuv[k] * eta;
            a2[k] = self.cv[k] + self.cuv[k] * xi + self.cvv[k] * eta;
        }
        let pos = Vec3::new(p[0], p[1], p[2]);
        let t1 = Vec3::new(a1[0], a1[1], a1[2]);
        let t2 = Vec3::new(a2[0], a2[1], a2[2]);
        let n_raw = t1.cross(t2);
        let n_len = n_raw.norm();
        if !n_len.is_finite() || n_len <= 1e-12 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "reconstructed quadratic Rung-2 patch surface has degenerate normal",
            ));
        }
        Ok((pos, t1, t2, n_raw * (1.0 / n_len)))
    }

    /// Evaluates Kirchhoff–Love offset position `\mathbf{x}_{\text{shell}}(\xi, \eta) + z \mathbf{n}_{\text{shell}}(\xi, \eta)`.
    ///
    /// # Errors
    /// [`RefusalCode::DegenerateGeometry`] if the surface normal is degenerate.
    pub fn kirchhoff_love_point(&self, xi: f64, eta: f64, z_m: f64) -> Result<Vec3, Refusal> {
        let (pos, _, _, n) = self.evaluate(xi, eta)?;
        Ok(pos + n * z_m)
    }

    /// Evaluates the exact physical second fundamental form `[k11, k22, 2*k12]` (`1/m`) at `(0, 0)`.
    ///
    /// # Errors
    /// [`RefusalCode::DegenerateGeometry`] if the surface normal is degenerate.
    pub fn center_curvature(&self) -> Result<[f64; 3], Refusal> {
        let (_, _, _, n) = self.evaluate(0.0, 0.0)?;
        let k11 = n.x * self.cuu[0] + n.y * self.cuu[1] + n.z * self.cuu[2];
        let k22 = n.x * self.cvv[0] + n.y * self.cvv[1] + n.z * self.cvv[2];
        let k12 = n.x * self.cuv[0] + n.y * self.cuv[1] + n.z * self.cuv[2];
        Ok([k11, k22, 2.0 * k12])
    }
}

/// Complete report emitted by [`audit_flagged_patch`] / [`audit_solver_flagged_patch`] (`FTX-K10`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KirchhoffLovePatchAudit {
    /// Requested zone identifier (`"cable"`, `"selvedge"`, `"boundary"`, or `"all"`).
    pub zone_id: String,
    /// Number of converged Rung-2 triangles contributing to the quadratic patch fit.
    pub selected_triangles: usize,
    /// Number of stitches in the Rung-1 yarn zoom (`1..=16`).
    pub rung1_stitches: usize,
    /// True when the free-selvedge edge was released during Rung-1 interior relaxation.
    pub free_selvedge_edge_released: bool,
    /// True when cable crossing topology was applied in the Rung-1 yarn patch.
    pub cable_crossing_mode: bool,
    /// Smooth quadratic Rung-2 shell surface reconstruction.
    pub shell_patch: QuadraticShellPatch,
    /// Center physical curvature `[k11, k22, 2*k12]` of the quadratic patch (`1/m`).
    pub shell_center_curvature_m_inv: [f64; 3],
    /// Pre-relaxation `lifted_tangle::certify_topology_det` isotopy validity.
    pub pre_relax_isotopy_valid: bool,
    /// Post-relaxation `lifted_tangle::certify_topology_det` isotopy validity.
    pub post_relax_isotopy_valid: bool,
    /// Minimum filament centerline clearance after Rung-1 relaxation (m).
    pub post_relax_min_clearance_m: f64,
    /// Count of parallel-transported Bishop boundary/interior frames computed on the complex.
    pub bishop_frame_count: usize,
    /// Newton iterations required to relax Rung-1 interior DOFs.
    pub rung1_newton_iters: u32,
    /// Final Rung-1 free-DOF residual Euclidean norm.
    pub rung1_final_residual: f64,
    /// Maximum interior nodal displacement discrepancy `max ||x_R1 - x_KL||` (m).
    pub max_nodal_displacement_discrepancy_m: f64,
    /// Rung-1 homogenized boundary reaction membrane resultant `[N11, N22, N12]` (N/m).
    pub rung1_boundary_resultant_n_m: [f64; 3],
    /// Rung-2 continuum area-averaged membrane resultant `[S11, S22, S12]` (N/m).
    pub rung2_continuum_resultant_n_m: [f64; 3],
    /// Relative boundary reaction resultant mismatch `||N_R1 - N_R2|| / max(||N_R2||, 1e-6)`.
    pub boundary_resultant_mismatch: f64,
    /// Evidence basis of the yarn-level audit (`Evidence::Estimate` unless measured yarn coupon).
    pub evidence: Evidence,
    /// Always `false`: software audit never authorizes live machine execution.
    pub hardware_execution_authorized: bool,
    /// Always `false`: software audit never validates physical knitting.
    pub physical_knitting_validated: bool,
    /// Always `false`: software audit never claims garment fit.
    pub fit_claimed: bool,
}

/// Deterministic 6×6 linear solve `A x = b` via Gaussian elimination with partial pivoting.
fn solve_6x6(mut a: [[f64; 6]; 6], mut b: [f64; 6]) -> Result<[f64; 6], Refusal> {
    for col in 0..6 {
        let mut piv_row = col;
        let mut piv_val = a[col][col].abs();
        for (row, r_vals) in a.iter().enumerate().skip(col + 1) {
            let v = r_vals[col].abs();
            if v > piv_val {
                piv_val = v;
                piv_row = row;
            }
        }
        if !piv_val.is_finite() || piv_val <= 1e-18 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "quadratic Rung-2 patch least-squares normal matrix is singular",
            ));
        }
        if piv_row != col {
            a.swap(col, piv_row);
            b.swap(col, piv_row);
        }
        let diag = a[col][col];
        for row in (col + 1)..6 {
            let factor = a[row][col] / diag;
            a[row][col] = 0.0;
            for k in (col + 1)..6 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0_f64; 6];
    for col in (0..6).rev() {
        let mut sum = b[col];
        for k in (col + 1)..6 {
            sum -= a[col][k] * x[k];
        }
        x[col] = sum / a[col][col];
        if !x[col].is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "non-finite quadratic Rung-2 patch coefficient",
            ));
        }
    }
    Ok(x)
}

/// Fits a smooth quadratic patch `\mathbf{x}_{\text{shell}}(\xi, \eta)` to `(rest_uv, deformed_xyz)` samples.
///
/// # Errors
/// [`RefusalCode::DegenerateGeometry`] if fewer than 6 vertices are provided or the basis is rank-deficient.
pub fn fit_quadratic_shell_patch(
    rest_uv: &[Vec2],
    deformed_xyz: &[Vec3],
) -> Result<QuadraticShellPatch, Refusal> {
    if rest_uv.len() != deformed_xyz.len() || rest_uv.len() < 6 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "quadratic Rung-2 shell patch reconstruction requires at least 6 matched vertices",
        ));
    }
    let n = rest_uv.len() as f64;
    let mut u0 = 0.0;
    let mut v0 = 0.0;
    for &uv in rest_uv {
        Refusal::finite("rest_uv.x", uv.x)?;
        Refusal::finite("rest_uv.y", uv.y)?;
        u0 += uv.x;
        v0 += uv.y;
    }
    u0 /= n;
    v0 /= n;
    for &p in deformed_xyz {
        if !p.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "non-finite deformed vertex in quadratic Rung-2 patch fit",
            ));
        }
    }

    // Rescale local coordinates by characteristic span for numerical conditioning of the 6x6 normal matrix.
    let mut span = 0.0_f64;
    for &uv in rest_uv {
        let d = det::sqrt((uv.x - u0) * (uv.x - u0) + (uv.y - v0) * (uv.y - v0));
        if d > span {
            span = d;
        }
    }
    if span <= 1e-12 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "quadratic Rung-2 patch vertices have zero material span",
        ));
    }
    let inv_s = 1.0 / span;

    let mut ata = [[0.0_f64; 6]; 6];
    let mut atb = [[0.0_f64; 6]; 3];
    for (&uv, &p) in rest_uv.iter().zip(deformed_xyz.iter()) {
        let sx = (uv.x - u0) * inv_s;
        let sy = (uv.y - v0) * inv_s;
        let phi = [1.0, sx, sy, 0.5 * sx * sx, sx * sy, 0.5 * sy * sy];
        let coords = [p.x, p.y, p.z];
        for r in 0..6 {
            for c in 0..6 {
                ata[r][c] += phi[r] * phi[c];
            }
            for axis in 0..3 {
                atb[axis][r] += phi[r] * coords[axis];
            }
        }
    }
    // Tiny curvature-only ridge (1e-12) guarantees invertibility on collinear/planar 6-node subsets
    // without perturbing non-degenerate fits beyond ~1e-11.
    for (d, row) in ata.iter_mut().enumerate().skip(3) {
        row[d] += 1e-12;
    }

    let mut c0 = [0.0; 3];
    let mut cu = [0.0; 3];
    let mut cv = [0.0; 3];
    let mut cuu = [0.0; 3];
    let mut cuv = [0.0; 3];
    let mut cvv = [0.0; 3];
    for axis in 0..3 {
        let sol = solve_6x6(ata, atb[axis])?;
        c0[axis] = sol[0];
        cu[axis] = sol[1] * inv_s;
        cv[axis] = sol[2] * inv_s;
        cuu[axis] = sol[3] * inv_s * inv_s;
        cuv[axis] = sol[4] * inv_s * inv_s;
        cvv[axis] = sol[5] * inv_s * inv_s;
    }

    let mut sq_err = 0.0_f64;
    let mut patch = QuadraticShellPatch {
        origin_uv: [u0, v0],
        c0,
        cu,
        cv,
        cuu,
        cuv,
        cvv,
        fit_rms_m: 0.0,
    };
    for (&uv, &p) in rest_uv.iter().zip(deformed_xyz.iter()) {
        let (pred, _, _, _) = patch.evaluate(uv.x - u0, uv.y - v0)?;
        let d = pred - p;
        sq_err += d.dot(d);
    }
    patch.fit_rms_m = det::sqrt(sq_err / n);
    Ok(patch)
}

/// Converts a right-handed 3×3 orthonormal basis `[e1, e2, e3]` (columns) into a unit quaternion
/// `[w, x, y, z]` using Shepperd's branch-free deterministic method (`ftx_core::det::sqrt` only).
fn basis_to_unit_quat(e1: Vec3, e2: Vec3, e3: Vec3) -> Result<[f64; 4], Refusal> {
    let m00 = e1.x;
    let m01 = e2.x;
    let m02 = e3.x;
    let m10 = e1.y;
    let m11 = e2.y;
    let m12 = e3.y;
    let m20 = e1.z;
    let m21 = e2.z;
    let m22 = e3.z;

    let tr = m00 + m11 + m22;
    let raw = if tr > 0.0 {
        let s = 2.0 * det::sqrt(tr + 1.0);
        [0.25 * s, (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s]
    } else if m00 > m11 && m00 > m22 {
        let s = 2.0 * det::sqrt(1.0 + m00 - m11 - m22);
        [(m21 - m12) / s, 0.25 * s, (m01 + m10) / s, (m02 + m20) / s]
    } else if m11 > m22 {
        let s = 2.0 * det::sqrt(1.0 + m11 - m00 - m22);
        [(m02 - m20) / s, (m01 + m10) / s, 0.25 * s, (m12 + m21) / s]
    } else {
        let s = 2.0 * det::sqrt(1.0 + m22 - m00 - m11);
        [(m10 - m01) / s, (m02 + m20) / s, (m12 + m21) / s, 0.25 * s]
    };
    quat_normalize::<CodimDetMath>(raw).map_err(|e| {
        Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!("boundary Cosserat frame quaternion failed normalization: {e}"),
        )
    })
}

/// Builds a surface-rotated right-handed Cosserat quaternion whose body `+e1` follows the mapped
/// yarn tangent and whose body `+e3` aligns as closely as possible with the Rung-2 shell normal.
fn kirchhoff_love_frame_quat(tangent_raw: Vec3, shell_normal: Vec3) -> Result<[f64; 4], Refusal> {
    let t_len = tangent_raw.norm();
    if !t_len.is_finite() || t_len <= 1e-12 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "degenerate yarn tangent when constructing Kirchhoff-Love boundary frame",
        ));
    }
    let e1 = tangent_raw * (1.0 / t_len);
    let mut e2_raw = shell_normal.cross(e1);
    if e2_raw.norm() <= 1e-10 {
        let fallback = if e1.x.abs() < 0.8 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        e2_raw = fallback.cross(e1);
    }
    let e2 = e2_raw * (1.0 / e2_raw.norm());
    let e3 = e1.cross(e2);
    let e3 = e3 * (1.0 / e3.norm());
    basis_to_unit_quat(e1, e2, e3)
}

/// Builds a `CosseratRod` and matching `FilamentComplex` data for a `patch_courses x patch_wales`
/// interlaced yarn patch mapped onto `shell_patch` via Kirchhoff–Love kinematics.
struct BuiltRung1Patch {
    network: RodNetwork,
    initial_positions: Vec<Vec<[f64; 3]>>,
    interior_node_mask: Vec<Vec<bool>>,
    complex: FilamentComplex,
    course_rod_count: usize,
    wale_rod_count: usize,
    width_m: f64,
    height_m: f64,
}

#[allow(clippy::too_many_arguments)]
fn build_rung1_kirchhoff_love_patch(
    shell_patch: &QuadraticShellPatch,
    wale_pitch_m: f64,
    course_height_m: f64,
    cfg: &LocalPatchAuditConfig,
    free_selvedge_edge: bool,
    cable_crossing_mode: bool,
) -> Result<BuiltRung1Patch, Refusal> {
    let nc = cfg.patch_courses;
    let nw = cfg.patch_wales;
    let sps = cfg.segments_per_stitch;
    let width_m = (nw as f64) * wale_pitch_m;
    let height_m = (nc as f64) * course_height_m;
    // Clear interlacing half-amplitude (> 2.2 * yarn_radius_m so crossing centerlines stay non-overlapping).
    let z_amp = 1.65 * cfg.yarn_radius_m;
    let section = RodSectionModel::LinearElasticIsotropic(LinearElasticIsotropic {
        ea: cfg.yarn_ea_n,
        ga: cfg.yarn_ga_n,
        gj: cfg.yarn_gj_nm2,
        ei: cfg.yarn_ei_nm2,
    });

    let mut rods: Vec<CosseratRod> = Vec::with_capacity(nc + nw);
    let mut initial_positions: Vec<Vec<[f64; 3]>> = Vec::with_capacity(nc + nw);
    let mut interior_node_mask: Vec<Vec<bool>> = Vec::with_capacity(nc + nw);
    let mut complex_positions = Vec::new();
    let mut complex_curves = Vec::new();
    let mut crossings = Vec::new();

    // Helper to build one yarn filament from flat (xi, eta, z) rest nodes mapped through Kirchhoff-Love.
    let mut add_filament = |flat_nodes: &[(f64, f64, f64)],
                            curve_id: u32,
                            pin_start: bool,
                            pin_end: bool|
     -> Result<(usize, Vec<usize>), Refusal> {
        let n_nodes = flat_nodes.len();
        let mut deformed = Vec::with_capacity(n_nodes);
        let mut normals = Vec::with_capacity(n_nodes);
        let mut rest_lengths = Vec::with_capacity(n_nodes - 1);
        for i in 0..n_nodes {
            let (xi, eta, z) = flat_nodes[i];
            let (p_s, _, _, n_s) = shell_patch.evaluate(xi, eta)?;
            let p_kl = p_s + n_s * z;
            deformed.push([p_kl.x, p_kl.y, p_kl.z]);
            normals.push(n_s);
            if i + 1 < n_nodes {
                let (xi1, eta1, z1) = flat_nodes[i + 1];
                let dxi = xi1 - xi;
                let deta = eta1 - eta;
                let dz = z1 - z;
                rest_lengths.push(det::sqrt(dxi * dxi + deta * deta + dz * dz));
            }
        }
        let mut quats = Vec::with_capacity(n_nodes);
        for i in 0..n_nodes {
            let t_vec = if i == 0 {
                Vec3::new(
                    deformed[1][0] - deformed[0][0],
                    deformed[1][1] - deformed[0][1],
                    deformed[1][2] - deformed[0][2],
                )
            } else if i + 1 == n_nodes {
                Vec3::new(
                    deformed[i][0] - deformed[i - 1][0],
                    deformed[i][1] - deformed[i - 1][1],
                    deformed[i][2] - deformed[i - 1][2],
                )
            } else {
                Vec3::new(
                    deformed[i + 1][0] - deformed[i - 1][0],
                    deformed[i + 1][1] - deformed[i - 1][1],
                    deformed[i + 1][2] - deformed[i - 1][2],
                )
            };
            quats.push(kirchhoff_love_frame_quat(t_vec, normals[i])?);
        }
        let mut mask = vec![true; n_nodes];
        if pin_start {
            mask[0] = false;
        }
        if pin_end {
            mask[n_nodes - 1] = false;
        }

        let base_node = complex_positions.len() / 3;
        let mut curve_nodes = Vec::with_capacity(n_nodes);
        for (idx, p) in deformed.iter().enumerate() {
            complex_positions.push(p[0]);
            complex_positions.push(p[1]);
            complex_positions.push(p[2]);
            curve_nodes.push(base_node + idx);
        }
        complex_curves.push(FilamentCurve {
            id: curve_id,
            nodes: curve_nodes.clone(),
            closed: false,
            periodic_shift: [0, 0, 0],
            radius_m: cfg.yarn_radius_m,
            segment_twist_rad: Vec::new(),
        });

        let mut flat_quats = Vec::with_capacity(n_nodes);
        let flat_normal = Vec3::new(0.0, 0.0, 1.0);
        for i in 0..n_nodes {
            let t_flat = if i == 0 {
                Vec3::new(
                    flat_nodes[1].0 - flat_nodes[0].0,
                    flat_nodes[1].1 - flat_nodes[0].1,
                    flat_nodes[1].2 - flat_nodes[0].2,
                )
            } else if i + 1 == n_nodes {
                Vec3::new(
                    flat_nodes[i].0 - flat_nodes[i - 1].0,
                    flat_nodes[i].1 - flat_nodes[i - 1].1,
                    flat_nodes[i].2 - flat_nodes[i - 1].2,
                )
            } else {
                Vec3::new(
                    flat_nodes[i + 1].0 - flat_nodes[i - 1].0,
                    flat_nodes[i + 1].1 - flat_nodes[i - 1].1,
                    flat_nodes[i + 1].2 - flat_nodes[i - 1].2,
                )
            };
            flat_quats.push(kirchhoff_love_frame_quat(t_flat, flat_normal)?);
        }

        let segs = n_nodes - 1;
        // Record stress-free flat interlaced loop reference strains (rest_gamma, rest_kappa) so
        // Rung-1 yarns retain their knitted interlacing geometry and respond solely to the Rung-2
        // shell deformation (stretch + curvature + free-selvedge release).
        let mut rest_gamma = Vec::with_capacity(segs);
        let mut rest_kappa = Vec::with_capacity(segs);
        for s in 0..segs {
            let pa = [flat_nodes[s].0, flat_nodes[s].1, flat_nodes[s].2];
            let pb = [
                flat_nodes[s + 1].0,
                flat_nodes[s + 1].1,
                flat_nodes[s + 1].2,
            ];
            let (rg, rk) = segment_strains::<CodimDetMath>(
                pa,
                flat_quats[s],
                pb,
                flat_quats[s + 1],
                rest_lengths[s],
                [0.0; 3],
                [0.0; 3],
            )
            .map_err(|e| {
                Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!("flat knitted reference strain computation failed: {e}"),
                )
            })?;
            rest_gamma.push(rg);
            rest_kappa.push(rk);
        }

        let rod = CosseratRod {
            positions: deformed.clone(),
            quats,
            rest_lengths_m: rest_lengths,
            rest_gamma,
            rest_kappa,
            sections: vec![section; segs],
        };
        let rod_idx = rods.len();
        rods.push(rod);
        initial_positions.push(deformed);
        interior_node_mask.push(mask);
        Ok((rod_idx, curve_nodes))
    };

    // Course-wise interlaced yarn filaments along +xi (x = wale axis).
    let n_course_segs = nw * sps;
    for c in 0..nc {
        let eta = ((c as f64) + 0.5) * course_height_m - 0.5 * height_m;
        let mut flat = Vec::with_capacity(n_course_segs + 1);
        for k in 0..=n_course_segs {
            let frac = (k as f64) / (n_course_segs as f64);
            let xi = (frac - 0.5) * width_m;
            // Smooth sinusoidal over/under wave aligned with wale centers at (w + 0.5) / nw.
            let phase = std::f64::consts::PI * ((nw as f64) * frac + (c as f64));
            let z = z_amp * det::sin(phase);
            flat.push((xi, eta, z));
        }
        // On a free selvedge zone, leave the +xi right selvedge boundary unconstrained so
        // free-edge curl / relaxation occurs naturally!
        let _ = add_filament(&flat, (c + 1) as u32, true, !free_selvedge_edge)?;
    }

    // Wale-wise interlocking filaments along +eta (y = course axis), optionally braided for cable mode.
    let n_wale_segs = nc * sps;
    let (_, _, _, center_normal) = shell_patch.evaluate(0.0, 0.0)?;
    let view_dir = [center_normal.x, center_normal.y, center_normal.z];
    for w in 0..nw {
        let xi_base = ((w as f64) + 0.5) * wale_pitch_m - 0.5 * width_m;
        let mut flat = Vec::with_capacity(n_wale_segs + 1);
        for k in 0..=n_wale_segs {
            let frac = (k as f64) / (n_wale_segs as f64);
            let eta = (frac - 0.5) * height_m;
            // Cable crossing swaps adjacent wale pair trajectories smoothly across mid-height.
            let cable_dx = if cable_crossing_mode && nw >= 2 && w < 2 {
                let sign = if w == 0 { 1.0 } else { -1.0 };
                let s_curve = 0.5 * (1.0 - det::cos(std::f64::consts::PI * frac));
                sign * wale_pitch_m * s_curve
            } else {
                0.0
            };
            let phase = std::f64::consts::PI * ((nc as f64) * frac + (w as f64));
            // Opposite sign from course filament at intersection centers so yarns weave over/under cleanly.
            // In cable crossing mode, elevate the braided pair above/below the course layer (`|z_course| <= z_amp`)
            // so both odd and even `patch_courses` retain guaranteed > 2*r_y clearance across all crossings.
            let z = if cable_crossing_mode && nw >= 2 && w < 2 {
                let braid_sign = if w == 0 { 1.0 } else { -1.0 };
                braid_sign * 2.5 * z_amp
            } else {
                -z_amp * det::sin(phase)
            };
            flat.push((xi_base + cable_dx, eta, z));
        }
        let _ = add_filament(&flat, (nc + w + 1) as u32, true, true)?;
    }

    // Register certified crossing specs: in cable mode certify the braided strand crossing plus
    // any unbraided wale-course intersections; in standard mode certify all wale-course crossings.
    if cable_crossing_mode && nw >= 2 {
        let mid_seg = n_wale_segs / 2;
        if mid_seg < n_wale_segs {
            crossings.push(CrossingSpec {
                over_curve: nc,
                over_segment: mid_seg,
                under_curve: nc + 1,
                under_segment: mid_seg,
                under_image_shift: [0, 0, 0],
                view_dir,
                expected_sign: CrossingSign::Positive,
            });
        }
    }
    let wale_start = if cable_crossing_mode && nw >= 2 { 2 } else { 0 };
    for c in 0..nc {
        for w in wale_start..nw {
            let c_seg = w * sps + sps / 2;
            let w_seg = c * sps + sps / 2;
            if c_seg < n_course_segs && w_seg < n_wale_segs {
                let over_course = ((c + w) % 2) == 0;
                let (over_curve, over_segment, under_curve, under_segment) = if over_course {
                    (c, c_seg, nc + w, w_seg)
                } else {
                    (nc + w, w_seg, c, c_seg)
                };
                crossings.push(CrossingSpec {
                    over_curve,
                    over_segment,
                    under_curve,
                    under_segment,
                    under_image_shift: [0, 0, 0],
                    view_dir,
                    expected_sign: if over_course {
                        CrossingSign::Positive
                    } else {
                        CrossingSign::Negative
                    },
                });
            }
        }
    }

    let mut network = RodNetwork::new(rods, Vec::new(), Vec::new());
    let layout = network.layout();
    for (r_idx, mask) in interior_node_mask.iter().enumerate() {
        let base = layout.cosserat_offsets[r_idx];
        for (node_idx, &is_interior) in mask.iter().enumerate() {
            if !is_interior {
                // Pin ALL 6 DOFs (position + surface-rotated Cosserat orientation) to avoid C^0 kinks!
                for k in 0..6 {
                    network.pinned_dofs.insert(base + 6 * node_idx + k);
                }
            }
        }
    }

    let complex = FilamentComplex {
        periodicity: Periodicity::Bounded,
        positions_m: complex_positions,
        curves: complex_curves,
        crossings,
    };

    Ok(BuiltRung1Patch {
        network,
        initial_positions,
        interior_node_mask,
        complex,
        course_rod_count: nc,
        wale_rod_count: nw,
        width_m,
        height_m,
    })
}

/// Builds the orthonormal deformed tangent basis `(e1, e2)` at the Rung-2 patch center `(0, 0)`.
fn shell_tangent_basis(shell_patch: &QuadraticShellPatch) -> Result<(Vec3, Vec3), Refusal> {
    let (_, a1, a2, _) = shell_patch.evaluate(0.0, 0.0)?;
    let e1_len = a1.norm();
    if !e1_len.is_finite() || e1_len <= 1e-12 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "degenerate Rung-2 patch tangent basis",
        ));
    }
    let e1 = a1 * (1.0 / e1_len);
    let e2_raw = a2 - e1 * a2.dot(e1);
    let e2_len = e2_raw.norm();
    if !e2_len.is_finite() || e2_len <= 1e-12 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "degenerate Rung-2 patch tangent basis",
        ));
    }
    let e2 = e2_raw * (1.0 / e2_len);
    Ok((e1, e2))
}

/// Evaluates homogenized Rung-1 boundary reaction resultant `[N11, N22, N12]` (N/m) from exact
/// Cosserat internal endpoint reactions projected onto the Rung-2 patch center tangent basis.
fn compute_rung1_boundary_resultant(
    network: &RodNetwork,
    shell_patch: &QuadraticShellPatch,
    course_rod_count: usize,
    wale_rod_count: usize,
    width_m: f64,
    height_m: f64,
) -> Result<[f64; 3], Refusal> {
    let (e1, e2) = shell_tangent_basis(shell_patch)?;

    // Sum internal nodal reaction forces at start (-face) and end (+face) of course & wale rods.
    let mut f_x_total = Vec3::ZERO;
    for r_idx in 0..course_rod_count {
        let rod = &network.cosserat_rods[r_idx];
        let last = rod.segment_count() - 1;
        let eval_start = evaluate_cosserat_segment::<CodimDetMath, _>(
            rod.positions[0],
            rod.quats[0],
            rod.positions[1],
            rod.quats[1],
            rod.rest_lengths_m[0],
            rod.rest_gamma[0],
            rod.rest_kappa[0],
            &rod.sections[0],
            &network.cosserat_histories[r_idx][0],
        )
        .map_err(|e| Refusal::new(RefusalCode::NonFinite, format!("Cosserat eval failed: {e}")))?;
        let eval_end = evaluate_cosserat_segment::<CodimDetMath, _>(
            rod.positions[last],
            rod.quats[last],
            rod.positions[last + 1],
            rod.quats[last + 1],
            rod.rest_lengths_m[last],
            rod.rest_gamma[last],
            rod.rest_kappa[last],
            &rod.sections[last],
            &network.cosserat_histories[r_idx][last],
        )
        .map_err(|e| Refusal::new(RefusalCode::NonFinite, format!("Cosserat eval failed: {e}")))?;
        // Average magnitude from (-x) and (+x) ends: f_plus = +grad_end, f_minus = -grad_start.
        let f_start = Vec3::new(
            -eval_start.grad_12[0],
            -eval_start.grad_12[1],
            -eval_start.grad_12[2],
        );
        let f_end = Vec3::new(
            eval_end.grad_12[6],
            eval_end.grad_12[7],
            eval_end.grad_12[8],
        );
        f_x_total += (f_start + f_end) * 0.5;
    }

    let mut f_y_total = Vec3::ZERO;
    for w_idx in 0..wale_rod_count {
        let r_idx = course_rod_count + w_idx;
        let rod = &network.cosserat_rods[r_idx];
        let last = rod.segment_count() - 1;
        let eval_start = evaluate_cosserat_segment::<CodimDetMath, _>(
            rod.positions[0],
            rod.quats[0],
            rod.positions[1],
            rod.quats[1],
            rod.rest_lengths_m[0],
            rod.rest_gamma[0],
            rod.rest_kappa[0],
            &rod.sections[0],
            &network.cosserat_histories[r_idx][0],
        )
        .map_err(|e| Refusal::new(RefusalCode::NonFinite, format!("Cosserat eval failed: {e}")))?;
        let eval_end = evaluate_cosserat_segment::<CodimDetMath, _>(
            rod.positions[last],
            rod.quats[last],
            rod.positions[last + 1],
            rod.quats[last + 1],
            rod.rest_lengths_m[last],
            rod.rest_gamma[last],
            rod.rest_kappa[last],
            &rod.sections[last],
            &network.cosserat_histories[r_idx][last],
        )
        .map_err(|e| Refusal::new(RefusalCode::NonFinite, format!("Cosserat eval failed: {e}")))?;
        let f_start = Vec3::new(
            -eval_start.grad_12[0],
            -eval_start.grad_12[1],
            -eval_start.grad_12[2],
        );
        let f_end = Vec3::new(
            eval_end.grad_12[6],
            eval_end.grad_12[7],
            eval_end.grad_12[8],
        );
        f_y_total += (f_start + f_end) * 0.5;
    }

    let n11 = f_x_total.dot(e1) / height_m;
    let n22 = f_y_total.dot(e2) / width_m;
    let n12 = 0.5 * (f_x_total.dot(e2) / height_m + f_y_total.dot(e1) / width_m);
    Ok([n11, n22, n12])
}

/// Computes the area-averaged Rung-2 continuum First Piola–Kirchhoff membrane resultant
/// `[N11, N22, N12]` (N/m) across `selected_triangles` in the same deformed tangent basis
/// `(e1, e2)` used by [`compute_rung1_boundary_resultant`], dispatching through the solver's
/// authoritative [`ClothModel::membrane_elastic_local`] (including coupled knit, tabulated
/// nonlinear responses, and compression-softening models).
fn compute_rung2_continuum_resultant(
    solver: &Solver,
    shell_patch: &QuadraticShellPatch,
    selected_triangles: &[usize],
) -> Result<[f64; 3], Refusal> {
    let (e1, e2) = shell_tangent_basis(shell_patch)?;
    let mut sum = [0.0_f64; 3];
    let mut area_sum = 0.0_f64;
    for &ti in selected_triangles {
        let e = &solver.model.membranes[ti];
        let local = solver.model.membrane_elastic_local(ti, &solver.x);
        if !local.energy.is_finite() || local.grad.iter().any(|v| !v.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                format!("Rung-2 membrane evaluation produced non-finite stress on triangle {ti}"),
            ));
        }
        let (g1, g2) = (e.g[1], e.g[2]);
        let det_g = g1[0] * g2[1] - g1[1] * g2[0];
        if !det_g.is_finite() || det_g.abs() <= 1e-24 || !e.area.is_finite() || e.area <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("degenerate Rung-2 membrane triangle {ti}"),
            ));
        }
        // Recover rest edge vectors d1 = x1_0 - x0_0, d2 = x2_0 - x0_0 from Dm^{-1} rows g1, g2.
        // Because grad_a = area * (p1 * g[a][0] + p2 * g[a][1]) and Dm * Dm^{-1} = I,
        // [p1, p2] = [grad_1, grad_2] * Dm / area recovers exact First Piola-Kirchhoff columns.
        let d1 = Vec2::new(g2[1] / det_g, -g2[0] / det_g);
        let d2 = Vec2::new(-g1[1] / det_g, g1[0] / det_g);
        let grad1 = Vec3::new(local.grad[3], local.grad[4], local.grad[5]);
        let grad2 = Vec3::new(local.grad[6], local.grad[7], local.grad[8]);
        let inv_area = 1.0 / e.area;
        let p1 = (grad1 * d1.x + grad2 * d2.x) * inv_area;
        let p2 = (grad1 * d1.y + grad2 * d2.y) * inv_area;
        let n11 = p1.dot(e1);
        let n22 = p2.dot(e2);
        let n12 = 0.5 * (p1.dot(e2) + p2.dot(e1));
        sum[0] += n11 * e.area;
        sum[1] += n22 * e.area;
        sum[2] += n12 * e.area;
        area_sum += e.area;
    }
    if !area_sum.is_finite() || area_sum <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "selected Rung-2 patch triangles have zero positive area",
        ));
    }
    Ok([sum[0] / area_sum, sum[1] / area_sum, sum[2] / area_sum])
}

/// Audits a converged [`Solver`] over an explicit set of flagged triangle indices by fitting a
/// smooth quadratic Rung-2 surface, coupling Kirchhoff–Love boundary positions and orientations,
/// certifying topology, relaxing Rung-1 interior Cosserat DOFs, and reporting displacement and
/// boundary reaction resultant discrepancies (`FTX-K10`).
///
/// # Errors
/// Refuses fail-closed on invalid config, empty/degenerate triangle selection, failed topology
/// certification, or non-convergent Rung-1 Newton relaxation.
#[allow(clippy::too_many_arguments)]
pub fn audit_solver_flagged_patch(
    solver: &Solver,
    selected_triangles: &[usize],
    zone_id: &str,
    wale_pitch_m: f64,
    course_height_m: f64,
    free_selvedge_edge: bool,
    cable_crossing_mode: bool,
    cfg: &LocalPatchAuditConfig,
) -> Result<KirchhoffLovePatchAudit, Refusal> {
    audit_solver_flagged_patch_inner(
        solver,
        selected_triangles,
        None,
        zone_id,
        wale_pitch_m,
        course_height_m,
        free_selvedge_edge,
        cable_crossing_mode,
        cfg,
    )
}

#[allow(clippy::too_many_arguments)]
fn audit_solver_flagged_patch_inner(
    solver: &Solver,
    selected_triangles: &[usize],
    unfolded_samples: Option<(&[Vec2], &[Vec3])>,
    zone_id: &str,
    wale_pitch_m: f64,
    course_height_m: f64,
    free_selvedge_edge: bool,
    cable_crossing_mode: bool,
    cfg: &LocalPatchAuditConfig,
) -> Result<KirchhoffLovePatchAudit, Refusal> {
    cfg.validate()?;
    Refusal::finite("wale_pitch_m", wale_pitch_m)?;
    Refusal::finite("course_height_m", course_height_m)?;
    if wale_pitch_m <= 0.0 || course_height_m <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "wale_pitch_m and course_height_m must be strictly positive",
        ));
    }
    if selected_triangles.is_empty() {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "cannot audit empty triangle selection",
        ));
    }

    // Deduplicate triangle indices in deterministic sorted order and gather unique vertices;
    // expand by one topological ring if < 6 vertices.
    let mut unique_tris = BTreeSet::new();
    let mut vert_set = BTreeSet::new();
    for &ti in selected_triangles {
        let e = solver.model.membranes.get(ti).ok_or_else(|| {
            Refusal::new(
                RefusalCode::OutOfRange,
                format!("selected triangle index {ti} out of bounds"),
            )
        })?;
        unique_tris.insert(ti);
        for &vi in &e.v {
            vert_set.insert(vi);
        }
    }
    let unique_tri_vec: Vec<usize> = unique_tris.into_iter().collect();
    let shell_patch = if let Some((rest_uv, deformed_xyz)) = unfolded_samples {
        fit_quadratic_shell_patch(rest_uv, deformed_xyz)?
    } else {
        if vert_set.len() < 6 {
            let seed = vert_set.clone();
            for e in &solver.model.membranes {
                if e.v.iter().any(|vi| seed.contains(vi)) {
                    for &vi in &e.v {
                        vert_set.insert(vi);
                    }
                }
            }
        }
        let rest_uv: Vec<Vec2> = vert_set.iter().map(|&vi| solver.model.rest[vi]).collect();
        let deformed_xyz: Vec<Vec3> = vert_set.iter().map(|&vi| solver.x[vi]).collect();
        fit_quadratic_shell_patch(&rest_uv, &deformed_xyz)?
    };
    let shell_center_curvature_m_inv = shell_patch.center_curvature()?;

    let mut built = build_rung1_kirchhoff_love_patch(
        &shell_patch,
        wale_pitch_m,
        course_height_m,
        cfg,
        free_selvedge_edge,
        cable_crossing_mode,
    )?;

    // Certify pre-relaxation topology & compute Bishop frames.
    let pre_cert = certify_topology_det(&built.complex).map_err(|e| {
        Refusal::new(
            RefusalCode::VerificationMismatch,
            format!("pre-relaxation Rung-1 filament topology certification failed: {e}"),
        )
    })?;
    if !pre_cert.isotopy_valid {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "pre-relaxation Rung-1 patch failed isotopy certification",
        ));
    }
    let bishop_frames = compute_bishop_frames::<TangleDetMath>(&built.complex).map_err(|e| {
        Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!("Rung-1 Bishop frame transport failed: {e}"),
        )
    })?;
    let bishop_frame_count: usize = bishop_frames.tangents.len();

    // Relax interior 6-DOF Cosserat DOFs under Kirchhoff-Love clamped boundary conditions.
    let solver_cfg = SolverConfig {
        load_steps: 1,
        max_newton_iters: cfg.max_newton_iters,
        tol_residual: cfg.newton_tol,
        ..SolverConfig::default()
    };
    let mut bridge = NoContactBridge;
    let solve_out = solve_network::<CodimDetMath, _>(&mut built.network, &mut bridge, &solver_cfg)
        .map_err(|e| {
            Refusal::new(
                RefusalCode::NotConverged,
                format!("Rung-1 local Kirchhoff-Love patch relaxation failed: {e}"),
            )
        })?;
    let res_tol = cfg.newton_tol.max(1e-7);
    if !solve_out.report.final_residual_norm.is_finite()
        || solve_out.report.final_residual_norm > res_tol
    {
        return Err(Refusal::new(
            RefusalCode::NotConverged,
            format!(
                "Rung-1 local Kirchhoff-Love patch residual {:.3e} exceeded tolerance {:.3e}",
                solve_out.report.final_residual_norm, res_tol
            ),
        ));
    }

    // Compute max interior nodal displacement discrepancy ||x_R1 - x_KL|| and sync relaxed complex.
    let mut max_disp = 0.0_f64;
    let mut relaxed_positions = Vec::with_capacity(built.complex.positions_m.len());
    for (r_idx, rod) in built.network.cosserat_rods.iter().enumerate() {
        for (n_idx, &p) in rod.positions.iter().enumerate() {
            relaxed_positions.push(p[0]);
            relaxed_positions.push(p[1]);
            relaxed_positions.push(p[2]);
            if built.interior_node_mask[r_idx][n_idx] {
                let p0 = built.initial_positions[r_idx][n_idx];
                let dx = p[0] - p0[0];
                let dy = p[1] - p0[1];
                let dz = p[2] - p0[2];
                let d = det::sqrt(dx * dx + dy * dy + dz * dz);
                if d > max_disp {
                    max_disp = d;
                }
            }
        }
    }
    built.complex.positions_m = relaxed_positions;

    // Re-certify post-relaxation filament topology (guaranteeing zero crossing flips).
    let post_cert = certify_topology_det(&built.complex).map_err(|e| {
        Refusal::new(
            RefusalCode::VerificationMismatch,
            format!("post-relaxation Rung-1 filament topology certification failed: {e}"),
        )
    })?;
    if !post_cert.isotopy_valid {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "post-relaxation Rung-1 patch violated filament isotopy (min_clearance_m={:.3e})",
                post_cert.min_clearance_m
            ),
        ));
    }

    let rung1_res = compute_rung1_boundary_resultant(
        &built.network,
        &shell_patch,
        built.course_rod_count,
        built.wale_rod_count,
        built.width_m,
        built.height_m,
    )?;
    let rung2_res = compute_rung2_continuum_resultant(solver, &shell_patch, &unique_tri_vec)?;
    let diff_norm = det::sqrt(
        (rung1_res[0] - rung2_res[0]) * (rung1_res[0] - rung2_res[0])
            + (rung1_res[1] - rung2_res[1]) * (rung1_res[1] - rung2_res[1])
            + (rung1_res[2] - rung2_res[2]) * (rung1_res[2] - rung2_res[2]),
    );
    let r2_norm = det::sqrt(
        rung2_res[0] * rung2_res[0] + rung2_res[1] * rung2_res[1] + rung2_res[2] * rung2_res[2],
    );
    let boundary_resultant_mismatch = diff_norm / r2_norm.max(1e-6);

    Ok(KirchhoffLovePatchAudit {
        zone_id: zone_id.to_string(),
        selected_triangles: unique_tri_vec.len(),
        rung1_stitches: cfg.patch_courses * cfg.patch_wales,
        free_selvedge_edge_released: free_selvedge_edge,
        cable_crossing_mode,
        shell_patch,
        shell_center_curvature_m_inv,
        pre_relax_isotopy_valid: pre_cert.isotopy_valid,
        post_relax_isotopy_valid: post_cert.isotopy_valid,
        post_relax_min_clearance_m: post_cert.min_clearance_m,
        bishop_frame_count,
        rung1_newton_iters: solve_out.report.newton_iters,
        rung1_final_residual: solve_out.report.final_residual_norm,
        max_nodal_displacement_discrepancy_m: max_disp,
        rung1_boundary_resultant_n_m: rung1_res,
        rung2_continuum_resultant_n_m: rung2_res,
        boundary_resultant_mismatch,
        evidence: Evidence::Estimate,
        hardware_execution_authorized: false,
        physical_knitting_validated: false,
        fit_claimed: false,
    })
}

/// High-level `FTX-K10` entry point: audits a flagged zone (`"cable"`, `"selvedge"`,
/// `"boundary"`, or `"all"`) on a converged [`KnitDrapeResult`] + [`KnitDoc`].
///
/// # Errors
/// Refuses unknown zone labels, empty selections, invalid configuration, topology violations, or
/// non-convergent Rung-1 relaxation.
pub fn audit_flagged_patch(
    drape: &KnitDrapeResult,
    doc: &KnitDoc,
    zone_id: &str,
    cfg: &LocalPatchAuditConfig,
) -> Result<KirchhoffLovePatchAudit, Refusal> {
    doc.validate()?;
    let zone = zone_id.trim().to_ascii_lowercase();
    if !matches!(zone.as_str(), "all" | "boundary" | "selvedge" | "cable") {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "unsupported local patch zone_id '{zone_id}' (expected all, boundary, selvedge, or cable)"
            ),
        ));
    }

    let mut edge_counts: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for e in &drape.solver.model.membranes {
        for k in 0..3 {
            let (a, b) = (e.v[k], e.v[(k + 1) % 3]);
            *edge_counts.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }

    let cable_stitch_ids: BTreeSet<u32> = doc
        .stitches
        .iter()
        .filter(|s| matches!(s.kind, LoopKind::Cable))
        .map(|s| s.id)
        .collect();

    let mut selected = Vec::new();
    for (ti, e) in drape.solver.model.membranes.iter().enumerate() {
        let is_boundary = (0..3).any(|k| {
            let (a, b) = (e.v[k], e.v[(k + 1) % 3]);
            edge_counts.get(&(a.min(b), a.max(b))).copied().unwrap_or(0) == 1
        });
        let is_cable = drape
            .surface
            .triangle_stitch_ids
            .get(ti)
            .is_some_and(|ids| ids.iter().any(|id| cable_stitch_ids.contains(id)));
        let take = match zone.as_str() {
            "all" => true,
            "boundary" | "selvedge" => is_boundary,
            "cable" => is_cable,
            _ => false,
        };
        if take {
            selected.push(ti);
        }
    }
    if zone == "cable" && selected.is_empty() {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "cannot audit 'cable' zone: draped knit surface has no triangles referencing cable stitches",
        )
        .repair("audit 'all', 'boundary', or 'selvedge' on non-cable knit panels, or include cable stitches in the pattern"));
    }

    let free_selvedge_edge = matches!(zone.as_str(), "selvedge" | "boundary");
    let cable_crossing_mode = zone == "cable";
    let wale_pitch_m = drape.surface.wale_pitch_m;
    let course_height_m = drape.surface.course_height_m;

    if drape.surface.topology == KnitSurfaceTopology::Tube {
        let unfolded =
            unfold_local_tube_patch(&drape.surface, &drape.solver.x, &selected, &zone, cfg)?;
        audit_solver_flagged_patch_inner(
            &drape.solver,
            &unfolded.local_tris,
            Some((&unfolded.rest_uv, &unfolded.deformed_xyz)),
            &zone,
            wale_pitch_m,
            course_height_m,
            free_selvedge_edge,
            cable_crossing_mode,
            cfg,
        )
    } else {
        audit_solver_flagged_patch(
            &drape.solver,
            &selected,
            &zone,
            wale_pitch_m,
            course_height_m,
            free_selvedge_edge,
            cable_crossing_mode,
            cfg,
        )
    }
}

struct UnfoldedTubePatch {
    local_tris: Vec<usize>,
    rest_uv: Vec<Vec2>,
    deformed_xyz: Vec<Vec3>,
}

/// Deterministically unfolds a local topological disk on a closed tubular [`KnitSurfaceMesh`]
/// using exact per-triangle intrinsic rest charts (`tri_rest_m`), avoiding both the collapsed
/// per-triangle origins in `ClothModel::rest` and 360-degree tube wraparound when fitting the
/// local Rung-2 quadratic shell patch.
fn unfold_local_tube_patch(
    surface: &KnitSurfaceMesh,
    deformed_x: &[Vec3],
    selected: &[usize],
    zone: &str,
    cfg: &LocalPatchAuditConfig,
) -> Result<UnfoldedTubePatch, Refusal> {
    if selected.is_empty() {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "cannot audit empty triangle selection",
        ));
    }
    let mid_course = (u64::from(surface.course_range[0]) + u64::from(surface.course_range[1])) / 2;
    let (min_logical_wale, max_logical_wale) =
        surface
            .vertices
            .iter()
            .fold((i64::MAX, i64::MIN), |(lo, hi), v| {
                let w = i64::from(v.logical_wale);
                (lo.min(w), hi.max(w))
            });
    let mid_wale = (min_logical_wale + max_logical_wale) / 2;
    let seed_tri = *selected
        .iter()
        .min_by_key(|&&ti| {
            let tri = surface.triangles[ti];
            let all_front = tri
                .iter()
                .all(|&vi| surface.vertices[vi].logical_side == Some(KnitSurfaceSide::Front));
            let avg_course = (u64::from(surface.vertices[tri[0]].course)
                + u64::from(surface.vertices[tri[1]].course)
                + u64::from(surface.vertices[tri[2]].course))
                / 3;
            let avg_wale = (i64::from(surface.vertices[tri[0]].logical_wale)
                + i64::from(surface.vertices[tri[1]].logical_wale)
                + i64::from(surface.vertices[tri[2]].logical_wale))
                / 3;
            let course_dist = if zone == "all" {
                avg_course.abs_diff(mid_course)
            } else {
                0
            };
            (!all_front, course_dist, avg_wale.abs_diff(mid_wale), ti)
        })
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::DegenerateGeometry,
                "cannot select seed triangle for tubular Rung-1 patch audit",
            )
        })?;

    let mut edge_to_tris: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (ti, tri) in surface.triangles.iter().enumerate() {
        for (k0, k1) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (tri[k0].min(tri[k1]), tri[k0].max(tri[k1]));
            edge_to_tris.entry((a, b)).or_default().push(ti);
        }
    }

    let max_hops = cfg.patch_courses.max(cfg.patch_wales).max(2) + 1;
    let seed = surface.triangles[seed_tri];
    let seed_chart = surface.tri_rest_m[seed_tri];
    let seed_count = surface.vertices[seed[0]].course_stitches;
    let max_arc_half_span =
        (0.30 * (seed_count as f64) * surface.wale_pitch_m).max(1.5 * surface.wale_pitch_m);
    let max_cone_slit = 0.20 * surface.wale_pitch_m;
    let seed_v0 = (seed_chart[0].y + seed_chart[1].y + seed_chart[2].y) / 3.0;

    let mut uv: BTreeMap<usize, Vec2> = BTreeMap::new();
    for k in 0..3 {
        uv.insert(seed[k], seed_chart[k]);
    }
    let mut patch_tris: BTreeSet<usize> = BTreeSet::new();
    patch_tris.insert(seed_tri);
    let mut queue = VecDeque::new();
    queue.push_back((seed_tri, 0usize));

    while let Some((tri_idx, depth)) = queue.pop_front() {
        if depth >= max_hops {
            continue;
        }
        let tri = surface.triangles[tri_idx];
        for (k0, k1) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (tri[k0], tri[k1]);
            let Some(adj_list) = edge_to_tris.get(&(a.min(b), a.max(b))) else {
                continue;
            };
            let (Some(&uv_a), Some(&uv_b)) = (uv.get(&a), uv.get(&b)) else {
                continue;
            };
            let dw = uv_b - uv_a;
            let w_len = dw.norm();
            if !w_len.is_finite() || w_len <= 1e-12 {
                continue;
            }
            let ew = dw * (1.0 / w_len);
            for &adj in adj_list {
                if patch_tris.contains(&adj) {
                    continue;
                }
                let atri = surface.triangles[adj];
                let achart = surface.tri_rest_m[adj];
                let Some(ia) = atri.iter().position(|&v| v == a) else {
                    continue;
                };
                let Some(ib) = atri.iter().position(|&v| v == b) else {
                    continue;
                };
                let ic = 3 - ia - ib;
                let c = atri[ic];
                let dl = achart[ib] - achart[ia];
                let l_len = dl.norm();
                if !l_len.is_finite() || l_len <= 1e-12 {
                    continue;
                }
                let el = dl * (1.0 / l_len);
                let cos_r = el.x * ew.x + el.y * ew.y;
                let sin_r = el.x * ew.y - el.y * ew.x;
                let dc = achart[ic] - achart[ia];
                let uv_c = Vec2::new(
                    uv_a.x + cos_r * dc.x - sin_r * dc.y,
                    uv_a.y + sin_r * dc.x + cos_r * dc.y,
                );
                if !uv_c.is_finite() || (uv_c.y - seed_v0).abs() > max_arc_half_span {
                    continue;
                }
                // Refuse closing a loop around a shaped-tube cone singularity where the
                // unfolded chart would acquire a slit discontinuity.
                if let Some(&existing) = uv.get(&c)
                    && (existing - uv_c).norm() > max_cone_slit
                {
                    continue;
                }
                uv.entry(c).or_insert(uv_c);
                patch_tris.insert(adj);
                queue.push_back((adj, depth + 1));
            }
        }
    }

    let selected_set: BTreeSet<usize> = selected.iter().copied().collect();
    let local_selected: Vec<usize> = patch_tris
        .iter()
        .copied()
        .filter(|ti| selected_set.contains(ti))
        .collect();
    let local_tris = if local_selected.is_empty() {
        patch_tris.into_iter().collect()
    } else {
        local_selected
    };
    let rest_uv: Vec<Vec2> = uv.values().copied().collect();
    let deformed_xyz: Vec<Vec3> = uv.keys().map(|&vi| deformed_x[vi]).collect();
    Ok(UnfoldedTubePatch {
        local_tris,
        rest_uv,
        deformed_xyz,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth::{ClothModel, hex_grid};
    use crate::elements::Membrane;
    use crate::knit::CoupledKnitMembrane;

    fn curved_prestretched_knit_solver() -> Solver {
        let (rest, tris) = hex_grid(0.030, 0.030, 0.005, Vec2::ZERO);
        let mut model = ClothModel::new(
            rest.clone(),
            &tris,
            Membrane::orthotropic(180.0, 95.0, 0.3, 48.0, 0.2),
            1e-5,
            0.25,
        )
        .expect("cloth model");
        let n_tri = model.membranes.len();
        let coupled = vec![Some(CoupledKnitMembrane::reference_stockinette_estimate()); n_tri];
        model
            .set_coupled_knit_membranes(&coupled)
            .expect("bind coupled knit membrane");
        // Smoothly stretched & cylindrical-curled Rung-2 equilibrium state.
        let radius = 0.08_f64;
        let x: Vec<Vec3> = rest
            .iter()
            .map(|p| {
                let u = p.x * 1.06;
                let v = p.y * 1.03;
                let theta = u / radius;
                let (st, ct) = det::sin_cos(theta);
                Vec3::new(radius * st, v, radius * (1.0 - ct))
            })
            .collect();
        let fixed = vec![[false; 3]; x.len()];
        Solver::new(model, x, &fixed, Vec3::ZERO)
    }

    #[test]
    fn kirchhoff_love_local_patch_audit_is_deterministic_for_cable_and_selvedge() {
        let solver = curved_prestretched_knit_solver();
        let all_tris: Vec<usize> = (0..solver.model.membranes.len()).collect();
        let cfg = LocalPatchAuditConfig::reference_worsted_estimate();

        let selvedge_a = audit_solver_flagged_patch(
            &solver, &all_tris, "selvedge", 0.0045, 0.0035, true, false, &cfg,
        )
        .expect("selvedge audit");
        let selvedge_b = audit_solver_flagged_patch(
            &solver, &all_tris, "selvedge", 0.0045, 0.0035, true, false, &cfg,
        )
        .expect("selvedge audit replay");
        assert_eq!(
            selvedge_a, selvedge_b,
            "selvedge audit must be bit-identical"
        );
        assert!(selvedge_a.pre_relax_isotopy_valid);
        assert!(selvedge_a.post_relax_isotopy_valid);
        assert!(selvedge_a.post_relax_min_clearance_m > 0.0);
        assert!(selvedge_a.free_selvedge_edge_released);
        assert!(selvedge_a.max_nodal_displacement_discrepancy_m.is_finite());
        assert!(selvedge_a.boundary_resultant_mismatch.is_finite());
        assert!(selvedge_a.shell_center_curvature_m_inv[0].abs() > 5.0);
        assert_eq!(selvedge_a.evidence, Evidence::Estimate);
        assert!(!selvedge_a.hardware_execution_authorized);
        assert!(!selvedge_a.physical_knitting_validated);
        assert!(!selvedge_a.fit_claimed);

        let cable_a = audit_solver_flagged_patch(
            &solver, &all_tris, "cable", 0.0045, 0.0035, false, true, &cfg,
        )
        .expect("cable audit");
        assert!(cable_a.pre_relax_isotopy_valid);
        assert!(cable_a.post_relax_isotopy_valid);
        assert!(cable_a.cable_crossing_mode);
        assert!(cable_a.bishop_frame_count > 0);
        assert!(cable_a.max_nodal_displacement_discrepancy_m.is_finite());
        assert!(cable_a.boundary_resultant_mismatch.is_finite());

        // Odd patch_courses (3x2) in cable mode must keep positive braid clearance and valid isotopy.
        let odd_cable_cfg = LocalPatchAuditConfig {
            patch_courses: 3,
            patch_wales: 2,
            ..cfg
        };
        let odd_cable = audit_solver_flagged_patch(
            &solver,
            &all_tris,
            "cable",
            0.0045,
            0.0035,
            false,
            true,
            &odd_cable_cfg,
        )
        .expect("odd-course cable audit");
        assert!(odd_cable.pre_relax_isotopy_valid);
        assert!(odd_cable.post_relax_isotopy_valid);
        assert!(odd_cable.post_relax_min_clearance_m > 0.0);

        // Duplicate triangle indices must deduplicate deterministically to identical Rung-2 resultants.
        let mut dup_tris = all_tris.clone();
        dup_tris.push(all_tris[0]);
        dup_tris.push(all_tris[0]);
        let cable_dup = audit_solver_flagged_patch(
            &solver, &dup_tris, "cable", 0.0045, 0.0035, false, true, &cfg,
        )
        .expect("deduplicated cable audit");
        assert_eq!(cable_dup, cable_a);
    }

    #[test]
    fn rung2_continuum_resultant_matches_exact_pk1_nominal_traction_and_compression_softening() {
        let (rest, tris) = hex_grid(0.030, 0.030, 0.005, Vec2::ZERO);
        // 1. Finite biaxial stretch with CoupledKnitMembrane: verify P = F * S nominal scaling
        //    (n11 = lambda1 * S11, n22 = lambda2 * S22, n12 = 0) to machine precision.
        let lambda1 = 1.25_f64;
        let lambda2 = 1.15_f64;
        let e11 = 0.5 * (lambda1 * lambda1 - 1.0);
        let e22 = 0.5 * (lambda2 * lambda2 - 1.0);
        let mut model = ClothModel::new(
            rest.clone(),
            &tris,
            Membrane::orthotropic(180.0, 95.0, 0.3, 48.0, 0.2),
            1e-5,
            0.25,
        )
        .expect("cloth model");
        let coupled_law = CoupledKnitMembrane::reference_stockinette_estimate();
        let n_tri = model.membranes.len();
        model
            .set_coupled_knit_membranes(&vec![Some(coupled_law); n_tri])
            .expect("bind coupled knit");
        let x_stretch: Vec<Vec3> = rest
            .iter()
            .map(|p| Vec3::new(p.x * lambda1, p.y * lambda2, 0.0))
            .collect();
        let fixed = vec![[false; 3]; x_stretch.len()];
        let solver_stretch = Solver::new(model, x_stretch.clone(), &fixed, Vec3::ZERO);
        let patch_stretch = fit_quadratic_shell_patch(&rest, &x_stretch).expect("fit flat patch");
        let all_tris: Vec<usize> = (0..n_tri).collect();
        let r2 = compute_rung2_continuum_resultant(&solver_stretch, &patch_stretch, &all_tris)
            .expect("compute PK1 resultant");
        let pk2 = coupled_law
            .evaluate([e11, e22, 0.0])
            .expect("eval knit")
            .stress;
        let expected_n11 = lambda1 * pk2[0];
        let expected_n22 = lambda2 * pk2[1];
        assert!(
            (r2[0] - expected_n11).abs() < 1e-9 * expected_n11.abs().max(1.0),
            "r2[0]={} expected PK1 {}",
            r2[0],
            expected_n11
        );
        assert!(
            (r2[1] - expected_n22).abs() < 1e-9 * expected_n22.abs().max(1.0),
            "r2[1]={} expected PK1 {}",
            r2[1],
            expected_n22
        );
        assert!(r2[2].abs() < 1e-9, "zero shear expected, got {}", r2[2]);

        // 2. Uniaxial compression with linear Membrane compression softening: resultant must
        //    honor compression softening instead of returning unsoftened Q * E.
        let mut comp_mem = Membrane::orthotropic(200.0, 120.0, 0.25, 50.0, 0.2);
        comp_mem.compression = [0.02, 0.02];
        comp_mem.transition = 1e-4;
        let comp_model =
            ClothModel::new(rest.clone(), &tris, comp_mem, 1e-5, 0.25).expect("comp model");
        let lambda_c = 0.90_f64;
        let x_comp: Vec<Vec3> = rest
            .iter()
            .map(|p| Vec3::new(p.x * lambda_c, p.y, 0.0))
            .collect();
        let solver_comp = Solver::new(comp_model, x_comp.clone(), &fixed, Vec3::ZERO);
        let patch_comp = fit_quadratic_shell_patch(&rest, &x_comp).expect("fit comp patch");
        let r2_comp = compute_rung2_continuum_resultant(&solver_comp, &patch_comp, &all_tris)
            .expect("compute softened resultant");
        let unsoftened_s11 = comp_mem.q[0][0] * 0.5 * (lambda_c * lambda_c - 1.0);
        assert!(
            r2_comp[0].abs() < 0.05 * unsoftened_s11.abs(),
            "compression softening must attenuate compressive resultant: got {}, unsoftened {}",
            r2_comp[0],
            unsoftened_s11
        );
    }
}
