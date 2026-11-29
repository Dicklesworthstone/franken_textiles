//! Dual-sided thermal dwell, zero-speed oven scorch guard, thermoplastic `T_g`
//! creep ceiling, and sacrificial startup/shutdown leader verifier (`FS-K11`).

use super::{PhysicalVerifyError, check_finite};

/// Continuous thermal-zone specification and material thermal hazard limits.
#[derive(Clone, Debug, PartialEq)]
pub struct ThermalDwellSpec {
    /// Active heated oven/curing zone length `L_oven > 0` (metres).
    pub oven_length_m: f64,
    /// Operating oven temperature (°C).
    pub oven_temp_c: f64,
    /// Optional thermoplastic glass-transition temperature `T_g` (°C).
    /// When `Some(tg)`, requires `oven_temp_c <= tg - tg_creep_margin_c`.
    pub glass_transition_tg_c: Option<f64>,
    /// Required safety margin below `T_g` (°C, typically `15.0`).
    pub tg_creep_margin_c: f64,
    /// Minimum dwell time required for curing/fixation `tau_fix_min_s > 0` (s); `None` fails closed.
    pub tau_fix_min_s: Option<f64>,
    /// Maximum dwell time before thermal scorch/degradation `tau_scorch_max_s` (s); `None` fails closed.
    pub tau_scorch_max_s: Option<f64>,
    /// Distance from applicator to feeder/take-up reference (`>= 0`, m).
    pub applicator_to_feeder_path_m: f64,
    /// Ramp-up/ramp-down acceleration/thermal stabilization length (`>= 0`, m).
    pub ramp_length_m: f64,
    /// Programmed sacrificial startup leader length (m).
    pub startup_leader_m: f64,
    /// Programmed sacrificial shutdown trailer length (m).
    pub shutdown_trailer_m: f64,
    /// Per-segment minimum and maximum line speeds `(v_min_m_s, v_max_m_s)` inside the oven.
    pub segment_speed_bands_m_s: Vec<(f64, f64)>,
}

/// Verified thermal dwell and leader summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalDwellReport {
    /// Shortest dwell time observed across all segments (`L_oven / v_max`, s).
    pub min_dwell_observed_s: f64,
    /// Longest dwell time observed across all segments (`L_oven / v_min`, s).
    pub max_dwell_observed_s: f64,
    /// Required minimum sacrificial leader/trailer length `max(ramp, path)` (m).
    pub required_sacrificial_m: f64,
}

/// Enforces `T_g` creep ceiling, sacrificial startup/shutdown leader lengths,
/// strict `v_min > 0` zero-speed scorch prohibition, and dual-sided dwell bounds
/// `tau_fix_min <= L_oven / v_max <= L_oven / v_min <= tau_scorch_max`.
#[allow(clippy::too_many_lines)]
pub fn verify_thermal_dwell(
    spec: &ThermalDwellSpec,
) -> Result<ThermalDwellReport, PhysicalVerifyError> {
    check_finite("oven_length_m", spec.oven_length_m)?;
    check_finite("oven_temp_c", spec.oven_temp_c)?;
    check_finite("tg_creep_margin_c", spec.tg_creep_margin_c)?;
    check_finite(
        "applicator_to_feeder_path_m",
        spec.applicator_to_feeder_path_m,
    )?;
    check_finite("ramp_length_m", spec.ramp_length_m)?;
    check_finite("startup_leader_m", spec.startup_leader_m)?;
    check_finite("shutdown_trailer_m", spec.shutdown_trailer_m)?;

    if spec.oven_length_m <= 0.0
        || spec.tg_creep_margin_c < 0.0
        || spec.applicator_to_feeder_path_m < 0.0
        || spec.ramp_length_m < 0.0
        || spec.segment_speed_bands_m_s.is_empty()
    {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "invalid oven length, margin, path lengths, or empty speed schedule",
        });
    }

    if let Some(tg) = spec.glass_transition_tg_c {
        check_finite("glass_transition_tg_c", tg)?;
        let safe_ceiling = tg - spec.tg_creep_margin_c;
        if spec.oven_temp_c > safe_ceiling {
            return Err(PhysicalVerifyError::ThermalCreepHazard {
                oven_temp_c: spec.oven_temp_c,
                safe_ceiling_c: safe_ceiling,
            });
        }
    }

    let tau_min = spec
        .tau_fix_min_s
        .ok_or(PhysicalVerifyError::UncertainHazardLimit {
            limit: "tau_fix_min_s",
        })?;
    let tau_max = spec
        .tau_scorch_max_s
        .ok_or(PhysicalVerifyError::UncertainHazardLimit {
            limit: "tau_scorch_max_s",
        })?;
    check_finite("tau_fix_min_s", tau_min)?;
    check_finite("tau_scorch_max_s", tau_max)?;
    if tau_min <= 0.0 || tau_max < tau_min {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "dwell bounds must satisfy 0 < tau_fix_min_s <= tau_scorch_max_s",
        });
    }

    let required_sacrificial_m = spec.ramp_length_m.max(spec.applicator_to_feeder_path_m);
    if spec.startup_leader_m < required_sacrificial_m {
        return Err(PhysicalVerifyError::InsufficientSacrificialLeader {
            which: "startup_leader_m",
            supplied_m: spec.startup_leader_m,
            required_m: required_sacrificial_m,
        });
    }
    if spec.shutdown_trailer_m < required_sacrificial_m {
        return Err(PhysicalVerifyError::InsufficientSacrificialLeader {
            which: "shutdown_trailer_m",
            supplied_m: spec.shutdown_trailer_m,
            required_m: required_sacrificial_m,
        });
    }

    let mut min_dwell_obs = f64::INFINITY;
    let mut max_dwell_obs = 0.0_f64;

    for (idx, &(v_min, v_max)) in spec.segment_speed_bands_m_s.iter().enumerate() {
        check_finite("v_min_m_s", v_min)?;
        check_finite("v_max_m_s", v_max)?;
        if v_min <= 0.0 {
            return Err(PhysicalVerifyError::ZeroSpeedOvenScorch { segment_index: idx });
        }
        if v_max < v_min {
            return Err(PhysicalVerifyError::InvalidParameter {
                detail: "segment speed band requires v_min_m_s <= v_max_m_s",
            });
        }
        let dwell_short = spec.oven_length_m / v_max;
        let dwell_long = spec.oven_length_m / v_min;
        if dwell_short < tau_min {
            return Err(PhysicalVerifyError::DwellWindowViolated {
                segment_index: idx,
                dwell_s: dwell_short,
                min_dwell_s: tau_min,
                max_dwell_s: tau_max,
            });
        }
        if dwell_long > tau_max {
            return Err(PhysicalVerifyError::DwellWindowViolated {
                segment_index: idx,
                dwell_s: dwell_long,
                min_dwell_s: tau_min,
                max_dwell_s: tau_max,
            });
        }
        min_dwell_obs = min_dwell_obs.min(dwell_short);
        max_dwell_obs = max_dwell_obs.max(dwell_long);
    }

    Ok(ThermalDwellReport {
        min_dwell_observed_s: min_dwell_obs,
        max_dwell_observed_s: max_dwell_obs,
        required_sacrificial_m,
    })
}
