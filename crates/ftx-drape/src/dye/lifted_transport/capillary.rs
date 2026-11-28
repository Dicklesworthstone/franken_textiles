//! Unsaturated Brooks–Corey capillary wicking, positivity-preserving
//! evaporation, and Kirchhoff junction network implicit solver.
//!
//! Provenance: lifted verbatim from `/data/projects/frankensim/crates/fs-transport/src/kernel/capillary.rs`
//! (`FS-K07`, workspace snapshot `2026-11-28`, golden FNV64 `0xf77b_f0a3_2521_f79f`).

use core::ops::ControlFlow;
use std::collections::BTreeMap;

use super::{BoundaryKind, DetMath, TransportError, TransportNetwork, arrhenius_rate};

/// Evaporation sink law for unsaturated porous liquid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EvaporationModel {
    /// Zero evaporation.
    None,
    /// Linear in saturation: `q_evap = phi * k_evap(T) * max(1 - RH, 0) * max(theta, 0)`.
    Linear {
        /// Reference evaporation rate (`s^-1`) at `t_ref_k` and `RH = 0`.
        k_evap_ref_s_inv: f64,
        /// Arrhenius activation energy (`J/mol`).
        ea_evap_j_mol: f64,
    },
    /// Smooth Michaelis–Menten saturating evaporation:
    /// `q_evap = phi * k_evap(T) * max(1 - RH, 0) * theta_sat * theta / (theta_half + theta)`.
    Saturating {
        /// Reference evaporation rate (`s^-1`) at `t_ref_k` and `RH = 0`.
        k_evap_ref_s_inv: f64,
        /// Arrhenius activation energy (`J/mol`).
        ea_evap_j_mol: f64,
        /// Half-saturation fraction relative to `theta_sat` (`> 0`).
        half_sat_frac: f64,
    },
}

/// Configuration for the implicit capillary Brooks–Corey solver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapillaryConfig {
    /// Saturated liquid volume fraction `theta_sat in (0, 1]`.
    pub theta_sat: f64,
    /// Reference capillary diffusivity `D_0(T_ref)` (`m^2/s`, `>= 0`).
    pub d0_ref_m2_s: f64,
    /// Arrhenius activation energy (`J/mol`) for `D_0(T)`.
    pub d0_activation_j_mol: f64,
    /// Reference temperature `T_ref` (`K`, `> 0`).
    pub t_ref_k: f64,
    /// Brooks–Corey power-law exponent `m >= 1.0`.
    pub brooks_corey_m: f64,
    /// Evaporation sink model.
    pub evaporation: EvaporationModel,
    /// Maximum M-matrix Picard warm-start iterations per time step.
    pub picard_max_iters: usize,
    /// Maximum exact-Jacobian Newton polish iterations per time step.
    pub newton_max_iters: usize,
    /// Infinity-norm residual convergence tolerance (`<= 1e-12` recommended).
    pub residual_tol: f64,
    /// Diagonal regularization applied to a junction row ONLY when all
    /// incident arm conductances and advective weights vanish (`|diag| <= reg`).
    pub junction_reg: f64,
}

impl Default for CapillaryConfig {
    fn default() -> Self {
        Self {
            theta_sat: 1.0,
            d0_ref_m2_s: 1.0e-5,
            d0_activation_j_mol: 0.0,
            t_ref_k: 298.15,
            brooks_corey_m: 1.0,
            evaporation: EvaporationModel::None,
            picard_max_iters: 16,
            newton_max_iters: 32,
            residual_tol: 1.0e-12,
            junction_reg: 1.0e-24,
        }
    }
}

impl CapillaryConfig {
    /// Validate all physical and solver parameters.
    pub fn validate(&self) -> Result<(), TransportError> {
        if !self.theta_sat.is_finite() || self.theta_sat <= 0.0 || self.theta_sat > 1.0 {
            return Err(TransportError::InvalidParameter {
                detail: "theta_sat must be in (0, 1]",
            });
        }
        if !self.d0_ref_m2_s.is_finite() || self.d0_ref_m2_s < 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "d0_ref_m2_s must be finite and >= 0",
            });
        }
        if !self.d0_activation_j_mol.is_finite() {
            return Err(TransportError::NonFiniteInput {
                context: "d0_activation_j_mol",
            });
        }
        if !self.t_ref_k.is_finite() || self.t_ref_k <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "t_ref_k must be finite and > 0",
            });
        }
        if !self.brooks_corey_m.is_finite() || self.brooks_corey_m < 1.0 {
            return Err(TransportError::InvalidParameter {
                detail: "brooks_corey_m must be finite and >= 1.0",
            });
        }
        match self.evaporation {
            EvaporationModel::None => {}
            EvaporationModel::Linear {
                k_evap_ref_s_inv,
                ea_evap_j_mol,
            } => {
                if !k_evap_ref_s_inv.is_finite() || k_evap_ref_s_inv < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "k_evap_ref_s_inv must be finite and >= 0",
                    });
                }
                if !ea_evap_j_mol.is_finite() {
                    return Err(TransportError::NonFiniteInput {
                        context: "ea_evap_j_mol",
                    });
                }
            }
            EvaporationModel::Saturating {
                k_evap_ref_s_inv,
                ea_evap_j_mol,
                half_sat_frac,
            } => {
                if !k_evap_ref_s_inv.is_finite() || k_evap_ref_s_inv < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "k_evap_ref_s_inv must be finite and >= 0",
                    });
                }
                if !ea_evap_j_mol.is_finite() {
                    return Err(TransportError::NonFiniteInput {
                        context: "ea_evap_j_mol",
                    });
                }
                if !half_sat_frac.is_finite() || half_sat_frac <= 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "half_sat_frac must be finite and > 0",
                    });
                }
            }
        }
        if self.picard_max_iters == 0 && self.newton_max_iters == 0 {
            return Err(TransportError::InvalidParameter {
                detail: "at least one Picard or Newton iteration must be permitted",
            });
        }
        if !self.residual_tol.is_finite() || self.residual_tol <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "residual_tol must be finite and > 0",
            });
        }
        if !self.junction_reg.is_finite() || self.junction_reg <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "junction_reg must be finite and > 0",
            });
        }
        Ok(())
    }
}

/// Output of a single implicit capillary time step.
#[derive(Clone, Debug, PartialEq)]
pub struct CapillaryStepResult {
    /// Converged cell saturations `theta^{n+1}` (length `n_cells`).
    pub theta_next: Vec<f64>,
    /// Converged Kirchhoff junction saturations `theta_v^{n+1}` (length `n_junctions`).
    pub junction_theta_next: Vec<f64>,
    /// Volumetric liquid fluxes across internal faces (`m^3/s`, positive `left -> right`).
    pub face_flux_m3_s: Vec<f64>,
    /// Volumetric liquid fluxes across boundary faces (`m^3/s`, positive `boundary -> cell`).
    pub boundary_flux_m3_s: Vec<f64>,
    /// Volumetric liquid fluxes across junction arms (`m^3/s`, positive `cell -> junction`).
    pub junction_arm_flux_m3_s: Vec<f64>,
    /// Number of M-matrix Picard iterations executed.
    pub picard_iters: usize,
    /// Number of safeguarded Newton polish iterations executed.
    pub newton_iters: usize,
}

/// Evaluate Brooks–Corey capillary diffusivity `D(theta, T)` and `dD/d(theta)`.
#[inline]
pub(crate) fn diffusivity_and_deriv<M: DetMath>(
    cfg: &CapillaryConfig,
    theta: f64,
    temp_k: f64,
) -> Result<(f64, f64), TransportError> {
    let d0 = arrhenius_rate::<M>(
        cfg.d0_ref_m2_s,
        cfg.d0_activation_j_mol,
        temp_k,
        cfg.t_ref_k,
    )?;
    if theta <= 0.0 || d0 == 0.0 {
        return Ok((0.0, 0.0));
    }
    let r = theta / cfg.theta_sat;
    if (cfg.brooks_corey_m - 1.0).abs() == 0.0 {
        Ok((d0 * r, d0 / cfg.theta_sat))
    } else {
        let m = cfg.brooks_corey_m;
        let rm1 = M::pow(r, m - 1.0);
        let d = d0 * rm1 * r;
        let dd = d0 * m * rm1 / cfg.theta_sat;
        Ok((d, dd))
    }
}

/// Evaluate evaporation rate factor `r_evap(theta)` (so `q_evap_pore = r_evap * theta`),
/// value `q_evap_pore`, and derivative `dq_evap_pore / dtheta` (excluding `phi_i * V_i`).
#[inline]
pub(crate) fn evap_factor_val_deriv<M: DetMath>(
    cfg: &CapillaryConfig,
    theta: f64,
    temp_k: f64,
    rh: f64,
) -> Result<(f64, f64, f64), TransportError> {
    let dry_drive = (1.0 - rh).max(0.0);
    if dry_drive == 0.0 {
        return Ok((0.0, 0.0, 0.0));
    }
    let th = theta.max(0.0);
    match cfg.evaporation {
        EvaporationModel::None => Ok((0.0, 0.0, 0.0)),
        EvaporationModel::Linear {
            k_evap_ref_s_inv,
            ea_evap_j_mol,
        } => {
            let k = arrhenius_rate::<M>(k_evap_ref_s_inv, ea_evap_j_mol, temp_k, cfg.t_ref_k)?;
            let coeff = k * dry_drive;
            let deriv = if theta >= 0.0 { coeff } else { 0.0 };
            Ok((coeff, coeff * th, deriv))
        }
        EvaporationModel::Saturating {
            k_evap_ref_s_inv,
            ea_evap_j_mol,
            half_sat_frac,
        } => {
            let k = arrhenius_rate::<M>(k_evap_ref_s_inv, ea_evap_j_mol, temp_k, cfg.t_ref_k)?;
            let theta_half = half_sat_frac * cfg.theta_sat;
            let denom = theta_half + th;
            let coeff = k * dry_drive * cfg.theta_sat;
            let factor = coeff / denom;
            let val = factor * th;
            let deriv = if theta >= 0.0 {
                coeff * theta_half / (denom * denom)
            } else {
                0.0
            };
            Ok((factor, val, deriv))
        }
    }
}

/// Solve a tridiagonal linear system `A x = rhs` via Thomas algorithm.
/// `lower[i]` is `A_{i, i-1}` (with `lower[0]` ignored), `diag[i]` is `A_{i, i}`,
/// `upper[i]` is `A_{i, i+1}` (with `upper[n-1]` ignored).
pub(crate) fn solve_tridiagonal(
    lower: &[f64],
    diag: &[f64],
    upper: &[f64],
    rhs: &[f64],
) -> Result<Vec<f64>, TransportError> {
    let n = diag.len();
    if lower.len() != n || upper.len() != n || rhs.len() != n {
        return Err(TransportError::DimensionMismatch {
            expected: n,
            got: rhs.len(),
        });
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut c_prime = vec![0.0; n];
    let mut d_prime = vec![0.0; n];
    let mut x = vec![0.0; n];

    let pivot0 = diag[0];
    if !pivot0.is_finite() || pivot0.abs() <= 1.0e-100 {
        return Err(TransportError::LinearSolveSingular { index: 0 });
    }
    c_prime[0] = upper[0] / pivot0;
    d_prime[0] = rhs[0] / pivot0;

    for i in 1..n {
        let denom = diag[i] - lower[i] * c_prime[i - 1];
        if !denom.is_finite() || denom.abs() <= 1.0e-100 {
            return Err(TransportError::LinearSolveSingular { index: i });
        }
        c_prime[i] = if i + 1 < n { upper[i] / denom } else { 0.0 };
        d_prime[i] = (rhs[i] - lower[i] * d_prime[i - 1]) / denom;
    }

    x[n - 1] = d_prime[n - 1];
    for i in (0..n - 1).rev() {
        x[i] = d_prime[i] - c_prime[i] * x[i + 1];
    }
    Ok(x)
}

/// Solve the transpose tridiagonal system `A^T lambda = rhs`.
pub(crate) fn solve_tridiagonal_transpose(
    lower: &[f64],
    diag: &[f64],
    upper: &[f64],
    rhs: &[f64],
) -> Result<Vec<f64>, TransportError> {
    let n = diag.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut t_lower = vec![0.0; n];
    let mut t_upper = vec![0.0; n];
    t_lower[1..n].copy_from_slice(&upper[..(n - 1)]);
    t_upper[..(n - 1)].copy_from_slice(&lower[1..n]);
    solve_tridiagonal(&t_lower, diag, &t_upper, rhs)
}

/// Deterministic sparse row-pivoted LU factorization for network systems,
/// supporting both `solve` (`A x = b`) and `solve_transpose` (`A^T lambda = g`).
#[derive(Clone, Debug)]
pub(crate) struct SparseMMatrixLu {
    n: usize,
    perm: Vec<usize>,
    l_rows: Vec<Vec<(usize, f64)>>,
    u_diag: Vec<f64>,
    u_rows: Vec<Vec<(usize, f64)>>,
}

impl SparseMMatrixLu {
    /// Factorize an `n x n` matrix accumulated in deterministic sorted `BTreeMap<(row, col), val>`.
    pub(crate) fn factorize(
        n: usize,
        entries: &BTreeMap<(usize, usize), f64>,
    ) -> Result<Self, TransportError> {
        let mut rows: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        for (&(r, c), &v) in entries {
            if r >= n || c >= n {
                return Err(TransportError::InvalidTopology {
                    detail: "sparse matrix entry out of bounds",
                });
            }
            if !v.is_finite() {
                return Err(TransportError::NonFiniteInput {
                    context: "sparse linear system entry",
                });
            }
            if v != 0.0 {
                rows[r].push((c, v));
            }
        }

        let mut perm: Vec<usize> = (0..n).collect();
        let mut l_rows: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        let mut u_diag = vec![0.0; n];
        let mut u_rows: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];

        for k in 0..n {
            // Find pivot row p >= k with maximum |A_{p, k}|.
            let mut best_row = k;
            let mut best_abs = 0.0;
            for (p, row) in rows.iter().enumerate().skip(k) {
                if let Some(&(col, val)) = row.first()
                    && col == k
                {
                    let av = val.abs();
                    if av > best_abs {
                        best_abs = av;
                        best_row = p;
                    }
                }
            }
            if !best_abs.is_finite() || best_abs <= 1.0e-100 {
                return Err(TransportError::LinearSolveSingular { index: k });
            }
            if best_row != k {
                rows.swap(k, best_row);
                perm.swap(k, best_row);
                l_rows.swap(k, best_row);
            }

            let piv_row = core::mem::take(&mut rows[k]);
            let mut piv_iter = piv_row.into_iter();
            let Some((c0, diag_val)) = piv_iter.next() else {
                return Err(TransportError::LinearSolveSingular { index: k });
            };
            if c0 != k || !diag_val.is_finite() || diag_val.abs() <= 1.0e-100 {
                return Err(TransportError::LinearSolveSingular { index: k });
            }
            u_diag[k] = diag_val;
            let u_tail: Vec<(usize, f64)> = piv_iter.collect();

            for (i, row_i) in rows.iter_mut().enumerate().skip(k + 1) {
                if let Some(&(col0, a_ik)) = row_i.first()
                    && col0 == k
                {
                    let factor = a_ik / diag_val;
                    l_rows[i].push((k, factor));
                    let merged = merge_sub_row(&row_i[1..], &u_tail, factor);
                    *row_i = merged;
                }
            }
            u_rows[k] = u_tail;
        }

        Ok(Self {
            n,
            perm,
            l_rows,
            u_diag,
            u_rows,
        })
    }

    /// Solve `A x = rhs`.
    pub(crate) fn solve(&self, rhs: &[f64]) -> Result<Vec<f64>, TransportError> {
        if rhs.len() != self.n {
            return Err(TransportError::DimensionMismatch {
                expected: self.n,
                got: rhs.len(),
            });
        }
        let mut y = vec![0.0; self.n];
        for (k, &orig_row) in self.perm.iter().enumerate() {
            y[k] = rhs[orig_row];
        }
        for i in 0..self.n {
            let mut s = y[i];
            for &(j, l_ij) in &self.l_rows[i] {
                s -= l_ij * y[j];
            }
            y[i] = s;
        }
        let mut x = vec![0.0; self.n];
        for i in (0..self.n).rev() {
            let mut s = y[i];
            for &(j, u_ij) in &self.u_rows[i] {
                s -= u_ij * x[j];
            }
            x[i] = s / self.u_diag[i];
        }
        Ok(x)
    }

    /// Solve `A^T lambda = rhs`.
    pub(crate) fn solve_transpose(&self, rhs: &[f64]) -> Result<Vec<f64>, TransportError> {
        if rhs.len() != self.n {
            return Err(TransportError::DimensionMismatch {
                expected: self.n,
                got: rhs.len(),
            });
        }
        let mut y = rhs.to_vec();
        for i in 0..self.n {
            y[i] /= self.u_diag[i];
            let yi = y[i];
            if yi != 0.0 {
                for &(j, u_ij) in &self.u_rows[i] {
                    y[j] -= u_ij * yi;
                }
            }
        }
        let mut z = y;
        for i in (0..self.n).rev() {
            let zi = z[i];
            if zi != 0.0 {
                for &(j, l_ij) in &self.l_rows[i] {
                    z[j] -= l_ij * zi;
                }
            }
        }
        let mut lambda = vec![0.0; self.n];
        for (k, &orig_row) in self.perm.iter().enumerate() {
            lambda[orig_row] = z[k];
        }
        Ok(lambda)
    }
}

/// Merge-subtract `factor * u_tail` from sorted sparse `row_tail` (both sorted by col).
fn merge_sub_row(
    row_tail: &[(usize, f64)],
    u_tail: &[(usize, f64)],
    factor: f64,
) -> Vec<(usize, f64)> {
    let mut out = Vec::with_capacity(row_tail.len() + u_tail.len());
    let mut i = 0;
    let mut j = 0;
    while i < row_tail.len() && j < u_tail.len() {
        let (ci, vi) = row_tail[i];
        let (cj, vj) = u_tail[j];
        match ci.cmp(&cj) {
            core::cmp::Ordering::Less => {
                if vi != 0.0 {
                    out.push((ci, vi));
                }
                i += 1;
            }
            core::cmp::Ordering::Greater => {
                let val = -factor * vj;
                if val != 0.0 {
                    out.push((cj, val));
                }
                j += 1;
            }
            core::cmp::Ordering::Equal => {
                let val = vi - factor * vj;
                if val != 0.0 {
                    out.push((ci, val));
                }
                i += 1;
                j += 1;
            }
        }
    }
    while i < row_tail.len() {
        if row_tail[i].1 != 0.0 {
            out.push(row_tail[i]);
        }
        i += 1;
    }
    while j < u_tail.len() {
        let val = -factor * u_tail[j].1;
        if val != 0.0 {
            out.push((u_tail[j].0, val));
        }
        j += 1;
    }
    out
}

/// Linear system dispatch (`Tridiagonal` fast-path vs general `SparseMMatrixLu`).
pub(crate) enum LinearSystem {
    Tridiagonal {
        lower: Vec<f64>,
        diag: Vec<f64>,
        upper: Vec<f64>,
    },
    Sparse(BTreeMap<(usize, usize), f64>, usize),
}

impl LinearSystem {
    pub(crate) fn new(network: &TransportNetwork) -> Self {
        if network.is_contiguous_1d() {
            let n = network.cells.len();
            Self::Tridiagonal {
                lower: vec![0.0; n],
                diag: vec![0.0; n],
                upper: vec![0.0; n],
            }
        } else {
            let n = network.cells.len() + network.junctions.len();
            Self::Sparse(BTreeMap::new(), n)
        }
    }

    #[inline]
    pub(crate) fn add(&mut self, r: usize, c: usize, val: f64) {
        if val == 0.0 {
            return;
        }
        match self {
            Self::Tridiagonal { lower, diag, upper } => {
                if r == c {
                    diag[r] += val;
                } else if c + 1 == r {
                    lower[r] += val;
                } else if r + 1 == c {
                    upper[r] += val;
                }
            }
            Self::Sparse(map, _) => {
                *map.entry((r, c)).or_insert(0.0) += val;
            }
        }
    }

    pub(crate) fn diag_abs(&self, idx: usize) -> f64 {
        match self {
            Self::Tridiagonal { diag, .. } => diag[idx].abs(),
            Self::Sparse(map, _) => map.get(&(idx, idx)).copied().unwrap_or(0.0).abs(),
        }
    }

    pub(crate) fn solve(&self, rhs: &[f64]) -> Result<Vec<f64>, TransportError> {
        match self {
            Self::Tridiagonal { lower, diag, upper } => solve_tridiagonal(lower, diag, upper, rhs),
            Self::Sparse(map, n) => {
                let lu = SparseMMatrixLu::factorize(*n, map)?;
                lu.solve(rhs)
            }
        }
    }

    pub(crate) fn solve_transpose(&self, rhs: &[f64]) -> Result<Vec<f64>, TransportError> {
        match self {
            Self::Tridiagonal { lower, diag, upper } => {
                solve_tridiagonal_transpose(lower, diag, upper, rhs)
            }
            Self::Sparse(map, n) => {
                let lu = SparseMMatrixLu::factorize(*n, map)?;
                lu.solve_transpose(rhs)
            }
        }
    }
}

/// Evaluate capillary residual `F(theta, theta_junc)`, optional per-row convergence
/// tolerances, Jacobian, and fluxes. Returns `(max_raw_res, max_scaled_res)`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn eval_capillary_residual<M: DetMath>(
    network: &TransportNetwork,
    cfg: &CapillaryConfig,
    dt_s: f64,
    theta_prev: &[f64],
    theta_cur: &[f64],
    theta_junc: &[f64],
    temperature_k: &[f64],
    rh: &[f64],
    q_inj_s_inv: &[f64],
    mut res: Option<&mut [f64]>,
    mut row_tol_out: Option<&mut [f64]>,
    mut jac: Option<&mut LinearSystem>,
    mut face_flux_out: Option<&mut [f64]>,
    mut boundary_flux_out: Option<&mut [f64]>,
    mut junc_arm_flux_out: Option<&mut [f64]>,
) -> Result<(f64, f64), TransportError> {
    let n_cells = network.cells.len();
    let n_junc = network.junctions.len();
    if let Some(r) = res.as_deref_mut() {
        r.fill(0.0);
    }

    let need_tol = row_tol_out.is_some();
    let mut cell_vp_over_dt = if need_tol {
        vec![0.0; n_cells]
    } else {
        Vec::new()
    };
    let mut cell_flux_mag = if need_tol {
        vec![0.0; n_cells]
    } else {
        Vec::new()
    };
    let mut cell_cancel_mag = if need_tol {
        vec![0.0; n_cells]
    } else {
        Vec::new()
    };
    let mut junc_flux_sum = if need_tol {
        vec![0.0; n_junc]
    } else {
        Vec::new()
    };
    let mut junc_flux_max = if need_tol {
        vec![0.0_f64; n_junc]
    } else {
        Vec::new()
    };
    let mut junc_cancel_sum = if need_tol {
        vec![0.0; n_junc]
    } else {
        Vec::new()
    };

    // Precompute cell D and dD/dtheta.
    let mut d_cell = Vec::with_capacity(n_cells);
    let mut dd_cell = Vec::with_capacity(n_cells);
    for i in 0..n_cells {
        let (d, dd) = diffusivity_and_deriv::<M>(cfg, theta_cur[i], temperature_k[i])?;
        d_cell.push(d);
        dd_cell.push(dd);
    }

    // Accumulation, injection, and evaporation on each cell.
    for i in 0..n_cells {
        let vp = network.cells[i].pore_volume_m3();
        let (_, q_evap, dq_evap) =
            evap_factor_val_deriv::<M>(cfg, theta_cur[i], temperature_k[i], rh[i])?;
        if let Some(r) = res.as_deref_mut() {
            r[i] += vp * ((theta_cur[i] - theta_prev[i]) / dt_s + q_evap - q_inj_s_inv[i]);
        }
        if need_tol {
            let vp_dt = vp / dt_s;
            let src_sink = vp * (q_evap.abs() + q_inj_s_inv[i].abs());
            cell_vp_over_dt[i] = vp_dt;
            cell_flux_mag[i] += src_sink;
            cell_cancel_mag[i] += vp_dt * (theta_cur[i].abs() + theta_prev[i].abs()) + src_sink;
        }
        if let Some(j) = jac.as_deref_mut() {
            j.add(i, i, vp * (1.0 / dt_s + dq_evap));
        }
    }

    // Internal faces.
    for (f_idx, f) in network.faces.iter().enumerate() {
        let i = f.left_cell;
        let j = f.right_cell;
        let phi_i = network.cells[i].porosity;
        let phi_j = network.cells[j].porosity;
        let phi_f = 0.5 * (phi_i + phi_j);
        let d_f = 0.5 * (d_cell[i] + d_cell[j]);

        let adv_flux = if f.adv_velocity_m_s >= 0.0 {
            f.area_m2 * f.adv_velocity_m_s * phi_i * theta_cur[i]
        } else {
            f.area_m2 * f.adv_velocity_m_s * phi_j * theta_cur[j]
        };
        let dtheta = theta_cur[i] - theta_cur[j];
        let cond = f.area_m2 * phi_f / f.distance_m;
        let diff_flux = cond * d_f * dtheta;
        let q_f = adv_flux + diff_flux;

        if let Some(ff) = face_flux_out.as_deref_mut() {
            ff[f_idx] = q_f;
        }
        if let Some(r) = res.as_deref_mut() {
            r[i] += q_f;
            r[j] -= q_f;
        }
        if need_tol {
            let q_abs = q_f.abs();
            let cancel = adv_flux.abs() + cond * d_f * (theta_cur[i].abs() + theta_cur[j].abs());
            cell_flux_mag[i] += q_abs;
            cell_flux_mag[j] += q_abs;
            cell_cancel_mag[i] += cancel;
            cell_cancel_mag[j] += cancel;
        }
        if let Some(mat) = jac.as_deref_mut() {
            let dq_di = cond * (d_f + 0.5 * dd_cell[i] * dtheta)
                + if f.adv_velocity_m_s >= 0.0 {
                    f.area_m2 * f.adv_velocity_m_s * phi_i
                } else {
                    0.0
                };
            let dq_dj = cond * (-d_f + 0.5 * dd_cell[j] * dtheta)
                + if f.adv_velocity_m_s < 0.0 {
                    f.area_m2 * f.adv_velocity_m_s * phi_j
                } else {
                    0.0
                };
            mat.add(i, i, dq_di);
            mat.add(i, j, dq_dj);
            mat.add(j, i, -dq_di);
            mat.add(j, j, -dq_dj);
        }
    }

    // External boundaries (flux positive boundary -> cell).
    for (b_idx, b) in network.boundaries.iter().enumerate() {
        let i = b.cell;
        let phi_i = network.cells[i].porosity;
        match &b.kind {
            BoundaryKind::ZeroFluxNeumann => {
                if let Some(bf) = boundary_flux_out.as_deref_mut() {
                    bf[b_idx] = 0.0;
                }
            }
            BoundaryKind::DirichletReservoir { theta: theta_b, .. } => {
                let (d_b, _) = diffusivity_and_deriv::<M>(cfg, *theta_b, temperature_k[i])?;
                let d_f = 0.5 * (d_b + d_cell[i]);
                let adv_flux = if b.adv_velocity_m_s >= 0.0 {
                    b.area_m2 * b.adv_velocity_m_s * phi_i * (*theta_b)
                } else {
                    b.area_m2 * b.adv_velocity_m_s * phi_i * theta_cur[i]
                };
                let dtheta = *theta_b - theta_cur[i];
                let cond = b.area_m2 * phi_i / b.half_distance_m;
                let diff_flux = cond * d_f * dtheta;
                let q_b = adv_flux + diff_flux;
                if let Some(bf) = boundary_flux_out.as_deref_mut() {
                    bf[b_idx] = q_b;
                }
                if let Some(r) = res.as_deref_mut() {
                    r[i] -= q_b;
                }
                if need_tol {
                    let cancel = adv_flux.abs() + cond * d_f * (theta_b.abs() + theta_cur[i].abs());
                    cell_flux_mag[i] += q_b.abs();
                    cell_cancel_mag[i] += cancel;
                }
                if let Some(mat) = jac.as_deref_mut() {
                    let dq_di = cond * (-d_f + 0.5 * dd_cell[i] * dtheta)
                        + if b.adv_velocity_m_s < 0.0 {
                            b.area_m2 * b.adv_velocity_m_s * phi_i
                        } else {
                            0.0
                        };
                    mat.add(i, i, -dq_di);
                }
            }
        }
    }

    // Kirchhoff junctions.
    let mut arm_cursor = 0usize;
    for v_idx in 0..n_junc {
        let jspec = &network.junctions[v_idx];
        let v_dof = n_cells + v_idx;
        let t_v = jspec
            .arms
            .iter()
            .map(|a| temperature_k[a.cell])
            .sum::<f64>()
            / (jspec.arms.len() as f64);
        let (d_v, dd_v) = diffusivity_and_deriv::<M>(cfg, theta_junc[v_idx], t_v)?;

        for a in &jspec.arms {
            let i = a.cell;
            let phi_i = network.cells[i].porosity;
            let phi_v = jspec.porosity;
            let phi_a = 0.5 * (phi_i + phi_v);
            let d_a = 0.5 * (d_cell[i] + d_v);

            let adv_flux = if a.adv_velocity_m_s >= 0.0 {
                a.area_m2 * a.adv_velocity_m_s * phi_i * theta_cur[i]
            } else {
                a.area_m2 * a.adv_velocity_m_s * phi_v * theta_junc[v_idx]
            };
            let dtheta = theta_cur[i] - theta_junc[v_idx];
            let cond = a.area_m2 * phi_a / a.half_distance_m;
            let diff_flux = cond * d_a * dtheta;
            let q_a = adv_flux + diff_flux;

            if let Some(jf) = junc_arm_flux_out.as_deref_mut() {
                jf[arm_cursor] = q_a;
            }
            arm_cursor += 1;

            if let Some(r) = res.as_deref_mut() {
                r[i] += q_a;
                r[v_dof] -= q_a;
            }
            if need_tol {
                let q_abs = q_a.abs();
                let cancel =
                    adv_flux.abs() + cond * d_a * (theta_cur[i].abs() + theta_junc[v_idx].abs());
                cell_flux_mag[i] += q_abs;
                cell_cancel_mag[i] += cancel;
                junc_flux_sum[v_idx] += q_abs;
                junc_flux_max[v_idx] = junc_flux_max[v_idx].max(q_abs);
                junc_cancel_sum[v_idx] += cancel;
            }
            if let Some(mat) = jac.as_deref_mut() {
                let dq_di = cond * (d_a + 0.5 * dd_cell[i] * dtheta)
                    + if a.adv_velocity_m_s >= 0.0 {
                        a.area_m2 * a.adv_velocity_m_s * phi_i
                    } else {
                        0.0
                    };
                let dq_dv = cond * (-d_a + 0.5 * dd_v * dtheta)
                    + if a.adv_velocity_m_s < 0.0 {
                        a.area_m2 * a.adv_velocity_m_s * phi_v
                    } else {
                        0.0
                    };
                mat.add(i, i, dq_di);
                mat.add(i, v_dof, dq_dv);
                mat.add(v_dof, i, -dq_di);
                mat.add(v_dof, v_dof, -dq_dv);
            }
        }

        if let Some(mat) = jac.as_deref_mut()
            && mat.diag_abs(v_dof) <= 1.0e-30
        {
            mat.add(v_dof, v_dof, cfg.junction_reg);
            if let Some(r) = res.as_deref_mut() {
                r[v_dof] += cfg.junction_reg * theta_junc[v_idx];
            }
        }
    }

    if let Some(tol_out) = row_tol_out.as_deref_mut() {
        for i in 0..n_cells {
            let base_scale = cell_vp_over_dt[i].max(cell_flux_mag[i]);
            let cancel_scale = cell_vp_over_dt[i].max(cell_cancel_mag[i]);
            tol_out[i] = (0.05 * cfg.residual_tol * base_scale)
                .max(64.0 * f64::EPSILON * cancel_scale)
                .max(1.0e-30 * cell_vp_over_dt[i]);
        }
        for v_idx in 0..n_junc {
            let v_dof = n_cells + v_idx;
            tol_out[v_dof] = (0.05 * cfg.residual_tol * junc_flux_max[v_idx].max(cfg.junction_reg))
                .max(64.0 * f64::EPSILON * junc_flux_sum[v_idx])
                .max(8.0 * f64::EPSILON * junc_cancel_sum[v_idx]);
        }
    }

    let (max_raw, max_scaled) = match (res.as_deref(), row_tol_out.as_deref()) {
        (Some(r), Some(t)) => {
            let mut raw = 0.0_f64;
            let mut scaled = 0.0_f64;
            for (&rv, &tv) in r.iter().zip(t.iter()) {
                let abs_r = rv.abs();
                raw = raw.max(abs_r);
                scaled = scaled.max(abs_r / tv);
            }
            (raw, scaled)
        }
        (Some(r), None) => {
            let raw = r.iter().fold(0.0_f64, |acc, &v| acc.max(v.abs()));
            (raw, 0.0)
        }
        _ => (0.0, 0.0),
    };
    Ok((max_raw, max_scaled))
}

/// Perform one M-matrix Picard linear step solving for `(theta_next, theta_junc_next)`
/// with diffusivities and evaporation factors frozen at `(theta_cur, theta_junc)`.
#[allow(clippy::too_many_arguments)]
fn picard_step<M: DetMath>(
    network: &TransportNetwork,
    cfg: &CapillaryConfig,
    dt_s: f64,
    theta_prev: &[f64],
    theta_cur: &[f64],
    theta_junc: &[f64],
    temperature_k: &[f64],
    rh: &[f64],
    q_inj_s_inv: &[f64],
) -> Result<(Vec<f64>, Vec<f64>), TransportError> {
    let n_cells = network.cells.len();
    let n_junc = network.junctions.len();
    let n_total = n_cells + n_junc;

    let mut d_cell = Vec::with_capacity(n_cells);
    for i in 0..n_cells {
        let (d, _) = diffusivity_and_deriv::<M>(cfg, theta_cur[i], temperature_k[i])?;
        d_cell.push(d);
    }

    let mut sys = LinearSystem::new(network);
    let mut rhs = vec![0.0; n_total];

    for i in 0..n_cells {
        let vp = network.cells[i].pore_volume_m3();
        let (r_evap, _, _) =
            evap_factor_val_deriv::<M>(cfg, theta_cur[i], temperature_k[i], rh[i])?;
        sys.add(i, i, vp * (1.0 / dt_s + r_evap));
        rhs[i] += vp * (theta_prev[i] / dt_s + q_inj_s_inv[i]);
    }

    for f in &network.faces {
        let i = f.left_cell;
        let j = f.right_cell;
        let phi_i = network.cells[i].porosity;
        let phi_j = network.cells[j].porosity;
        let phi_f = 0.5 * (phi_i + phi_j);
        let d_f = 0.5 * (d_cell[i] + d_cell[j]);
        let cond = f.area_m2 * d_f * phi_f / f.distance_m;
        let c_ij = cond + f.area_m2 * (-f.adv_velocity_m_s).max(0.0) * phi_j;
        let c_ji = cond + f.area_m2 * f.adv_velocity_m_s.max(0.0) * phi_i;
        sys.add(i, i, c_ji);
        sys.add(i, j, -c_ij);
        sys.add(j, j, c_ij);
        sys.add(j, i, -c_ji);
    }

    for b in &network.boundaries {
        let i = b.cell;
        let phi_i = network.cells[i].porosity;
        if let BoundaryKind::DirichletReservoir { theta: theta_b, .. } = &b.kind {
            let (d_b, _) = diffusivity_and_deriv::<M>(cfg, *theta_b, temperature_k[i])?;
            let d_f = 0.5 * (d_b + d_cell[i]);
            let cond = b.area_m2 * d_f * phi_i / b.half_distance_m;
            let in_rate = cond + b.area_m2 * b.adv_velocity_m_s.max(0.0) * phi_i;
            let out_rate = cond + b.area_m2 * (-b.adv_velocity_m_s).max(0.0) * phi_i;
            sys.add(i, i, out_rate);
            rhs[i] += in_rate * (*theta_b);
        }
    }

    for (v_idx, jspec) in network.junctions.iter().enumerate() {
        let v_dof = n_cells + v_idx;
        let t_v = jspec
            .arms
            .iter()
            .map(|a| temperature_k[a.cell])
            .sum::<f64>()
            / (jspec.arms.len() as f64);
        let (d_v, _) = diffusivity_and_deriv::<M>(cfg, theta_junc[v_idx], t_v)?;
        for a in &jspec.arms {
            let i = a.cell;
            let phi_i = network.cells[i].porosity;
            let phi_v = jspec.porosity;
            let phi_a = 0.5 * (phi_i + phi_v);
            let d_a = 0.5 * (d_cell[i] + d_v);
            let cond = a.area_m2 * d_a * phi_a / a.half_distance_m;
            let c_iv = cond + a.area_m2 * (-a.adv_velocity_m_s).max(0.0) * phi_v;
            let c_vi = cond + a.area_m2 * a.adv_velocity_m_s.max(0.0) * phi_i;
            sys.add(i, i, c_vi);
            sys.add(i, v_dof, -c_iv);
            sys.add(v_dof, v_dof, c_iv);
            sys.add(v_dof, i, -c_vi);
        }
        if sys.diag_abs(v_dof) <= 1.0e-30 {
            sys.add(v_dof, v_dof, cfg.junction_reg);
        }
    }

    let sol = sys.solve(&rhs)?;
    let mut th_next = sol[..n_cells].to_vec();
    let mut j_next = sol[n_cells..].to_vec();
    for v in &mut th_next {
        if *v < 0.0 && *v > -1.0e-15 {
            *v = 0.0;
        }
    }
    for v in &mut j_next {
        if *v < 0.0 && *v > -1.0e-15 {
            *v = 0.0;
        }
    }
    Ok((th_next, j_next))
}

/// Solve one implicit capillary time step (`step_idx`) with M-matrix Picard
/// warm-start followed by exact-Jacobian Newton polish to `residual_tol`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn step_capillary<M: DetMath, C: FnMut(usize) -> ControlFlow<()>>(
    network: &TransportNetwork,
    cfg: &CapillaryConfig,
    step_idx: usize,
    dt_s: f64,
    theta_prev: &[f64],
    theta_junc_guess: &[f64],
    temperature_k: &[f64],
    rh: &[f64],
    q_inj_s_inv: &[f64],
    mut cancel: C,
) -> Result<CapillaryStepResult, TransportError> {
    network.validate()?;
    cfg.validate()?;
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return Err(TransportError::InvalidParameter {
            detail: "dt_s must be finite and > 0",
        });
    }
    let n_cells = network.cells.len();
    let n_junc = network.junctions.len();
    if theta_prev.len() != n_cells {
        return Err(TransportError::DimensionMismatch {
            expected: n_cells,
            got: theta_prev.len(),
        });
    }
    if theta_junc_guess.len() != n_junc {
        return Err(TransportError::DimensionMismatch {
            expected: n_junc,
            got: theta_junc_guess.len(),
        });
    }
    if temperature_k.len() != n_cells {
        return Err(TransportError::DimensionMismatch {
            expected: n_cells,
            got: temperature_k.len(),
        });
    }
    if rh.len() != n_cells {
        return Err(TransportError::DimensionMismatch {
            expected: n_cells,
            got: rh.len(),
        });
    }
    if q_inj_s_inv.len() != n_cells {
        return Err(TransportError::DimensionMismatch {
            expected: n_cells,
            got: q_inj_s_inv.len(),
        });
    }
    for i in 0..n_cells {
        if !theta_prev[i].is_finite() || theta_prev[i] < 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "theta_prev must be finite and >= 0",
            });
        }
        if !rh[i].is_finite() || rh[i] < 0.0 || rh[i] > 1.0 {
            return Err(TransportError::InvalidParameter {
                detail: "rh must be in [0, 1]",
            });
        }
        if !q_inj_s_inv[i].is_finite() || q_inj_s_inv[i] < 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "q_inj_s_inv must be finite and >= 0",
            });
        }
    }
    for b in &network.boundaries {
        if let BoundaryKind::DirichletReservoir { theta, .. } = b.kind
            && theta > cfg.theta_sat * (1.0 + 1.0e-9)
        {
            return Err(TransportError::Oversaturated {
                cell: b.cell,
                theta,
                theta_sat: cfg.theta_sat,
            });
        }
    }
    if cancel(step_idx).is_break() {
        return Err(TransportError::Cancelled);
    }

    let n_total = n_cells + n_junc;
    let mut theta_cur = theta_prev.to_vec();
    let mut theta_junc = theta_junc_guess.to_vec();
    let mut res = vec![0.0; n_total];
    let mut row_tol = vec![0.0; n_total];

    let (mut cur_res, mut cur_scaled) = eval_capillary_residual::<M>(
        network,
        cfg,
        dt_s,
        theta_prev,
        &theta_cur,
        &theta_junc,
        temperature_k,
        rh,
        q_inj_s_inv,
        Some(&mut res),
        Some(&mut row_tol),
        None,
        None,
        None,
        None,
    )?;

    let mut picard_iters = 0usize;
    let mut newton_iters = 0usize;

    // Phase 1: M-matrix Picard warm-start.
    for _ in 0..cfg.picard_max_iters {
        if cur_scaled <= 1.0 {
            break;
        }
        if cancel(step_idx).is_break() {
            return Err(TransportError::Cancelled);
        }
        let (next_c, next_j) = picard_step::<M>(
            network,
            cfg,
            dt_s,
            theta_prev,
            &theta_cur,
            &theta_junc,
            temperature_k,
            rh,
            q_inj_s_inv,
        )?;
        picard_iters += 1;
        theta_cur = next_c;
        theta_junc = next_j;
        (cur_res, cur_scaled) = eval_capillary_residual::<M>(
            network,
            cfg,
            dt_s,
            theta_prev,
            &theta_cur,
            &theta_junc,
            temperature_k,
            rh,
            q_inj_s_inv,
            Some(&mut res),
            Some(&mut row_tol),
            None,
            None,
            None,
            None,
        )?;
    }

    // Phase 2: Exact-Jacobian Newton polish with non-negative backtracking & Picard fallback.
    let mut trial_res = vec![0.0; n_total];
    let mut trial_tol = vec![0.0; n_total];
    for _ in 0..cfg.newton_max_iters {
        if cur_scaled <= 1.0 {
            break;
        }
        if cancel(step_idx).is_break() {
            return Err(TransportError::Cancelled);
        }
        let mut jac = LinearSystem::new(network);
        (cur_res, cur_scaled) = eval_capillary_residual::<M>(
            network,
            cfg,
            dt_s,
            theta_prev,
            &theta_cur,
            &theta_junc,
            temperature_k,
            rh,
            q_inj_s_inv,
            Some(&mut res),
            Some(&mut row_tol),
            Some(&mut jac),
            None,
            None,
            None,
        )?;
        if cur_scaled <= 1.0 {
            break;
        }
        let neg_res: Vec<f64> = res.iter().map(|&v| -v).collect();
        let delta = jac.solve(&neg_res)?;

        let mut accepted = false;
        let mut alpha = 1.0;
        for _ in 0..16 {
            let mut cand_c = Vec::with_capacity(n_cells);
            let mut cand_j = Vec::with_capacity(n_junc);
            let mut nonneg_ok = true;
            for i in 0..n_cells {
                let v = theta_cur[i] + alpha * delta[i];
                if v < -1.0e-15 {
                    nonneg_ok = false;
                    break;
                }
                cand_c.push(v.max(0.0));
            }
            if nonneg_ok {
                for v_idx in 0..n_junc {
                    let v = theta_junc[v_idx] + alpha * delta[n_cells + v_idx];
                    if v < -1.0e-15 {
                        nonneg_ok = false;
                        break;
                    }
                    cand_j.push(v.max(0.0));
                }
            }
            if nonneg_ok {
                let (cand_raw, cand_scaled) = eval_capillary_residual::<M>(
                    network,
                    cfg,
                    dt_s,
                    theta_prev,
                    &cand_c,
                    &cand_j,
                    temperature_k,
                    rh,
                    q_inj_s_inv,
                    Some(&mut trial_res),
                    Some(&mut trial_tol),
                    None,
                    None,
                    None,
                    None,
                )?;
                if cand_scaled <= 1.0 || cand_scaled < cur_scaled {
                    theta_cur = cand_c;
                    theta_junc = cand_j;
                    cur_res = cand_raw;
                    cur_scaled = cand_scaled;
                    newton_iters += 1;
                    accepted = true;
                    break;
                }
            }
            alpha *= 0.5;
        }

        if !accepted {
            // Fall back to one M-matrix Picard step to advance the sharp front safely.
            let (next_c, next_j) = picard_step::<M>(
                network,
                cfg,
                dt_s,
                theta_prev,
                &theta_cur,
                &theta_junc,
                temperature_k,
                rh,
                q_inj_s_inv,
            )?;
            picard_iters += 1;
            theta_cur = next_c;
            theta_junc = next_j;
            (cur_res, cur_scaled) = eval_capillary_residual::<M>(
                network,
                cfg,
                dt_s,
                theta_prev,
                &theta_cur,
                &theta_junc,
                temperature_k,
                rh,
                q_inj_s_inv,
                Some(&mut res),
                Some(&mut row_tol),
                None,
                None,
                None,
                None,
            )?;
        }
    }

    if cur_scaled > 1.0 {
        return Err(TransportError::NonlinearDidNotConverge {
            step: step_idx,
            residual: cur_res,
        });
    }

    // Fail-closed oversaturation check (never clamp silently).
    for (i, &th) in theta_cur.iter().enumerate() {
        if th > cfg.theta_sat * (1.0 + 1.0e-9) {
            return Err(TransportError::Oversaturated {
                cell: i,
                theta: th,
                theta_sat: cfg.theta_sat,
            });
        }
    }

    let n_arms: usize = network.junctions.iter().map(|j| j.arms.len()).sum();
    let mut face_flux_m3_s = vec![0.0; network.faces.len()];
    let mut boundary_flux_m3_s = vec![0.0; network.boundaries.len()];
    let mut junction_arm_flux_m3_s = vec![0.0; n_arms];

    eval_capillary_residual::<M>(
        network,
        cfg,
        dt_s,
        theta_prev,
        &theta_cur,
        &theta_junc,
        temperature_k,
        rh,
        q_inj_s_inv,
        None,
        None,
        None,
        Some(&mut face_flux_m3_s),
        Some(&mut boundary_flux_m3_s),
        Some(&mut junction_arm_flux_m3_s),
    )?;

    Ok(CapillaryStepResult {
        theta_next: theta_cur,
        junction_theta_next: theta_junc,
        face_flux_m3_s,
        boundary_flux_m3_s,
        junction_arm_flux_m3_s,
        picard_iters,
        newton_iters,
    })
}

/// Assemble the converged capillary Jacobian `J = dF/dtheta` and solve `J^T mu = adj_theta`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_capillary_jacobian_transpose<M: DetMath>(
    network: &TransportNetwork,
    cfg: &CapillaryConfig,
    dt_s: f64,
    theta_prev: &[f64],
    theta_next: &[f64],
    theta_junc_next: &[f64],
    temperature_k: &[f64],
    rh: &[f64],
    q_inj_s_inv: &[f64],
    adj_rhs: &[f64],
) -> Result<Vec<f64>, TransportError> {
    let mut jac = LinearSystem::new(network);
    eval_capillary_residual::<M>(
        network,
        cfg,
        dt_s,
        theta_prev,
        theta_next,
        theta_junc_next,
        temperature_k,
        rh,
        q_inj_s_inv,
        None,
        None,
        Some(&mut jac),
        None,
        None,
        None,
    )?;
    jac.solve_transpose(adj_rhs)
}
