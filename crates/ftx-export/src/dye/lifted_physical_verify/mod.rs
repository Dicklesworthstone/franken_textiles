#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)]

//! Pure-Kernel Leaf lifted from `/data/projects/frankensim/crates/fs-fab/src/kernel/physical_verify/`
//! (`FS-K11` / `FTX-K16`).
//!
//! Provenance:
//! - Source files: `/data/projects/frankensim/crates/fs-fab/src/kernel/physical_verify/{mod.rs,tension_capstan.rs,span_strain.rs,thermal_dwell.rs,accumulator_buffer.rs,golden_vectors.rs}`
//! - Upstream bead: `FS-K11` (`/data/projects/frankensim` workspace snapshot `2026-11-28`;
//!   note `/data/projects/frankensim` has no `.git` directory)
//! - Pinned golden digests:
//!   - `PHYSICAL_VERIFY_GOLDEN_FNV64 = 0x62eb_b3fb_c68a_1101`
//!   - `PHYSICAL_VERIFY_GOLDEN_SHA256 = b76350d840deb71f80cf096807d3e7d6f3a61c42293d995a1a4dbba68bfb61b5`
//! - Local adaptations:
//!   - Added [`FtxDetMath`] binding [`DetMath`] onto `ftx_core::det::{sqrt,ln,exp,sin,cos}`
//!     (zero platform libm, cross-ISA bit-identical across native & `wasm32`).
//!   - Added [`compute_ftx_golden_digests`] convenience entry point and [`physical_verify_error_to_refusal`] mapper.

pub mod accumulator_buffer;
pub mod golden_vectors;
pub mod span_strain;
pub mod tension_capstan;
pub mod thermal_dwell;

use core::fmt;

use ftx_core::{Refusal, RefusalCode};

pub use accumulator_buffer::{
    AccumulatorReport, AccumulatorSpec, IntakeTimelineEvent, verify_accumulator_timeline,
};
pub use golden_vectors::{
    PHYSICAL_VERIFY_GOLDEN_FNV64, PHYSICAL_VERIFY_GOLDEN_SHA256, compute_golden_digests,
};
pub use span_strain::{SpanSegment, SpanStrainReport, verify_span_strains};
pub use tension_capstan::{
    CapstanCascadeReport, CapstanCascadeSpec, GuidePinContact, verify_capstan_cascade,
};
pub use thermal_dwell::{ThermalDwellReport, ThermalDwellSpec, verify_thermal_dwell};

/// Deterministic elementary-function interface decoupling pure physical verification kernel math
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

/// Canonical [`DetMath`] binding backed by `ftx_core::det` (`FTX-K16`).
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

/// Typed fail-closed error returned by the lifted physical fabrication verifier.
#[derive(Clone, Debug, PartialEq)]
pub enum PhysicalVerifyError {
    /// A required numeric input was `NaN` or `±Inf`.
    NonFiniteInput {
        /// Field or stage name.
        context: &'static str,
    },
    /// A required physical hazard limit is unmeasured / `UNCERTAIN` (`None`); fails closed.
    UncertainHazardLimit {
        /// Missing limit identifier.
        limit: &'static str,
    },
    /// Invalid physical configuration parameter.
    InvalidParameter {
        /// Explanation.
        detail: &'static str,
    },
    /// Peak dry or wet line tension exceeded material tenacity limit.
    TenacityExceeded {
        /// Peak computed tension (N).
        peak_tension_n: f64,
        /// Admissible tenacity ceiling (N).
        limit_n: f64,
        /// True if failure occurred in the wet-zone cascade.
        is_wet_zone: bool,
    },
    /// Geometric diagonal span strain exceeded admissible elongation.
    SpanStrainExceeded {
        /// Index of violating span.
        span_index: usize,
        /// Computed engineering strain.
        strain: f64,
        /// Admissible strain ceiling.
        max_strain: f64,
    },
    /// Oven temperature exceeds `T_g - creep_margin_c`.
    ThermalCreepHazard {
        /// Operating oven temperature (°C).
        oven_temp_c: f64,
        /// Maximum safe temperature `T_g - margin` (°C).
        safe_ceiling_c: f64,
    },
    /// Zero or non-positive line speed inside active thermal zone (immediate scorch risk).
    ZeroSpeedOvenScorch {
        /// Violating segment index.
        segment_index: usize,
    },
    /// Thermal dwell time falls outside `[tau_fix_min_s, tau_scorch_max_s]`.
    DwellWindowViolated {
        /// Violating segment index.
        segment_index: usize,
        /// Computed dwell duration (s).
        dwell_s: f64,
        /// Minimum fixation dwell (s).
        min_dwell_s: f64,
        /// Maximum scorch dwell (s).
        max_dwell_s: f64,
    },
    /// Sacrificial startup leader or shutdown trailer shorter than required ramp/path length.
    InsufficientSacrificialLeader {
        /// `"startup_leader_m"` or `"shutdown_trailer_m"`.
        which: &'static str,
        /// Supplied length (m).
        supplied_m: f64,
        /// Required minimum length (m).
        required_m: f64,
    },
    /// Accumulator buffer depleted below `f_min * L_cap` or overflowed above `f_max * L_cap`.
    AccumulatorBoundViolated {
        /// Event index where bound was crossed.
        event_index: usize,
        /// Simulation time (s) of first breach.
        time_s: f64,
        /// Buffer length at breach (m).
        buffer_m: f64,
        /// Allowed lower bound (m).
        min_buffer_m: f64,
        /// Allowed upper bound (m).
        max_buffer_m: f64,
    },
}

impl fmt::Display for PhysicalVerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { context } => {
                write!(f, "non-finite physical verification input in `{context}`")
            }
            Self::UncertainHazardLimit { limit } => {
                write!(f, "refused fail-closed: uncertain hazard limit `{limit}`")
            }
            Self::InvalidParameter { detail } => {
                write!(f, "invalid physical verification parameter: {detail}")
            }
            Self::TenacityExceeded {
                peak_tension_n,
                limit_n,
                is_wet_zone,
            } => write!(
                f,
                "{} tension {peak_tension_n:.3} N exceeds tenacity limit {limit_n:.3} N",
                if *is_wet_zone { "wet-zone" } else { "dry-zone" }
            ),
            Self::SpanStrainExceeded {
                span_index,
                strain,
                max_strain,
            } => write!(
                f,
                "span #{span_index} strain {strain:.4} exceeds limit {max_strain:.4}"
            ),
            Self::ThermalCreepHazard {
                oven_temp_c,
                safe_ceiling_c,
            } => write!(
                f,
                "oven temperature {oven_temp_c:.1} C exceeds creep ceiling {safe_ceiling_c:.1} C"
            ),
            Self::ZeroSpeedOvenScorch { segment_index } => write!(
                f,
                "segment #{segment_index} has zero/non-positive speed in thermal oven (scorch hazard)"
            ),
            Self::DwellWindowViolated {
                segment_index,
                dwell_s,
                min_dwell_s,
                max_dwell_s,
            } => write!(
                f,
                "segment #{segment_index} dwell {dwell_s:.3} s outside [{min_dwell_s:.3}, {max_dwell_s:.3}] s"
            ),
            Self::InsufficientSacrificialLeader {
                which,
                supplied_m,
                required_m,
            } => write!(
                f,
                "{which} = {supplied_m:.3} m is shorter than required {required_m:.3} m"
            ),
            Self::AccumulatorBoundViolated {
                event_index,
                time_s,
                buffer_m,
                min_buffer_m,
                max_buffer_m,
            } => write!(
                f,
                "accumulator bound breached at event #{event_index} (t={time_s:.3}s): {buffer_m:.4} m outside [{min_buffer_m:.4}, {max_buffer_m:.4}] m"
            ),
        }
    }
}

impl std::error::Error for PhysicalVerifyError {}

#[inline]
pub(crate) fn check_finite(context: &'static str, v: f64) -> Result<f64, PhysicalVerifyError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(PhysicalVerifyError::NonFiniteInput { context })
    }
}

/// Computes the canonical `(fnv1a_64, sha256)` golden digests for the lifted `physical_verify` kernel.
#[must_use]
pub fn compute_ftx_golden_digests() -> (u64, [u8; 32]) {
    compute_golden_digests::<FtxDetMath>()
}

/// Maps a lifted [`PhysicalVerifyError`] into a structured FrankenTextiles [`Refusal`].
#[must_use]
pub fn physical_verify_error_to_refusal(err: PhysicalVerifyError) -> Refusal {
    match err {
        PhysicalVerifyError::NonFiniteInput { context } => Refusal::new(
            RefusalCode::NonFinite,
            format!("lifted physical_verify non-finite input in {context}"),
        ),
        PhysicalVerifyError::InvalidParameter { detail } => {
            Refusal::new(RefusalCode::InvalidDocument, detail.to_string())
        }
        other => Refusal::new(RefusalCode::MaterialProcessHazard, other.to_string()),
    }
}
