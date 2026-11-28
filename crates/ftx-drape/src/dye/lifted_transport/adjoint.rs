//! Exact discrete reverse-mode adjoint (VJP) for coupled unsaturated capillary
//! wicking, conserved-mass solute transport, competitive fixation, and shrinkage.
//!
//! Provenance: lifted from `/data/projects/frankensim/crates/fs-transport/src/kernel/adjoint.rs`
//! (`FS-K07`, workspace snapshot `2026-11-28`, golden FNV64 `0xf77b_f0a3_2521_f79f`), with one
//! local adjoint fix: competitive fixation VJP evaluates the exact right-hand derivative
//! `dc_fix/dm_star = 1 - exp(-r_k * sigma)` whenever `r_k > 0` (including `m_star == 0`, so
//! box-constrained inverse dyeing starting from undyed yarn `u = 0` receives nonzero gradients
//! while preserving the pinned golden digests bit-for-bit).

use core::ops::ControlFlow;

use super::capillary::{CapillaryConfig, solve_capillary_jacobian_transpose};
use super::solute_sorption::{
    ShrinkageModel, SoluteSorptionConfig, TransportInputs, TransportOutput, assemble_solute_system,
    boundary_cap_flux_deriv, internal_cap_flux_derivs, junction_arm_cap_flux_derivs,
    quintic_percolation,
};
use super::{
    BoundaryKind, CarrierCouplingMode, DetMath, TransportError, TransportNetwork, arrhenius_rate,
};

/// Reverse-mode adjoint seeds on final simulation outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct AdjointSeeds {
    /// Seed `dL / d(theta_final)` (`n_cells`).
    pub adj_theta_final: Vec<f64>,
    /// Seed `dL / d(m_final)` (`n_cells * n_species`).
    pub adj_m_final: Vec<f64>,
    /// Seed `dL / d(c_fix_final)` (`n_cells * n_species`).
    pub adj_c_fix_final: Vec<f64>,
    /// Seed `dL / d(c_dry_fix)` (`n_cells * n_species`).
    pub adj_c_dry_fix: Vec<f64>,
    /// Seed `dL / d(ds_dry_m)` (`n_cells`).
    pub adj_ds_dry: Vec<f64>,
    /// Seed `dL / d(eps_shrink)` (`n_cells`).
    pub adj_eps_shrink: Vec<f64>,
}

impl AdjointSeeds {
    /// Allocate zeroed seeds for `n_cells` and `n_species`.
    #[must_use]
    pub fn zeros(n_cells: usize, n_species: usize) -> Self {
        let cs = n_cells * n_species;
        Self {
            adj_theta_final: vec![0.0; n_cells],
            adj_m_final: vec![0.0; cs],
            adj_c_fix_final: vec![0.0; cs],
            adj_c_dry_fix: vec![0.0; cs],
            adj_ds_dry: vec![0.0; n_cells],
            adj_eps_shrink: vec![0.0; n_cells],
        }
    }
}

/// Exact discrete reverse-mode VJP sensitivities with respect to inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct TransportAdjoint {
    /// Sensitivity `dL / d(u_init)` (`n_cells * n_species`).
    pub adj_u_init: Vec<f64>,
    /// Sensitivity `dL / d(u_step)` (`n_steps x (n_cells * n_species)`).
    pub adj_u_step: Vec<Vec<f64>>,
    /// Sensitivity `dL / d(theta_base_init)` (`n_cells`).
    pub adj_theta_base_init: Vec<f64>,
    /// Sensitivity `dL / d(q_base_step)` (`n_steps x n_cells`).
    pub adj_q_base_step: Vec<Vec<f64>>,
    /// Sensitivity `dL / d(m_base_init)` (`n_cells * n_species`).
    pub adj_m_base_init: Vec<f64>,
    /// Sensitivity `dL / d(c_fix_init)` (`n_cells * n_species`).
    pub adj_c_fix_init: Vec<f64>,
}

/// Compute exact discrete reverse-mode VJP through saved forward checkpoints
/// in `O((N_cells + N_junctions) * N_species * N_steps)`.
#[allow(clippy::too_many_lines)]
pub fn vjp_transport<M: DetMath, C: FnMut(usize) -> ControlFlow<()>>(
    network: &TransportNetwork,
    cap_cfg: &CapillaryConfig,
    sol_cfg: &SoluteSorptionConfig,
    inputs: &TransportInputs,
    output: &TransportOutput,
    seeds: &AdjointSeeds,
    mut cancel: C,
) -> Result<TransportAdjoint, TransportError> {
    network.validate()?;
    cap_cfg.validate()?;
    sol_cfg.validate(cap_cfg.theta_sat)?;
    inputs.validate(network, cap_cfg, sol_cfg)?;

    let n_cells = network.cells.len();
    let n_junc = network.junctions.len();
    let n_sp = sol_cfg.n_species;
    let n_steps = inputs.dt_steps_s.len();
    let cs = n_cells * n_sp;

    // Validate seed dimensions.
    if seeds.adj_theta_final.len() != n_cells
        || seeds.adj_ds_dry.len() != n_cells
        || seeds.adj_eps_shrink.len() != n_cells
    {
        return Err(TransportError::DimensionMismatch {
            expected: n_cells,
            got: seeds.adj_theta_final.len(),
        });
    }
    if seeds.adj_m_final.len() != cs
        || seeds.adj_c_fix_final.len() != cs
        || seeds.adj_c_dry_fix.len() != cs
    {
        return Err(TransportError::DimensionMismatch {
            expected: cs,
            got: seeds.adj_m_final.len(),
        });
    }
    for (slice, context) in [
        (&seeds.adj_theta_final, "AdjointSeeds::adj_theta_final"),
        (&seeds.adj_ds_dry, "AdjointSeeds::adj_ds_dry"),
        (&seeds.adj_eps_shrink, "AdjointSeeds::adj_eps_shrink"),
        (&seeds.adj_m_final, "AdjointSeeds::adj_m_final"),
        (&seeds.adj_c_fix_final, "AdjointSeeds::adj_c_fix_final"),
        (&seeds.adj_c_dry_fix, "AdjointSeeds::adj_c_dry_fix"),
    ] {
        if slice.iter().any(|v| !v.is_finite()) {
            return Err(TransportError::NonFiniteInput { context });
        }
    }

    // Validate checkpoint shapes.
    let ckpt = &output.checkpoints;
    if ckpt.theta_hist.len() != n_steps + 1
        || ckpt.m_hist.len() != n_steps + 1
        || ckpt.c_fix_hist.len() != n_steps + 1
        || ckpt.junction_theta_hist.len() != n_steps
        || ckpt.q_inj_hist.len() != n_steps
        || ckpt.m_star_hist.len() != n_steps
        || ckpt.junction_m_star_hist.len() != n_steps
        || ckpt.sigma_hist.len() != n_steps
        || ckpt.cap_face_flux_hist.len() != n_steps
        || ckpt.cap_boundary_flux_hist.len() != n_steps
        || ckpt.cap_junc_arm_flux_hist.len() != n_steps
    {
        return Err(TransportError::MissingCheckpoint);
    }

    let mut adj_theta_hist = vec![vec![0.0; n_cells]; n_steps + 1];
    let mut adj_m = seeds.adj_m_final.clone();
    let mut adj_c_fix = seeds.adj_c_fix_final.clone();
    let mut adj_u_step = vec![vec![0.0; cs]; n_steps];
    let mut adj_q_base_step = vec![vec![0.0; n_cells]; n_steps];

    // 1. Reverse pass through concentration densification & drying shrinkage.
    let mut adj_eps = seeds.adj_eps_shrink.clone();
    for i in 0..n_cells {
        let scale = 1.0 - output.eps_shrink[i];
        adj_eps[i] -= network.cells[i].length_m * seeds.adj_ds_dry[i];
        for k in 0..n_sp {
            let idx = i * n_sp + k;
            adj_c_fix[idx] += seeds.adj_c_dry_fix[idx] / scale;
            adj_eps[i] += seeds.adj_c_dry_fix[idx] * output.c_fix_final[idx] / (scale * scale);
        }
        adj_theta_hist[n_steps][i] += seeds.adj_theta_final[i];
    }

    match sol_cfg.shrinkage {
        ShrinkageModel::Uniform(_) => {}
        ShrinkageModel::FinalSaturation { max_shrinkage } => {
            for i in 0..n_cells {
                let th_f = ckpt.theta_hist[n_steps][i];
                if th_f > 0.0 && th_f < cap_cfg.theta_sat {
                    adj_theta_hist[n_steps][i] += adj_eps[i] * (-max_shrinkage / cap_cfg.theta_sat);
                }
            }
        }
        ShrinkageModel::PeakSaturationExact { max_shrinkage } => {
            for i in 0..n_cells {
                let mut n_peak = 0usize;
                let mut peak = ckpt.theta_hist[0][i];
                for (n, row) in ckpt.theta_hist.iter().enumerate() {
                    if row[i] > peak {
                        peak = row[i];
                        n_peak = n;
                    }
                }
                let th_f = ckpt.theta_hist[n_steps][i];
                let raw_frac = (peak - th_f) / cap_cfg.theta_sat;
                if raw_frac > 0.0 && raw_frac < 1.0 {
                    let s = adj_eps[i] * (max_shrinkage / cap_cfg.theta_sat);
                    adj_theta_hist[n_peak][i] += s;
                    adj_theta_hist[n_steps][i] -= s;
                }
            }
        }
        ShrinkageModel::PeakSaturationLse {
            max_shrinkage,
            beta,
        } => {
            let delta_reg = 1.0e-6 * cap_cfg.theta_sat;
            let n_inv = 1.0 / ((n_steps + 1) as f64);
            for i in 0..n_cells {
                let mut m_max = 0.0_f64;
                for row in &ckpt.theta_hist {
                    m_max = m_max.max(row[i]);
                }
                let mut sum_exp = 0.0;
                for row in &ckpt.theta_hist {
                    sum_exp += M::exp(beta * (row[i] - m_max));
                }
                let theta_peak_lse = m_max + M::ln(sum_exp * n_inv) / beta;
                let th_f = ckpt.theta_hist[n_steps][i];
                let diff = theta_peak_lse - th_f;
                let r_diff = M::sqrt(diff * diff + delta_reg * delta_reg);
                let smooth_pos = 0.5 * (diff + r_diff - delta_reg);
                let frac = smooth_pos / cap_cfg.theta_sat;
                if frac > 0.0 && frac < 1.0 {
                    let d_eps_d_diff =
                        (max_shrinkage / cap_cfg.theta_sat) * 0.5 * (1.0 + diff / r_diff);
                    let adj_diff = adj_eps[i] * d_eps_d_diff;
                    adj_theta_hist[n_steps][i] -= adj_diff;
                    for (n, row) in ckpt.theta_hist.iter().enumerate() {
                        let w_n = M::exp(beta * (row[i] - m_max)) / sum_exp;
                        adj_theta_hist[n][i] += adj_diff * w_n;
                    }
                }
            }
        }
    }

    // 2. Reverse time-step loop.
    for step_idx in (0..n_steps).rev() {
        if cancel(step_idx).is_break() {
            return Err(TransportError::Cancelled);
        }
        let dt_s = inputs.dt_steps_s[step_idx];
        let theta_prev = &ckpt.theta_hist[step_idx];
        let theta_next = &ckpt.theta_hist[step_idx + 1];
        let junc_theta_next = &ckpt.junction_theta_hist[step_idx];
        let q_inj = &ckpt.q_inj_hist[step_idx];
        let m_prev = &ckpt.m_hist[step_idx];
        let m_star = &ckpt.m_star_hist[step_idx];
        let junc_m_star = &ckpt.junction_m_star_hist[step_idx];
        let sigma = &ckpt.sigma_hist[step_idx];
        let c_fix_prev = &ckpt.c_fix_hist[step_idx];
        let cap_face_flux = &ckpt.cap_face_flux_hist[step_idx];
        let cap_boundary_flux = &ckpt.cap_boundary_flux_hist[step_idx];
        let cap_junc_arm_flux = &ckpt.cap_junc_arm_flux_hist[step_idx];
        let temp_k = &inputs.temperature_step_k[step_idx];
        let rh = &inputs.rh_step[step_idx];

        let mut adj_theta_step = adj_theta_hist[step_idx + 1].clone();
        let mut adj_junc_step = vec![0.0; n_junc];
        let mut adj_m_star = vec![0.0; cs];
        let mut adj_m_prev = vec![0.0; cs];
        let mut adj_c_fix_prev = vec![0.0; cs];

        // 2a. Competitive fixation scalar IFT per cell.
        let inv_s_max = 1.0 / sol_cfg.s_max;
        let mut k_t = vec![0.0; n_sp];
        let mut rates = vec![0.0; n_sp];
        for i in 0..n_cells {
            let (chi, dchi) =
                quintic_percolation(theta_next[i], sol_cfg.theta_irr, sol_cfg.theta_perc);
            for k in 0..n_sp {
                k_t[k] = arrhenius_rate::<M>(
                    sol_cfg.k_fix_ref_s_inv[k],
                    sol_cfg.ea_fix_j_mol[k],
                    temp_k[i],
                    sol_cfg.t_ref_k,
                )?;
                rates[k] = k_t[k] * chi;
            }
            let start = i * n_sp;
            let s0: f64 = c_fix_prev[start..start + n_sp].iter().sum();
            let rem_cap = sol_cfg.s_max - s0;
            if rem_cap <= 0.0 || rates.iter().all(|&r| r <= 0.0) {
                for k in 0..n_sp {
                    adj_m_star[start + k] += adj_m[start + k];
                    adj_c_fix_prev[start + k] += adj_c_fix[start + k];
                }
                continue;
            }

            let sig = sigma[i];
            let mut d_sorbed_sum = 0.0;
            let mut adj_sig = 0.0;
            let mut adj_rates = vec![0.0; n_sp];
            for k in 0..n_sp {
                let rk = rates[k];
                let mk = m_star[start + k];
                if rk > 0.0 {
                    let x = -rk * sig;
                    let exp_x = M::exp(x);
                    let one_m_exp = -M::expm1(x);
                    adj_m_star[start + k] +=
                        adj_m[start + k] * exp_x + adj_c_fix[start + k] * one_m_exp;
                    adj_c_fix_prev[start + k] += adj_c_fix[start + k];
                    let diff_adj = adj_c_fix[start + k] - adj_m[start + k];
                    adj_rates[k] += diff_adj * mk * sig * exp_x;
                    adj_sig += diff_adj * mk * rk * exp_x;
                    d_sorbed_sum += mk * rk * exp_x;
                } else {
                    adj_m_star[start + k] += adj_m[start + k];
                    adj_c_fix_prev[start + k] += adj_c_fix[start + k];
                }
            }
            let h_prime = 1.0 + dt_s * inv_s_max * d_sorbed_sum;
            let lam_sig = adj_sig / h_prime;
            let scale_dt_s = dt_s * inv_s_max;
            for k in 0..n_sp {
                let rk = rates[k];
                let mk = m_star[start + k];
                adj_c_fix_prev[start + k] -= lam_sig * scale_dt_s;
                if rk > 0.0 {
                    let x = -rk * sig;
                    let exp_x = M::exp(x);
                    let one_m_exp = -M::expm1(x);
                    adj_m_star[start + k] -= lam_sig * scale_dt_s * one_m_exp;
                    adj_rates[k] -= lam_sig * scale_dt_s * mk * sig * exp_x;
                }
                adj_theta_step[i] += adj_rates[k] * k_t[k] * dchi;
            }
        }

        // 2b. Solute advection-diffusion transpose solve B_k^T nu_k = adj_m_star_k
        // and exact flux sensitivity wrt (theta_next, junc_theta_next).
        let eps_th = sol_cfg.eps_theta;
        for k in 0..n_sp {
            let mut m_prev_k = Vec::with_capacity(n_cells);
            let mut u_step_k = Vec::with_capacity(n_cells);
            let mut adj_rhs_k = vec![0.0; n_cells + n_junc];
            for i in 0..n_cells {
                m_prev_k.push(m_prev[i * n_sp + k]);
                u_step_k.push(inputs.u_step[step_idx][i * n_sp + k]);
                adj_rhs_k[i] = adj_m_star[i * n_sp + k];
            }
            if adj_rhs_k.iter().all(|&v| v == 0.0) {
                continue;
            }
            let (sys_k, _) = assemble_solute_system(
                network,
                sol_cfg,
                k,
                dt_s,
                theta_next,
                junc_theta_next,
                cap_face_flux,
                cap_boundary_flux,
                cap_junc_arm_flux,
                &m_prev_k,
                &u_step_k,
                cap_cfg.junction_reg,
            );
            let nu_k = sys_k.solve_transpose(&adj_rhs_k)?;

            for i in 0..n_cells {
                let v_bulk = network.cells[i].bulk_volume_m3();
                adj_m_prev[i * n_sp + k] += (v_bulk / dt_s) * nu_k[i];
                adj_u_step[step_idx][i * n_sp + k] += v_bulk * nu_k[i];
            }

            let rf = sol_cfg.rf_retardation[k];
            let d_k = sol_cfg.diffusivity_m2_s[k];

            // Internal faces: sensitivity of F_{f,k} wrt theta_i, theta_j.
            for (f_idx, f) in network.faces.iter().enumerate() {
                let i = f.left_cell;
                let j = f.right_cell;
                let dnu = nu_k[i] - nu_k[j];
                if dnu == 0.0 {
                    continue;
                }
                let phi_i = network.cells[i].porosity;
                let phi_j = network.cells[j].porosity;
                let wi = phi_i * theta_next[i];
                let wj = phi_j * theta_next[j];
                let wi_reg = wi.max(eps_th);
                let wj_reg = wj.max(eps_th);
                let mi = m_star[i * n_sp + k];
                let mj = m_star[j * n_sp + k];
                let q_f = cap_face_flux[f_idx];
                let (dq_di, dq_dj) =
                    internal_cap_flux_derivs::<M>(network, cap_cfg, f_idx, theta_next, temp_k)?;

                // Advective part.
                let (dadv_di, dadv_dj) = if q_f >= 0.0 {
                    let factor = rf * mi / wi_reg;
                    let f_adv = factor * q_f;
                    let dw_term = if wi > eps_th {
                        -f_adv * (phi_i / wi_reg)
                    } else {
                        0.0
                    };
                    (factor * dq_di + dw_term, factor * dq_dj)
                } else {
                    let factor = rf * mj / wj_reg;
                    let f_adv = factor * q_f;
                    let dw_term = if wj > eps_th {
                        -f_adv * (phi_j / wj_reg)
                    } else {
                        0.0
                    };
                    (factor * dq_di, factor * dq_dj + dw_term)
                };

                // Diffusive part.
                let sum_w = wi + wj;
                let s_ij = sum_w.max(eps_th);
                let wf = (2.0 * wi * wj) / s_ij;
                let dwf_dwi = (2.0 * wj) / s_ij - if sum_w > eps_th { wf / s_ij } else { 0.0 };
                let dwf_dwj = (2.0 * wi) / s_ij - if sum_w > eps_th { wf / s_ij } else { 0.0 };
                let ci = mi / wi_reg;
                let cj = mj / wj_reg;
                let dci_dwi = if wi > eps_th { -ci / wi_reg } else { 0.0 };
                let dcj_dwj = if wj > eps_th { -cj / wj_reg } else { 0.0 };
                let diff_pref = f.area_m2 * d_k / f.distance_m;
                let ddiff_di = diff_pref * phi_i * (dwf_dwi * (ci - cj) + wf * dci_dwi);
                let ddiff_dj = diff_pref * phi_j * (dwf_dwj * (ci - cj) - wf * dcj_dwj);

                adj_theta_step[i] -= dnu * (dadv_di + ddiff_di);
                adj_theta_step[j] -= dnu * (dadv_dj + ddiff_dj);
            }

            // Boundary faces: contribution to residual is -F_{b,k} on cell i.
            for (b_idx, b) in network.boundaries.iter().enumerate() {
                let i = b.cell;
                if nu_k[i] == 0.0 {
                    continue;
                }
                if let BoundaryKind::DirichletReservoir {
                    theta: theta_b,
                    species_conc,
                } = &b.kind
                {
                    let c_b = species_conc[k];
                    let phi_i = network.cells[i].porosity;
                    let wi = phi_i * theta_next[i];
                    let wb = phi_i * (*theta_b);
                    let wi_reg = wi.max(eps_th);
                    let mi = m_star[i * n_sp + k];
                    let q_b = cap_boundary_flux[b_idx];
                    let dq_di =
                        boundary_cap_flux_deriv::<M>(network, cap_cfg, b_idx, theta_next, temp_k)?;

                    let dadv_di = if q_b >= 0.0 {
                        rf * c_b * dq_di
                    } else {
                        let factor = rf * mi / wi_reg;
                        let f_adv = factor * q_b;
                        let dw_term = if wi > eps_th {
                            -f_adv * (phi_i / wi_reg)
                        } else {
                            0.0
                        };
                        factor * dq_di + dw_term
                    };

                    let sum_w = wb + wi;
                    let s_bi = sum_w.max(eps_th);
                    let wf = (2.0 * wb * wi) / s_bi;
                    let dwf_dwi = (2.0 * wb) / s_bi - if sum_w > eps_th { wf / s_bi } else { 0.0 };
                    let ci = mi / wi_reg;
                    let dci_dwi = if wi > eps_th { -ci / wi_reg } else { 0.0 };
                    let diff_pref = b.area_m2 * d_k / b.half_distance_m;
                    let ddiff_di = diff_pref * phi_i * (dwf_dwi * (c_b - ci) - wf * dci_dwi);

                    // +nu_k[i] * dF_{b,k}/dtheta_i because residual has -F_{b,k}.
                    adj_theta_step[i] += nu_k[i] * (dadv_di + ddiff_di);
                }
            }

            // Junction arms: contribution to residual is +(nu_i - nu_{N+v}) * F_{a,k}.
            let mut arm_cursor = 0usize;
            for (v_idx, jspec) in network.junctions.iter().enumerate() {
                let v_dof = n_cells + v_idx;
                for (a_local_idx, a) in jspec.arms.iter().enumerate() {
                    let i = a.cell;
                    let dnu = nu_k[i] - nu_k[v_dof];
                    let q_a = cap_junc_arm_flux[arm_cursor];
                    arm_cursor += 1;
                    if dnu == 0.0 {
                        continue;
                    }
                    let phi_i = network.cells[i].porosity;
                    let phi_v = jspec.porosity;
                    let wi = phi_i * theta_next[i];
                    let wv = phi_v * junc_theta_next[v_idx];
                    let wi_reg = wi.max(eps_th);
                    let wv_reg = wv.max(eps_th);
                    let mi = m_star[i * n_sp + k];
                    let mv = junc_m_star[v_idx * n_sp + k];
                    let (dq_di, dq_dv) = junction_arm_cap_flux_derivs::<M>(
                        network,
                        cap_cfg,
                        v_idx,
                        a_local_idx,
                        theta_next,
                        junc_theta_next,
                        temp_k,
                    )?;

                    let (dadv_di, dadv_dv) = if q_a >= 0.0 {
                        let factor = rf * mi / wi_reg;
                        let f_adv = factor * q_a;
                        let dw_term = if wi > eps_th {
                            -f_adv * (phi_i / wi_reg)
                        } else {
                            0.0
                        };
                        (factor * dq_di + dw_term, factor * dq_dv)
                    } else {
                        let factor = rf * mv / wv_reg;
                        let f_adv = factor * q_a;
                        let dw_term = if wv > eps_th {
                            -f_adv * (phi_v / wv_reg)
                        } else {
                            0.0
                        };
                        (factor * dq_di, factor * dq_dv + dw_term)
                    };

                    let sum_w = wi + wv;
                    let s_iv = sum_w.max(eps_th);
                    let wf = (2.0 * wi * wv) / s_iv;
                    let dwf_dwi = (2.0 * wv) / s_iv - if sum_w > eps_th { wf / s_iv } else { 0.0 };
                    let dwf_dwv = (2.0 * wi) / s_iv - if sum_w > eps_th { wf / s_iv } else { 0.0 };
                    let ci = mi / wi_reg;
                    let cv = mv / wv_reg;
                    let dci_dwi = if wi > eps_th { -ci / wi_reg } else { 0.0 };
                    let dcv_dwv = if wv > eps_th { -cv / wv_reg } else { 0.0 };
                    let diff_pref = a.area_m2 * d_k / a.half_distance_m;
                    let ddiff_di = diff_pref * phi_i * (dwf_dwi * (ci - cv) + wf * dci_dwi);
                    let ddiff_dv = diff_pref * phi_v * (dwf_dwv * (ci - cv) - wf * dcv_dwv);

                    adj_theta_step[i] -= dnu * (dadv_di + ddiff_di);
                    adj_junc_step[v_idx] -= dnu * (dadv_dv + ddiff_dv);
                }
            }
        }

        // 2c. Capillary nonlinear IFT transpose solve J^T mu = adj_theta_step.
        let need_cap_adj =
            adj_theta_step.iter().any(|&v| v != 0.0) || adj_junc_step.iter().any(|&v| v != 0.0);
        if need_cap_adj {
            let mut adj_rhs_cap = Vec::with_capacity(n_cells + n_junc);
            adj_rhs_cap.extend_from_slice(&adj_theta_step);
            adj_rhs_cap.extend_from_slice(&adj_junc_step);
            let mu = solve_capillary_jacobian_transpose::<M>(
                network,
                cap_cfg,
                dt_s,
                theta_prev,
                theta_next,
                junc_theta_next,
                temp_k,
                rh,
                q_inj,
                &adj_rhs_cap,
            )?;
            for i in 0..n_cells {
                let vp = network.cells[i].pore_volume_m3();
                adj_theta_hist[step_idx][i] += (vp / dt_s) * mu[i];
                adj_q_base_step[step_idx][i] += vp * mu[i];
            }
            if let CarrierCouplingMode::DoseCoupledDropVolume { alpha_per_species } =
                &inputs.coupling
            {
                for i in 0..n_cells {
                    let v_bulk = network.cells[i].bulk_volume_m3();
                    for (k, &ak) in alpha_per_species.iter().enumerate() {
                        adj_u_step[step_idx][i * n_sp + k] += ak * v_bulk * mu[i];
                    }
                }
            }
        }

        adj_m = adj_m_prev;
        adj_c_fix = adj_c_fix_prev;
    }

    // 3. Initial condition sensitivities.
    let mut adj_u_init = adj_m.clone();
    if let CarrierCouplingMode::DoseCoupledDropVolume { alpha_per_species } = &inputs.coupling {
        for i in 0..n_cells {
            let inv_phi = 1.0 / network.cells[i].porosity;
            let th0_bar = adj_theta_hist[0][i];
            for (k, &ak) in alpha_per_species.iter().enumerate() {
                adj_u_init[i * n_sp + k] += (ak * inv_phi) * th0_bar;
            }
        }
    }

    Ok(TransportAdjoint {
        adj_u_init,
        adj_u_step,
        adj_theta_base_init: adj_theta_hist[0].clone(),
        adj_q_base_step,
        adj_m_base_init: adj_m,
        adj_c_fix_init: adj_c_fix,
    })
}
