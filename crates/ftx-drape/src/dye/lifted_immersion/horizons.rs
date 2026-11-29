//! Coherent open-loop phase-registration horizons and bandwidth/gamut residual split (`FS-K12`).

use super::DetMath;

/// Computes exact coherent open-loop horizons `(n_max_unidirectional, n_max_boustrophedon)`
/// before RMS arc-length phase error reaches half a unit cell (`0.5` -> variance `<= 0.25`):
/// - Unidirectional / circular: `(N * eps)^2 + N * sigma_eta^2 <= 0.25`
/// - Boustrophedon / alternating rows (adjacent rows tear by 2x both systematic and shared-prefix
///   random walk): `(2 * N * eps)^2 + 4 * N * sigma_eta^2 <= 0.25`.
#[must_use]
pub fn coherent_open_loop_horizons<M: DetMath>(
    systematic_eps: f64,
    stochastic_sigma_eta: f64,
) -> (usize, usize) {
    if !systematic_eps.is_finite()
        || !stochastic_sigma_eta.is_finite()
        || stochastic_sigma_eta < 0.0
    {
        return (0, 0);
    }
    let solve = |topo_mult: f64| -> usize {
        let bias = topo_mult * systematic_eps.abs();
        let jitter = topo_mult * stochastic_sigma_eta;
        if bias == 0.0 && jitter == 0.0 {
            return usize::MAX;
        }
        // Rationalized root of (N * bias)^2 + N * jitter^2 = 0.25:
        // N = 0.5 / (jitter^2 + sqrt(jitter^4 + bias^2))
        let v = jitter * jitter;
        let denom = v + M::sqrt(v * v + bias * bias);
        let root = 0.5 / denom;
        if root >= (usize::MAX as f64) {
            usize::MAX
        } else {
            root.floor() as usize
        }
    };
    (solve(1.0), solve(2.0))
}

/// Separation of total target-field residual into irreducible gamut-clipping floor versus
/// spatial-frequency bandwidth / transport-blur residual.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResidualBudgetSplit {
    /// Irreducible error from clipping target field onto admissible actuator/material gamut.
    pub gamut_floor_energy: f64,
    /// Additional spatial-frequency energy lost to causal transport low-pass filtering & drift.
    pub bandwidth_and_drift_energy: f64,
    /// Total masked target energy `sum_i w_i * ||target_i||^2`.
    pub total_target_energy: f64,
    /// Fraction of masked target spatial-frequency energy unrecoverable `(gamut + bw) / total`.
    pub unreproducible_energy_fraction: f64,
}

/// Computes the exact masked residual split across `target`, `gamut_clamped_target`, and
/// `reconstructed` signal arrays weighted by foreground mask `weights`.
#[must_use]
pub fn compute_residual_budget_split(
    target: &[f64],
    gamut_clamped_target: &[f64],
    reconstructed: &[f64],
    weights: &[f64],
) -> ResidualBudgetSplit {
    let n = target
        .len()
        .min(gamut_clamped_target.len())
        .min(reconstructed.len())
        .min(weights.len());
    let mut gamut_e = 0.0_f64;
    let mut bw_e = 0.0_f64;
    let mut total_e = 0.0_f64;

    for i in 0..n {
        let w = weights[i].max(0.0);
        if w <= 0.0 {
            continue;
        }
        let dg = target[i] - gamut_clamped_target[i];
        let db = gamut_clamped_target[i] - reconstructed[i];
        gamut_e += w * dg * dg;
        bw_e += w * db * db;
        total_e += w * target[i] * target[i];
    }

    let frac = if total_e > 1e-15 {
        ((gamut_e + bw_e) / total_e).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ResidualBudgetSplit {
        gamut_floor_energy: gamut_e,
        bandwidth_and_drift_energy: bw_e,
        total_target_energy: total_e,
        unreproducible_energy_fraction: frac,
    }
}
