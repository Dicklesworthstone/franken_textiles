#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)]

//! Pure-Kernel Leaf lifted from `/data/projects/frankensim/crates/fs-optics/src/kernel/` (`FS-K08` / `FTX-K14`).
//!
//! Provenance:
//! - Source files: `/data/projects/frankensim/crates/fs-optics/src/kernel/{mod.rs,fresnel_spectral.rs,kubelka_munk.rs,fiber.rs,colorimetry.rs,golden_vectors.rs}`
//! - Upstream bead: `FS-K08` (`/data/projects/frankensim` workspace snapshot `2026-11-28`;
//!   note `/data/projects/frankensim` has no `.git` directory)
//! - Pinned golden digests:
//!   - `OPTICS_KERNEL_GOLDEN_FNV64 = 0xe16f_99bc_92c5_dcb5`
//!   - `OPTICS_KERNEL_GOLDEN_SHA256 = 181ba0016a8a20fcf3d5f935a64e415d78d670cbb37035257f80f140c044aff2`
//! - Local adaptations:
//!   - Added [`FtxDetMath`] binding [`DetMath`] onto `ftx_core::det::{sqrt,cbrt,ln,exp,expm1,sin,cos,atan2,tanh,pow}`
//!     (zero platform libm, cross-ISA bit-identical across native & `wasm32`).
//!   - Added [`compute_ftx_golden_digests`] convenience entry point and [`optics_error_to_refusal`] mapper.

pub mod colorimetry;
pub mod fiber;
pub mod fresnel_spectral;
pub mod golden_vectors;
pub mod kubelka_munk;

use core::fmt;

use ftx_core::{Refusal, RefusalCode};

pub use colorimetry::{
    CieLab, CieXyz, ciede2000_exact, ciede2000_sq_smooth, ciede2000_sq_smooth_grad, xyz_to_lab,
};
pub use fiber::{FiberGlintEval, FiberOpticsParams, evaluate_fiber_glint_xyz};
pub use fresnel_spectral::{
    FresnelDielectricEval, LAMBDA_MAX, LAMBDA_MIN, LiftedSpectrum, QUAD_BINS, SpectralGrid,
    WHITEPOINT_D50, WHITEPOINT_D65, WHITEPOINT_E, WHITEPOINT_F2, beer_lambert, cauchy_ior,
    fresnel_conductor, fresnel_dielectric, lift_rgb, linear_srgb_to_xyz, snell_cos_t,
    xyz_to_linear_srgb,
};
pub use golden_vectors::{
    OPTICS_KERNEL_GOLDEN_FNV64, OPTICS_KERNEL_GOLDEN_SHA256, compute_golden_digests,
};
pub use kubelka_munk::{
    MultiColorantKmSpec, kubelka_munk_finite_slab, kubelka_munk_finite_slab_and_grad,
    kubelka_munk_r_inf, kubelka_munk_r_inf_dx, saunderson_correct, saunderson_correct_dr,
};

/// Deterministic elementary-function interface decoupling pure optical kernel math
/// from platform `libm`.
pub trait DetMath {
    /// IEEE-754 square root.
    fn sqrt(x: f64) -> f64;
    /// Deterministic cube root (<= 2 ULP cross-ISA).
    fn cbrt(x: f64) -> f64;
    /// Natural logarithm.
    fn ln(x: f64) -> f64;
    /// Exponential `e^x`.
    fn exp(x: f64) -> f64;
    /// Accurate `e^x - 1` near zero.
    fn expm1(x: f64) -> f64;
    /// Sine (radians).
    fn sin(x: f64) -> f64;
    /// Cosine (radians).
    fn cos(x: f64) -> f64;
    /// Two-argument arctangent (radians).
    fn atan2(y: f64, x: f64) -> f64;
    /// Hyperbolic tangent.
    fn tanh(x: f64) -> f64;
    /// Deterministic power `x^y`.
    fn pow(x: f64, y: f64) -> f64;
}

/// Canonical [`DetMath`] binding backed by `ftx_core::det` (`FTX-K14`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FtxDetMath;

impl DetMath for FtxDetMath {
    #[inline]
    fn sqrt(x: f64) -> f64 {
        ftx_core::det::sqrt(x)
    }
    #[inline]
    fn cbrt(x: f64) -> f64 {
        ftx_core::det::cbrt(x)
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
    fn expm1(x: f64) -> f64 {
        ftx_core::det::expm1(x)
    }
    #[inline]
    fn sin(x: f64) -> f64 {
        ftx_core::det::sin(x)
    }
    #[inline]
    fn cos(x: f64) -> f64 {
        ftx_core::det::cos(x)
    }
    #[inline]
    fn atan2(y: f64, x: f64) -> f64 {
        ftx_core::det::atan2(y, x)
    }
    #[inline]
    fn tanh(x: f64) -> f64 {
        ftx_core::det::tanh(x)
    }
    #[inline]
    fn pow(x: f64, y: f64) -> f64 {
        ftx_core::det::pow(x, y)
    }
}

/// Fail-closed typed errors for the lifted `fs-optics` Pure-Kernel Leaf.
#[derive(Clone, Debug, PartialEq)]
pub enum OpticsError {
    /// Non-finite scalar (`NaN` or `±Inf`) encountered.
    NonFiniteInput {
        /// Field or operation name.
        context: &'static str,
    },
    /// Domain constraint violated.
    InvalidParameter {
        /// Human-readable reason.
        detail: &'static str,
    },
    /// Spectral array or colorant count mismatch.
    DimensionMismatch {
        /// Expected length.
        expected: usize,
        /// Actual length.
        got: usize,
    },
}

impl fmt::Display for OpticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { context } => {
                write!(f, "non-finite optical input in `{context}`")
            }
            Self::InvalidParameter { detail } => write!(f, "invalid optical parameter: {detail}"),
            Self::DimensionMismatch { expected, got } => {
                write!(
                    f,
                    "optical dimension mismatch: expected {expected}, got {got}"
                )
            }
        }
    }
}

impl std::error::Error for OpticsError {}

#[inline]
pub(crate) fn check_finite(context: &'static str, v: f64) -> Result<f64, OpticsError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(OpticsError::NonFiniteInput { context })
    }
}

/// Computes the canonical `(fnv1a_64, sha256)` golden digests for the lifted `fs-optics` kernel.
#[must_use]
pub fn compute_ftx_golden_digests() -> (u64, [u8; 32]) {
    compute_golden_digests::<FtxDetMath>()
}

/// Maps a lifted [`OpticsError`] into a structured FrankenTextiles [`Refusal`].
#[must_use]
pub fn optics_error_to_refusal(err: OpticsError) -> Refusal {
    match err {
        OpticsError::NonFiniteInput { context } => Refusal::new(
            RefusalCode::NonFinite,
            format!("lifted optics kernel non-finite input in {context}"),
        ),
        OpticsError::InvalidParameter { detail } => {
            Refusal::new(RefusalCode::OutOfRange, detail.to_string())
        }
        OpticsError::DimensionMismatch { expected, got } => Refusal::new(
            RefusalCode::InvalidDocument,
            format!("lifted optics dimension mismatch: expected {expected}, got {got}"),
        ),
    }
}
