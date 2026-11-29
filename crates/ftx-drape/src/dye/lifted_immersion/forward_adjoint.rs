//! Decoupled Stage-1 / K-Scenario forward-adjoint traits and joint CVaR inverse solver
//! (`FS-K12`).
//!
//! Stage 1 (causal 1D transport / curing / wicking kernel `ImmersionStage1`) executes
//! strictly ONCE per optimizer iteration outside the `K`-scenario Sobol KL drift loop!

use super::DetMath;
use super::ImmersionError;
use super::bertsekas_lbfgs::{BertsekasLbfgsConfig, minimize_bertsekas_lbfgs};
use super::cvar_epigraph::{
    add_control_regularizers, optimal_cvar_eta, smooth_cvar_epigraph_and_grad,
};
use super::sobol_kl_drift::{DriftScenario, generate_sobol_kl_scenarios};

/// Stage-1 causal 1D transport/blurring operator factored OUTSIDE the `K`-scenario drift loop.
pub trait ImmersionStage1 {
    /// Forward map `u -> state` (e.g. injected dose -> fixed dry concentration profile).
    fn forward(&self, u: &[f64]) -> Result<Vec<f64>, ImmersionError>;

    /// Reverse-mode VJP `(u, state, adj_state) -> adj_u`.
    fn vjp(&self, u: &[f64], state: &[f64], adj_state: &[f64]) -> Result<Vec<f64>, ImmersionError>;
}

/// Drift-parameterized immersion & downstream response operator evaluated across `K` Sobol scenarios.
pub trait ImmersionScenario {
    /// Evaluates scenario loss `L_k(state; scenario)` and exact gradient `dL_k / d(state)`.
    fn eval_and_vjp(
        &self,
        state: &[f64],
        scenario: &DriftScenario,
    ) -> Result<(f64, Vec<f64>), ImmersionError>;
}

/// Configuration for the 1D-immersion CVaR inverse problem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImmersionInverseConfig {
    /// Number of 1D spatial control cells.
    pub n_cells: usize,
    /// Number of control channels per cell (e.g. colorants or actuator monomers).
    pub n_channels: usize,
    /// Number of deterministic Sobol KL drift scenarios (`16..=32`).
    pub n_scenarios: usize,
    /// Maximum systematic arc-length drift magnitude `eps_max >= 0`.
    pub systematic_eps_max: f64,
    /// CVaR tail confidence level `alpha in (0, 1)` (e.g. `0.90`).
    pub cvar_alpha: f64,
    /// Softplus epigraph smoothing parameter `tau > 0`.
    pub cvar_tau: f64,
    /// Sobolev `H^1` smoothness weight `beta_sob >= 0`.
    pub beta_sob: f64,
    /// Smooth Huberized changeover weight `beta_purge >= 0`.
    pub beta_purge: f64,
    /// Huber smoothing epsilon `eps_sw > 0`.
    pub huber_eps_sw: f64,
    /// Bertsekas Two-Metric Projected L-BFGS solver settings.
    pub lbfgs: BertsekasLbfgsConfig,
}

/// Joint `(u, eta)` evaluation snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ImmersionEval {
    /// Total smooth CVaR epigraph + regularizer objective.
    pub objective: f64,
    /// Exact gradient w.r.t. control vector `u`.
    pub grad_u: Vec<f64>,
    /// Exact gradient w.r.t. unconstrained epigraph threshold `eta`.
    pub grad_eta: f64,
    /// Individual scenario losses `L_k(u)`.
    pub scenario_losses: Vec<f64>,
}

/// Complete output of [`solve_immersion_inverse`].
#[derive(Clone, Debug, PartialEq)]
pub struct ImmersionInverseSolution {
    /// Optimal non-negative control vector `u* in [0, u_max]`.
    pub u_opt: Vec<f64>,
    /// Optimal unconstrained CVaR epigraph threshold `eta*`.
    pub eta_opt: f64,
    /// Initial objective at `(u0, eta0)`.
    pub initial_objective: f64,
    /// Final objective at `(u_opt, eta_opt)`.
    pub final_objective: f64,
    /// Final per-scenario losses `L_k(u_opt)`.
    pub final_scenario_losses: Vec<f64>,
    /// Final projected gradient L2 norm.
    pub projected_grad_norm: f64,
    /// Number of Bertsekas L-BFGS iterations completed.
    pub iterations: usize,
    /// True if projected gradient tolerance was satisfied.
    pub converged: bool,
}

/// Evaluates the factored Stage-1 + `K`-scenario smooth CVaR epigraph objective and exact
/// joint gradient `(grad_u, grad_eta)` at `(u, eta)`.
pub fn evaluate_immersion_objective_and_grad<M, S1, S2>(
    stage1: &S1,
    scenario_eval: &S2,
    scenarios: &[DriftScenario],
    u: &[f64],
    eta: f64,
    cfg: &ImmersionInverseConfig,
) -> Result<ImmersionEval, ImmersionError>
where
    M: DetMath,
    S1: ImmersionStage1,
    S2: ImmersionScenario,
{
    let n_u = cfg.n_cells.saturating_mul(cfg.n_channels);
    if u.len() != n_u || n_u == 0 || scenarios.is_empty() {
        return Err(ImmersionError::InvalidParameter {
            detail: "control length mismatch or empty scenarios",
        });
    }
    if !eta.is_finite() || u.iter().any(|v| !v.is_finite()) {
        return Err(ImmersionError::NonFinite {
            context: "control vector u or epigraph eta",
        });
    }

    // Stage 1 executes ONCE outside the K-scenario drift loop!
    let state = stage1.forward(u)?;
    let n_state = state.len();

    let mut losses = Vec::with_capacity(scenarios.len());
    let mut scen_adjs = Vec::with_capacity(scenarios.len());
    for sc in scenarios {
        let (lk, adj_k) = scenario_eval.eval_and_vjp(&state, sc)?;
        if !lk.is_finite() || adj_k.len() != n_state {
            return Err(ImmersionError::NonFinite {
                context: "scenario evaluation",
            });
        }
        losses.push(lk);
        scen_adjs.push(adj_k);
    }

    let (cvar_val, grad_eta, d_losses) =
        smooth_cvar_epigraph_and_grad::<M>(&losses, eta, cfg.cvar_alpha, cfg.cvar_tau);

    // Combine scenario adjoints into one single Stage-1 VJP!
    let mut adj_state = vec![0.0_f64; n_state];
    for (wk, adj_k) in d_losses.iter().zip(scen_adjs.iter()) {
        for i in 0..n_state {
            adj_state[i] += wk * adj_k[i];
        }
    }

    let mut grad_u = stage1.vjp(u, &state, &adj_state)?;
    if grad_u.len() != n_u {
        return Err(ImmersionError::InvalidParameter {
            detail: "Stage-1 VJP returned mismatched gradient length",
        });
    }

    let reg_val = add_control_regularizers::<M>(
        u,
        cfg.n_cells,
        cfg.n_channels,
        cfg.beta_sob,
        cfg.beta_purge,
        cfg.huber_eps_sw,
        &mut grad_u,
    );

    Ok(ImmersionEval {
        objective: cvar_val + reg_val,
        grad_u,
        grad_eta,
        scenario_losses: losses,
    })
}

/// Solves the joint smooth CVaR epigraph 1D-immersion inverse problem over
/// `(u, eta) in [0, u_max]^N x R` (`eta` strictly unconstrained!) via Bertsekas Two-Metric
/// Projected L-BFGS.
pub fn solve_immersion_inverse<M, S1, S2>(
    stage1: &S1,
    scenario_eval: &S2,
    u0: &[f64],
    u_max: &[f64],
    cfg: &ImmersionInverseConfig,
) -> Result<ImmersionInverseSolution, ImmersionError>
where
    M: DetMath,
    S1: ImmersionStage1,
    S2: ImmersionScenario,
{
    let n_u = cfg.n_cells.saturating_mul(cfg.n_channels);
    if u0.len() != n_u || u_max.len() != n_u || n_u == 0 || cfg.n_scenarios == 0 {
        return Err(ImmersionError::InvalidParameter {
            detail: "u0/u_max length mismatch or zero scenarios",
        });
    }
    let scenarios = generate_sobol_kl_scenarios::<M>(cfg.n_scenarios, cfg.systematic_eps_max);

    // Warm-start unconstrained eta at optimal CVaR quantile for u0
    let state0 = stage1.forward(u0)?;
    let mut losses0 = Vec::with_capacity(scenarios.len());
    for sc in &scenarios {
        let (lk, _) = scenario_eval.eval_and_vjp(&state0, sc)?;
        losses0.push(lk);
    }
    let eta0 = optimal_cvar_eta::<M>(&losses0, cfg.cvar_alpha, cfg.cvar_tau);

    let mut x0 = Vec::with_capacity(n_u + 1);
    let mut lower = Vec::with_capacity(n_u + 1);
    let mut upper = Vec::with_capacity(n_u + 1);
    for i in 0..n_u {
        x0.push(u0[i].clamp(0.0, u_max[i]));
        lower.push(0.0);
        upper.push(u_max[i]);
    }
    // Strictly unconstrained epigraph threshold eta in (-inf, +inf)!
    x0.push(eta0);
    lower.push(f64::NEG_INFINITY);
    upper.push(f64::INFINITY);

    let res = minimize_bertsekas_lbfgs::<M, _>(&x0, &lower, &upper, &cfg.lbfgs, |x| {
        let u_slice = &x[..n_u];
        let eta = x[n_u];
        let ev = evaluate_immersion_objective_and_grad::<M, _, _>(
            stage1,
            scenario_eval,
            &scenarios,
            u_slice,
            eta,
            cfg,
        )?;
        let mut grad = Vec::with_capacity(n_u + 1);
        grad.extend_from_slice(&ev.grad_u);
        grad.push(ev.grad_eta);
        Ok((ev.objective, grad))
    })?;

    let u_opt = res.x[..n_u].to_vec();
    let eta_opt = res.x[n_u];
    let final_eval = evaluate_immersion_objective_and_grad::<M, _, _>(
        stage1,
        scenario_eval,
        &scenarios,
        &u_opt,
        eta_opt,
        cfg,
    )?;

    Ok(ImmersionInverseSolution {
        u_opt,
        eta_opt,
        initial_objective: res.initial_objective,
        final_objective: res.objective,
        final_scenario_losses: final_eval.scenario_losses,
        projected_grad_norm: res.projected_grad_norm,
        iterations: res.iterations,
        converged: res.converged,
    })
}
