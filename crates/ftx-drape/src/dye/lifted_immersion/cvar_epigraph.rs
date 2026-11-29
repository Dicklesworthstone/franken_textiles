//! Overflow-safe `C^infty`-smoothed Rockafellar–Uryasev CVaR epigraph objective
//! plus Sobolev `H^1` smoothness and Huberized changeover regularizers (`FS-K12`).

use super::DetMath;

/// Overflow-safe `C^infty` softplus `psi_tau(z) = max(z, 0) + tau * ln(1 + exp(-|z|/tau))`
/// and its exact derivative `psi_tau'(z) = sigmoid(z / tau)`.
#[inline]
#[must_use]
pub fn softplus_and_deriv<M: DetMath>(z: f64, tau: f64) -> (f64, f64) {
    let t = tau.max(1e-12);
    let y = z / t;
    if y >= 0.0 {
        let e = M::exp(-y);
        let val = z + t * M::ln(1.0 + e);
        let deriv = 1.0 / (1.0 + e);
        (val, deriv)
    } else {
        let e = M::exp(y);
        let val = t * M::ln(1.0 + e);
        let deriv = e / (1.0 + e);
        (val, deriv)
    }
}

/// Evaluates the joint smooth Rockafellar–Uryasev CVaR epigraph
/// `J(L, eta) = eta + (1 / ((1 - alpha) * K)) * sum_k psi_tau(L_k - eta)`,
/// returning `(value, dJ/deta, dJ/dL_k)`.
#[must_use]
pub fn smooth_cvar_epigraph_and_grad<M: DetMath>(
    scenario_losses: &[f64],
    eta: f64,
    alpha: f64,
    tau: f64,
) -> (f64, f64, Vec<f64>) {
    let k_f = scenario_losses.len().max(1) as f64;
    let one_minus_a = (1.0 - alpha).clamp(1e-6, 1.0);
    let scale = 1.0 / (one_minus_a * k_f);

    let mut sum_psi = 0.0_f64;
    let mut sum_dpsi = 0.0_f64;
    let mut d_losses = Vec::with_capacity(scenario_losses.len());

    for &lk in scenario_losses {
        let (psi, dpsi) = softplus_and_deriv::<M>(lk - eta, tau);
        sum_psi += psi;
        sum_dpsi += dpsi;
        d_losses.push(scale * dpsi);
    }

    let val = eta + scale * sum_psi;
    let d_eta = 1.0 - scale * sum_dpsi;
    (val, d_eta, d_losses)
}

/// Computes the unique minimizer `eta*` of `J(L, eta)` via deterministic bisection
/// (useful for warm-starting the joint unconstrained `eta` coordinate).
#[must_use]
pub fn optimal_cvar_eta<M: DetMath>(scenario_losses: &[f64], alpha: f64, tau: f64) -> f64 {
    if scenario_losses.is_empty() {
        return 0.0;
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &v in scenario_losses {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    lo -= 20.0 * tau.max(1e-6);
    hi += 20.0 * tau.max(1e-6);

    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let (_, g, _) = smooth_cvar_epigraph_and_grad::<M>(scenario_losses, mid, alpha, tau);
        if g < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Adds Sobolev `H^1` smoothness `beta_sob * sum_{i} ||u_{i+1} - u_i||^2` and
/// smooth Huberized changeover penalty
/// `beta_purge * sum_{i} (sqrt(||u_{i+1} - u_i||^2 + eps_sw^2) - eps_sw)`
/// for a flattened `(n_cells, n_channels)` control vector `u`.
pub fn add_control_regularizers<M: DetMath>(
    u: &[f64],
    n_cells: usize,
    n_channels: usize,
    beta_sob: f64,
    beta_purge: f64,
    eps_sw: f64,
    grad_u: &mut [f64],
) -> f64 {
    if n_cells < 2 || n_channels == 0 {
        return 0.0;
    }
    let mut reg_val = 0.0_f64;
    let inv_n = 1.0 / (n_cells as f64);
    let e2 = eps_sw * eps_sw;

    for i in 0..(n_cells - 1) {
        let mut diff_sq = 0.0_f64;
        for ch in 0..n_channels {
            let d = u[(i + 1) * n_channels + ch] - u[i * n_channels + ch];
            diff_sq += d * d;
        }
        if beta_sob > 0.0 {
            let w = beta_sob * inv_n;
            reg_val += w * diff_sq;
            for ch in 0..n_channels {
                let d = u[(i + 1) * n_channels + ch] - u[i * n_channels + ch];
                grad_u[(i + 1) * n_channels + ch] += 2.0 * w * d;
                grad_u[i * n_channels + ch] -= 2.0 * w * d;
            }
        }
        if beta_purge > 0.0 {
            let w = beta_purge * inv_n;
            let root = M::sqrt(diff_sq + e2);
            reg_val += w * (root - eps_sw);
            let coeff = w / root;
            for ch in 0..n_channels {
                let d = u[(i + 1) * n_channels + ch] - u[i * n_channels + ch];
                let g = coeff * d;
                grad_u[(i + 1) * n_channels + ch] += g;
                grad_u[i * n_channels + ch] -= g;
            }
        }
    }
    reg_val
}
