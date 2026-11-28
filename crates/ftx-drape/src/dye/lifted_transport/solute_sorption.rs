//! Conserved-mass multi-species solute transport, capillary Darcy advection,
//! `C^2` quintic percolation mobility, warped-time competitive fixation,
//! thermal dwell integration, and mass-conserving drying shrinkage.
//!
//! Provenance: lifted verbatim from `/data/projects/frankensim/crates/fs-transport/src/kernel/solute_sorption.rs`
//! (`FS-K07`, workspace snapshot `2026-11-28`, golden FNV64 `0xf77b_f0a3_2521_f79f`).

use core::ops::ControlFlow;

use super::capillary::{
    CapillaryConfig, CapillaryStepResult, LinearSystem, diffusivity_and_deriv, step_capillary,
};
use super::{
    BoundaryKind, CarrierCouplingMode, DetMath, TransportError, TransportNetwork, arrhenius_rate,
};

/// Drying shrinkage law coupled to moisture saturation history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShrinkageModel {
    /// Constant uniform linear shrinkage fraction `eps in [0, 0.95]`.
    Uniform(f64),
    /// Linear in final moisture deficit: `max_shrinkage * (1 - theta_final / theta_sat)`.
    FinalSaturation {
        /// Maximum linear shrinkage strain at complete dryness (`[0, 0.95]`).
        max_shrinkage: f64,
    },
    /// Exact peak-to-final saturation drop:
    /// `max_shrinkage * max(max_n theta^n - theta_final, 0) / theta_sat`.
    PeakSaturationExact {
        /// Maximum linear shrinkage strain (`[0, 0.95]`).
        max_shrinkage: f64,
    },
    /// Smooth `C^infty` LogSumExp approximation of peak-to-final saturation drop.
    PeakSaturationLse {
        /// Maximum linear shrinkage strain (`[0, 0.95]`).
        max_shrinkage: f64,
        /// LogSumExp sharpness parameter `beta > 0`.
        beta: f64,
    },
}

/// Configuration for multi-species solute transport, sorption/fixation, and shrinkage.
#[derive(Clone, Debug, PartialEq)]
pub struct SoluteSorptionConfig {
    /// Number of transported chemical species (`>= 1`).
    pub n_species: usize,
    /// Chromatographic retardation/mobility factor `R_{f,k} > 0` per species.
    pub rf_retardation: Vec<f64>,
    /// Molecular diffusivity `D_k >= 0` (`m^2/s`) per species.
    pub diffusivity_m2_s: Vec<f64>,
    /// Reference fixation rate `k_{fix,k}(T_ref) >= 0` (`s^-1`) per species.
    pub k_fix_ref_s_inv: Vec<f64>,
    /// Fixation Arrhenius activation energy (`J/mol`) per species.
    pub ea_fix_j_mol: Vec<f64>,
    /// Reference temperature `T_ref` (`K`, `> 0`).
    pub t_ref_k: f64,
    /// Total sorbent capacity `S_max > 0` (`mol/m^3_bulk`).
    pub s_max: f64,
    /// Irreducible saturation below which fixation mobility vanishes (`theta_irr >= 0`).
    pub theta_irr: f64,
    /// Percolation saturation above which fixation mobility reaches `1.0` (`theta_perc > theta_irr`).
    pub theta_perc: f64,
    /// Positive saturation floor `eps_theta > 0` regularizing dry interstitial velocity.
    pub eps_theta: f64,
    /// Threshold temperature (`K`) for linear thermal dwell accumulation.
    pub thermal_threshold_k: f64,
    /// Arrhenius activation energy (`J/mol`) for equivalent-time dwell integral.
    pub ea_dwell_j_mol: f64,
    /// Moisture-induced drying shrinkage model.
    pub shrinkage: ShrinkageModel,
}

impl SoluteSorptionConfig {
    /// Validate all species-level and physical configuration parameters against `theta_sat`.
    #[allow(clippy::too_many_lines)]
    pub fn validate(&self, theta_sat: f64) -> Result<(), TransportError> {
        if self.n_species == 0 {
            return Err(TransportError::InvalidParameter {
                detail: "n_species must be >= 1",
            });
        }
        for (len, label) in [
            (self.rf_retardation.len(), "rf_retardation"),
            (self.diffusivity_m2_s.len(), "diffusivity_m2_s"),
            (self.k_fix_ref_s_inv.len(), "k_fix_ref_s_inv"),
            (self.ea_fix_j_mol.len(), "ea_fix_j_mol"),
        ] {
            let _ = label;
            if len != self.n_species {
                return Err(TransportError::DimensionMismatch {
                    expected: self.n_species,
                    got: len,
                });
            }
        }
        for k in 0..self.n_species {
            if !self.rf_retardation[k].is_finite() || self.rf_retardation[k] <= 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "rf_retardation must be finite and > 0",
                });
            }
            if !self.diffusivity_m2_s[k].is_finite() || self.diffusivity_m2_s[k] < 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "diffusivity_m2_s must be finite and >= 0",
                });
            }
            if !self.k_fix_ref_s_inv[k].is_finite() || self.k_fix_ref_s_inv[k] < 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "k_fix_ref_s_inv must be finite and >= 0",
                });
            }
            if !self.ea_fix_j_mol[k].is_finite() {
                return Err(TransportError::NonFiniteInput {
                    context: "ea_fix_j_mol",
                });
            }
        }
        if !self.t_ref_k.is_finite() || self.t_ref_k <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "t_ref_k must be finite and > 0",
            });
        }
        if !self.s_max.is_finite() || self.s_max <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "s_max must be finite and > 0",
            });
        }
        if !self.theta_irr.is_finite()
            || !self.theta_perc.is_finite()
            || self.theta_irr < 0.0
            || self.theta_irr >= self.theta_perc
            || self.theta_perc > theta_sat + 1.0e-12
        {
            return Err(TransportError::InvalidParameter {
                detail: "require 0 <= theta_irr < theta_perc <= theta_sat",
            });
        }
        if !self.eps_theta.is_finite() || self.eps_theta <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "eps_theta must be finite and > 0",
            });
        }
        if !self.thermal_threshold_k.is_finite() || !self.ea_dwell_j_mol.is_finite() {
            return Err(TransportError::NonFiniteInput {
                context: "thermal_threshold_k / ea_dwell_j_mol",
            });
        }
        match self.shrinkage {
            ShrinkageModel::Uniform(eps) => {
                if !eps.is_finite() || !(0.0..=0.95).contains(&eps) {
                    return Err(TransportError::InvalidParameter {
                        detail: "uniform shrinkage must be in [0, 0.95]",
                    });
                }
            }
            ShrinkageModel::FinalSaturation { max_shrinkage }
            | ShrinkageModel::PeakSaturationExact { max_shrinkage } => {
                if !max_shrinkage.is_finite() || !(0.0..=0.95).contains(&max_shrinkage) {
                    return Err(TransportError::InvalidParameter {
                        detail: "max_shrinkage must be in [0, 0.95]",
                    });
                }
            }
            ShrinkageModel::PeakSaturationLse {
                max_shrinkage,
                beta,
            } => {
                if !max_shrinkage.is_finite() || !(0.0..=0.95).contains(&max_shrinkage) {
                    return Err(TransportError::InvalidParameter {
                        detail: "max_shrinkage must be in [0, 0.95]",
                    });
                }
                if !beta.is_finite() || beta <= 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "PeakSaturationLse beta must be finite and > 0",
                    });
                }
            }
        }
        Ok(())
    }
}

/// Complete multi-step forward problem inputs (all strict SI).
#[derive(Clone, Debug, PartialEq)]
pub struct TransportInputs {
    /// Time step sizes `Delta t_n > 0` (`s`), length `n_steps`.
    pub dt_steps_s: Vec<f64>,
    /// Base initial liquid saturation `theta_base^0 >= 0`, length `n_cells`.
    pub theta_base_init: Vec<f64>,
    /// Base pore-volume liquid injection rate `q_base^n >= 0` (`s^-1`), `n_steps x n_cells`.
    pub q_base_step: Vec<Vec<f64>>,
    /// Base initial mobile solute mass `M_{base,i,k}^0 >= 0` (`mol/m^3_bulk`),
    /// flattened row-major `cell * n_species + k`.
    pub m_base_init: Vec<f64>,
    /// Initial sorbed/fixed solute concentration `c_{fix,i,k}^0 >= 0` (`mol/m^3_bulk`),
    /// flattened row-major `cell * n_species + k`.
    pub c_fix_init: Vec<f64>,
    /// Initial solute dose `u_{init,i,k} >= 0` (`mol/m^3_bulk`),
    /// flattened row-major `cell * n_species + k`.
    pub u_init: Vec<f64>,
    /// Per-step solute injection rate `u_{step,i,k}^n >= 0` (`mol/(m^3_bulk * s)`),
    /// `n_steps x (n_cells * n_species)`.
    pub u_step: Vec<Vec<f64>>,
    /// Cell temperatures (`K`, `> 0`), `n_steps x n_cells`.
    pub temperature_step_k: Vec<Vec<f64>>,
    /// Cell relative humidities (`[0, 1]`), `n_steps x n_cells`.
    pub rh_step: Vec<Vec<f64>>,
    /// Carrier coupling mode linking `u` to liquid saturation/injection.
    pub coupling: CarrierCouplingMode,
}

impl TransportInputs {
    /// Validate all input array dimensions, finiteness, and physical bounds.
    #[allow(clippy::too_many_lines)]
    pub fn validate(
        &self,
        network: &TransportNetwork,
        cap_cfg: &CapillaryConfig,
        sol_cfg: &SoluteSorptionConfig,
    ) -> Result<(), TransportError> {
        let n_cells = network.cells.len();
        let n_sp = sol_cfg.n_species;
        let n_steps = self.dt_steps_s.len();
        let cs = n_cells * n_sp;

        for b in &network.boundaries {
            if let BoundaryKind::DirichletReservoir {
                theta,
                species_conc,
            } = &b.kind
            {
                if *theta > cap_cfg.theta_sat * (1.0 + 1.0e-9) {
                    return Err(TransportError::Oversaturated {
                        cell: b.cell,
                        theta: *theta,
                        theta_sat: cap_cfg.theta_sat,
                    });
                }
                if species_conc.len() != n_sp {
                    return Err(TransportError::DimensionMismatch {
                        expected: n_sp,
                        got: species_conc.len(),
                    });
                }
            }
        }

        if let CarrierCouplingMode::DoseCoupledDropVolume { alpha_per_species } = &self.coupling {
            if alpha_per_species.len() != n_sp {
                return Err(TransportError::DimensionMismatch {
                    expected: n_sp,
                    got: alpha_per_species.len(),
                });
            }
            for &a in alpha_per_species {
                if !a.is_finite() || a < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "alpha_per_species must be finite and >= 0",
                    });
                }
            }
        }

        if self.theta_base_init.len() != n_cells {
            return Err(TransportError::DimensionMismatch {
                expected: n_cells,
                got: self.theta_base_init.len(),
            });
        }
        for (len, expected) in [
            (self.m_base_init.len(), cs),
            (self.c_fix_init.len(), cs),
            (self.u_init.len(), cs),
        ] {
            if len != expected {
                return Err(TransportError::DimensionMismatch { expected, got: len });
            }
        }

        for (i, &th) in self.theta_base_init.iter().enumerate() {
            if !th.is_finite() || th < 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "theta_base_init must be finite and >= 0",
                });
            }
            if th > cap_cfg.theta_sat * (1.0 + 1.0e-9) {
                return Err(TransportError::Oversaturated {
                    cell: i,
                    theta: th,
                    theta_sat: cap_cfg.theta_sat,
                });
            }
        }
        for i in 0..n_cells {
            let mut sum_fix = 0.0;
            for k in 0..n_sp {
                let idx = i * n_sp + k;
                if !self.m_base_init[idx].is_finite() || self.m_base_init[idx] < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "m_base_init must be finite and >= 0",
                    });
                }
                if !self.c_fix_init[idx].is_finite() || self.c_fix_init[idx] < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "c_fix_init must be finite and >= 0",
                    });
                }
                if !self.u_init[idx].is_finite() || self.u_init[idx] < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "u_init must be finite and >= 0",
                    });
                }
                sum_fix += self.c_fix_init[idx];
            }
            if sum_fix > sol_cfg.s_max * (1.0 + 1.0e-12) {
                return Err(TransportError::InvalidParameter {
                    detail: "initial fixed species sum exceeds s_max",
                });
            }
        }

        for (len, label) in [
            (self.q_base_step.len(), "q_base_step"),
            (self.u_step.len(), "u_step"),
            (self.temperature_step_k.len(), "temperature_step_k"),
            (self.rh_step.len(), "rh_step"),
        ] {
            let _ = label;
            if len != n_steps {
                return Err(TransportError::DimensionMismatch {
                    expected: n_steps,
                    got: len,
                });
            }
        }

        for n in 0..n_steps {
            let dt = self.dt_steps_s[n];
            if !dt.is_finite() || dt <= 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "each dt_steps_s must be finite and > 0",
                });
            }
            if self.q_base_step[n].len() != n_cells {
                return Err(TransportError::DimensionMismatch {
                    expected: n_cells,
                    got: self.q_base_step[n].len(),
                });
            }
            if self.temperature_step_k[n].len() != n_cells {
                return Err(TransportError::DimensionMismatch {
                    expected: n_cells,
                    got: self.temperature_step_k[n].len(),
                });
            }
            if self.rh_step[n].len() != n_cells {
                return Err(TransportError::DimensionMismatch {
                    expected: n_cells,
                    got: self.rh_step[n].len(),
                });
            }
            if self.u_step[n].len() != cs {
                return Err(TransportError::DimensionMismatch {
                    expected: cs,
                    got: self.u_step[n].len(),
                });
            }
            for i in 0..n_cells {
                if !self.q_base_step[n][i].is_finite() || self.q_base_step[n][i] < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "q_base_step must be finite and >= 0",
                    });
                }
                if !self.temperature_step_k[n][i].is_finite()
                    || self.temperature_step_k[n][i] <= 0.0
                {
                    return Err(TransportError::InvalidParameter {
                        detail: "temperature_step_k must be finite and > 0",
                    });
                }
                if !self.rh_step[n][i].is_finite()
                    || self.rh_step[n][i] < 0.0
                    || self.rh_step[n][i] > 1.0
                {
                    return Err(TransportError::InvalidParameter {
                        detail: "rh_step must be in [0, 1]",
                    });
                }
            }
            for &u in &self.u_step[n] {
                if !u.is_finite() || u < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "u_step must be finite and >= 0",
                    });
                }
            }
        }
        Ok(())
    }
}

/// Forward trajectory checkpoints stored for `O(N_cells * N_steps)` reverse-mode VJP.
#[derive(Clone, Debug, PartialEq)]
pub struct TransportCheckpoints {
    /// Cell saturations `theta^0 .. theta^{n_steps}` (`(n_steps + 1) x n_cells`).
    pub theta_hist: Vec<Vec<f64>>,
    /// Junction saturations `theta_v^{n+1}` (`n_steps x n_junctions`).
    pub junction_theta_hist: Vec<Vec<f64>>,
    /// Effective pore liquid injection rates `q_inj^n` (`n_steps x n_cells`).
    pub q_inj_hist: Vec<Vec<f64>>,
    /// Mobile solute masses `M^0 .. M^{n_steps}` (`(n_steps + 1) x (n_cells * n_species)`).
    pub m_hist: Vec<Vec<f64>>,
    /// Post-advection-diffusion, pre-fixation mobile solute masses `M^{*,n}` (`n_steps x (n_cells * n_species)`).
    pub m_star_hist: Vec<Vec<f64>>,
    /// Post-advection-diffusion junction mobile solute masses `M_v^{*,n}` (`n_steps x (n_junctions * n_species)`).
    pub junction_m_star_hist: Vec<Vec<f64>>,
    /// Competitive fixation warped-time roots `sigma_i^{*,n}` (`n_steps x n_cells`).
    pub sigma_hist: Vec<Vec<f64>>,
    /// Fixed solute concentrations `c_fix^0 .. c_fix^{n_steps}` (`(n_steps + 1) x (n_cells * n_species)`).
    pub c_fix_hist: Vec<Vec<f64>>,
    /// Converged capillary internal face fluxes (`n_steps x n_faces`).
    pub cap_face_flux_hist: Vec<Vec<f64>>,
    /// Converged capillary boundary fluxes (`n_steps x n_boundaries`).
    pub cap_boundary_flux_hist: Vec<Vec<f64>>,
    /// Converged capillary junction arm fluxes (`n_steps x n_arms`).
    pub cap_junc_arm_flux_hist: Vec<Vec<f64>>,
}

/// Complete coupled forward transport simulation result.
#[derive(Clone, Debug, PartialEq)]
pub struct TransportOutput {
    /// Final cell saturations `theta^{n_steps}`.
    pub theta_final: Vec<f64>,
    /// Final mobile solute mass `M_k^{n_steps}` (`mol/m^3_bulk`), row-major `cell * n_species + k`.
    pub m_final: Vec<f64>,
    /// Final fixed solute concentration `c_k^{fix}` (`mol/m^3_bulk`), row-major `cell * n_species + k`.
    pub c_fix_final: Vec<f64>,
    /// Shrinkage-densified dry fixed concentration `c_dry^{fix} = c^{fix} / (1 - eps_shrink)`.
    pub c_dry_fix: Vec<f64>,
    /// Dry cell lengths `ds_dry = length_m * (1 - eps_shrink)` (`m`).
    pub ds_dry_m: Vec<f64>,
    /// Linear drying shrinkage strain `eps_shrink in [0, 0.95]` per cell.
    pub eps_shrink: Vec<f64>,
    /// Linear thermal dwell integral `sum_n dt_n * max(T - T_thresh, 0)` (`K * s`) per cell.
    pub thermal_dwell_k_s: Vec<f64>,
    /// Arrhenius equivalent thermal dwell time (`s`) per cell.
    pub arrhenius_dwell_s: Vec<f64>,
    /// Cumulative Picard iterations across all time steps.
    pub total_picard_iters: usize,
    /// Cumulative Newton polish iterations across all time steps.
    pub total_newton_iters: usize,
    /// Saved checkpoints for discrete reverse-mode VJP.
    pub checkpoints: TransportCheckpoints,
}

/// Smooth `C^2` quintic Hermite percolation mobility `chi_mob(theta)` and derivative `dchi/dtheta`.
#[inline]
pub(crate) fn quintic_percolation(theta: f64, theta_irr: f64, theta_perc: f64) -> (f64, f64) {
    if theta <= theta_irr {
        return (0.0, 0.0);
    }
    if theta >= theta_perc {
        return (1.0, 0.0);
    }
    let span = theta_perc - theta_irr;
    let t = (theta - theta_irr) / span;
    let t2 = t * t;
    let t3 = t2 * t;
    let chi = t3 * (10.0 - 15.0 * t + 6.0 * t2);
    let one_m_t = 1.0 - t;
    let dchi = 30.0 * t2 * (one_m_t * one_m_t) / span;
    (chi, dchi)
}

/// Solve the scalar competitive fixation root `H(sigma*) = 0` for one cell and
/// return `(sigma_star, m_next, c_fix_next)`.
pub(crate) fn solve_competitive_fixation_cell<M: DetMath>(
    dt_s: f64,
    s_max: f64,
    m_star: &[f64],
    c_fix_prev: &[f64],
    rates: &[f64],
) -> (f64, Vec<f64>, Vec<f64>) {
    let m_sp = m_star.len();
    let s0: f64 = c_fix_prev.iter().sum();
    let rem_cap = (s_max - s0).max(0.0);
    if rem_cap <= 0.0 || dt_s <= 0.0 || rates.iter().all(|&r| r <= 0.0) {
        return (0.0, m_star.to_vec(), c_fix_prev.to_vec());
    }

    let inv_s_max = 1.0 / s_max;
    let sigma_hi = dt_s * (rem_cap * inv_s_max);
    let mut lo = 0.0;
    let mut hi = sigma_hi;
    let mut sigma = sigma_hi;

    for _ in 0..64 {
        let mut sorbed_sum = 0.0;
        let mut d_sorbed_sum = 0.0;
        for k in 0..m_sp {
            let rk = rates[k];
            let mk = m_star[k];
            if rk > 0.0 && mk > 0.0 {
                let x = -rk * sigma;
                let one_m_exp = -M::expm1(x);
                let exp_x = M::exp(x);
                sorbed_sum += mk * one_m_exp;
                d_sorbed_sum += mk * rk * exp_x;
            }
        }
        let h_val = sigma - dt_s * inv_s_max * (rem_cap - sorbed_sum);
        if h_val.abs() <= 1.0e-15 * dt_s.max(1.0) {
            break;
        }
        if h_val < 0.0 {
            lo = sigma;
        } else {
            hi = sigma;
        }
        let h_prime = 1.0 + dt_s * inv_s_max * d_sorbed_sum;
        let newton = sigma - h_val / h_prime;
        let next = if newton > lo && newton < hi {
            newton
        } else {
            0.5 * (lo + hi)
        };
        if (next - sigma).abs() <= 1.0e-14 * (1.0 + sigma) {
            sigma = next;
            break;
        }
        sigma = next;
    }

    let mut m_next = Vec::with_capacity(m_sp);
    let mut c_fix_next = Vec::with_capacity(m_sp);
    for k in 0..m_sp {
        let rk = rates[k];
        let mk = m_star[k];
        if rk > 0.0 && mk > 0.0 {
            let x = -rk * sigma;
            let exp_x = M::exp(x);
            let dm = -mk * M::expm1(x);
            m_next.push((mk * exp_x).max(0.0));
            c_fix_next.push((c_fix_prev[k] + dm).max(0.0));
        } else {
            m_next.push(mk);
            c_fix_next.push(c_fix_prev[k]);
        }
    }
    (sigma, m_next, c_fix_next)
}

/// Assemble the linear conserved-mass solute transport operator `B_k(theta^{n+1})`
/// and RHS vector for species `k`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn assemble_solute_system(
    network: &TransportNetwork,
    sol_cfg: &SoluteSorptionConfig,
    species_idx: usize,
    dt_s: f64,
    theta_next: &[f64],
    junc_theta_next: &[f64],
    cap_face_flux: &[f64],
    cap_boundary_flux: &[f64],
    cap_junc_arm_flux: &[f64],
    m_prev_species: &[f64],
    u_step_species: &[f64],
    junction_reg: f64,
) -> (LinearSystem, Vec<f64>) {
    let n_cells = network.cells.len();
    let n_junc = network.junctions.len();
    let n_total = n_cells + n_junc;
    let rf = sol_cfg.rf_retardation[species_idx];
    let d_k = sol_cfg.diffusivity_m2_s[species_idx];
    let eps_th = sol_cfg.eps_theta;

    let mut sys = LinearSystem::new(network);
    let mut rhs = vec![0.0; n_total];

    for i in 0..n_cells {
        let v_bulk = network.cells[i].bulk_volume_m3();
        sys.add(i, i, v_bulk / dt_s);
        rhs[i] += v_bulk * (m_prev_species[i] / dt_s + u_step_species[i]);
    }

    // Internal faces.
    for (f_idx, f) in network.faces.iter().enumerate() {
        let i = f.left_cell;
        let j = f.right_cell;
        let wi = network.cells[i].porosity * theta_next[i];
        let wj = network.cells[j].porosity * theta_next[j];
        let wi_reg = wi.max(eps_th);
        let wj_reg = wj.max(eps_th);
        let q_f = cap_face_flux[f_idx];

        let wf = (2.0 * wi * wj) / (wi + wj).max(eps_th);
        let diff_cond = f.area_m2 * d_k * wf / f.distance_m;
        let diff_i = diff_cond / wi_reg;
        let diff_j = diff_cond / wj_reg;

        let (adv_i, adv_neg_j) = if q_f >= 0.0 {
            (rf * q_f / wi_reg, 0.0)
        } else {
            (0.0, rf * (-q_f) / wj_reg)
        };

        let c_ii = adv_i + diff_i;
        let c_jj = adv_neg_j + diff_j;
        sys.add(i, i, c_ii);
        sys.add(i, j, -c_jj);
        sys.add(j, j, c_jj);
        sys.add(j, i, -c_ii);
    }

    // Boundary faces.
    for (b_idx, b) in network.boundaries.iter().enumerate() {
        let i = b.cell;
        let phi_i = network.cells[i].porosity;
        if let BoundaryKind::DirichletReservoir {
            theta: theta_b,
            species_conc,
        } = &b.kind
        {
            let c_b = species_conc[species_idx];
            let wi = phi_i * theta_next[i];
            let wb = phi_i * (*theta_b);
            let wi_reg = wi.max(eps_th);
            let q_b = cap_boundary_flux[b_idx];

            let wf = (2.0 * wi * wb) / (wi + wb).max(eps_th);
            let diff_cond = b.area_m2 * d_k * wf / b.half_distance_m;
            let diff_out = diff_cond / wi_reg;

            if q_b >= 0.0 {
                // Inflow from reservoir: advective inflow goes to RHS.
                sys.add(i, i, diff_out);
                rhs[i] += (rf * q_b + diff_cond) * c_b;
            } else {
                // Outflow to reservoir: advective outflow goes to diagonal.
                let adv_out = rf * (-q_b) / wi_reg;
                sys.add(i, i, adv_out + diff_out);
                rhs[i] += diff_cond * c_b;
            }
        }
    }

    // Kirchhoff junctions.
    let mut arm_cursor = 0usize;
    for (v_idx, jspec) in network.junctions.iter().enumerate() {
        let v_dof = n_cells + v_idx;
        let wv = jspec.porosity * junc_theta_next[v_idx];
        let wv_reg = wv.max(eps_th);

        for a in &jspec.arms {
            let i = a.cell;
            let wi = network.cells[i].porosity * theta_next[i];
            let wi_reg = wi.max(eps_th);
            let q_a = cap_junc_arm_flux[arm_cursor];
            arm_cursor += 1;

            let wa = (2.0 * wi * wv) / (wi + wv).max(eps_th);
            let diff_cond = a.area_m2 * d_k * wa / a.half_distance_m;
            let diff_i = diff_cond / wi_reg;
            let diff_v = diff_cond / wv_reg;

            let (adv_i, adv_neg_v) = if q_a >= 0.0 {
                (rf * q_a / wi_reg, 0.0)
            } else {
                (0.0, rf * (-q_a) / wv_reg)
            };

            let c_ii = adv_i + diff_i;
            let c_vv = adv_neg_v + diff_v;
            sys.add(i, i, c_ii);
            sys.add(i, v_dof, -c_vv);
            sys.add(v_dof, v_dof, c_vv);
            sys.add(v_dof, i, -c_ii);
        }

        if sys.diag_abs(v_dof) <= 1.0e-30 {
            sys.add(v_dof, v_dof, junction_reg);
        }
    }

    (sys, rhs)
}

/// Evaluate drying shrinkage `eps_shrink` (and optional derivative wrt `theta_hist`)
/// for all cells.
pub(crate) fn compute_shrinkage<M: DetMath>(
    model: ShrinkageModel,
    theta_sat: f64,
    theta_hist: &[Vec<f64>],
) -> Result<Vec<f64>, TransportError> {
    let n_steps_p1 = theta_hist.len();
    if n_steps_p1 == 0 {
        return Err(TransportError::MissingCheckpoint);
    }
    let n_cells = theta_hist[0].len();
    let theta_final = &theta_hist[n_steps_p1 - 1];
    let mut eps = vec![0.0; n_cells];

    match model {
        ShrinkageModel::Uniform(u) => {
            eps.fill(u);
        }
        ShrinkageModel::FinalSaturation { max_shrinkage } => {
            for i in 0..n_cells {
                let deficit = (1.0 - theta_final[i] / theta_sat).clamp(0.0, 1.0);
                eps[i] = max_shrinkage * deficit;
            }
        }
        ShrinkageModel::PeakSaturationExact { max_shrinkage } => {
            for i in 0..n_cells {
                let mut peak = 0.0_f64;
                for row in theta_hist {
                    peak = peak.max(row[i]);
                }
                let drop = ((peak - theta_final[i]) / theta_sat).clamp(0.0, 1.0);
                eps[i] = max_shrinkage * drop;
            }
        }
        ShrinkageModel::PeakSaturationLse {
            max_shrinkage,
            beta,
        } => {
            let delta_reg = 1.0e-6 * theta_sat;
            let n_inv = 1.0 / (n_steps_p1 as f64);
            for i in 0..n_cells {
                let mut m_max = 0.0_f64;
                for row in theta_hist {
                    m_max = m_max.max(row[i]);
                }
                let mut sum_exp = 0.0;
                for row in theta_hist {
                    sum_exp += M::exp(beta * (row[i] - m_max));
                }
                let theta_peak_lse = m_max + M::ln(sum_exp * n_inv) / beta;
                let diff = theta_peak_lse - theta_final[i];
                let smooth_pos =
                    0.5 * (diff + M::sqrt(diff * diff + delta_reg * delta_reg) - delta_reg);
                let frac = (smooth_pos / theta_sat).clamp(0.0, 1.0);
                eps[i] = max_shrinkage * frac;
            }
        }
    }

    Ok(eps)
}

/// Run the full coupled capillary + conserved-mass solute + competitive sorption
/// + thermal dwell + drying shrinkage forward simulation.
#[allow(clippy::too_many_lines)]
pub fn run_transport<M: DetMath, C: FnMut(usize) -> ControlFlow<()>>(
    network: &TransportNetwork,
    cap_cfg: &CapillaryConfig,
    sol_cfg: &SoluteSorptionConfig,
    inputs: &TransportInputs,
    mut cancel: C,
) -> Result<TransportOutput, TransportError> {
    network.validate()?;
    cap_cfg.validate()?;
    sol_cfg.validate(cap_cfg.theta_sat)?;
    inputs.validate(network, cap_cfg, sol_cfg)?;

    let n_cells = network.cells.len();
    let n_junc = network.junctions.len();
    let n_sp = sol_cfg.n_species;
    let n_steps = inputs.dt_steps_s.len();
    let cs = n_cells * n_sp;

    let mut theta_cur = inputs.theta_base_init.clone();
    let mut m_cur = inputs.m_base_init.clone();
    for i in 0..n_cells {
        for k in 0..n_sp {
            let idx = i * n_sp + k;
            m_cur[idx] += inputs.u_init[idx];
        }
    }
    if let CarrierCouplingMode::DoseCoupledDropVolume { alpha_per_species } = &inputs.coupling {
        for i in 0..n_cells {
            let mut extra = 0.0;
            for (k, &ak) in alpha_per_species.iter().enumerate() {
                extra += ak * inputs.u_init[i * n_sp + k];
            }
            theta_cur[i] += extra / network.cells[i].porosity;
            if theta_cur[i] > cap_cfg.theta_sat * (1.0 + 1.0e-9) {
                return Err(TransportError::Oversaturated {
                    cell: i,
                    theta: theta_cur[i],
                    theta_sat: cap_cfg.theta_sat,
                });
            }
        }
    }
    let mut c_fix_cur = inputs.c_fix_init.clone();

    let mut theta_hist = Vec::with_capacity(n_steps + 1);
    theta_hist.push(theta_cur.clone());
    let mut junction_theta_hist = Vec::with_capacity(n_steps);
    let mut q_inj_hist = Vec::with_capacity(n_steps);
    let mut m_hist = Vec::with_capacity(n_steps + 1);
    m_hist.push(m_cur.clone());
    let mut m_star_hist = Vec::with_capacity(n_steps);
    let mut junction_m_star_hist = Vec::with_capacity(n_steps);
    let mut sigma_hist = Vec::with_capacity(n_steps);
    let mut c_fix_hist = Vec::with_capacity(n_steps + 1);
    c_fix_hist.push(c_fix_cur.clone());
    let mut cap_face_flux_hist = Vec::with_capacity(n_steps);
    let mut cap_boundary_flux_hist = Vec::with_capacity(n_steps);
    let mut cap_junc_arm_flux_hist = Vec::with_capacity(n_steps);

    let mut thermal_dwell_k_s = vec![0.0; n_cells];
    let mut arrhenius_dwell_s = vec![0.0; n_cells];
    let mut total_picard_iters = 0usize;
    let mut total_newton_iters = 0usize;
    let mut junc_guess = vec![0.0; n_junc];

    for step_idx in 0..n_steps {
        if cancel(step_idx).is_break() {
            return Err(TransportError::Cancelled);
        }
        let dt_s = inputs.dt_steps_s[step_idx];
        let temp_k = &inputs.temperature_step_k[step_idx];
        let rh = &inputs.rh_step[step_idx];

        let mut q_inj = inputs.q_base_step[step_idx].clone();
        if let CarrierCouplingMode::DoseCoupledDropVolume { alpha_per_species } = &inputs.coupling {
            for i in 0..n_cells {
                let mut extra = 0.0;
                for (k, &ak) in alpha_per_species.iter().enumerate() {
                    extra += ak * inputs.u_step[step_idx][i * n_sp + k];
                }
                q_inj[i] += extra / network.cells[i].porosity;
            }
        }

        // 1. Capillary saturation step.
        let cap_step: CapillaryStepResult = step_capillary::<M, _>(
            network,
            cap_cfg,
            step_idx,
            dt_s,
            &theta_cur,
            &junc_guess,
            temp_k,
            rh,
            &q_inj,
            &mut cancel,
        )?;
        total_picard_iters += cap_step.picard_iters;
        total_newton_iters += cap_step.newton_iters;
        junc_guess.clone_from(&cap_step.junction_theta_next);

        // 2. Conserved-mass multi-species solute advection-diffusion step.
        let mut m_star = vec![0.0; cs];
        let mut junc_m_star = vec![0.0; n_junc * n_sp];
        for k in 0..n_sp {
            let mut m_prev_k = Vec::with_capacity(n_cells);
            let mut u_step_k = Vec::with_capacity(n_cells);
            for i in 0..n_cells {
                m_prev_k.push(m_cur[i * n_sp + k]);
                u_step_k.push(inputs.u_step[step_idx][i * n_sp + k]);
            }
            let (sys_k, rhs_k) = assemble_solute_system(
                network,
                sol_cfg,
                k,
                dt_s,
                &cap_step.theta_next,
                &cap_step.junction_theta_next,
                &cap_step.face_flux_m3_s,
                &cap_step.boundary_flux_m3_s,
                &cap_step.junction_arm_flux_m3_s,
                &m_prev_k,
                &u_step_k,
                cap_cfg.junction_reg,
            );
            let sol_k = sys_k.solve(&rhs_k)?;
            for i in 0..n_cells {
                let v = sol_k[i];
                m_star[i * n_sp + k] = if v < 0.0 && v > -1.0e-15 {
                    0.0
                } else {
                    v.max(0.0)
                };
            }
            for v_idx in 0..n_junc {
                let v = sol_k[n_cells + v_idx];
                junc_m_star[v_idx * n_sp + k] = if v < 0.0 && v > -1.0e-15 {
                    0.0
                } else {
                    v.max(0.0)
                };
            }
        }

        // 3. Per-cell competitive fixation and thermal dwell accumulation.
        let mut m_next = vec![0.0; cs];
        let mut c_fix_next = vec![0.0; cs];
        let mut sigma_vec = vec![0.0; n_cells];
        let mut rates = vec![0.0; n_sp];

        for i in 0..n_cells {
            let (chi, _) = quintic_percolation(
                cap_step.theta_next[i],
                sol_cfg.theta_irr,
                sol_cfg.theta_perc,
            );
            for k in 0..n_sp {
                let k_t = arrhenius_rate::<M>(
                    sol_cfg.k_fix_ref_s_inv[k],
                    sol_cfg.ea_fix_j_mol[k],
                    temp_k[i],
                    sol_cfg.t_ref_k,
                )?;
                rates[k] = k_t * chi;
            }
            let start = i * n_sp;
            let end = start + n_sp;
            let (sigma_i, m_cell_next, c_cell_next) = solve_competitive_fixation_cell::<M>(
                dt_s,
                sol_cfg.s_max,
                &m_star[start..end],
                &c_fix_cur[start..end],
                &rates,
            );
            sigma_vec[i] = sigma_i;
            m_next[start..end].copy_from_slice(&m_cell_next);
            c_fix_next[start..end].copy_from_slice(&c_cell_next);

            thermal_dwell_k_s[i] += dt_s * (temp_k[i] - sol_cfg.thermal_threshold_k).max(0.0);
            let dwell_factor =
                arrhenius_rate::<M>(1.0, sol_cfg.ea_dwell_j_mol, temp_k[i], sol_cfg.t_ref_k)?;
            arrhenius_dwell_s[i] += dt_s * dwell_factor;
        }

        theta_cur = cap_step.theta_next;
        m_cur = m_next;
        c_fix_cur = c_fix_next;

        theta_hist.push(theta_cur.clone());
        junction_theta_hist.push(cap_step.junction_theta_next);
        q_inj_hist.push(q_inj);
        m_hist.push(m_cur.clone());
        m_star_hist.push(m_star);
        junction_m_star_hist.push(junc_m_star);
        sigma_hist.push(sigma_vec);
        c_fix_hist.push(c_fix_cur.clone());
        cap_face_flux_hist.push(cap_step.face_flux_m3_s);
        cap_boundary_flux_hist.push(cap_step.boundary_flux_m3_s);
        cap_junc_arm_flux_hist.push(cap_step.junction_arm_flux_m3_s);
    }

    // 4. Shrinkage & mass-conserving concentration densification.
    let eps_shrink = compute_shrinkage::<M>(sol_cfg.shrinkage, cap_cfg.theta_sat, &theta_hist)?;
    let mut ds_dry_m = Vec::with_capacity(n_cells);
    let mut c_dry_fix = vec![0.0; cs];
    for i in 0..n_cells {
        let scale = 1.0 - eps_shrink[i];
        ds_dry_m.push(network.cells[i].length_m * scale);
        for k in 0..n_sp {
            let idx = i * n_sp + k;
            c_dry_fix[idx] = c_fix_cur[idx] / scale;
        }
    }

    Ok(TransportOutput {
        theta_final: theta_cur,
        m_final: m_cur,
        c_fix_final: c_fix_cur,
        c_dry_fix,
        ds_dry_m,
        eps_shrink,
        thermal_dwell_k_s,
        arrhenius_dwell_s,
        total_picard_iters,
        total_newton_iters,
        checkpoints: TransportCheckpoints {
            theta_hist,
            junction_theta_hist,
            q_inj_hist,
            m_hist,
            m_star_hist,
            junction_m_star_hist,
            sigma_hist,
            c_fix_hist,
            cap_face_flux_hist,
            cap_boundary_flux_hist,
            cap_junc_arm_flux_hist,
        },
    })
}

/// Evaluate `Q_f` partial derivatives `(dQ_f/dtheta_i, dQ_f/dtheta_j)` for an internal face.
#[inline]
pub(crate) fn internal_cap_flux_derivs<M: DetMath>(
    network: &TransportNetwork,
    cap_cfg: &CapillaryConfig,
    f_idx: usize,
    theta: &[f64],
    temp_k: &[f64],
) -> Result<(f64, f64), TransportError> {
    let f = &network.faces[f_idx];
    let i = f.left_cell;
    let j = f.right_cell;
    let phi_i = network.cells[i].porosity;
    let phi_j = network.cells[j].porosity;
    let phi_f = 0.5 * (phi_i + phi_j);
    let (d_i, dd_i) = diffusivity_and_deriv::<M>(cap_cfg, theta[i], temp_k[i])?;
    let (d_j, dd_j) = diffusivity_and_deriv::<M>(cap_cfg, theta[j], temp_k[j])?;
    let d_f = 0.5 * (d_i + d_j);
    let dtheta = theta[i] - theta[j];
    let cond = f.area_m2 * phi_f / f.distance_m;
    let dq_di = cond * (d_f + 0.5 * dd_i * dtheta)
        + if f.adv_velocity_m_s >= 0.0 {
            f.area_m2 * f.adv_velocity_m_s * phi_i
        } else {
            0.0
        };
    let dq_dj = cond * (-d_f + 0.5 * dd_j * dtheta)
        + if f.adv_velocity_m_s < 0.0 {
            f.area_m2 * f.adv_velocity_m_s * phi_j
        } else {
            0.0
        };
    Ok((dq_di, dq_dj))
}

/// Evaluate `Q_b` partial derivative `dQ_b/dtheta_i` for a Dirichlet boundary face.
#[inline]
pub(crate) fn boundary_cap_flux_deriv<M: DetMath>(
    network: &TransportNetwork,
    cap_cfg: &CapillaryConfig,
    b_idx: usize,
    theta: &[f64],
    temp_k: &[f64],
) -> Result<f64, TransportError> {
    let b = &network.boundaries[b_idx];
    let i = b.cell;
    let phi_i = network.cells[i].porosity;
    match &b.kind {
        BoundaryKind::ZeroFluxNeumann => Ok(0.0),
        BoundaryKind::DirichletReservoir { theta: theta_b, .. } => {
            let (d_b, _) = diffusivity_and_deriv::<M>(cap_cfg, *theta_b, temp_k[i])?;
            let (d_i, dd_i) = diffusivity_and_deriv::<M>(cap_cfg, theta[i], temp_k[i])?;
            let d_f = 0.5 * (d_b + d_i);
            let dtheta = *theta_b - theta[i];
            let cond = b.area_m2 * phi_i / b.half_distance_m;
            let dq_di = cond * (-d_f + 0.5 * dd_i * dtheta)
                + if b.adv_velocity_m_s < 0.0 {
                    b.area_m2 * b.adv_velocity_m_s * phi_i
                } else {
                    0.0
                };
            Ok(dq_di)
        }
    }
}

/// Evaluate `Q_a` partial derivatives `(dQ_a/dtheta_i, dQ_a/dtheta_v)` for a junction arm.
#[inline]
pub(crate) fn junction_arm_cap_flux_derivs<M: DetMath>(
    network: &TransportNetwork,
    cap_cfg: &CapillaryConfig,
    v_idx: usize,
    arm_idx_in_junc: usize,
    theta: &[f64],
    junc_theta: &[f64],
    temp_k: &[f64],
) -> Result<(f64, f64), TransportError> {
    let jspec = &network.junctions[v_idx];
    let a = &jspec.arms[arm_idx_in_junc];
    let i = a.cell;
    let phi_i = network.cells[i].porosity;
    let phi_v = jspec.porosity;
    let phi_a = 0.5 * (phi_i + phi_v);
    let t_v =
        jspec.arms.iter().map(|arm| temp_k[arm.cell]).sum::<f64>() / (jspec.arms.len() as f64);
    let (d_i, dd_i) = diffusivity_and_deriv::<M>(cap_cfg, theta[i], temp_k[i])?;
    let (d_v, dd_v) = diffusivity_and_deriv::<M>(cap_cfg, junc_theta[v_idx], t_v)?;
    let d_a = 0.5 * (d_i + d_v);
    let dtheta = theta[i] - junc_theta[v_idx];
    let cond = a.area_m2 * phi_a / a.half_distance_m;
    let dq_di = cond * (d_a + 0.5 * dd_i * dtheta)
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
    Ok((dq_di, dq_dv))
}
