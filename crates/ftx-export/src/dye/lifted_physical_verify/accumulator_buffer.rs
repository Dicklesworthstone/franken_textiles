//! Deterministic P-trimmed dancer-arm accumulator buffer verifier (`FS-K11`).
//!
//! Integrates `dL_buf / dt = v_supply(t) - v_intake(t)` where the upstream
//! continuous process line runs at proportional-trimmed speed
//! `v_supply(t) = clamp(v_nom + k_p * (L_target - L_buf(t)), v_min, v_max)`,
//! strictly enforcing `f_min * L_cap <= L_buf(t) <= f_max * L_cap` (default `[0.05, 0.95]`)
//! across downstream pass speeds, direction reversals, and zero-feed pauses.

use super::{PhysicalVerifyError, check_finite};

/// Downstream piecewise-constant intake timeline event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntakeTimelineEvent {
    /// Event duration `dt > 0` (seconds).
    pub duration_s: f64,
    /// Downstream material consumption speed `v_intake >= 0` (m/s; `0.0` during pauses/transfers).
    pub intake_speed_m_s: f64,
}

/// P-trimmed dancer-arm accumulator specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccumulatorSpec {
    /// Total mechanical dancer-arm storage capacity `L_cap > 0` (metres).
    pub capacity_m: f64,
    /// Minimum admissible fill fraction `f_min in (0, f_max)` (default `0.05`).
    pub min_fill_frac: f64,
    /// Maximum admissible fill fraction `f_max in (f_min, 1)` (default `0.95`).
    pub max_fill_frac: f64,
    /// Initial stored buffer length `L_buf(0)` (metres).
    pub initial_buffer_m: f64,
    /// Target equilibrium setpoint `L_target` (metres, typically `0.5 * L_cap`).
    pub target_buffer_m: f64,
    /// Nominal upstream supply line speed `v_nom` (m/s).
    pub nominal_supply_m_s: f64,
    /// Proportional trim gain `k_p >= 0` (`s^-1`).
    pub kp_s_inv: f64,
    /// Minimum admissible upstream supply speed `v_min > 0` (m/s, preventing oven scorch!).
    pub v_supply_min_m_s: f64,
    /// Maximum admissible upstream supply speed `v_max >= v_min` (m/s).
    pub v_supply_max_m_s: f64,
    /// Maximum deterministic integration substep size (s, e.g. `0.01`).
    pub max_substep_s: f64,
}

/// Verified accumulator buffer trajectory bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccumulatorReport {
    /// Minimum stored buffer length encountered over the timeline (m).
    pub min_buffer_m: f64,
    /// Maximum stored buffer length encountered over the timeline (m).
    pub max_buffer_m: f64,
    /// Final stored buffer length at end of timeline (m).
    pub final_buffer_m: f64,
    /// Total integrated material supplied by upstream line (m).
    pub total_supplied_m: f64,
    /// Total integrated material consumed by downstream machine (m).
    pub total_consumed_m: f64,
}

/// Verifies dancer-arm buffer safety across an explicit timeline of passes, reversals, and pauses.
pub fn verify_accumulator_timeline(
    spec: &AccumulatorSpec,
    events: &[IntakeTimelineEvent],
) -> Result<AccumulatorReport, PhysicalVerifyError> {
    check_finite("capacity_m", spec.capacity_m)?;
    check_finite("min_fill_frac", spec.min_fill_frac)?;
    check_finite("max_fill_frac", spec.max_fill_frac)?;
    check_finite("initial_buffer_m", spec.initial_buffer_m)?;
    check_finite("target_buffer_m", spec.target_buffer_m)?;
    check_finite("nominal_supply_m_s", spec.nominal_supply_m_s)?;
    check_finite("kp_s_inv", spec.kp_s_inv)?;
    check_finite("v_supply_min_m_s", spec.v_supply_min_m_s)?;
    check_finite("v_supply_max_m_s", spec.v_supply_max_m_s)?;
    check_finite("max_substep_s", spec.max_substep_s)?;

    if spec.capacity_m <= 0.0
        || spec.min_fill_frac <= 0.0
        || spec.max_fill_frac >= 1.0
        || spec.min_fill_frac >= spec.max_fill_frac
        || spec.kp_s_inv < 0.0
        || spec.v_supply_min_m_s <= 0.0
        || spec.v_supply_max_m_s < spec.v_supply_min_m_s
        || spec.max_substep_s <= 0.0
    {
        return Err(PhysicalVerifyError::InvalidParameter {
            detail: "invalid accumulator capacity, fill bounds, gain, speed range, or substep",
        });
    }

    let min_allowed = spec.min_fill_frac * spec.capacity_m;
    let max_allowed = spec.max_fill_frac * spec.capacity_m;
    let mut buf = spec.initial_buffer_m;
    if buf < min_allowed || buf > max_allowed {
        return Err(PhysicalVerifyError::AccumulatorBoundViolated {
            event_index: 0,
            time_s: 0.0,
            buffer_m: buf,
            min_buffer_m: min_allowed,
            max_buffer_m: max_allowed,
        });
    }

    let mut min_obs = buf;
    let mut max_obs = buf;
    let mut total_supplied = 0.0_f64;
    let mut total_consumed = 0.0_f64;
    let mut t_cur = 0.0_f64;

    for (idx, ev) in events.iter().enumerate() {
        check_finite("duration_s", ev.duration_s)?;
        check_finite("intake_speed_m_s", ev.intake_speed_m_s)?;
        if ev.duration_s < 0.0 || ev.intake_speed_m_s < 0.0 {
            return Err(PhysicalVerifyError::InvalidParameter {
                detail: "timeline event duration and intake_speed must be non-negative",
            });
        }
        if ev.duration_s == 0.0 {
            continue;
        }
        let n_sub = (ev.duration_s / spec.max_substep_s).ceil().max(1.0) as usize;
        let dt = ev.duration_s / (n_sub as f64);
        for _ in 0..n_sub {
            // Midpoint RK2 step for smooth deterministic accuracy
            let v1 = (spec.nominal_supply_m_s + spec.kp_s_inv * (spec.target_buffer_m - buf))
                .clamp(spec.v_supply_min_m_s, spec.v_supply_max_m_s);
            let buf_mid = buf + 0.5 * dt * (v1 - ev.intake_speed_m_s);
            let v2 = (spec.nominal_supply_m_s + spec.kp_s_inv * (spec.target_buffer_m - buf_mid))
                .clamp(spec.v_supply_min_m_s, spec.v_supply_max_m_s);
            buf += dt * (v2 - ev.intake_speed_m_s);
            total_supplied += dt * v2;
            total_consumed += dt * ev.intake_speed_m_s;
            t_cur += dt;

            if buf < min_allowed || buf > max_allowed {
                return Err(PhysicalVerifyError::AccumulatorBoundViolated {
                    event_index: idx,
                    time_s: t_cur,
                    buffer_m: buf,
                    min_buffer_m: min_allowed,
                    max_buffer_m: max_allowed,
                });
            }
            min_obs = min_obs.min(buf);
            max_obs = max_obs.max(buf);
        }
    }

    Ok(AccumulatorReport {
        min_buffer_m: min_obs,
        max_buffer_m: max_obs,
        final_buffer_m: buf,
        total_supplied_m: total_supplied,
        total_consumed_m: total_consumed,
    })
}
