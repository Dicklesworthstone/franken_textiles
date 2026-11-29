//! Sequential Euler–Eytelwein Capstan guide-pin tension cascade and dry/wet
//! material tenacity margin verifier (`FS-K11`).

use super::DetMath;
use super::{PhysicalVerifyError, check_finite};

/// One guide pin / roller / eyelet along a continuous filament or web feed path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuidePinContact {
    /// Coulomb friction coefficient `mu >= 0` at this pin.
    pub friction_mu: f64,
    /// Wrap angle `theta >= 0` (radians).
    pub wrap_angle_rad: f64,
    /// True if the filament/web is saturated with liquid at this guide pin.
    pub is_wet_zone: bool,
}

/// Tension cascade specification and fail-closed material tenacity limits.
#[derive(Clone, Debug, PartialEq)]
pub struct CapstanCascadeSpec {
    /// Upstream feed back-tension `T_0 > 0` (Newtons).
    pub inlet_tension_n: f64,
    /// Ordered sequence of guide-pin contacts along the path.
    pub pins: Vec<GuidePinContact>,
    /// Measured/certified dry breaking tenacity (Newtons); `None` (`UNCERTAIN`) fails closed.
    pub dry_tenacity_n: Option<f64>,
    /// Wet tenacity retention ratio in `(0, 1]` applied in wet zones; `None` fails closed if any pin is wet.
    pub wet_retention_ratio: Option<f64>,
    /// Conservative working safety factor in `(0, 1]` (e.g. `0.5` => allow at most 50% of breaking load).
    pub safety_factor: f64,
}

/// Verified tension profile output from [`verify_capstan_cascade`].
#[derive(Clone, Debug, PartialEq)]
pub struct CapstanCascadeReport {
    /// Tension immediately after each guide pin (N), plus `inlet_tension_n` at index `0`.
    pub tensions_n: Vec<f64>,
    /// Peak tension across dry-zone pins (N).
    pub peak_dry_tension_n: f64,
    /// Peak tension across wet-zone pins (N; `0.0` if no wet pins).
    pub peak_wet_tension_n: f64,
    /// Minimum dry safety margin `1 - peak_dry / dry_limit`.
    pub dry_margin_frac: f64,
    /// Minimum wet safety margin `1 - peak_wet / wet_limit` (`1.0` if no wet pins).
    pub wet_margin_frac: f64,
}

/// Evaluates `T_{k+1} = T_k * exp(mu_k * theta_k)` across every guide pin and enforces
/// dry and wet tenacity ceilings fail-closed.
#[allow(clippy::too_many_lines)]
pub fn verify_capstan_cascade<M: DetMath>(
    spec: &CapstanCascadeSpec,
) -> Result<CapstanCascadeReport, PhysicalVerifyError> {
    check_finite("inlet_tension_n", spec.inlet_tension_n)?;
    check_finite("safety_factor", spec.safety_factor)?;
    if spec.inlet_tension_n <= 0.0
        || !(0.0..=1.0).contains(&spec.safety_factor)
        || spec.safety_factor == 0.0
    {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "inlet_tension_n must be > 0 and safety_factor in (0, 1]",
        });
    }
    let dry_tenacity = spec
        .dry_tenacity_n
        .ok_or(PhysicalVerifyError::UncertainHazardLimit {
            limit: "dry_tenacity_n",
        })?;
    check_finite("dry_tenacity_n", dry_tenacity)?;
    if dry_tenacity <= 0.0 {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "dry_tenacity_n must be strictly positive",
        });
    }
    let dry_limit = dry_tenacity * spec.safety_factor;

    let any_wet = spec.pins.iter().any(|p| p.is_wet_zone);
    let wet_limit = if any_wet {
        let ret = spec
            .wet_retention_ratio
            .ok_or(PhysicalVerifyError::UncertainHazardLimit {
                limit: "wet_retention_ratio",
            })?;
        check_finite("wet_retention_ratio", ret)?;
        if ret <= 0.0 || ret > 1.0 {
            return Err(PhysicalVerifyError::InvalidParameter {
                detail: "wet_retention_ratio must lie in (0, 1]",
            });
        }
        dry_limit * ret
    } else {
        dry_limit
    };

    let mut tensions_n = Vec::with_capacity(spec.pins.len() + 1);
    let mut t = spec.inlet_tension_n;
    tensions_n.push(t);
    let mut peak_dry = t;
    let mut peak_wet = 0.0_f64;

    if t > dry_limit {
        return Err(PhysicalVerifyError::TenacityExceeded {
            peak_tension_n: t,
            limit_n: dry_limit,
            is_wet_zone: false,
        });
    }

    for pin in &spec.pins {
        check_finite("friction_mu", pin.friction_mu)?;
        check_finite("wrap_angle_rad", pin.wrap_angle_rad)?;
        if pin.friction_mu < 0.0 || pin.wrap_angle_rad < 0.0 {
            return Err(PhysicalVerifyError::InvalidParameter {
                detail: "guide-pin friction_mu and wrap_angle_rad must be non-negative",
            });
        }
        let exponent = pin.friction_mu * pin.wrap_angle_rad;
        if exponent > 60.0 {
            return Err(PhysicalVerifyError::TenacityExceeded {
                peak_tension_n: f64::MAX,
                limit_n: if pin.is_wet_zone {
                    wet_limit
                } else {
                    dry_limit
                },
                is_wet_zone: pin.is_wet_zone,
            });
        }
        t *= M::exp(exponent);
        if !t.is_finite() {
            return Err(PhysicalVerifyError::TenacityExceeded {
                peak_tension_n: f64::MAX,
                limit_n: if pin.is_wet_zone {
                    wet_limit
                } else {
                    dry_limit
                },
                is_wet_zone: pin.is_wet_zone,
            });
        }
        tensions_n.push(t);
        if pin.is_wet_zone {
            peak_wet = peak_wet.max(t);
            if t > wet_limit {
                return Err(PhysicalVerifyError::TenacityExceeded {
                    peak_tension_n: t,
                    limit_n: wet_limit,
                    is_wet_zone: true,
                });
            }
        } else {
            peak_dry = peak_dry.max(t);
            if t > dry_limit {
                return Err(PhysicalVerifyError::TenacityExceeded {
                    peak_tension_n: t,
                    limit_n: dry_limit,
                    is_wet_zone: false,
                });
            }
        }
    }

    Ok(CapstanCascadeReport {
        tensions_n,
        peak_dry_tension_n: peak_dry,
        peak_wet_tension_n: peak_wet,
        dry_margin_frac: (1.0 - peak_dry / dry_limit).max(0.0),
        wet_margin_frac: if any_wet {
            (1.0 - peak_wet / wet_limit).max(0.0)
        } else {
            1.0
        },
    })
}
