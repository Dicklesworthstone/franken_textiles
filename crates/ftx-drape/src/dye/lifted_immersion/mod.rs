#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)]

//! Pure-Kernel Leaf lifted from `/data/projects/frankensim/crates/fs-fab/src/kernel/immersion_inverse/`
//! (`FS-K12` / `FTX-K15`).
//!
//! Provenance:
//! - Source files: `/data/projects/frankensim/crates/fs-fab/src/kernel/immersion_inverse/{mod.rs,sobol_kl_drift.rs,cvar_epigraph.rs,bertsekas_lbfgs.rs,forward_adjoint.rs,horizons.rs,golden_vectors.rs}`
//! - Upstream bead: `FS-K12` (`/data/projects/frankensim` workspace snapshot `2026-11-28`;
//!   note `/data/projects/frankensim` has no `.git` directory)
//! - Pinned golden digests:
//!   - `IMMERSION_INVERSE_GOLDEN_FNV64 = 0xce2c_5155_ee97_70ef`
//!   - `IMMERSION_INVERSE_GOLDEN_SHA256 = da10523ebd20926c263022687dc28be0468395e081f5723340aced43e037e88e`
//! - Local adaptations:
//!   - Added [`FtxDetMath`] binding [`DetMath`] onto `ftx_core::det::{sqrt,ln,exp,sin,cos}`
//!     (zero platform libm, cross-ISA bit-identical across native & `wasm32`).
//!   - Added [`compute_ftx_golden_digests`] convenience entry point and [`immersion_error_to_refusal`] mapper.

pub mod bertsekas_lbfgs;
pub mod cvar_epigraph;
pub mod forward_adjoint;
pub mod golden_vectors;
pub mod horizons;
pub mod sobol_kl_drift;

use core::fmt;

use ftx_core::{Refusal, RefusalCode};

pub use bertsekas_lbfgs::{BertsekasLbfgsConfig, BertsekasLbfgsResult, minimize_bertsekas_lbfgs};
pub use cvar_epigraph::{
    add_control_regularizers, optimal_cvar_eta, smooth_cvar_epigraph_and_grad, softplus_and_deriv,
};
pub use forward_adjoint::{
    ImmersionEval, ImmersionInverseConfig, ImmersionInverseSolution, ImmersionScenario,
    ImmersionStage1, evaluate_immersion_objective_and_grad, solve_immersion_inverse,
};
pub use golden_vectors::{
    IMMERSION_INVERSE_GOLDEN_FNV64, IMMERSION_INVERSE_GOLDEN_SHA256, compute_golden_digests,
};
pub use horizons::{
    ResidualBudgetSplit, coherent_open_loop_horizons, compute_residual_budget_split,
};
pub use sobol_kl_drift::{
    DriftScenario, KL_BROWNIAN_MODES, brownian_sine_basis, eval_brownian_walk,
    generate_sobol_kl_scenarios,
};

/// Deterministic elementary-function interface decoupling pure immersion inverse kernel math
/// from platform `libm`.
pub trait DetMath {
    /// IEEE-754 square root.
    fn sqrt(x: f64) -> f64;
    /// Natural logarithm.
    fn ln(x: f64) -> f64;
    /// Exponential `e^x`.
    fn exp(x: f64) -> f64;
    /// Sine (radians).
    fn sin(x: f64) -> f64;
    /// Cosine (radians).
    fn cos(x: f64) -> f64;
}

/// Canonical [`DetMath`] binding backed by `ftx_core::det` (`FTX-K15`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FtxDetMath;

impl DetMath for FtxDetMath {
    #[inline]
    fn sqrt(x: f64) -> f64 {
        ftx_core::det::sqrt(x)
    }
    #[inline]
    fn ln(x: f64) -> f64 {
        ftx_core::det::ln(x)
    }
    #[inline]
    fn exp(x: f64) -> f64 {
        ftx_core::det::exp(x)
    }
    #[inline]
    fn sin(x: f64) -> f64 {
        ftx_core::det::sin(x)
    }
    #[inline]
    fn cos(x: f64) -> f64 {
        ftx_core::det::cos(x)
    }
}

/// Typed error returned by the lifted 1D-immersion inverse optimization kernel.
#[derive(Clone, Debug, PartialEq)]
pub enum ImmersionError {
    /// Non-finite value encountered in inputs, states, or gradients.
    NonFinite {
        /// Stage or parameter context.
        context: &'static str,
    },
    /// Invalid configuration or dimension mismatch.
    InvalidParameter {
        /// Diagnostic detail.
        detail: &'static str,
    },
}

impl fmt::Display for ImmersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFinite { context } => {
                write!(
                    f,
                    "non-finite value in immersion inverse kernel `{context}`"
                )
            }
            Self::InvalidParameter { detail } => {
                write!(f, "invalid immersion inverse parameter: {detail}")
            }
        }
    }
}

impl std::error::Error for ImmersionError {}

/// Computes the canonical `(fnv1a_64, sha256)` golden digests for the lifted `immersion_inverse` kernel.
#[must_use]
pub fn compute_ftx_golden_digests() -> (u64, [u8; 32]) {
    compute_golden_digests::<FtxDetMath>()
}

/// Maps a lifted [`ImmersionError`] into a structured FrankenTextiles [`Refusal`].
#[must_use]
pub fn immersion_error_to_refusal(err: ImmersionError) -> Refusal {
    match err {
        ImmersionError::NonFinite { context } => Refusal::new(
            RefusalCode::NonFinite,
            format!("lifted immersion kernel non-finite value in {context}"),
        ),
        ImmersionError::InvalidParameter { detail } => {
            Refusal::new(RefusalCode::InvalidDocument, detail.to_string())
        }
    }
}
