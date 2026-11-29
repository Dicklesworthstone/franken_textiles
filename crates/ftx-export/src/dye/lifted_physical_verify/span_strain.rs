//! Geometric diagonal span-strain verifier for transfers, tow bridging, and
//! filament spans (`FS-K11`).

use super::DetMath;
use super::{PhysicalVerifyError, check_finite};

/// One geometric filament/tow span between two 3D anchor points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpanSegment {
    /// Start anchor point in metres.
    pub start_m: [f64; 3],
    /// End anchor point in metres.
    pub end_m: [f64; 3],
    /// Unstrained reference length `L_rest > 0` (metres).
    pub rest_length_m: f64,
}

/// Verified geometric span-strain summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpanStrainReport {
    /// Maximum positive engineering strain observed across all spans.
    pub max_strain: f64,
    /// Index of the span realizing `max_strain` (`0` if empty).
    pub worst_span_index: usize,
    /// Admissible working strain ceiling (`elongation_at_break * safety_factor`).
    pub admissible_strain: f64,
}

/// Checks every geometric span against `elongation_at_break * safety_factor`,
/// refusing `None` (`UNCERTAIN`) material elongation limits fail-closed.
pub fn verify_span_strains<M: DetMath>(
    spans: &[SpanSegment],
    elongation_at_break: Option<f64>,
    safety_factor: f64,
) -> Result<SpanStrainReport, PhysicalVerifyError> {
    check_finite("safety_factor", safety_factor)?;
    if safety_factor <= 0.0 || safety_factor > 1.0 {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "span strain safety_factor must lie in (0, 1]",
        });
    }
    let e_break = elongation_at_break.ok_or(PhysicalVerifyError::UncertainHazardLimit {
        limit: "elongation_at_break",
    })?;
    check_finite("elongation_at_break", e_break)?;
    if e_break <= 0.0 {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "elongation_at_break must be strictly positive",
        });
    }
    let admissible_strain = e_break * safety_factor;
    let mut max_strain = 0.0_f64;
    let mut worst_span_index = 0usize;

    for (idx, sp) in spans.iter().enumerate() {
        check_finite("rest_length_m", sp.rest_length_m)?;
        if sp.rest_length_m <= 0.0 {
            return Err(PhysicalVerifyError::InvalidParameter {
                detail: "span rest_length_m must be strictly positive",
            });
        }
        let mut d2 = 0.0_f64;
        for a in 0..3 {
            check_finite("start_m", sp.start_m[a])?;
            check_finite("end_m", sp.end_m[a])?;
            let d = sp.end_m[a] - sp.start_m[a];
            d2 += d * d;
        }
        let dist = M::sqrt(d2);
        let strain = ((dist - sp.rest_length_m) / sp.rest_length_m).max(0.0);
        if strain > max_strain {
            max_strain = strain;
            worst_span_index = idx;
        }
        if strain > admissible_strain {
            return Err(PhysicalVerifyError::SpanStrainExceeded {
                span_index: idx,
                strain,
                max_strain: admissible_strain,
            });
        }
    }

    Ok(SpanStrainReport {
        max_strain,
        worst_span_index,
        admissible_strain,
    })
}
