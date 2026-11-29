//! Pure-Rust Bertsekas Two-Metric Projected L-BFGS optimizer (`FS-K12`) over
//! box-constrained variables with arbitrarily mixed bounded and unconstrained
//! coordinates (supporting `(u, eta) in [0, u_max]^M x R` where `eta` is strictly
//! unconstrained!).

use super::DetMath;
use super::ImmersionError;

/// Configuration for Bertsekas Two-Metric Projected L-BFGS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BertsekasLbfgsConfig {
    /// Maximum outer iterations.
    pub max_iters: usize,
    /// L-BFGS memory window `m` (default `10`).
    pub memory: usize,
    /// Projected-gradient L2 norm stopping tolerance.
    pub grad_tol: f64,
    /// Upper cap `eps_bar` on Bertsekas active-set boundary tolerance.
    pub active_eps_bar: f64,
    /// Armijo sufficient-decrease constant `c_1 in (0, 0.5)`.
    pub armijo_c1: f64,
    /// Maximum backtracking trials per iteration.
    pub max_line_search_steps: usize,
}

impl Default for BertsekasLbfgsConfig {
    fn default() -> Self {
        Self {
            max_iters: 80,
            memory: 10,
            grad_tol: 1e-6,
            active_eps_bar: 1e-4,
            armijo_c1: 1e-4,
            max_line_search_steps: 24,
        }
    }
}

/// Convergence telemetry from Bertsekas Two-Metric Projected L-BFGS.
#[derive(Clone, Debug, PartialEq)]
pub struct BertsekasLbfgsResult {
    /// Optimal projected variable vector `x*`.
    pub x: Vec<f64>,
    /// Final objective value `f(x*)`.
    pub objective: f64,
    /// Initial objective value `f(x_0)`.
    pub initial_objective: f64,
    /// Final projected gradient L2 norm `||x - Pi(x - g)||_2`.
    pub projected_grad_norm: f64,
    /// Outer iterations executed.
    pub iterations: usize,
    /// True if `projected_grad_norm <= grad_tol`.
    pub converged: bool,
}

/// Minimizes `f(x)` subject to `lower[i] <= x[i] <= upper[i]` (where `lower[i] = -inf` and
/// `upper[i] = +inf` indicate unconstrained coordinates such as the CVaR threshold `eta`).
#[allow(clippy::too_many_lines)]
pub fn minimize_bertsekas_lbfgs<M, F>(
    x0: &[f64],
    lower: &[f64],
    upper: &[f64],
    cfg: &BertsekasLbfgsConfig,
    mut eval_fn: F,
) -> Result<BertsekasLbfgsResult, ImmersionError>
where
    M: DetMath,
    F: FnMut(&[f64]) -> Result<(f64, Vec<f64>), ImmersionError>,
{
    let n = x0.len();
    if n == 0 || lower.len() != n || upper.len() != n || cfg.memory == 0 {
        return Err(ImmersionError::InvalidParameter {
            detail: "x0, lower, upper must have identical non-zero length and memory >= 1",
        });
    }
    let mut x = Vec::with_capacity(n);
    for i in 0..n {
        if !x0[i].is_finite() || lower[i] > upper[i] {
            return Err(ImmersionError::InvalidParameter {
                detail: "invalid initial point or inverted box bounds",
            });
        }
        x.push(x0[i].clamp(lower[i], upper[i]));
    }

    let (mut f_val, mut g) = eval_fn(&x)?;
    if !f_val.is_finite() || g.len() != n || g.iter().any(|v| !v.is_finite()) {
        return Err(ImmersionError::NonFinite {
            context: "initial objective or gradient",
        });
    }
    let initial_objective = f_val;

    let mut s_hist: Vec<Vec<f64>> = Vec::with_capacity(cfg.memory);
    let mut y_hist: Vec<Vec<f64>> = Vec::with_capacity(cfg.memory);
    let mut rho_hist: Vec<f64> = Vec::with_capacity(cfg.memory);

    let mut iters = 0usize;
    let mut converged = false;

    for _iter in 0..cfg.max_iters {
        let pg_norm = projected_grad_norm::<M>(&x, &g, lower, upper);
        if pg_norm <= cfg.grad_tol {
            converged = true;
            break;
        }

        // Exact Bertsekas active-set boundary tolerance:
        // eps_k = min(eps_bar, ||x_k - Pi(x_k - g_k)||_2)
        let eps_k = cfg.active_eps_bar.min(pg_norm);
        let mut is_binding = vec![false; n];
        for i in 0..n {
            let at_lo = lower[i].is_finite() && x[i] <= lower[i] + eps_k && g[i] > 0.0;
            let at_hi = upper[i].is_finite() && x[i] >= upper[i] - eps_k && g[i] < 0.0;
            is_binding[i] = at_lo || at_hi;
        }

        // Two-metric direction:
        // - Free variables F_k: L-BFGS two-loop recursion restricted strictly to F_k.
        // - Binding variables B_k: positive-diagonal steepest descent (-gamma * g_i).
        let mut gamma = 1.0_f64;
        if let (Some(s_last), Some(y_last)) = (s_hist.last(), y_hist.last()) {
            let mut sy = 0.0_f64;
            let mut yy = 0.0_f64;
            for i in 0..n {
                if !is_binding[i] {
                    sy += s_last[i] * y_last[i];
                    yy += y_last[i] * y_last[i];
                }
            }
            if sy > 1e-14 && yy > 1e-14 {
                gamma = (sy / yy).clamp(1e-6, 1e6);
            }
        }

        // Two-loop L-BFGS on free subspace F_k
        let mut q = vec![0.0_f64; n];
        for i in 0..n {
            if !is_binding[i] {
                q[i] = g[i];
            }
        }
        let m_cur = s_hist.len();
        let mut alphas = vec![0.0_f64; m_cur];
        let mut free_rhos = vec![0.0_f64; m_cur];
        for k in (0..m_cur).rev() {
            let mut sy_f = 0.0_f64;
            let mut sq_f = 0.0_f64;
            for i in 0..n {
                if !is_binding[i] {
                    sy_f += s_hist[k][i] * y_hist[k][i];
                    sq_f += s_hist[k][i] * q[i];
                }
            }
            if sy_f > 1e-14 {
                let rho_f = 1.0 / sy_f;
                free_rhos[k] = rho_f;
                let a = rho_f * sq_f;
                alphas[k] = a;
                for i in 0..n {
                    if !is_binding[i] {
                        q[i] -= a * y_hist[k][i];
                    }
                }
            }
        }

        let mut r = vec![0.0_f64; n];
        for i in 0..n {
            if !is_binding[i] {
                r[i] = gamma * q[i];
            }
        }
        for k in 0..m_cur {
            let rho_f = free_rhos[k];
            if rho_f > 0.0 {
                let mut yr_f = 0.0_f64;
                for i in 0..n {
                    if !is_binding[i] {
                        yr_f += y_hist[k][i] * r[i];
                    }
                }
                let beta = rho_f * yr_f;
                let diff = alphas[k] - beta;
                for i in 0..n {
                    if !is_binding[i] {
                        r[i] += s_hist[k][i] * diff;
                    }
                }
            }
        }

        let mut d = vec![0.0_f64; n];
        let mut free_slope = 0.0_f64;
        for i in 0..n {
            if is_binding[i] {
                d[i] = -gamma * g[i];
            } else {
                d[i] = -r[i];
                free_slope += g[i] * d[i];
            }
        }
        // Safeguard: if free-subspace L-BFGS direction is not descent, fall back to -gamma * g.
        if !free_slope.is_finite() || free_slope >= 0.0 {
            for i in 0..n {
                if !is_binding[i] {
                    d[i] = -gamma * g[i];
                }
            }
        }

        // Projected Armijo backtracking along x(alpha) = Pi(x + alpha * d)
        let mut alpha_step = 1.0_f64;
        let mut accepted = false;
        let mut x_next = vec![0.0_f64; n];
        let mut f_next = f_val;
        let mut g_next = g.clone();

        for _ls in 0..cfg.max_line_search_steps {
            let mut descent_rhs = 0.0_f64;
            for i in 0..n {
                let xi = (x[i] + alpha_step * d[i]).clamp(lower[i], upper[i]);
                x_next[i] = xi;
                // Bertsekas exact projected Armijo decrease measure:
                descent_rhs += g[i] * (x[i] - xi);
            }
            if let Ok((f_try, g_try)) = eval_fn(&x_next)
                && f_try.is_finite()
                && g_try.len() == n
                && g_try.iter().all(|v| v.is_finite())
                && f_try <= f_val - cfg.armijo_c1 * descent_rhs.max(0.0)
            {
                f_next = f_try;
                g_next = g_try;
                accepted = true;
                break;
            }
            alpha_step *= 0.5;
        }

        if !accepted {
            // Try one safeguarded pure steepest-descent fallback before stopping cleanly
            let mut alpha_sd = 1.0 / (1.0 + pg_norm);
            for _ls in 0..cfg.max_line_search_steps {
                let mut descent_rhs = 0.0_f64;
                for i in 0..n {
                    let xi = (x[i] - alpha_sd * g[i]).clamp(lower[i], upper[i]);
                    x_next[i] = xi;
                    descent_rhs += g[i] * (x[i] - xi);
                }
                if let Ok((f_try, g_try)) = eval_fn(&x_next)
                    && f_try.is_finite()
                    && g_try.len() == n
                    && g_try.iter().all(|v| v.is_finite())
                    && f_try <= f_val - cfg.armijo_c1 * descent_rhs.max(0.0)
                {
                    f_next = f_try;
                    g_next = g_try;
                    accepted = true;
                    break;
                }
                alpha_sd *= 0.5;
            }
            if !accepted {
                break;
            }
        }

        // Safeguarded L-BFGS curvature update
        let mut s_k = vec![0.0_f64; n];
        let mut y_k = vec![0.0_f64; n];
        let mut sy = 0.0_f64;
        let mut ss = 0.0_f64;
        let mut yy = 0.0_f64;
        for i in 0..n {
            s_k[i] = x_next[i] - x[i];
            y_k[i] = g_next[i] - g[i];
            sy += s_k[i] * y_k[i];
            ss += s_k[i] * s_k[i];
            yy += y_k[i] * y_k[i];
        }
        if sy > 1e-10 * M::sqrt(ss) * M::sqrt(yy) {
            if s_hist.len() == cfg.memory {
                s_hist.remove(0);
                y_hist.remove(0);
                rho_hist.remove(0);
            }
            s_hist.push(s_k);
            y_hist.push(y_k);
            rho_hist.push(1.0 / sy);
        }

        x = x_next;
        f_val = f_next;
        g = g_next;
        iters += 1;
    }

    let pg_norm = projected_grad_norm::<M>(&x, &g, lower, upper);
    if pg_norm <= cfg.grad_tol {
        converged = true;
    }

    Ok(BertsekasLbfgsResult {
        x,
        objective: f_val,
        initial_objective,
        projected_grad_norm: pg_norm,
        iterations: iters,
        converged,
    })
}

fn projected_grad_norm<M: DetMath>(x: &[f64], g: &[f64], lower: &[f64], upper: &[f64]) -> f64 {
    let mut sum = 0.0_f64;
    for i in 0..x.len() {
        let proj = (x[i] - g[i]).clamp(lower[i], upper[i]);
        let diff = x[i] - proj;
        sum += diff * diff;
    }
    M::sqrt(sum)
}
