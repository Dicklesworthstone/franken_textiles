//! Continuous yarn-dyeing physical hazard verifier & deterministic machine emitter (`FTX-K16`).
//!
//! Enforces:
//! 1. Sequential Euler–Eytelwein Capstan tension cascade vs dry & wet-tenacity breaking limits;
//! 2. Thermoplastic `T_g` creep margin (`oven_temp_c <= yarn_tg_c - 15 C`);
//! 3. Dual-sided thermal fixation / scorch dwell window (`tau_fix <= L/v_max <= L/v_min <= tau_scorch`);
//! 4. Sacrificial startup/shutdown ramp leaders covering `applicator_to_feeder_path_m`;
//! 5. Regime III P-trimmed dancer-arm accumulator ODE bounds (`f_min*L_cap <= L_buf(t) <= f_max*L_cap`)
//!    across knit passes, reversals, transfers, racks, and operator pauses;
//! 6. Child/infant wash-off, ISO 105-C06, ISO 105-X12, and saliva fastness gates;
//! 7. Deterministic `.csv`, `.gcode`, and sealed `ftx-dye-cert/1` (`hardware_execution_authorized: false`).

pub mod lifted_physical_verify;

use std::collections::BTreeMap;
use std::fmt::Write as _;

pub use lifted_physical_verify::{
    PHYSICAL_VERIFY_GOLDEN_FNV64, PHYSICAL_VERIFY_GOLDEN_SHA256,
    compute_ftx_golden_digests as compute_ftx_physical_verify_golden_digests,
};

use ftx_core::receipt::{canonical_json_sha256, sha256_hex};
use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::dye::{
    DYE_PROGRAM_SCHEMA, DyeMachineProfile, DyePlanUncertaintyReceipt, DyeSegment, DyeingRegime,
    OpticalMeasurementBasis, YarnDyeProgram, YarnDyeingQualification,
};
use ftx_pattern::knit::{CalibrationSwatchCaps, FourClaimsVerdict, WearerAgeClass};
use ftx_pattern::materials::{Evidence, Source};
use serde::{Deserialize, Serialize};

/// Schema tag for sealed yarn-dyeing machine certificates.
pub const DYE_CERT_SCHEMA: &str = "ftx-dye-cert/1";

/// Physical hazard verification telemetry for one [`YarnDyeProgram`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DyeHazardReport {
    /// Peak predicted dry-zone tension along capstan guides, in Newtons.
    pub peak_dry_tension_n: f64,
    /// Peak predicted wet-zone tension along capstan guides, in Newtons.
    pub peak_wet_tension_n: f64,
    /// Minimum wet-tenacity safety factor (`wet_breaking_n / peak_wet_tension_n`).
    pub min_wet_safety_factor: f64,
    /// Minimum oven fixation dwell time across all segments, in seconds.
    pub min_oven_dwell_s: f64,
    /// Maximum oven scorch dwell time across all segments, in seconds.
    pub max_oven_dwell_s: f64,
    /// Minimum and maximum dancer-arm accumulator buffer fill `[min_m, max_m]` (Regime III only).
    pub accumulator_buffer_range_m: Option<[f64; 2]>,
    /// Ordered list of all passed physical hazard checks.
    pub checks_passed: Vec<String>,
}

#[derive(Serialize)]
struct DyeCertSealView<'a> {
    schema: &'a str,
    program_sha256: &'a str,
    machine_sha256: &'a str,
    qualification_sha256: &'a Option<String>,
    uncertainty_receipt_sha256: &'a Option<String>,
    wearer_age_class: WearerAgeClass,
    hardware_execution_authorized: bool,
    physical_dyeing_validated: bool,
    hazard_report: &'a DyeHazardReport,
    four_claims: &'a FourClaimsVerdict,
}

/// Sealed `ftx-dye-cert/1` continuous dyeing machine certificate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DyeMachineCert {
    /// Must equal [`DYE_CERT_SCHEMA`].
    pub schema: String,
    /// Canonical SHA-256 of the verified [`YarnDyeProgram`].
    pub program_sha256: String,
    /// Canonical SHA-256 of the [`DyeMachineProfile`].
    pub machine_sha256: String,
    /// Optional SHA-256 of [`YarnDyeingQualification`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualification_sha256: Option<String>,
    /// Optional SHA-256 of sealed Seam-4 [`DyePlanUncertaintyReceipt`] (`FTX-K13`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertainty_receipt_sha256: Option<String>,
    /// Required wearer age class.
    pub wearer_age_class: WearerAgeClass,
    /// ALWAYS `false`: software verification never authorizes unattended dye-rig execution.
    pub hardware_execution_authorized: bool,
    /// ALWAYS `false`: software verification never proves physical color/fastness without Exp-4 wash test.
    pub physical_dyeing_validated: bool,
    /// Verified physical hazard report.
    pub hazard_report: DyeHazardReport,
    /// Four-Claims separation record (`fit_claimed: false`).
    pub four_claims: FourClaimsVerdict,
    /// Sealed canonical SHA-256 over all fields above.
    pub cert_sha256: String,
}

impl DyeMachineCert {
    /// Verifies seal integrity and constitutional no-claim booleans on `ftx-dye-cert/1`.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] on wrong schema or [`RefusalCode::VerificationMismatch`]
    /// if tampered or if safety booleans were flipped to `true`.
    pub fn verify_integrity(&self) -> Result<(), Refusal> {
        if self.schema != DYE_CERT_SCHEMA {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unexpected dye cert schema '{}'", self.schema),
            ));
        }
        if self.hardware_execution_authorized
            || self.physical_dyeing_validated
            || self.four_claims.fit_claimed
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye machine certificate violates constitutional no-claim invariants (hardware_execution_authorized, physical_dyeing_validated, and fit_claimed must be false)",
            ));
        }
        let view = DyeCertSealView {
            schema: &self.schema,
            program_sha256: &self.program_sha256,
            machine_sha256: &self.machine_sha256,
            qualification_sha256: &self.qualification_sha256,
            uncertainty_receipt_sha256: &self.uncertainty_receipt_sha256,
            wearer_age_class: self.wearer_age_class,
            hardware_execution_authorized: self.hardware_execution_authorized,
            physical_dyeing_validated: self.physical_dyeing_validated,
            hazard_report: &self.hazard_report,
            four_claims: &self.four_claims,
        };
        let expected = canonical_json_sha256(&view)?;
        if expected != self.cert_sha256 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye machine certificate cert_sha256 mismatch (tampered)",
            ));
        }
        Ok(())
    }
}

/// Complete exported yarn-dyeing controller bundle.
#[derive(Clone, Debug)]
pub struct DyeExportBundle {
    /// Deterministic tabular schedule CSV (`s_start_m,s_end_m,speed_m_s,fiducial,dose_0,...`).
    pub schedule_csv: String,
    /// Deterministic motion/dosing controller G-code (`G1` arc advance + `M` channel valve commands).
    pub controller_gcode: String,
    /// Sealed `ftx-dye-cert/1` certificate.
    pub cert: DyeMachineCert,
    /// Pretty JSON of `cert`.
    pub cert_json: String,
    /// SHA-256 of `controller_gcode`.
    pub gcode_sha256: String,
}

/// Complete `Exp-4` stepped bleed, shrinkage, tenacity, and colorfastness calibration swatch kit (`FTX-K16`).
#[derive(Clone, Debug)]
pub struct DyeBleedSwatchBundle {
    /// Hard-capped `CalibrationSwatchOnly` (`not_for_garment_wear: true`, `<= 40 m`) stepped dye program.
    pub program: YarnDyeProgram,
    /// Verified CSV, G-code, and sealed `ftx-dye-cert/1` bundle.
    pub export: DyeExportBundle,
    /// Blank `YarnDyeingQualification` template bound to exact `material_sha256` and `dye_machine_sha256`.
    pub qualification_template: YarnDyeingQualification,
    /// Deterministic JSON of `qualification_template`.
    pub qualification_template_json: String,
}

/// Verifies every physical hazard invariant of a [`YarnDyeProgram`] against [`DyeMachineProfile`]
/// and [`YarnDyeingQualification`], then emits deterministic `.csv`, `.gcode`, and `ftx-dye-cert/1`.
///
/// # Errors
/// Fails closed with [`RefusalCode::MaterialProcessHazard`], [`RefusalCode::UnqualifiedProcess`],
/// or [`RefusalCode::VerificationMismatch`] on any hazard or missing qualification.
pub fn verify_and_export_dye_program(
    program: &YarnDyeProgram,
    machine: &DyeMachineProfile,
    qualification: Option<&YarnDyeingQualification>,
    expected_material_sha256: Option<&str>,
) -> Result<DyeExportBundle, Refusal> {
    verify_and_export_dye_program_with_receipt(
        program,
        machine,
        qualification,
        expected_material_sha256,
        None,
    )
}

/// Verifies every physical hazard invariant of a [`YarnDyeProgram`] against [`DyeMachineProfile`],
/// [`YarnDyeingQualification`], and an optional sealed Seam-4 [`DyePlanUncertaintyReceipt`] (`FTX-K13`),
/// then emits deterministic `.csv`, `.gcode`, and `ftx-dye-cert/1` stamped with `uncertainty_receipt_sha256`.
///
/// # Errors
/// Fails closed with [`RefusalCode::MaterialProcessHazard`], [`RefusalCode::UnqualifiedProcess`],
/// or [`RefusalCode::VerificationMismatch`] on any hazard, missing qualification, or tampered receipt.
pub fn verify_and_export_dye_program_with_receipt(
    program: &YarnDyeProgram,
    machine: &DyeMachineProfile,
    qualification: Option<&YarnDyeingQualification>,
    expected_material_sha256: Option<&str>,
    uncertainty_receipt: Option<&DyePlanUncertaintyReceipt>,
) -> Result<DyeExportBundle, Refusal> {
    program.validate()?;
    machine.validate()?;
    let machine_sha256 = machine.canonical_sha256()?;
    if program.machine_sha256 != machine_sha256 {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "dye program machine_sha256 does not match target DyeMachineProfile",
        ));
    }

    // Qualification & wearer child/infant fastness gate
    let (qual_sha, dry_break_n, wet_break_n, yarn_tg_c) = if program.wearer_age_class
        == WearerAgeClass::CalibrationSwatchOnly
    {
        if let Some(q) = qualification {
            let mat_sha = expected_material_sha256.unwrap_or(&q.material_sha256);
            q.validate_for_wearer(
                WearerAgeClass::CalibrationSwatchOnly,
                mat_sha,
                &machine_sha256,
            )?;
            let dry = q.yarn_breaking_force_n;
            let wet = dry * q.wet_tenacity_retention_ratio;
            (Some(q.canonical_sha256()?), dry, wet, q.yarn_tg_c)
        } else {
            // Conservative fail-closed swatch baseline (explicitly stamped unvalidated)
            (None, 6.0, 4.0, None)
        }
    } else {
        let Some(q) = qualification else {
            return Err(Refusal::new(
                RefusalCode::UnqualifiedProcess,
                "wearable dyed garment requires a qualified YarnDyeingQualification (Exp-4)",
            )
            .repair("run an Exp-4 bleed/shrinkage/fastness coupon test and pass `--dye-qual`"));
        };
        let mat_sha = expected_material_sha256.unwrap_or(&q.material_sha256);
        q.validate_for_wearer(program.wearer_age_class, mat_sha, &machine_sha256)?;
        let dry = q.yarn_breaking_force_n;
        let wet = dry * q.wet_tenacity_retention_ratio;
        (Some(q.canonical_sha256()?), dry, wet, q.yarn_tg_c)
    };
    if let Some(bound_qual_sha) = &program.qualification_sha256
        && qual_sha.as_deref() != Some(bound_qual_sha.as_str())
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "dye program qualification_sha256 does not match supplied YarnDyeingQualification",
        ));
    }
    if program.name.contains(['\n', '\r']) || machine.id.contains(['\n', '\r']) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "dye program name and machine id cannot contain line breaks",
        ));
    }
    for p in &machine.primaries {
        if p.id.contains(['\n', '\r', ',']) {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "dye primary id '{}' cannot contain commas or line breaks",
                    p.id
                ),
            ));
        }
    }

    if program.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
        let last_end_m = program.segments.last().map_or(0.0, |s| s.s_end_m);
        let total_yarn_m = program.startup_leader_m + last_end_m + program.shutdown_trailer_m;
        if total_yarn_m > CalibrationSwatchCaps::MAX_YARN_M + 1e-9 {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!(
                    "calibration dye swatch total yarn length {total_yarn_m:.2} m exceeds hard cap {:.1} m",
                    CalibrationSwatchCaps::MAX_YARN_M
                ),
            ));
        }
    }

    // 1. Sequential Euler-Eytelwein Capstan tension cascade delegated to lifted `fs-fab::kernel::physical_verify` (`FTX-K16`)
    for pin in &machine.guide_capstan_pins {
        let factor = ftx_core::det::exp(pin.mu_friction * pin.wrap_angle_rad);
        if !factor.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "Capstan tension cascade overflowed to non-finite tension",
            ));
        }
    }
    let dry_limit_n = 0.65 * dry_break_n;
    let wet_limit_n = 0.55 * wet_break_n;
    if !dry_limit_n.is_finite()
        || !wet_limit_n.is_finite()
        || dry_limit_n <= 0.0
        || wet_limit_n <= 0.0
    {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "yarn dry and wet breaking force limits must be finite and strictly positive",
        ));
    }
    let (peak_dry, peak_wet) = if machine.entry_tension_n == 0.0 {
        (0.0_f64, 0.0_f64)
    } else {
        let lifted_pins: Vec<lifted_physical_verify::GuidePinContact> = machine
            .guide_capstan_pins
            .iter()
            .map(|p| lifted_physical_verify::GuidePinContact {
                friction_mu: p.mu_friction,
                wrap_angle_rad: p.wrap_angle_rad,
                is_wet_zone: p.wet_zone,
            })
            .collect();
        let any_wet_pin = lifted_pins.iter().any(|p| p.is_wet_zone);
        // Handle wet-strengthened fibers (e.g. linen where wet_limit_n > dry_limit_n) without
        // clamping `wet_retention_ratio` below its true limit: pass `max(dry_limit_n, wet_limit_n)`
        // as the cascade dry ceiling when wet-strengthened and check `peak_dry > dry_limit_n` right after.
        let (cascade_dry_tenacity, cascade_wet_retention) =
            if any_wet_pin && wet_limit_n > dry_limit_n {
                (wet_limit_n, Some(1.0))
            } else if any_wet_pin {
                (dry_limit_n, Some(wet_limit_n / dry_limit_n))
            } else {
                (dry_limit_n, None)
            };
        let cap_spec = lifted_physical_verify::CapstanCascadeSpec {
            inlet_tension_n: machine.entry_tension_n,
            pins: lifted_pins,
            dry_tenacity_n: Some(cascade_dry_tenacity),
            wet_retention_ratio: cascade_wet_retention,
            safety_factor: 1.0,
        };
        let cap_rep = lifted_physical_verify::verify_capstan_cascade::<
            lifted_physical_verify::FtxDetMath,
        >(&cap_spec)
        .map_err(lifted_physical_verify::physical_verify_error_to_refusal)?;
        (cap_rep.peak_dry_tension_n, cap_rep.peak_wet_tension_n)
    };
    let min_wet_safety_factor = if peak_wet > 1e-12 {
        wet_break_n / peak_wet
    } else {
        f64::INFINITY
    };
    if peak_dry > dry_limit_n {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "Capstan dry yarn tension {peak_dry:.2} N exceeds 65% of breaking force ({dry_break_n:.2} N)"
            ),
        ));
    }
    if peak_wet > wet_limit_n {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "Capstan wet yarn tension {peak_wet:.2} N exceeds 55% of wet breaking force ({wet_break_n:.2} N)"
            ),
        ));
    }

    // 2-4. Thermoplastic T_g creep guard, dual-sided thermal dwell, dose bounds, and sacrificial leaders
    // delegated to lifted `fs-fab::kernel::physical_verify::verify_thermal_dwell` (`FTX-K16`).
    let req_fix_dwell = machine
        .primaries
        .iter()
        .map(|p| p.min_fixation_dwell_s)
        .fold(0.0_f64, f64::max);
    let mut max_speed_seen = 0.0_f64;
    let mut speed_bands = Vec::with_capacity(program.segments.len());
    for (idx, seg) in program.segments.iter().enumerate() {
        if seg.target_speed_m_s < machine.min_line_speed_m_s
            || seg.target_speed_m_s > machine.max_line_speed_m_s
        {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!(
                    "segment {idx} speed {:.4} m/s outside machine envelope [{:.4}, {:.4}] m/s",
                    seg.target_speed_m_s, machine.min_line_speed_m_s, machine.max_line_speed_m_s
                ),
            ));
        }
        max_speed_seen = max_speed_seen.max(seg.target_speed_m_s);
        speed_bands.push((seg.target_speed_m_s, seg.target_speed_m_s));
        if seg.doses.len() != machine.primaries.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("segment {idx} dose count disagrees with machine primary count"),
            ));
        }
        for (p, &d) in seg.doses.iter().enumerate() {
            if d > machine.primaries[p].max_dose_per_m + 1e-9 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "segment {idx} primary '{}' dose {d:.4} exceeds max {:.4}",
                        machine.primaries[p].id, machine.primaries[p].max_dose_per_m
                    ),
                ));
            }
        }
    }
    let ramp_len = (max_speed_seen * max_speed_seen) / (2.0 * machine.max_line_accel_m_s2);
    if program.shutdown_trailer_m + 1e-9 < ramp_len {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "shutdown_trailer_m {:.3} m is shorter than required deceleration ramp {:.3} m",
                program.shutdown_trailer_m, ramp_len
            ),
        ));
    }
    let min_leader = ramp_len.max(machine.applicator_to_feeder_path_m);
    let thermal_spec = lifted_physical_verify::ThermalDwellSpec {
        oven_length_m: machine.oven_length_m,
        oven_temp_c: machine.oven_temp_c,
        glass_transition_tg_c: yarn_tg_c,
        tg_creep_margin_c: 15.0,
        tau_fix_min_s: Some(req_fix_dwell.max(1e-12)),
        tau_scorch_max_s: Some(machine.scorch_max_dwell_s),
        applicator_to_feeder_path_m: machine.applicator_to_feeder_path_m,
        ramp_length_m: ramp_len,
        startup_leader_m: program.startup_leader_m + 1e-9,
        // Deceleration trailer bound is verified explicitly above against `ramp_len`;
        // applicator-to-feeder lead-in applies to the startup leader.
        shutdown_trailer_m: (program.shutdown_trailer_m + 1e-9).max(min_leader),
        segment_speed_bands_m_s: speed_bands,
    };
    let thermal_rep = lifted_physical_verify::verify_thermal_dwell(&thermal_spec)
        .map_err(lifted_physical_verify::physical_verify_error_to_refusal)?;
    let mut min_dwell = thermal_rep.min_dwell_observed_s;
    let mut max_dwell = thermal_rep.max_dwell_observed_s;

    // 5. Regime II hardware sensor gate & Regime III P-trimmed dancer-arm accumulator ODE verification
    if !machine.has_optical_fiducial_sensor
        && (program.regime == DyeingRegime::Regime2FiducialSynced
            || program.segments.iter().any(|seg| seg.fiducial_mark))
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "optical fiducial mark or Regime II fiducial-synced dyeing refused: machine lacks optical fiducial sensor",
        )
        .repair("disable fiducial_mark flags or select a dye machine equipped with an optical fiducial sensor"));
    }
    let accumulator_buffer_range_m = if program.regime == DyeingRegime::Regime3InlineDancer {
        let Some(acc) = &machine.accumulator else {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "Regime III inline dyeing refused: machine profile lacks dancer-arm accumulator",
            ));
        };
        let tl = program.regime3_intake_timeline.as_ref().ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "Regime III requires regime3_intake_timeline",
            )
        })?;
        let lo_m = acc.min_fill_fraction * acc.capacity_m;
        let hi_m = acc.max_fill_fraction * acc.capacity_m;
        let mut buf = acc.initial_buffer_preload_m;
        if buf < lo_m || buf > hi_m {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!(
                    "Regime III initial dancer preload {buf:.3} m lies outside safe buffer bounds [{lo_m:.3}, {hi_m:.3}] m"
                ),
            )
            .repair("adjust initial_buffer_preload_m within the safe accumulator fill fraction"));
        }
        let mut v_dye = 0.5 * (machine.min_line_speed_m_s + machine.max_line_speed_m_s);
        let mut min_v_dye = v_dye;
        let mut max_v_dye = v_dye;
        let mut min_buf = buf;
        let mut max_buf = buf;
        let mut total_intake_m = 0.0_f64;

        const MAX_TOTAL_ACCUMULATOR_STEPS: usize = 5_000_000;
        let mut total_steps: usize = 0;
        for (ev_idx, ev) in tl.events.iter().enumerate() {
            total_intake_m += ev.yarn_intake_speed_m_s * ev.duration_s;
            let raw_steps = (ev.duration_s / tl.dt_verify_s).ceil().max(1.0);
            if !raw_steps.is_finite() || raw_steps > 1_000_000.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "Regime III intake event #{ev_idx} requires too many verification substeps ({raw_steps:.0} > 1_000_000)"
                    ),
                ));
            }
            let steps = raw_steps as usize;
            total_steps = total_steps.saturating_add(steps);
            if total_steps > MAX_TOTAL_ACCUMULATOR_STEPS {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "Regime III intake timeline exceeds {MAX_TOTAL_ACCUMULATOR_STEPS} total verification substeps"
                    ),
                ));
            }
            let dt = ev.duration_s / (steps as f64);
            for _ in 0..steps {
                // Proportional trim controller steering dye line speed inside [v_min, v_max] with accel cap
                let v_cmd = (ev.yarn_intake_speed_m_s
                    + acc.dancer_kp_s_inv * (acc.target_buffer_m - buf))
                    .clamp(machine.min_line_speed_m_s, machine.max_line_speed_m_s);
                let max_dv = machine.max_line_accel_m_s2 * dt;
                v_dye += (v_cmd - v_dye).clamp(-max_dv, max_dv);
                v_dye = v_dye.clamp(machine.min_line_speed_m_s, machine.max_line_speed_m_s);
                min_v_dye = min_v_dye.min(v_dye);
                max_v_dye = max_v_dye.max(v_dye);
                buf += (v_dye - ev.yarn_intake_speed_m_s) * dt;
                min_buf = min_buf.min(buf);
                max_buf = max_buf.max(buf);
                if buf < lo_m || buf > hi_m {
                    return Err(Refusal::new(
                        RefusalCode::MaterialProcessHazard,
                        format!(
                            "Regime III dancer accumulator breached [{lo_m:.3}, {hi_m:.3}] m during {:?} event #{ev_idx} (buffer={buf:.3} m)",
                            ev.kind
                        ),
                    )
                    .repair("increase dancer capacity, shorten zero-feed pause/transfer dwells, or switch to offline Regime I/II/IV"));
                }
            }
        }
        let available_yarn_m =
            program.segments.last().map_or(0.0, |s| s.s_end_m) + acc.initial_buffer_preload_m;
        if total_intake_m > available_yarn_m + 1e-6 {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!(
                    "Regime III Knitout intake timeline consumes {total_intake_m:.3} m, exceeding available programmed + preloaded yarn ({available_yarn_m:.3} m)"
                ),
            )
            .repair("plan the dye program against the full matching KnitDoc/Knitout yarn length before inline export"));
        }
        min_dwell = min_dwell.min(machine.oven_length_m / max_v_dye);
        max_dwell = max_dwell.max(machine.oven_length_m / min_v_dye);
        if min_dwell + 1e-9 < req_fix_dwell || max_dwell > machine.scorch_max_dwell_s + 1e-9 {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!(
                    "Regime III inline dancer speed range [{min_v_dye:.4}, {max_v_dye:.4}] m/s yields oven dwell [{min_dwell:.2}, {max_dwell:.2}] s outside [{req_fix_dwell:.2}, {:.2}] s",
                    machine.scorch_max_dwell_s
                ),
            ));
        }
        let inline_ramp_len = (max_v_dye * max_v_dye) / (2.0 * machine.max_line_accel_m_s2);
        if program.startup_leader_m + 1e-9 < inline_ramp_len
            || program.shutdown_trailer_m + 1e-9 < inline_ramp_len
        {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!(
                    "Regime III inline dancer peak speed {max_v_dye:.4} m/s requires ramp length {inline_ramp_len:.3} m, exceeding startup_leader_m ({:.3} m) or shutdown_trailer_m ({:.3} m)",
                    program.startup_leader_m, program.shutdown_trailer_m
                ),
            )
            .repair("increase startup_leader_m and shutdown_trailer_m to cover max_line_speed_m_s braking distance"));
        }
        Some([min_buf, max_buf])
    } else {
        None
    };

    let hazard_report = DyeHazardReport {
        peak_dry_tension_n: peak_dry,
        peak_wet_tension_n: peak_wet,
        min_wet_safety_factor: if min_wet_safety_factor.is_finite() {
            min_wet_safety_factor
        } else {
            999.0
        },
        min_oven_dwell_s: min_dwell,
        max_oven_dwell_s: max_dwell,
        accumulator_buffer_range_m,
        checks_passed: vec![
            "1_capstan_dry_and_wet_tenacity".to_string(),
            "2_thermoplastic_tg_creep_guard".to_string(),
            "3_dual_sided_fixation_and_scorch_dwell".to_string(),
            "4_sacrificial_ramp_and_path_leaders".to_string(),
            "5_regime_sensor_and_accumulator_bounds".to_string(),
            "6_wearer_age_and_fastness_gates".to_string(),
        ],
    };

    // Emit deterministic CSV schedule
    let mut csv = String::new();
    csv.push_str("s_start_m,s_end_m,target_speed_m_s,fiducial_mark");
    for p in &machine.primaries {
        let _ = write!(csv, ",dose_{}", p.id);
    }
    csv.push('\n');
    for seg in &program.segments {
        let _ = write!(
            csv,
            "{:.6},{:.6},{:.5},{}",
            seg.s_start_m,
            seg.s_end_m,
            seg.target_speed_m_s,
            u8::from(seg.fiducial_mark)
        );
        for &d in &seg.doses {
            let _ = write!(csv, ",{d:.5}");
        }
        csv.push('\n');
    }

    // Emit deterministic motion/dosing G-code
    let mut gcode = String::new();
    let _ = writeln!(
        gcode,
        "; FrankenTextiles ftx-dye-program/1 ({})",
        program.name
    );
    let _ = writeln!(
        gcode,
        "; machine: {} | regime: {:?}",
        machine.id, program.regime
    );
    gcode.push_str("; hardware_execution_authorized: false\n");
    gcode.push_str("G21 ; millimetres\nG90 ; absolute yarn arc-length E\n");
    let _ = writeln!(gcode, "M104 S{:.1} ; oven setpoint C", machine.oven_temp_c);
    let leader_mm = program.startup_leader_m * 1000.0;
    let first_seg = &program.segments[0];
    let init_feed_mm_min = first_seg.target_speed_m_s * 60_000.0;
    let _ = writeln!(
        gcode,
        "G1 E{leader_mm:.3} F{init_feed_mm_min:.1} ; sacrificial startup leader"
    );
    if first_seg.s_start_m > 1e-12 {
        let pre_offset_mm = leader_mm + first_seg.s_start_m * 1000.0;
        gcode.push_str("M400 ALL=0 ; undyed pre-offset before first dyed segment\n");
        let _ = writeln!(
            gcode,
            "G1 E{pre_offset_mm:.3} F{init_feed_mm_min:.1} ; advance to s_start_m"
        );
    }
    for seg in &program.segments {
        let e_mm = leader_mm + seg.s_end_m * 1000.0;
        let feed = seg.target_speed_m_s * 60_000.0;
        if seg.fiducial_mark {
            gcode.push_str("M401 ; emit optical fiducial mark\n");
        }
        let dose_tokens: Vec<String> = seg
            .doses
            .iter()
            .enumerate()
            .map(|(i, d)| format!("P{i}={d:.4}"))
            .collect();
        let _ = writeln!(gcode, "M400 {} ; set primary doses", dose_tokens.join(" "));
        let _ = writeln!(gcode, "G1 E{e_mm:.3} F{feed:.1}");
    }
    let last_seg = program
        .segments
        .last()
        .expect("validated non-empty segments");
    let last_end_m = last_seg.s_end_m;
    let last_feed_mm_min = last_seg.target_speed_m_s * 60_000.0;
    let total_e_mm = leader_mm + last_end_m * 1000.0 + program.shutdown_trailer_m * 1000.0;
    gcode.push_str("M400 ALL=0 ; valves off\n");
    let _ = writeln!(
        gcode,
        "G1 E{total_e_mm:.3} F{last_feed_mm_min:.1} ; sacrificial shutdown trailer"
    );
    gcode.push_str("M104 S0 ; oven off\nM2 ; program end\n");

    verify_dye_export_readback(&csv, &gcode, program, machine)?;

    let program_sha256 = program.canonical_sha256()?;
    let mut hazard_report = hazard_report;
    let uncertainty_receipt_sha256 = if let Some(receipt) = uncertainty_receipt {
        receipt.verify_integrity()?;
        if receipt.program_sha256 != program_sha256 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye plan uncertainty receipt program_sha256 does not match YarnDyeProgram",
            ));
        }
        if receipt.machine_sha256 != machine_sha256 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye plan uncertainty receipt machine_sha256 does not match DyeMachineProfile",
            ));
        }
        if receipt.regime != program.regime {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye plan uncertainty receipt regime does not match YarnDyeProgram",
            ));
        }
        if let Some(rq) = &receipt.qualification_sha256
            && qual_sha.as_deref() != Some(rq.as_str())
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye plan uncertainty receipt qualification_sha256 does not match supplied YarnDyeingQualification",
            ));
        }
        if qual_sha.is_some() && receipt.qualification_sha256.is_none() {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "dye plan uncertainty receipt has no qualification_sha256 for the supplied YarnDyeingQualification",
            ));
        }
        hazard_report
            .checks_passed
            .push("7_uncertainty_receipt_verified".to_string());
        Some(receipt.payload_sha256.clone())
    } else {
        None
    };

    let gcode_sha256 = sha256_hex(gcode.as_bytes());
    let four_claims = FourClaimsVerdict {
        parity_basis: "ftx_dye_program_v1_verified".to_string(),
        physics_basis: if uncertainty_receipt_sha256.is_some() {
            "capstan_dwell_accumulator_km_transport_and_uncertainty_receipt".to_string()
        } else {
            "capstan_dwell_accumulator_and_km_transport".to_string()
        },
        fit_claimed: false,
        performance_basis: "unbenchmarked".to_string(),
    };
    let seal_view = DyeCertSealView {
        schema: DYE_CERT_SCHEMA,
        program_sha256: &program_sha256,
        machine_sha256: &machine_sha256,
        qualification_sha256: &qual_sha,
        uncertainty_receipt_sha256: &uncertainty_receipt_sha256,
        wearer_age_class: program.wearer_age_class,
        hardware_execution_authorized: false,
        physical_dyeing_validated: false,
        hazard_report: &hazard_report,
        four_claims: &four_claims,
    };
    let cert_sha256 = canonical_json_sha256(&seal_view)?;
    let cert = DyeMachineCert {
        schema: DYE_CERT_SCHEMA.to_string(),
        program_sha256,
        machine_sha256,
        qualification_sha256: qual_sha,
        uncertainty_receipt_sha256,
        wearer_age_class: program.wearer_age_class,
        hardware_execution_authorized: false,
        physical_dyeing_validated: false,
        hazard_report,
        four_claims,
        cert_sha256,
    };
    cert.verify_integrity()?;
    let cert_json = serde_json::to_string_pretty(&cert).map_err(|e| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            format!("cannot serialize dye certificate: {e}"),
        )
    })?;

    Ok(DyeExportBundle {
        schedule_csv: csv,
        controller_gcode: gcode,
        cert,
        cert_json,
        gcode_sha256,
    })
}

/// Independent read-back verifier for emitted dye schedule CSV and controller G-code (`FTX-K16`).
///
/// Re-parses every CSV row and G-code command to guarantee:
/// - exact segment count, monotonic non-overlapping arc ranges, speed envelope, and dose bounds;
/// - monotonic non-decreasing `G1 E` yarn advance (never reversing wet yarn through the oven/capstan);
/// - matching oven setpoint (`M104`), explicit safety disclaimer comment, and clean `M2` termination.
///
/// # Errors
/// [`RefusalCode::VerificationMismatch`] if either file fails read-back checks.
pub fn verify_dye_export_readback(
    schedule_csv: &str,
    controller_gcode: &str,
    program: &YarnDyeProgram,
    machine: &DyeMachineProfile,
) -> Result<(), Refusal> {
    program.validate()?;
    machine.validate()?;
    if program
        .segments
        .iter()
        .any(|seg| seg.doses.len() != machine.primaries.len())
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "dye read-back failed: segment dose channel count disagrees with machine primaries",
        ));
    }
    let req_fix_dwell = machine
        .primaries
        .iter()
        .map(|p| p.min_fixation_dwell_s)
        .fold(0.0_f64, f64::max);

    // 1. Parse and verify CSV schedule (exact per-segment fidelity and thermal dwell envelope)
    let mut csv_lines = schedule_csv.lines();
    let Some(header) = csv_lines.next() else {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "dye CSV read-back failed: empty schedule",
        ));
    };
    let mut expected_header = "s_start_m,s_end_m,target_speed_m_s,fiducial_mark".to_string();
    for p in &machine.primaries {
        let _ = write!(expected_header, ",dose_{}", p.id);
    }
    if header != expected_header {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "dye CSV read-back failed: header disagrees with machine primaries",
        ));
    }
    let expected_cols = 4 + machine.primaries.len();
    let mut parsed_rows = 0usize;
    let mut prev_end: Option<f64> = None;
    for (row_idx, line) in csv_lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let Some(expected_seg) = program.segments.get(parsed_rows) else {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "dye CSV row {row_idx} exceeds program segment count {}",
                    program.segments.len()
                ),
            ));
        };
        let cols: Vec<&str> = line.split(',').collect();
        if cols.len() != expected_cols {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "dye CSV row {row_idx} column count {} != expected {expected_cols}",
                    cols.len()
                ),
            ));
        }
        let s_start: f64 = cols[0].parse().map_err(|_| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye CSV row {row_idx} invalid s_start_m"),
            )
        })?;
        let s_end: f64 = cols[1].parse().map_err(|_| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye CSV row {row_idx} invalid s_end_m"),
            )
        })?;
        let speed: f64 = cols[2].parse().map_err(|_| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye CSV row {row_idx} invalid target_speed_m_s"),
            )
        })?;
        if !s_start.is_finite()
            || !s_end.is_finite()
            || s_end <= s_start
            || (s_start - expected_seg.s_start_m).abs() > 1e-5
            || (s_end - expected_seg.s_end_m).abs() > 1e-5
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye CSV row {row_idx} arc range disagrees with program segment"),
            ));
        }
        if let Some(pe) = prev_end
            && (s_start - pe).abs() > 1e-5
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "dye CSV row {row_idx} start {s_start} disconnected from previous end {pe}"
                ),
            ));
        }
        prev_end = Some(s_end);
        let dwell = machine.oven_length_m / speed;
        if !speed.is_finite()
            || speed <= 0.0
            || speed + 1e-5 < machine.min_line_speed_m_s
            || speed - 1e-5 > machine.max_line_speed_m_s
            || (speed - expected_seg.target_speed_m_s).abs() > 1e-4
            || dwell + 1e-2 < req_fix_dwell
            || dwell > machine.scorch_max_dwell_s + 1e-2
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye CSV row {row_idx} speed {speed} violates envelope or segment target"),
            ));
        }
        let fiducial = match cols[3] {
            "0" => false,
            "1" => true,
            other => {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye CSV row {row_idx} invalid fiducial flag '{other}'"),
                ));
            }
        };
        if fiducial != expected_seg.fiducial_mark {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye CSV row {row_idx} fiducial flag disagrees with program segment"),
            ));
        }
        for (p_idx, tok) in cols[4..].iter().enumerate() {
            let dose: f64 = tok.parse().map_err(|_| {
                Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye CSV row {row_idx} invalid dose token '{tok}'"),
                )
            })?;
            if !dose.is_finite()
                || dose < -1e-6
                || dose > machine.primaries[p_idx].max_dose_per_m + 1e-4
                || (dose - expected_seg.doses[p_idx]).abs() > 1e-4
            {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "dye CSV row {row_idx} primary {p_idx} dose {dose} out of range or disagrees with program"
                    ),
                ));
            }
        }
        parsed_rows += 1;
    }
    if parsed_rows != program.segments.len() {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "dye CSV row count {parsed_rows} != program segment count {}",
                program.segments.len()
            ),
        ));
    }

    // 2. Parse and verify G-code ordering, monotonicity, dosing, feed/dwell, and end position
    let leader_mm = program.startup_leader_m * 1000.0;
    let first_seg = &program.segments[0];
    let last_seg = program
        .segments
        .last()
        .expect("validated non-empty segments");
    let init_feed_mm_min = first_seg.target_speed_m_s * 60_000.0;
    let last_feed_mm_min = last_seg.target_speed_m_s * 60_000.0;
    let has_pre_offset = first_seg.s_start_m > 1e-12;
    let seg_g1_start = 1 + usize::from(has_pre_offset);
    let expected_g1 = seg_g1_start + program.segments.len() + 1;
    let last_end_m = last_seg.s_end_m;
    let expected_total_e_mm = leader_mm + last_end_m * 1000.0 + program.shutdown_trailer_m * 1000.0;
    let expected_fiducials = program
        .segments
        .iter()
        .filter(|seg| seg.fiducial_mark)
        .count();

    let mut seen_no_hw = false;
    let mut seen_g21 = false;
    let mut seen_g90 = false;
    let mut seen_oven_set = false;
    let mut seen_oven_off = false;
    let mut seen_m2 = false;
    let mut valves_off = true;
    let mut pending_fiducial = false;
    let mut pending_m400_for_seg: Option<usize> = None;
    let mut seg_m400_seen = 0usize;
    let mut fiducials_seen = 0usize;
    let mut prev_e_mm = -1.0_f64;
    let mut g1_count = 0usize;
    let expected_oven_set = format!("M104 S{:.1}", machine.oven_temp_c);

    for (line_idx, raw_line) in controller_gcode.lines().enumerate() {
        let line_no = line_idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen_m2 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye G-code line {line_no}: unexpected command after M2"),
            ));
        }
        if trimmed == "; hardware_execution_authorized: false" {
            seen_no_hw = true;
            continue;
        }
        if trimmed.starts_with(';') {
            continue;
        }
        let code = trimmed.split(';').next().unwrap_or("").trim();
        if code == "G21" {
            if seen_g21 || g1_count > 0 {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: duplicate or late G21"),
                ));
            }
            seen_g21 = true;
        } else if code == "G90" {
            if seen_g90 || g1_count > 0 {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: duplicate or late G90"),
                ));
            }
            seen_g90 = true;
        } else if code == expected_oven_set {
            if seen_oven_set || seen_oven_off || g1_count > 0 {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: misplaced oven setpoint '{code}'"),
                ));
            }
            seen_oven_set = true;
        } else if code == "M104 S0" {
            if !seen_oven_set || seen_oven_off || g1_count != expected_g1 || !valves_off {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: premature or duplicate oven shutoff"),
                ));
            }
            seen_oven_off = true;
        } else if code == "M2" {
            seen_m2 = true;
        } else if code == "M401" {
            if !machine.has_optical_fiducial_sensor
                || !seen_oven_set
                || seen_oven_off
                || pending_fiducial
                || pending_m400_for_seg.is_some()
                || g1_count != seg_g1_start + seg_m400_seen
                || program
                    .segments
                    .get(seg_m400_seen)
                    .is_none_or(|seg| !seg.fiducial_mark)
            {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: unexpected or unsupported M401 fiducial"),
                ));
            }
            pending_fiducial = true;
            fiducials_seen += 1;
        } else if code.starts_with("M400 ") {
            if !seen_oven_set || seen_oven_off {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: M400 outside active oven window"),
                ));
            }
            if code == "M400 ALL=0" {
                let valid_pre_offset = has_pre_offset && g1_count == 1;
                let valid_shutdown = g1_count == seg_g1_start + program.segments.len();
                if pending_fiducial
                    || pending_m400_for_seg.is_some()
                    || (!valid_pre_offset && !valid_shutdown)
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!("dye G-code line {line_no}: misplaced M400 ALL=0"),
                    ));
                }
                valves_off = true;
            } else {
                if pending_m400_for_seg.is_some() || g1_count != seg_g1_start + seg_m400_seen {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "dye G-code line {line_no}: misplaced or back-to-back M400 without aligned G1 move"
                        ),
                    ));
                }
                let Some(seg) = program.segments.get(seg_m400_seen) else {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!("dye G-code line {line_no}: excess M400 dosing command"),
                    ));
                };
                if seg.fiducial_mark != pending_fiducial {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "dye G-code line {line_no}: fiducial mark mismatch for segment {seg_m400_seen}"
                        ),
                    ));
                }
                let tokens: Vec<&str> = code.split_whitespace().skip(1).collect();
                if tokens.len() != machine.primaries.len() {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "dye G-code line {line_no}: M400 primary count {} != expected {}",
                            tokens.len(),
                            machine.primaries.len()
                        ),
                    ));
                }
                for (p_idx, tok) in tokens.iter().enumerate() {
                    let prefix = format!("P{p_idx}=");
                    let Some(val_str) = tok.strip_prefix(&prefix) else {
                        return Err(Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!(
                                "dye G-code line {line_no}: expected '{prefix}<dose>', got '{tok}'"
                            ),
                        ));
                    };
                    let dose: f64 = val_str.parse().map_err(|_| {
                        Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!("dye G-code line {line_no}: malformed dose token '{tok}'"),
                        )
                    })?;
                    if !dose.is_finite()
                        || dose < -1e-6
                        || dose > machine.primaries[p_idx].max_dose_per_m + 1e-3
                        || (dose - seg.doses[p_idx]).abs() > 1e-3
                    {
                        return Err(Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!(
                                "dye G-code line {line_no}: primary {p_idx} dose {dose} out of range or disagrees with segment {seg_m400_seen}"
                            ),
                        ));
                    }
                }
                pending_fiducial = false;
                pending_m400_for_seg = Some(seg_m400_seen);
                seg_m400_seen += 1;
                valves_off = false;
            }
        } else if code.starts_with("G1 ") {
            if !seen_g21 || !seen_g90 || !seen_oven_set || seen_oven_off {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: G1 move outside initialized oven window"),
                ));
            }
            let mut e_val: Option<f64> = None;
            let mut f_val: Option<f64> = None;
            for tok in code.split_whitespace().skip(1) {
                if let Some(rest) = tok.strip_prefix('E') {
                    if e_val.is_some() {
                        return Err(Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!("dye G-code line {line_no}: duplicate E parameter"),
                        ));
                    }
                    let parsed: f64 = rest.parse().map_err(|_| {
                        Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!("dye G-code line {line_no}: malformed E token '{tok}'"),
                        )
                    })?;
                    e_val = Some(parsed);
                } else if let Some(rest) = tok.strip_prefix('F') {
                    if f_val.is_some() {
                        return Err(Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!("dye G-code line {line_no}: duplicate F parameter"),
                        ));
                    }
                    let parsed: f64 = rest.parse().map_err(|_| {
                        Refusal::new(
                            RefusalCode::VerificationMismatch,
                            format!("dye G-code line {line_no}: malformed F token '{tok}'"),
                        )
                    })?;
                    f_val = Some(parsed);
                } else {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!("dye G-code line {line_no}: unexpected G1 token '{tok}'"),
                    ));
                }
            }
            let (Some(e_mm), Some(feed)) = (e_val, f_val) else {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: malformed G1 move '{code}'"),
                ));
            };
            if !e_mm.is_finite()
                || !feed.is_finite()
                || feed <= 0.0
                || e_mm < 0.0
                || e_mm + 1e-6 < prev_e_mm
            {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "dye G-code line {line_no}: non-monotonic or invalid move E={e_mm} (prev {prev_e_mm}) F={feed}"
                    ),
                ));
            }
            let speed_m_s = feed / 60_000.0;
            let dwell = machine.oven_length_m / speed_m_s;
            if speed_m_s + 1e-4 < machine.min_line_speed_m_s
                || speed_m_s - 1e-4 > machine.max_line_speed_m_s
                || dwell + 1e-2 < req_fix_dwell
                || dwell > machine.scorch_max_dwell_s + 1e-2
            {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "dye G-code line {line_no}: feed F={feed} ({speed_m_s:.4} m/s, dwell {dwell:.2}s) violates speed or oven dwell bounds"
                    ),
                ));
            }
            if g1_count == 0 {
                if !valves_off
                    || (e_mm - leader_mm).abs() > 0.01
                    || (feed - init_feed_mm_min).abs() > 0.5
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!("dye G-code line {line_no}: startup leader move mismatch"),
                    ));
                }
            } else if has_pre_offset && g1_count == 1 {
                let expected_pre = leader_mm + first_seg.s_start_m * 1000.0;
                if !valves_off
                    || (e_mm - expected_pre).abs() > 0.01
                    || (feed - init_feed_mm_min).abs() > 0.5
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!("dye G-code line {line_no}: undyed pre-offset move mismatch"),
                    ));
                }
            } else if g1_count >= seg_g1_start && g1_count < seg_g1_start + program.segments.len() {
                let seg_idx = g1_count - seg_g1_start;
                if pending_m400_for_seg != Some(seg_idx) {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "dye G-code line {line_no}: missing M400 dosing command for segment {seg_idx}"
                        ),
                    ));
                }
                pending_m400_for_seg = None;
                let seg = &program.segments[seg_idx];
                let expected_e = leader_mm + seg.s_end_m * 1000.0;
                let expected_f = seg.target_speed_m_s * 60_000.0;
                if (e_mm - expected_e).abs() > 0.01 || (feed - expected_f).abs() > 0.5 {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "dye G-code line {line_no}: segment {seg_idx} G1 E/F disagrees with program"
                        ),
                    ));
                }
            } else if g1_count == seg_g1_start + program.segments.len() {
                if !valves_off
                    || pending_m400_for_seg.is_some()
                    || (e_mm - expected_total_e_mm).abs() > 0.01
                    || (feed - last_feed_mm_min).abs() > 0.5
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "dye G-code line {line_no}: shutdown trailer move mismatch or valves still open"
                        ),
                    ));
                }
            } else {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("dye G-code line {line_no}: excess G1 move"),
                ));
            }
            prev_e_mm = e_mm;
            g1_count += 1;
        } else {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("dye G-code line {line_no}: unsupported command '{code}'"),
            ));
        }
    }
    if !seen_no_hw
        || !seen_g21
        || !seen_g90
        || !seen_oven_set
        || !seen_oven_off
        || !seen_m2
        || g1_count != expected_g1
        || seg_m400_seen != program.segments.len()
        || pending_m400_for_seg.is_some()
        || pending_fiducial
        || !valves_off
        || fiducials_seen != expected_fiducials
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "dye G-code read-back failed: missing mandatory setup/dosing/oven/M2 commands or G1 count mismatch",
        ));
    }
    Ok(())
}

/// Generates a hard-capped `Exp-4` stepped bleed, shrinkage, wet-tenacity, and fastness calibration
/// swatch kit (`CalibrationSwatchOnly`, `not_for_garment_wear: true`, total yarn `<= 40.0 m`)
/// alongside a blank [`YarnDyeingQualification`] template (`FTX-K16`).
///
/// # Errors
/// If `machine` is invalid or cannot admit a safe calibration speed inside its dual dwell window.
pub fn export_exp4_bleed_swatch_kit(
    machine: &DyeMachineProfile,
    yarn_id: &str,
    material_sha256: &str,
) -> Result<DyeBleedSwatchBundle, Refusal> {
    machine.validate()?;
    if yarn_id.trim().is_empty() || material_sha256.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "Exp-4 bleed swatch kit requires non-empty yarn_id and material_sha256",
        ));
    }
    let machine_sha256 = machine.canonical_sha256()?;
    // Choose the geometric-safe midpoint line speed inside BOTH machine speed bounds and oven dwell window.
    let req_fix = machine
        .primaries
        .iter()
        .map(|p| p.min_fixation_dwell_s)
        .fold(0.0_f64, f64::max);
    let v_lo = machine
        .min_line_speed_m_s
        .max(machine.oven_length_m / machine.scorch_max_dwell_s);
    let v_hi = if req_fix > 0.0 {
        machine
            .max_line_speed_m_s
            .min(machine.oven_length_m / req_fix)
    } else {
        machine.max_line_speed_m_s
    };
    if v_lo > v_hi {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "dye machine '{}' has no feasible line speed satisfying both fixation and scorch dwell bounds ([{v_lo:.4}, {v_hi:.4}] m/s)",
                machine.id
            ),
        ));
    }
    let v_nom = 0.5 * (v_lo + v_hi);
    let ramp_len = (v_nom * v_nom) / (2.0 * machine.max_line_accel_m_s2);
    let startup_leader_m = ramp_len.max(machine.applicator_to_feeder_path_m) + 0.05;
    let shutdown_trailer_m = ramp_len + 0.10;

    // Emit sharp 0.40 m stepped pulses per primary (25%, 50%, 100% of max_dose) separated by 0.20 m undyed gaps
    // so the operator can directly measure capillary bleed sigma_wick, shrinkage, and K/S curves.
    let mut segments = Vec::new();
    let mut cursor = 0.0_f64;
    let n_p = machine.primaries.len();
    let levels = [0.25_f64, 0.50_f64, 1.0_f64];
    for p_idx in 0..n_p {
        for &lvl in &levels {
            let mut doses = vec![0.0; n_p];
            doses[p_idx] = machine.primaries[p_idx].max_dose_per_m * lvl;
            segments.push(DyeSegment {
                s_start_m: cursor,
                s_end_m: cursor + 0.40,
                target_speed_m_s: v_nom,
                doses,
                fiducial_mark: false,
            });
            cursor += 0.40;
            segments.push(DyeSegment {
                s_start_m: cursor,
                s_end_m: cursor + 0.20,
                target_speed_m_s: v_nom,
                doses: vec![0.0; n_p],
                fiducial_mark: false,
            });
            cursor += 0.20;
        }
    }

    let mut metadata = BTreeMap::new();
    metadata.insert("experiment".to_string(), "Exp-4".to_string());
    metadata.insert("wearable_certified".to_string(), "false".to_string());
    let program = YarnDyeProgram {
        schema: DYE_PROGRAM_SCHEMA.to_string(),
        name: format!("exp4-bleed-swatch-{yarn_id}"),
        run_id: 0,
        yarn_id: yarn_id.to_string(),
        wearer_age_class: WearerAgeClass::CalibrationSwatchOnly,
        regime: DyeingRegime::Regime1AStripes,
        machine_sha256: machine_sha256.clone(),
        qualification_sha256: None,
        startup_leader_m,
        shutdown_trailer_m,
        segments,
        regime3_intake_timeline: None,
        expected_delta_e00_p50: None,
        expected_delta_e00_p95: None,
        gamut_floor_delta_e00: None,
        unreproducible_energy_fraction: None,
        not_for_garment_wear: true,
        metadata,
    };
    let export = verify_and_export_dye_program(&program, machine, None, Some(material_sha256))?;

    let mut conditioning = BTreeMap::new();
    conditioning.insert(
        "protocol".to_string(),
        "dye Exp-4 stepped pulse strip -> fix -> soap wash-off -> dry flat 24h -> measure sigma_wick_mm, axial shrinkage %, wet tenacity, spectrophotometer K/S, and ISO 105 fastness".to_string(),
    );
    let qualification_template = YarnDyeingQualification {
        id: format!("exp4-{}-{yarn_id}", machine.id),
        material_sha256: material_sha256.to_string(),
        dye_machine_sha256: machine_sha256,
        yarn_lot_id: "FILL_IN_YARN_LOT_ID".to_string(),
        dye_lot_id: "FILL_IN_DYE_LOT_ID".to_string(),
        wick_dispersion_mm: 1.5,
        shrinkage_axial_pct: 2.0,
        wet_tenacity_retention_ratio: 0.90,
        yarn_breaking_force_n: 8.0,
        yarn_tg_c: None,
        optical_measurement_basis: OpticalMeasurementBasis::EstimateOnly,
        washing_off_validated: false,
        iso_105_c06_grade: None,
        iso_105_x12_wet_rub_grade: None,
        saliva_fastness_validated: false,
        evidence: Evidence::Estimate,
        source: Source {
            reference: "local:unmeasured_exp4_template".to_string(),
            accessed_on: "YYYY-MM-DD".to_string(),
            note: "Replace with physically measured Exp-4 coupon values before dyeing wearable garments".to_string(),
        },
        method: "Exp-4 stepped bleed/shrinkage/fastness swatch".to_string(),
        conditioning,
        allow_estimates: false,
    };
    let qualification_template_json = serde_json::to_string_pretty(&qualification_template)
        .map_err(|e| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("cannot serialize Exp-4 dye qualification template: {e}"),
            )
        })?;
    Ok(DyeBleedSwatchBundle {
        program,
        export,
        qualification_template,
        qualification_template_json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_pattern::dye::{IntakeEvent, IntakeEventKind, Regime3IntakeTimeline};

    #[test]
    fn dye_verifier_catches_accumulator_overflow_and_emits_verified_bundle() {
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let mhash = machine.canonical_sha256().unwrap();
        let qual = YarnDyeingQualification {
            id: "exp4-cotton".to_string(),
            material_sha256: "mat-cotton".to_string(),
            dye_machine_sha256: mhash.clone(),
            yarn_lot_id: "lot-1".to_string(),
            dye_lot_id: "dye-1".to_string(),
            wick_dispersion_mm: 1.5,
            shrinkage_axial_pct: 2.0,
            wet_tenacity_retention_ratio: 0.95,
            yarn_breaking_force_n: 9.0,
            yarn_tg_c: None,
            optical_measurement_basis: OpticalMeasurementBasis::SpectrophotometerD65_10Deg,
            washing_off_validated: true,
            iso_105_c06_grade: Some(4.5),
            iso_105_x12_wet_rub_grade: Some(4.5),
            saliva_fastness_validated: true,
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:exp4".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "cotton coupon".to_string(),
            },
            method: "steam fix + soap wash".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        let mut prog = YarnDyeProgram {
            schema: DYE_PROGRAM_SCHEMA.to_string(),
            name: "inline-toddler-stripe".to_string(),
            run_id: 0,
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            regime: DyeingRegime::Regime3InlineDancer,
            machine_sha256: mhash,
            qualification_sha256: Some(qual.canonical_sha256().unwrap()),
            startup_leader_m: 1.4,
            shutdown_trailer_m: 0.3,
            segments: vec![
                DyeSegment {
                    s_start_m: 0.0,
                    s_end_m: 1.0,
                    target_speed_m_s: 0.08,
                    doses: vec![0.4, 0.1, 0.0, 0.0],
                    fiducial_mark: false,
                },
                DyeSegment {
                    s_start_m: 1.0,
                    s_end_m: 2.0,
                    target_speed_m_s: 0.08,
                    doses: vec![0.0, 0.5, 0.3, 0.0],
                    fiducial_mark: false,
                },
            ],
            regime3_intake_timeline: Some(Regime3IntakeTimeline {
                events: vec![
                    IntakeEvent {
                        duration_s: 8.0,
                        yarn_intake_speed_m_s: 0.08,
                        kind: IntakeEventKind::KnitPass,
                    },
                    IntakeEvent {
                        duration_s: 2.0,
                        yarn_intake_speed_m_s: 0.0,
                        kind: IntakeEventKind::ReversalDwell,
                    },
                ],
                dt_verify_s: 0.05,
            }),
            expected_delta_e00_p50: Some(1.6),
            expected_delta_e00_p95: Some(2.9),
            gamut_floor_delta_e00: Some(0.8),
            unreproducible_energy_fraction: Some(0.04),
            not_for_garment_wear: false,
            metadata: BTreeMap::new(),
        };

        let bundle =
            verify_and_export_dye_program(&prog, &machine, Some(&qual), Some("mat-cotton"))
                .unwrap();
        assert!(!bundle.cert.hardware_execution_authorized);
        assert!(!bundle.cert.physical_dyeing_validated);
        assert!(bundle.controller_gcode.contains("G1 E"));
        assert!(bundle.schedule_csv.contains("dose_cyan"));
        // During the 2.0 s reversal pause the dancer controller slows v_dye below the static
        // 0.08 m/s segment speed (dwell 7.5 s), so the hazard report must expose that higher dwell.
        let static_dwell = machine.oven_length_m / 0.08;
        assert!(
            bundle.cert.hazard_report.max_oven_dwell_s > static_dwell + 1.0,
            "Regime III reversal pause dwell excursion must be reported (got {:.2} s vs static {:.2} s)",
            bundle.cert.hazard_report.max_oven_dwell_s,
            static_dwell
        );
        assert!(bundle.cert.hazard_report.max_oven_dwell_s <= machine.scorch_max_dwell_s + 1e-9);
        assert!(bundle.cert.hazard_report.min_oven_dwell_s >= 4.5 - 1e-9);
        bundle.cert.verify_integrity().unwrap();

        // Tampering with cert fails verify_integrity
        let mut tampered_cert = bundle.cert.clone();
        tampered_cert.hardware_execution_authorized = true;
        assert_eq!(
            tampered_cert.verify_integrity().unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        // Tampering G-code to retract yarn backwards fails read-back
        let backward_gcode = bundle
            .controller_gcode
            .replacen("G1 E3700.000", "G1 E100.000", 1);
        assert_eq!(
            verify_dye_export_readback(&bundle.schedule_csv, &backward_gcode, &prog, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // Multi-speed schedule uses the last segment's feed on the shutdown trailer move.
        let mut multi_speed = prog.clone();
        multi_speed.regime = DyeingRegime::Regime1AStripes;
        multi_speed.regime3_intake_timeline = None;
        multi_speed.segments = vec![
            DyeSegment {
                s_start_m: 0.0,
                s_end_m: 1.0,
                target_speed_m_s: 0.06,
                doses: vec![0.4, 0.1, 0.0, 0.0],
                fiducial_mark: false,
            },
            DyeSegment {
                s_start_m: 1.0,
                s_end_m: 2.0,
                target_speed_m_s: 0.10,
                doses: vec![0.1, 0.4, 0.0, 0.0],
                fiducial_mark: false,
            },
        ];
        let multi_bundle =
            verify_and_export_dye_program(&multi_speed, &machine, Some(&qual), Some("mat-cotton"))
                .unwrap();
        assert!(
            multi_bundle
                .controller_gcode
                .contains("G1 E3700.000 F6000.0 ; sacrificial shutdown trailer"),
            "shutdown trailer must continue at last segment feed (6000.0 mm/min), got:\n{}",
            multi_bundle.controller_gcode
        );

        // Regime III dancer speed surge above static target_speed_m_s refuses an under-sized trailer.
        let mut surge_machine = machine.clone();
        surge_machine.oven_length_m = 5.0;
        surge_machine.min_line_speed_m_s = 0.2;
        surge_machine.max_line_speed_m_s = 1.0;
        surge_machine.max_line_accel_m_s2 = 0.5;
        surge_machine.scorch_max_dwell_s = 30.0;
        surge_machine.applicator_to_feeder_path_m = 0.2;
        surge_machine.accumulator = Some(ftx_pattern::dye::DancerAccumulatorSpec {
            capacity_m: 4.0,
            min_fill_fraction: 0.1,
            max_fill_fraction: 0.9,
            initial_buffer_preload_m: 1.5,
            target_buffer_m: 2.0,
            dancer_kp_s_inv: 1.0,
        });
        let mut surge_qual = qual.clone();
        surge_qual.dye_machine_sha256 = surge_machine.canonical_sha256().unwrap();
        let mut surge_prog = prog.clone();
        surge_prog.machine_sha256 = surge_machine.canonical_sha256().unwrap();
        surge_prog.qualification_sha256 = Some(surge_qual.canonical_sha256().unwrap());
        // Static segment speed 0.6 m/s needs only 0.36 m ramp, while dancer surges toward 1.0 m/s
        // (up to 1.0 m ramp). A 0.50 m shutdown trailer passes static ramp check but fails inline check!
        surge_prog.startup_leader_m = 1.2;
        surge_prog.shutdown_trailer_m = 0.50;
        surge_prog.segments = vec![DyeSegment {
            s_start_m: 0.0,
            s_end_m: 4.0,
            target_speed_m_s: 0.6,
            doses: vec![0.4, 0.1, 0.0, 0.0],
            fiducial_mark: false,
        }];
        surge_prog.regime3_intake_timeline = Some(Regime3IntakeTimeline {
            events: vec![IntakeEvent {
                duration_s: 2.0,
                yarn_intake_speed_m_s: 0.95,
                kind: IntakeEventKind::KnitPass,
            }],
            dt_verify_s: 0.05,
        });
        let surge_err = verify_and_export_dye_program(
            &surge_prog,
            &surge_machine,
            Some(&surge_qual),
            Some("mat-cotton"),
        )
        .unwrap_err();
        assert_eq!(surge_err.code, RefusalCode::MaterialProcessHazard);
        assert!(
            surge_err.message.contains("requires ramp length"),
            "{}",
            surge_err.message
        );
        surge_prog.shutdown_trailer_m = 1.10;
        verify_and_export_dye_program(
            &surge_prog,
            &surge_machine,
            Some(&surge_qual),
            Some("mat-cotton"),
        )
        .unwrap();

        // Non-zero s_start_m emits an explicit undyed pre-offset and stays strictly monotonic!
        let mut offset_prog = prog.clone();
        offset_prog.regime = DyeingRegime::Regime1AStripes;
        offset_prog.regime3_intake_timeline = None;
        offset_prog.segments = vec![DyeSegment {
            s_start_m: 0.5,
            s_end_m: 2.0,
            target_speed_m_s: 0.08,
            doses: vec![0.4, 0.1, 0.0, 0.0],
            fiducial_mark: false,
        }];
        offset_prog.qualification_sha256 = Some(qual.canonical_sha256().unwrap());
        let offset_bundle =
            verify_and_export_dye_program(&offset_prog, &machine, Some(&qual), Some("mat-cotton"))
                .unwrap();
        assert!(offset_bundle.controller_gcode.contains("G1 E1900.000"));
        assert!(offset_bundle.controller_gcode.contains("G1 E3700.000"));

        // A 40-second zero-feed pause overflows the 1.5m dancer accumulator (min line speed 0.04 m/s -> +1.6m!)
        prog.regime3_intake_timeline = Some(Regime3IntakeTimeline {
            events: vec![IntakeEvent {
                duration_s: 40.0,
                yarn_intake_speed_m_s: 0.0,
                kind: IntakeEventKind::OperatorPause,
            }],
            dt_verify_s: 0.1,
        });
        let err = verify_and_export_dye_program(&prog, &machine, Some(&qual), Some("mat-cotton"))
            .unwrap_err();
        assert_eq!(err.code, RefusalCode::MaterialProcessHazard);

        // Tiny dt_verify_s CPU DoS must refuse cleanly with OutOfRange
        let mut dos_prog = prog.clone();
        dos_prog.regime3_intake_timeline = Some(Regime3IntakeTimeline {
            events: vec![IntakeEvent {
                duration_s: 100.0,
                yarn_intake_speed_m_s: 0.08,
                kind: IntakeEventKind::KnitPass,
            }],
            dt_verify_s: 1e-9,
        });
        assert_eq!(
            verify_and_export_dye_program(&dos_prog, &machine, Some(&qual), Some("mat-cotton"))
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        // CalibrationSwatchOnly with NaN qualification must NOT bypass Capstan/creep gates!
        let mut swatch_prog = prog.clone();
        swatch_prog.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;
        swatch_prog.not_for_garment_wear = true;
        swatch_prog.qualification_sha256 = None;
        swatch_prog.regime = DyeingRegime::Regime1AStripes;
        swatch_prog.regime3_intake_timeline = None;
        let mut nan_qual = qual.clone();
        nan_qual.yarn_breaking_force_n = f64::NAN;
        assert_eq!(
            verify_and_export_dye_program(&swatch_prog, &machine, Some(&nan_qual), None)
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );

        // CalibrationSwatchOnly exceeding 40m yarn cap refuses fail-closed
        let mut huge_swatch = swatch_prog.clone();
        huge_swatch.segments = vec![DyeSegment {
            s_start_m: 0.0,
            s_end_m: 45.0,
            target_speed_m_s: 0.08,
            doses: vec![0.2, 0.0, 0.0, 0.0],
            fiducial_mark: false,
        }];
        assert_eq!(
            verify_and_export_dye_program(&huge_swatch, &machine, None, None)
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Bound qualification_sha256 mismatch and G-code newline injection fail closed
        let mut bad_qsha = swatch_prog.clone();
        bad_qsha.qualification_sha256 = Some("0".repeat(64));
        assert_eq!(
            verify_and_export_dye_program(&bad_qsha, &machine, None, None)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        let mut bad_name = swatch_prog;
        bad_name.name = "stripe\nG1 E99999".to_string();
        assert_eq!(
            verify_and_export_dye_program(&bad_name, &machine, None, None)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );

        // Exp-4 bleed swatch kit exports cleanly with not_for_garment_wear = true and <= 40m yarn
        let kit = export_exp4_bleed_swatch_kit(&machine, "cotton-120tex", "mat-cotton").unwrap();
        assert!(kit.program.not_for_garment_wear);
        assert_eq!(
            kit.program.wearer_age_class,
            WearerAgeClass::CalibrationSwatchOnly
        );
        assert!(!kit.qualification_template.washing_off_validated);
        assert_eq!(kit.qualification_template.evidence, Evidence::Estimate);
        kit.export.cert.verify_integrity().unwrap();
    }

    #[test]
    fn dye_export_verifies_uncertainty_receipt_linkage_and_rejects_tamper_or_mismatch() {
        use ftx_pattern::dye::{
            DressedAppearanceSummary, DyeDriftLedger, DyeFeatureFloorSummary,
            DyePlanUncertaintyInput,
        };

        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let mhash = machine.canonical_sha256().unwrap();
        let qual = YarnDyeingQualification {
            id: "exp4-receipt-link".to_string(),
            material_sha256: "mat-cotton".to_string(),
            dye_machine_sha256: mhash.clone(),
            yarn_lot_id: "lot-1".to_string(),
            dye_lot_id: "dye-1".to_string(),
            wick_dispersion_mm: 1.2,
            shrinkage_axial_pct: 2.0,
            wet_tenacity_retention_ratio: 0.95,
            yarn_breaking_force_n: 9.0,
            yarn_tg_c: None,
            optical_measurement_basis: OpticalMeasurementBasis::CalibratedChartScanner,
            washing_off_validated: true,
            iso_105_c06_grade: Some(4.5),
            iso_105_x12_wet_rub_grade: Some(4.5),
            saliva_fastness_validated: true,
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:exp4".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "cotton coupon".to_string(),
            },
            method: "steam fix + soap wash".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        let qhash = qual.canonical_sha256().unwrap();
        let prog = YarnDyeProgram {
            schema: DYE_PROGRAM_SCHEMA.to_string(),
            name: "receipt-linked-stripe".to_string(),
            run_id: 0,
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1AStripes,
            machine_sha256: mhash.clone(),
            qualification_sha256: Some(qhash.clone()),
            startup_leader_m: 1.4,
            shutdown_trailer_m: 0.3,
            segments: vec![DyeSegment {
                s_start_m: 0.0,
                s_end_m: 1.0,
                target_speed_m_s: 0.08,
                doses: vec![0.4, 0.1, 0.0, 0.0],
                fiducial_mark: false,
            }],
            regime3_intake_timeline: None,
            expected_delta_e00_p50: Some(1.4),
            expected_delta_e00_p95: Some(2.6),
            gamut_floor_delta_e00: Some(0.6),
            unreproducible_energy_fraction: Some(0.05),
            not_for_garment_wear: false,
            metadata: BTreeMap::new(),
        };
        let phash = prog.canonical_sha256().unwrap();
        let make_receipt =
            |p_sha: String, m_sha: String, reg: DyeingRegime, q_sha: Option<String>| {
                DyePlanUncertaintyReceipt::seal(DyePlanUncertaintyInput {
                    program_sha256: p_sha,
                    machine_sha256: m_sha,
                    qualification_sha256: q_sha,
                    regime: reg,
                    optical_measurement_basis: OpticalMeasurementBasis::CalibratedChartScanner,
                    drift_ledger: DyeDriftLedger {
                        topology_multiplier: 1.0,
                        drift_epsilon: 0.002,
                        drift_sigma_eta: 0.015,
                        max_stitch_phase_shift: 0.5,
                        coherent_course_horizon: 10,
                        coherent_horizon_circular_stitches: 180,
                        coherent_horizon_flatbed_stitches: 60,
                    },
                    feature_floor: DyeFeatureFloorSummary {
                        sigma_wick_mm: 1.2,
                        sigma_wick_stitches: 0.18,
                        min_reproducible_feature_mm: 2.7,
                        chromatographic_halo_mm: 0.3,
                        unreproducible_energy_fraction: 0.05,
                    },
                    dressed_appearance: DressedAppearanceSummary {
                        delta_e00_mean: 1.5,
                        delta_e00_p50: 1.4,
                        delta_e00_p95: 2.6,
                        gamut_floor_delta_e00: 0.6,
                        aspect_ratio_stretch_bound: 1.05,
                        differential_shrinkage_stretch_perturbation_flagged: false,
                        pore_grin_through_alert_zones: Vec::new(),
                    },
                    evidence: Evidence::Measured,
                    gating_flags: Vec::new(),
                })
                .unwrap()
            };

        let receipt = make_receipt(
            phash.clone(),
            mhash.clone(),
            DyeingRegime::Regime1AStripes,
            Some(qhash.clone()),
        );
        let bundle = verify_and_export_dye_program_with_receipt(
            &prog,
            &machine,
            Some(&qual),
            Some("mat-cotton"),
            Some(&receipt),
        )
        .unwrap();
        assert_eq!(
            bundle.cert.uncertainty_receipt_sha256.as_deref(),
            Some(receipt.payload_sha256.as_str())
        );
        assert!(
            bundle
                .cert
                .hazard_report
                .checks_passed
                .iter()
                .any(|c| c == "7_uncertainty_receipt_verified")
        );
        bundle.cert.verify_integrity().unwrap();

        // Tampered receipt refuses
        let mut tampered = receipt.clone();
        tampered.dressed_appearance.delta_e00_p95 = 0.01;
        assert_eq!(
            verify_and_export_dye_program_with_receipt(
                &prog,
                &machine,
                Some(&qual),
                Some("mat-cotton"),
                Some(&tampered),
            )
            .unwrap_err()
            .code,
            RefusalCode::VerificationMismatch
        );

        // Mismatched program_sha256, machine_sha256, regime, or qualification_sha256 all refuse
        for bad_receipt in [
            make_receipt(
                "0".repeat(64),
                mhash.clone(),
                DyeingRegime::Regime1AStripes,
                Some(qhash.clone()),
            ),
            make_receipt(
                phash.clone(),
                "0".repeat(64),
                DyeingRegime::Regime1AStripes,
                Some(qhash.clone()),
            ),
            make_receipt(
                phash.clone(),
                mhash.clone(),
                DyeingRegime::Regime1BCircularPooling,
                Some(qhash),
            ),
            make_receipt(
                phash.clone(),
                mhash.clone(),
                DyeingRegime::Regime1AStripes,
                Some("0".repeat(64)),
            ),
        ] {
            assert_eq!(
                verify_and_export_dye_program_with_receipt(
                    &prog,
                    &machine,
                    Some(&qual),
                    Some("mat-cotton"),
                    Some(&bad_receipt),
                )
                .unwrap_err()
                .code,
                RefusalCode::VerificationMismatch
            );
        }

        // Unqualified receipt (qualification_sha256 = None, color_fidelity_claimed = false)
        // must still refuse when paired with a supplied YarnDyeingQualification.
        let unqualified_receipt = make_receipt(phash, mhash, DyeingRegime::Regime1AStripes, None);
        assert!(!unqualified_receipt.four_claims.color_fidelity_claimed);
        assert_eq!(
            verify_and_export_dye_program_with_receipt(
                &prog,
                &machine,
                Some(&qual),
                Some("mat-cotton"),
                Some(&unqualified_receipt),
            )
            .unwrap_err()
            .code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn dye_readback_rejects_tampered_m400_doses_scorch_feed_extra_tokens_and_swapped_csv() {
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let kit = export_exp4_bleed_swatch_kit(&machine, "cotton-120tex", "mat-cotton").unwrap();
        let csv = &kit.export.schedule_csv;
        let gcode = &kit.export.controller_gcode;

        // Clean export passes strict read-back.
        verify_dye_export_readback(csv, gcode, &kit.program, &machine).unwrap();

        // 1. Tampered M400 over-dose and shifted in-range dose must fail read-back.
        let seg0 = &kit.program.segments[0];
        let overdose_gcode = gcode.replacen(&format!("P0={:.4}", seg0.doses[0]), "P0=999.0000", 1);
        assert_eq!(
            verify_dye_export_readback(csv, &overdose_gcode, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        let orig_m400 = format!(
            "M400 P0={:.4} P1={:.4} P2={:.4} P3={:.4}",
            seg0.doses[0], seg0.doses[1], seg0.doses[2], seg0.doses[3]
        );
        let shifted_m400 = format!(
            "M400 P0={:.4} P1={:.4} P2={:.4} P3={:.4}",
            (seg0.doses[0] + 0.2).min(machine.primaries[0].max_dose_per_m),
            seg0.doses[1],
            seg0.doses[2],
            seg0.doses[3]
        );
        let swapped_dose_gcode = gcode.replacen(&orig_m400, &shifted_m400, 1);
        assert_eq!(
            verify_dye_export_readback(csv, &swapped_dose_gcode, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 2. Scorch-inducing slow feed F=60.0 (0.001 m/s) must fail read-back.
        let orig_feed = format!("F{:.1}", seg0.target_speed_m_s * 60_000.0);
        let scorch_gcode = gcode.replacen(&orig_feed, "F60.0", 1);
        assert_eq!(
            verify_dye_export_readback(csv, &scorch_gcode, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 3. Unknown extra token on a G1 move must fail read-back.
        let extra_tok_gcode = gcode.replacen(&orig_feed, &format!("{orig_feed} X-99"), 1);
        assert_eq!(
            verify_dye_export_readback(csv, &extra_tok_gcode, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 4. M401 optical fiducial on sensorless machine must fail read-back.
        let bad_fiducial_gcode = gcode.replacen(&orig_m400, &format!("M401\n{orig_m400}"), 1);
        assert_eq!(
            verify_dye_export_readback(csv, &bad_fiducial_gcode, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 5. Swapped dose in CSV schedule must fail read-back.
        let mut bad_csv_lines: Vec<String> = csv.lines().map(String::from).collect();
        bad_csv_lines[1] = bad_csv_lines[1].replacen(
            &format!("{:.5}", seg0.doses[0]),
            &format!("{:.5}", seg0.doses[0] + 0.1),
            1,
        );
        let bad_csv = format!("{}\n", bad_csv_lines.join("\n"));
        assert_eq!(
            verify_dye_export_readback(&bad_csv, gcode, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 6. Premature M401 before startup leader on a sensor-equipped machine must fail read-back.
        let mut fid_machine = machine.clone();
        fid_machine.has_optical_fiducial_sensor = true;
        let mut fid_prog = kit.program.clone();
        fid_prog.machine_sha256 = fid_machine.canonical_sha256().unwrap();
        fid_prog.regime = DyeingRegime::Regime2FiducialSynced;
        fid_prog.segments[0].fiducial_mark = true;
        let fid_bundle =
            verify_and_export_dye_program(&fid_prog, &fid_machine, None, None).unwrap();
        let leader_tok = format!("G1 E{:.3}", fid_prog.startup_leader_m * 1000.0);
        assert!(fid_bundle.controller_gcode.contains(&leader_tok));
        let early_m401 = fid_bundle
            .controller_gcode
            .replacen("M401 ; emit optical fiducial mark\n", "", 1)
            .replacen(
                &leader_tok,
                &format!("M401 ; moved before startup leader\n{leader_tok}"),
                1,
            );
        assert_eq!(
            verify_dye_export_readback(
                &fid_bundle.schedule_csv,
                &early_m401,
                &fid_prog,
                &fid_machine,
            )
            .unwrap_err()
            .code,
            RefusalCode::VerificationMismatch
        );

        // 7. Malformed E/F tokens followed by a valid E/F on the same G1 line must fail read-back
        //    instead of being silently overwritten by parse().ok().
        let malformed_e = gcode.replacen("G1 E", "G1 Ebad E", 1);
        assert_eq!(
            verify_dye_export_readback(csv, &malformed_e, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        let malformed_f = gcode.replacen(&orig_feed, &format!("Fbad {orig_feed}"), 1);
        assert_eq!(
            verify_dye_export_readback(csv, &malformed_f, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 8. In-envelope tampered startup-leader or shutdown-trailer feed must fail read-back.
        let shifted_speed = if (seg0.target_speed_m_s - machine.min_line_speed_m_s).abs() > 0.01 {
            machine.min_line_speed_m_s
        } else {
            machine.max_line_speed_m_s
        };
        let shifted_feed = format!("F{:.1}", shifted_speed * 60_000.0);
        assert_ne!(shifted_feed, orig_feed);
        let bad_leader_feed = gcode.replacen(
            &format!("{orig_feed} ; sacrificial startup leader"),
            &format!("{shifted_feed} ; sacrificial startup leader"),
            1,
        );
        assert_eq!(
            verify_dye_export_readback(csv, &bad_leader_feed, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        let bad_trailer_feed = gcode.replacen(
            &format!("{orig_feed} ; sacrificial shutdown trailer"),
            &format!("{shifted_feed} ; sacrificial shutdown trailer"),
            1,
        );
        assert_eq!(
            verify_dye_export_readback(csv, &bad_trailer_feed, &kit.program, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 9. Mismatched program dose count vs machine primaries refuses VerificationMismatch cleanly
        //    instead of panicking on out-of-bounds indexing inside verify_dye_export_readback.
        let mut fewer_channels = kit.program.clone();
        for seg in &mut fewer_channels.segments {
            seg.doses.truncate(1);
        }
        assert_eq!(
            verify_dye_export_readback(csv, gcode, &fewer_channels, &machine)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn adversarial_ten_fixture_dye_hazard_suite_refuses_every_physical_and_child_violation() {
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let mhash = machine.canonical_sha256().unwrap();
        let base_qual = YarnDyeingQualification {
            id: "dq-adv-base".to_string(),
            material_sha256: "mat-adv".to_string(),
            dye_machine_sha256: mhash.clone(),
            yarn_lot_id: "lot-1".to_string(),
            dye_lot_id: "dye-1".to_string(),
            wick_dispersion_mm: 1.5,
            shrinkage_axial_pct: 2.0,
            wet_tenacity_retention_ratio: 0.90,
            yarn_breaking_force_n: 8.5,
            yarn_tg_c: Some(150.0),
            optical_measurement_basis: OpticalMeasurementBasis::SpectrophotometerD65_10Deg,
            washing_off_validated: true,
            iso_105_c06_grade: Some(4.5),
            iso_105_x12_wet_rub_grade: Some(4.5),
            saliva_fastness_validated: true,
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:adv-exp4".to_string(),
                accessed_on: "2026-11-28".to_string(),
                note: "synthetic adversarial baseline".to_string(),
            },
            method: "Exp-4".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        let base_prog = YarnDyeProgram {
            schema: DYE_PROGRAM_SCHEMA.to_string(),
            name: "adv-base".to_string(),
            run_id: 0,
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            regime: DyeingRegime::Regime1AStripes,
            machine_sha256: mhash,
            qualification_sha256: None,
            startup_leader_m: 1.4,
            shutdown_trailer_m: 0.3,
            segments: vec![DyeSegment {
                s_start_m: 0.0,
                s_end_m: 3.0,
                target_speed_m_s: 0.08,
                doses: vec![0.3, 0.2, 0.1, 0.0],
                fiducial_mark: false,
            }],
            regime3_intake_timeline: None,
            expected_delta_e00_p50: Some(1.5),
            expected_delta_e00_p95: Some(3.0),
            gamut_floor_delta_e00: Some(0.5),
            unreproducible_energy_fraction: Some(0.02),
            not_for_garment_wear: false,
            metadata: BTreeMap::new(),
        };
        verify_and_export_dye_program(&base_prog, &machine, Some(&base_qual), Some("mat-adv"))
            .unwrap();

        // Fixture 1: Wet-tenacity Capstan breach
        let mut q_wet = base_qual.clone();
        q_wet.wet_tenacity_retention_ratio = 0.05;
        assert_eq!(
            verify_and_export_dye_program(&base_prog, &machine, Some(&q_wet), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 2: Dry-tenacity Capstan breach
        let mut q_dry = base_qual.clone();
        q_dry.yarn_breaking_force_n = 0.8;
        assert_eq!(
            verify_and_export_dye_program(&base_prog, &machine, Some(&q_dry), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 3: Thermoplastic T_g creep violation (oven 115 C > 120 - 15 = 105 C)
        let mut q_tg = base_qual.clone();
        q_tg.yarn_tg_c = Some(120.0);
        assert_eq!(
            verify_and_export_dye_program(&base_prog, &machine, Some(&q_tg), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 4: Slow-speed upper-dwell scorch violation
        let mut p_scorch = base_prog.clone();
        p_scorch.segments[0].target_speed_m_s = 0.02;
        assert_eq!(
            verify_and_export_dye_program(&p_scorch, &machine, Some(&base_qual), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 5: Fast-speed insufficient fixation dwell violation (0.60 / 0.15 = 4.0s < 4.5s)
        let mut m_fast = machine.clone();
        m_fast.max_line_speed_m_s = 0.15;
        let mut p_fast = base_prog.clone();
        p_fast.machine_sha256 = m_fast.canonical_sha256().unwrap();
        p_fast.segments[0].target_speed_m_s = 0.15;
        let mut q_fast = base_qual.clone();
        q_fast.dye_machine_sha256 = p_fast.machine_sha256.clone();
        assert_eq!(
            verify_and_export_dye_program(&p_fast, &m_fast, Some(&q_fast), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 6: Sacrificial startup leader violation
        let mut p_leader = base_prog.clone();
        p_leader.startup_leader_m = 0.2;
        assert_eq!(
            verify_and_export_dye_program(&p_leader, &machine, Some(&base_qual), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 7: Regime II fiducial-synced on sensorless machine
        let mut p_fid = base_prog.clone();
        p_fid.regime = DyeingRegime::Regime2FiducialSynced;
        assert_eq!(
            verify_and_export_dye_program(&p_fid, &machine, Some(&base_qual), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // Fixture 8: Regime III TransferPause dancer overflow
        let mut p_xfer = base_prog.clone();
        p_xfer.regime = DyeingRegime::Regime3InlineDancer;
        p_xfer.regime3_intake_timeline = Some(Regime3IntakeTimeline {
            events: vec![IntakeEvent {
                duration_s: 35.0,
                yarn_intake_speed_m_s: 0.0,
                kind: IntakeEventKind::TransferPause,
            }],
            dt_verify_s: 0.1,
        });
        assert_eq!(
            verify_and_export_dye_program(&p_xfer, &machine, Some(&base_qual), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 9: Regime III yarn-length exhaustion (timeline pulls more yarn than dyed + preload)
        let mut p_exhaust = base_prog.clone();
        p_exhaust.regime = DyeingRegime::Regime3InlineDancer;
        p_exhaust.regime3_intake_timeline = Some(Regime3IntakeTimeline {
            events: vec![IntakeEvent {
                duration_s: 80.0,
                yarn_intake_speed_m_s: 0.08, // 6.4 m > 3.0 m dyed + 0.75 m preload
                kind: IntakeEventKind::KnitPass,
            }],
            dt_verify_s: 0.1,
        });
        assert_eq!(
            verify_and_export_dye_program(&p_exhaust, &machine, Some(&base_qual), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Fixture 10: Child garment missing wash-off validation and missing ISO 105-C06 fastness
        let mut q_unwashed = base_qual.clone();
        q_unwashed.washing_off_validated = false;
        assert_eq!(
            verify_and_export_dye_program(&base_prog, &machine, Some(&q_unwashed), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );
        let mut q_low_c06 = base_qual.clone();
        q_low_c06.iso_105_c06_grade = Some(2.5);
        assert_eq!(
            verify_and_export_dye_program(&base_prog, &machine, Some(&q_low_c06), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );

        // Extra edge cases: 0.0 * exp(huge) Capstan NaN/Inf overflow guard + stray fiducial_mark on sensorless rig
        let mut inf_cap_machine = machine.clone();
        inf_cap_machine.entry_tension_n = 0.0;
        inf_cap_machine.guide_capstan_pins[0].wrap_angle_rad = 10_000.0;
        let mut inf_cap_prog = base_prog.clone();
        inf_cap_prog.machine_sha256 = inf_cap_machine.canonical_sha256().unwrap();
        let mut inf_cap_qual = base_qual.clone();
        inf_cap_qual.dye_machine_sha256 = inf_cap_prog.machine_sha256.clone();
        assert_eq!(
            verify_and_export_dye_program(
                &inf_cap_prog,
                &inf_cap_machine,
                Some(&inf_cap_qual),
                Some("mat-adv")
            )
            .unwrap_err()
            .code,
            RefusalCode::NonFinite
        );
        let mut stray_fid = base_prog.clone();
        stray_fid.segments[0].fiducial_mark = true;
        assert_eq!(
            verify_and_export_dye_program(&stray_fid, &machine, Some(&base_qual), Some("mat-adv"))
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // Wet-strengthened linen (wet_tenacity_retention_ratio = 1.25 > 0.65/0.55):
        // wet limit (0.55 * 1.25 * dry) exceeds dry limit (0.65 * dry) and must NOT be clamped down
        // to dry_limit while still enforcing dry_limit strictly on dry pins!
        let mut linen_machine = machine.clone();
        linen_machine.entry_tension_n = 1.0;
        linen_machine.guide_capstan_pins = vec![
            ftx_pattern::dye::CapstanPinSpec {
                label: "dry_inlet_guide".to_string(),
                mu_friction: 0.0,
                wrap_angle_rad: 0.0,
                wet_zone: false,
            },
            ftx_pattern::dye::CapstanPinSpec {
                label: "wet_bath_guide".to_string(),
                mu_friction: 0.25,
                wrap_angle_rad: 1.5,
                wet_zone: true,
            },
        ];
        let mut linen_prog = base_prog.clone();
        linen_prog.machine_sha256 = linen_machine.canonical_sha256().unwrap();
        let mut linen_qual = base_qual.clone();
        linen_qual.dye_machine_sha256 = linen_prog.machine_sha256.clone();
        linen_qual.yarn_breaking_force_n = 2.2; // dry_limit = 1.43 N (> 1.0 N inlet), wet_limit = 0.55 * 1.25 * 2.2 = 1.5125 N (> 1.455 N wet pin!)
        linen_qual.wet_tenacity_retention_ratio = 1.25;
        verify_and_export_dye_program(
            &linen_prog,
            &linen_machine,
            Some(&linen_qual),
            Some("mat-adv"),
        )
        .expect(
            "wet-strengthened linen within 55% wet breaking force must not be clamped to dry limit",
        );
        // Lowering dry breaking force so inlet dry pin breaches dry_limit still refuses fail-closed!
        linen_qual.yarn_breaking_force_n = 1.5; // dry_limit = 0.975 N < 1.0 N inlet
        assert_eq!(
            verify_and_export_dye_program(
                &linen_prog,
                &linen_machine,
                Some(&linen_qual),
                Some("mat-adv"),
            )
            .unwrap_err()
            .code,
            RefusalCode::MaterialProcessHazard
        );
    }
}
