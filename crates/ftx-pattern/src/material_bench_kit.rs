//! Self-serve bench textile characterization protocol (`ftx-bench-kit/1`) and fail-closed
//! observation ingestion (`ftx-bench-observations/1`).
//!
//! This module does NOT invent textile constants or relax honesty gates. It generates a
//! deterministic acquisition worksheet + printable SVG ruler/Peirce-incline checklist for
//! household/studio instruments, then validates and reduces raw repeat measurements (with
//! mandatory conditioning metadata, strict unit boundaries, zero-PII enforcement, bootstrap/
//! analytical uncertainty propagation, and held-out CHECK verification) into an ordinary
//! source-bearing [`Material`] record and frozen [`Selection`].
//!
//! Four-Claims honesty boundary:
//! - **Parity / Physics:** Peirce cantilever bending follows ASTM D1388 (`c = L_o * (cos(theta/2) / (8 * tan(theta)))^(1/3)`, `G = w * c^3`); inclined-plane slip follows Coulomb's law `mu = tan(theta)`; orthotropic 0°/90°/45° strip compliance inversion follows small-strain elasticity.
//! - **Fit:** NEVER claimed (`fit_claim = false`). Garment fit still requires a muslin or dressed photo.
//! - **Empirical qualification:** Synthetic-lab test runs set `synthetic_lab_only = true` -> `real_specimen_qualified = false`, keeping `ftx-tm2`/`ftx-tm8` honest until physical coupons are ingested.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode, det, receipt::sha256_hex};
use serde::{Deserialize, Serialize};

use crate::material_calibration::Partition;
use crate::material_catalog::Selection;
use crate::materials::{
    CATALOG_SCHEMA, Catalog, Component, Evidence, Form, Material, Quantity, Source,
};

/// Versioned schema for generated acquisition worksheets.
pub const BENCH_KIT_SCHEMA: &str = "ftx-bench-kit/1";
/// Versioned schema for authored bench observation payloads.
pub const BENCH_OBSERVATIONS_SCHEMA: &str = "ftx-bench-observations/1";
/// Versioned schema for ingestion reports and diagnostics.
pub const BENCH_INGEST_REPORT_SCHEMA: &str = "ftx-bench-ingest-report/1";

/// Standard gravity used for Peirce cantilever flexural rigidity (`G = rho_A * g * c^3`), m/s^2.
pub const GRAVITY_M_S2: f64 = 9.80665;
/// Canonical ASTM D1388 Peirce cantilever incline angle, degrees.
pub const PEIRCE_ANGLE_DEG: f64 = 41.5;

const BOOTSTRAP_RESAMPLES: usize = 500;
const MIN_FIT_REPEATS: usize = 3;
const MAX_REPEATS: usize = 512;

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn out_of_range(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::OutOfRange, message)
}

fn non_empty(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 2048
}

/// Strictly block personal identifying information in bench metadata (AGENTS.md Privacy rule).
fn check_no_pii(field: &str, value: &str) -> Result<(), Refusal> {
    let lower = value.to_lowercase();
    let trimmed = value.trim();
    if trimmed.contains('@') && trimmed.contains('.') {
        return Err(invalid(format!(
            "{field} appears to contain an email address; real-person PII is forbidden in bench metadata"
        )));
    }
    for forbidden_key in [
        "wearer_name",
        "child_name",
        "person_name",
        "full_name",
        "patient_name",
        "social_security",
        "ssn",
        "phone_number",
        "street_address",
        "home_address",
        "date_of_birth",
    ] {
        if field.to_lowercase().contains(forbidden_key) || lower.contains(forbidden_key) {
            return Err(invalid(format!(
                "{field} contains forbidden PII marker '{forbidden_key}'; never store personal wearer data in material bench records"
            )));
        }
    }
    // Reject US SSN pattern XXX-XX-XXXX.
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 11 {
        for w in bytes.windows(11) {
            if w[3] == b'-'
                && w[6] == b'-'
                && w[0..3].iter().all(u8::is_ascii_digit)
                && w[4..6].iter().all(u8::is_ascii_digit)
                && w[7..11].iter().all(u8::is_ascii_digit)
            {
                return Err(invalid(format!(
                    "{field} matches a government ID/SSN pattern; PII is forbidden"
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn check_iso_date(field: &str, date: &str) -> Result<(), Refusal> {
    let b = date.as_bytes();
    let ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit);
    if !ok {
        return Err(invalid(format!(
            "{field} must be an ISO-8601 calendar date YYYY-MM-DD (got '{date}')"
        )));
    }
    let year: u32 = date[0..4].parse().unwrap_or(0);
    let month: u32 = date[5..7].parse().unwrap_or(0);
    let day: u32 = date[8..10].parse().unwrap_or(0);
    let days = match month {
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    if !(1..=days).contains(&day) {
        return Err(invalid(format!(
            "{field} has invalid calendar date '{date}'"
        )));
    }
    Ok(())
}

/// Request to generate a deterministic `ftx-bench-kit/1` acquisition worksheet & SVG checklist.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchKitRequest {
    /// Stable catalog identifier for the swatch lot being characterized.
    pub material_id: String,
    /// Human-readable material / construction label (no wearer PII).
    pub name: String,
    /// Physical sheet level (`woven`, `knit`, `hide`, `nonwoven`, `laminate`, `sheet`).
    pub form: Form,
    /// Supplier/mill lot identifier (no PII).
    pub lot_id: String,
    /// Supplier or swatch source identifier (no PII).
    pub supplier_id: String,
    /// Planned or actual ISO-8601 date (`YYYY-MM-DD`).
    pub test_date: String,
    /// Optional fiber blend description.
    #[serde(default)]
    pub composition: Vec<Component>,
    /// Whether `composition` covers 100% of dry mass.
    #[serde(default)]
    pub composition_complete: bool,
    /// Optional construction/finish descriptors (`weave`, `gauge`, `finish`, `tanning`, etc.).
    #[serde(default)]
    pub structure: BTreeMap<String, String>,
    /// Include 45° bias strip cut (default `true`; omitting leaves shear unidentifiable).
    #[serde(default = "default_true")]
    pub include_bias_45: bool,
    /// Optional counterface name for body/form friction sled (default `"bare_skin_or_silicone_form"`).
    #[serde(default = "default_counterface")]
    pub body_counterface: String,
    /// Optional unlike-material counterface ID to include an extra interface sled section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlike_counterface: Option<String>,
    /// Weighted strip cut width in mm (default `50.0`).
    #[serde(default = "default_strip_width_mm")]
    pub strip_width_mm: f64,
    /// Weighted strip free gauge length in mm (default `150.0`).
    #[serde(default = "default_strip_gauge_mm")]
    pub strip_gauge_mm: f64,
    /// Minimum FIT repeats per scalar test (`>= 3`, default `5`).
    #[serde(default = "default_min_repeats")]
    pub min_repeats: usize,
}

fn default_true() -> bool {
    true
}

fn default_counterface() -> String {
    "silicone_body_surrogate_or_forearm_skin".to_owned()
}

fn default_strip_width_mm() -> f64 {
    50.0
}

fn default_strip_gauge_mm() -> f64 {
    150.0
}

fn default_min_repeats() -> usize {
    5
}

fn default_peirce_angle_deg() -> f64 {
    PEIRCE_ANGLE_DEG
}

/// One swatch cut item in the generated bench-kit protocol.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SwatchCutItem {
    /// Stable swatch item identifier.
    pub id: String,
    /// Canonical material property names informed by this swatch.
    pub property_targets: Vec<String>,
    /// Cut angle relative to warp/wale in degrees (`None` for orientation-independent tests).
    pub orientation_deg: Option<f64>,
    /// Swatch cut width and length in millimetres.
    pub dimensions_mm: [f64; 2],
    /// Recommended swatch count including held-out CHECK specimens.
    pub quantity: usize,
    /// Household or studio instrument used for this test.
    pub instrument: String,
    /// Concise step-by-step measurement procedure.
    pub procedure: String,
    /// Expected canonical unit on ingestion.
    pub canonical_unit: String,
    /// Explicitly forbidden units or test modes that fail closed on ingestion.
    pub forbidden_units_or_modes: Vec<String>,
}

/// Complete deterministic `ftx-bench-kit/1` worksheet and printable SVG ruler/gauge checklist.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchKitWorksheet {
    /// Schema identifier (`ftx-bench-kit/1`).
    pub schema: String,
    /// SHA-256 digest of the canonical serialized worksheet.
    pub worksheet_sha256: String,
    /// Target material identifier.
    pub material_id: String,
    /// Human-readable material label.
    pub name: String,
    /// Sheet-level textile form.
    pub form: Form,
    /// Lot identifier.
    pub lot_id: String,
    /// Supplier or swatch source identifier.
    pub supplier_id: String,
    /// Planned or actual ISO-8601 test date.
    pub test_date: String,
    /// Minimum required FIT repeats per scalar test.
    pub min_repeats: usize,
    /// Mandatory climate and provenance fields required before ingestion.
    pub required_conditioning: BTreeMap<String, String>,
    /// Ordered swatch cut and test checklist.
    pub swatches: Vec<SwatchCutItem>,
    /// Protocol advisories (e.g. warning when 45° bias cut is omitted).
    pub advisories: Vec<String>,
    /// Standalone W3C SVG calibration ruler + 41.5° Peirce incline checklist.
    pub gauge_checklist_svg: String,
    /// SHA-256 digest of [`Self::gauge_checklist_svg`].
    pub gauge_checklist_svg_sha256: String,
    /// Pre-populated observation skeleton matching `ftx-bench-observations/1`.
    pub observation_template: BenchObservations,
    /// Always `false`: a worksheet never claims garment fit.
    pub fit_claim: bool,
    /// Always `false`: a worksheet never claims empirical validation.
    pub empirical_validation_claim: bool,
    /// Always `false`: no automated hardware execution is authorized.
    pub hardware_execution_authorized: bool,
}

/// Shared specimen conditioning and operator provenance. Required for every ingestion.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditioningMetadata {
    /// Ambient relative humidity in percent (`10.0..=95.0`).
    pub relative_humidity_pct: f64,
    /// Ambient temperature in degrees Celsius (`5.0..=45.0`).
    pub temperature_c: f64,
    /// Specimen conditioning duration at the stated climate in hours (`> 0.0`).
    pub conditioning_hours: f64,
    /// Mill / roll / dye lot identifier (no PII).
    pub lot_id: String,
    /// Supplier or source label (no PII).
    pub supplier_id: String,
    /// ISO-8601 acquisition date (`YYYY-MM-DD`).
    pub test_date: String,
    /// Strictly positive relative operator repeatability floor (e.g. `0.02` for 2%).
    pub operator_uncertainty_rel: f64,
    /// Optional technical apparatus notes (no PII).
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
}

/// Digital gram-scale areal mass repeats.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MassObservations {
    /// Must be `"g/m2"` or `"kg/m2"`. `"mg/cm2"` and ambiguous units are refused fail-closed.
    pub unit: String,
    /// Observation provenance (`measured` required for measured output).
    pub evidence: Evidence,
    /// Strictly positive instrument repeatability standard deviation in `unit`.
    pub instrument_sigma: f64,
    /// FIT repeat areal-mass values (`>= 3`).
    pub fit_values: Vec<f64>,
    /// Independent held-out CHECK repeat areal-mass values (`>= 1`).
    pub check_values: Vec<f64>,
    /// Maximum tolerated relative CHECK residual (e.g. `0.08`).
    pub max_check_rel_residual: f64,
}

/// Unloaded stack caliper thickness repeats (strictly distinct from presser-foot thickness).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThicknessObservations {
    /// Must be `"unloaded_stack_caliper"`. Presser-foot modes (e.g. `0.5 kPa`) are refused.
    pub acquisition_mode: String,
    /// Optional explicit applied pressure in kPa; any nonzero value is refused fail-closed.
    #[serde(default)]
    pub applied_pressure_kpa: Option<f64>,
    /// Must be `"mm"` or `"m"`.
    pub unit: String,
    /// Number of plies in the unloaded stack (`>= 1`).
    pub plies: usize,
    /// Observation evidence class (`measured` required for measured output).
    pub evidence: Evidence,
    /// Strictly positive caliper resolution/repeatability sigma in `unit` (on the stack total).
    pub instrument_sigma: f64,
    /// FIT total stack height readings (`>= 3`).
    pub fit_stack_values: Vec<f64>,
    /// Independent held-out CHECK total stack height readings (`>= 1`).
    pub check_stack_values: Vec<f64>,
    /// Maximum tolerated relative CHECK residual.
    pub max_check_rel_residual: f64,
}

/// One ASTM D1388 Peirce cantilever overhang repeat.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeirceSample {
    /// Unique sample identifier.
    pub id: String,
    /// Strip direction relative to warp/wale (`0.0`, `90.0`, or `45.0`).
    pub direction_deg: f64,
    /// Measured overhang length `L_o` at touchdown on the incline, in `overhang_unit`.
    pub overhang: f64,
    /// FIT or held-out CHECK partition assignment.
    pub partition: Partition,
}

/// Peirce 41.5° cantilever overhang bending observations (`KAT 3`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeirceBendingObservations {
    /// Incline angle in degrees (default `41.5`, admitted in `30.0..=60.0`).
    #[serde(default = "default_peirce_angle_deg")]
    pub incline_angle_deg: f64,
    /// Must be `"mm"` or `"m"`.
    pub overhang_unit: String,
    /// Observation evidence class.
    pub evidence: Evidence,
    /// Strictly positive ruler/reading sigma in `overhang_unit`.
    pub instrument_sigma: f64,
    /// Directional overhang samples partitioned into FIT and CHECK.
    pub samples: Vec<PeirceSample>,
    /// Maximum tolerated relative CHECK residual on overhang length.
    pub max_check_rel_residual: f64,
}

/// Inclined-plane sled slip-angle repeats (`KAT 5`: `mu = tan(theta_slip)`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InclinedPlaneSeries {
    /// Counterface description (no PII).
    pub counterface: String,
    /// Must be strictly `"deg"` or `"rad"`.
    pub angle_unit: String,
    /// Observation evidence class.
    pub evidence: Evidence,
    /// Strictly positive angle repeatability sigma in `angle_unit`.
    pub instrument_sigma: f64,
    /// FIT slip angles (`>= 3`).
    pub fit_angles: Vec<f64>,
    /// Independent held-out CHECK slip angles (`>= 1`).
    pub check_angles: Vec<f64>,
    /// Maximum tolerated absolute CHECK residual in `mu`.
    pub max_check_abs_mu: f64,
}

/// Optional unlike-material inclined-plane interface series (e.g. leather on satin lining).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnlikeFrictionSeries {
    /// Identifier of the partner material tested against this fabric.
    pub partner_material_id: String,
    /// Inclined-plane slip-angle repeats against the partner counterface.
    pub series: InclinedPlaneSeries,
}

/// One loaded station on a weighted hanging/clamped strip photographed on the photo-scale sheet.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StripStation {
    /// Applied tensile load in newtons (`> 0.0`).
    pub load_n: f64,
    /// Measured elongation `delta_L` in `length_unit` (`> 0.0`).
    pub extension: f64,
    /// Optional measured mid-gauge width `w_after` in `length_unit` (required on `0°` or `90°` FIT strips for Poisson ratio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mid_width_after: Option<f64>,
}

/// One directional strip cut (`0°` warp, `90°` weft, or `45°` bias).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedStripRecord {
    /// Unique strip cut identifier.
    pub id: String,
    /// Cut orientation relative to warp/wale (`0.0`, `90.0`, or `45.0`).
    pub orientation_deg: f64,
    /// Undeformed strip width in `length_unit`.
    pub width: f64,
    /// Undeformed free gauge length in `length_unit`.
    pub gauge: f64,
    /// FIT or held-out CHECK partition assignment.
    pub partition: Partition,
    /// Load/extension stations recorded along this strip.
    pub stations: Vec<StripStation>,
}

/// Weighted strip hang / clamped-strip orthotropic membrane observations.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MembraneStripObservations {
    /// Must be `"mm"` or `"m"`.
    pub length_unit: String,
    /// Observation evidence class.
    pub evidence: Evidence,
    /// Strictly positive force repeatability sigma in newtons.
    pub force_sigma_n: f64,
    /// Strictly positive optical length/width repeatability sigma in `length_unit`.
    pub length_sigma: f64,
    /// Directional strip records covering 0°, 90°, and 45° FIT cuts plus CHECK.
    pub strips: Vec<WeightedStripRecord>,
    /// Maximum tolerated relative CHECK residual on predicted strip load.
    pub max_check_rel_residual: f64,
    /// Optional absolute width budget in `length_unit`, covering every CHECK load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_check_abs_width: Option<f64>,
}

/// Complete bench characterization observation payload consumed by `ftx materials bench-ingest`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchObservations {
    /// Must equal `ftx-bench-observations/1`.
    pub schema: String,
    /// Stable catalog identifier for the characterized material.
    pub material_id: String,
    /// Human-readable material label.
    pub name: String,
    /// Sheet-level textile form.
    pub form: Form,
    /// Fiber composition list.
    #[serde(default)]
    pub composition: Vec<Component>,
    /// True when composition accounts for 100% of dry mass.
    #[serde(default)]
    pub composition_complete: bool,
    /// Construction and finish descriptors.
    #[serde(default)]
    pub structure: BTreeMap<String, String>,
    /// Mandatory climate, lot, supplier, date, and operator uncertainty provenance.
    pub conditioning: ConditioningMetadata,
    /// Digital gram-scale areal mass observations.
    pub mass: MassObservations,
    /// Unloaded stack-caliper thickness observations.
    pub thickness: ThicknessObservations,
    /// Peirce cantilever overhang bending observations.
    pub bending: PeirceBendingObservations,
    /// Inclined-plane slip observations against skin or body surrogate.
    pub friction_skin: InclinedPlaneSeries,
    /// Inclined-plane slip observations fabric-on-fabric.
    pub friction_self: InclinedPlaneSeries,
    /// Optional unlike-material interface friction series.
    #[serde(default)]
    pub unlike_friction: Vec<UnlikeFrictionSeries>,
    /// Directional weighted strip in-plane membrane observations.
    pub membrane_strips: MembraneStripObservations,
    /// Explicit consent if an input block is `Evidence::Estimate` (never promotes to `Measured`!).
    #[serde(default)]
    pub allow_estimate_output: bool,
    /// Marks synthetic-lab software tests so `real_specimen_qualified` remains strictly `false`.
    #[serde(default)]
    pub synthetic_lab_only: bool,
}

/// Repeat variance, propagated uncertainty, and held-out CHECK summary for one scalar property.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScalarChannelDiagnostics {
    /// Canonical property key.
    pub property: String,
    /// Canonical SI unit.
    pub unit: String,
    /// Retained evidence class.
    pub evidence: Evidence,
    /// Reduced central value.
    pub value: f64,
    /// Sample standard deviation across FIT repeats.
    pub repeat_sd: f64,
    /// Combined standard uncertainty (repeat SE + instrument + operator).
    pub combined_sigma: f64,
    /// Propagated +/-2 sigma bounds in canonical unit.
    pub bounds_2sigma: [f64; 2],
    /// Number of FIT repeats used.
    pub fit_count: usize,
    /// Number of held-out CHECK repeats verified.
    pub check_count: usize,
    /// Held-out CHECK RMS residual.
    pub check_rms_residual: f64,
    /// Held-out CHECK peak residual.
    pub check_peak_residual: f64,
    /// Residual metric label (`relative` or `absolute`).
    pub check_metric: String,
}

/// Bootstrap uncertainty and CHECK diagnostics for inclined-plane Coulomb friction.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrictionChannelDiagnostics {
    /// Canonical friction property or unlike-pair key.
    pub property: String,
    /// Counterface identifier.
    pub counterface: String,
    /// Retained evidence class.
    pub evidence: Evidence,
    /// Mean kinetic coefficient `mean(tan(theta))`.
    pub mu_mean: f64,
    /// Sample standard deviation across FIT repeats.
    pub repeat_sd: f64,
    /// Deterministic bootstrap mean.
    pub bootstrap_mean: f64,
    /// Deterministic bootstrap standard error of the mean.
    pub bootstrap_sd: f64,
    /// Deterministic 95% bootstrap percentile interval `[lo, hi]`.
    pub bootstrap_ci95: [f64; 2],
    /// Combined uncertainty (bootstrap + angle instrument + operator).
    pub combined_sigma: f64,
    /// Number of deterministic bootstrap resamples.
    pub bootstrap_resamples: usize,
    /// Number of FIT repeats.
    pub fit_count: usize,
    /// Number of held-out CHECK repeats.
    pub check_count: usize,
    /// Held-out CHECK RMS absolute residual in `mu`.
    pub check_rms_abs_mu: f64,
    /// Held-out CHECK peak absolute residual in `mu`.
    pub check_peak_abs_mu: f64,
}

/// Directional Peirce bending summary.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeirceBendingDiagnostics {
    /// Incline angle in degrees.
    pub incline_angle_deg: f64,
    /// Exact Peirce factor `f(theta)`.
    pub peirce_factor: f64,
    /// Overall geometric-mean bending rigidity (`N*m`).
    pub effective_bending_nm: f64,
    /// Warp (`0 deg`) bending rigidity (`N*m`).
    pub warp_bending_nm: f64,
    /// Weft (`90 deg`) bending rigidity (`N*m`).
    pub weft_bending_nm: f64,
    /// Optional bias (`45 deg`) bending rigidity (`N*m`).
    pub bias_bending_nm: Option<f64>,
    /// Propagated standard uncertainty on `effective_bending_nm`.
    pub propagated_sigma_nm: f64,
    /// Sample standard deviation of per-sample rigidities (`N*m`).
    pub repeat_sd_nm: f64,
    /// Number of FIT overhang samples.
    pub fit_count: usize,
    /// Number of held-out CHECK overhang samples.
    pub check_count: usize,
    /// Held-out CHECK RMS relative overhang residual.
    pub check_rms_rel_overhang: f64,
    /// Held-out CHECK peak relative overhang residual.
    pub check_peak_rel_overhang: f64,
}

/// One independent transverse measurement at the observed axial extension.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StripWidthResidual {
    /// Cut ID from the observation file.
    pub id: String,
    /// One-based load position on this cut.
    pub station: usize,
    /// Applied force in newtons.
    pub load_n: f64,
    /// Mid-gauge width in the report's length unit.
    pub observed: f64,
    /// Uniaxial prediction in the same unit.
    pub predicted: f64,
    /// Prediction minus observation.
    pub error: f64,
}

/// CHECK widths are never used to identify the transverse response.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StripWidthCheck {
    /// Original length unit for all widths, errors and the optional budget.
    pub length_unit: String,
    /// Absent for a diagnostic comparison without a declared threshold.
    pub max_abs_error: Option<f64>,
    /// Root mean square of the independent errors.
    pub rms_error: f64,
    /// Largest absolute error.
    pub peak_abs_error: f64,
    /// Only supplied CHECK measurements, in input order.
    pub readings: Vec<StripWidthResidual>,
}

/// Membrane strip compliance reduction + Cramér–Rao lower bounds + held-out CHECK residuals.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MembraneStripDiagnostics {
    /// Reduced warp stiffness (`N/m`).
    pub warp_stiffness_n_m: f64,
    /// Reduced weft stiffness (`N/m`).
    pub weft_stiffness_n_m: f64,
    /// Reduced major Poisson ratio (`1`).
    pub poisson_warp_weft: f64,
    /// Reduced in-plane shear stiffness from 45° compliance inversion (`N/m`).
    pub shear_stiffness_n_m: f64,
    /// Observed 45° bias effective uniaxial modulus (`N/m`).
    pub bias_45_modulus_n_m: f64,
    /// Per-parameter Cramér–Rao lower bounds `[E1, E2, nu12, G12]`.
    pub cramer_rao_sigma: [f64; 4],
    /// Relative Cramér–Rao lower bounds `[E1, E2, nu12, G12]`.
    pub cramer_rao_rel: [f64; 4],
    /// Total FIT strip stations used.
    pub fit_stations: usize,
    /// Total held-out CHECK strip stations verified.
    pub check_stations: usize,
    /// Held-out CHECK RMS relative force residual.
    pub check_rms_rel_force: f64,
    /// Held-out CHECK peak relative force residual.
    pub check_peak_rel_force: f64,
    /// Absent if the test only checked forces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_check: Option<StripWidthCheck>,
}

/// Complete structured diagnostic log emitted by `bench-ingest`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchDiagnostics {
    /// Mass channel diagnostics.
    pub mass: ScalarChannelDiagnostics,
    /// Unloaded thickness channel diagnostics.
    pub thickness: ScalarChannelDiagnostics,
    /// Peirce cantilever bending diagnostics.
    pub bending: PeirceBendingDiagnostics,
    /// Skin/body-surrogate friction diagnostics.
    pub friction_skin: FrictionChannelDiagnostics,
    /// Self-contact friction diagnostics.
    pub friction_self: FrictionChannelDiagnostics,
    /// Optional unlike-material interface friction diagnostics.
    pub unlike_friction: Vec<FrictionChannelDiagnostics>,
    /// Weighted strip membrane diagnostics.
    pub membrane: MembraneStripDiagnostics,
}

/// Verified output of `ftx materials bench-ingest`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchIngestReport {
    /// Schema identifier (`ftx-bench-ingest-report/1`).
    pub schema: String,
    /// SHA-256 digest of the raw serialized input observations.
    pub input_sha256: String,
    /// SHA-256 lock digest of the emitted resolved material record.
    pub material_sha256: String,
    /// Complete source-bearing material record.
    pub material: Material,
    /// Portable SHA-256-locked frozen selection consumable by `ftx materials bind` / `ftx drape`.
    pub selection: Selection,
    /// Remaining missing mechanical properties (empty when fully characterized).
    pub missing_mechanics: Vec<String>,
    /// True when the emitted record passes full mechanical drape resolution.
    pub mechanics_ready: bool,
    /// Structured uncertainty, bootstrap, CRLB, and CHECK diagnostics.
    pub diagnostics: BenchDiagnostics,
    /// Mirrors `input.synthetic_lab_only` for honest separation of software gates from physical coupons.
    pub synthetic_lab_only: bool,
    /// True only for non-synthetic measured physical coupon ingestion.
    pub real_specimen_qualified: bool,
    /// Always `false`: material bench characterization never claims garment fit.
    pub fit_claim: bool,
    /// Always `false`: garment-level empirical validation requires muslin / physical tests.
    pub empirical_validation_claim: bool,
    /// Always `false`: no automated hardware execution is authorized.
    pub hardware_execution_authorized: bool,
}

/// Exact ASTM D1388 heavy-elastica cantilever factor `f(theta) = c / L_o` for a downward-bending
/// strip (`c^3 theta'' = (L_o - s) cos(theta)`, `theta(0) = 0`, `theta'(L_o) = 0`) whose chord
/// touches an incline at `incline_angle_deg`. At `41.5 deg`, `f(41.5) ≈ 0.49991` (matching Bickley
/// 1934 / ASTM D1388 `c = L_o / 2` without the `+5.7%` rigidity bias of Peirce's 1930 algebraic fit).
#[must_use]
pub fn peirce_factor(incline_angle_deg: f64) -> f64 {
    fn shoot_chord_deg(a: f64) -> f64 {
        const N: usize = 48;
        let du = a / (N as f64);
        let eval_k0 = |k0: f64| -> (f64, f64) {
            let mut th = 0.0_f64;
            let mut k = k0;
            let mut x = 0.0_f64;
            let mut y = 0.0_f64;
            for i in 0..N {
                let u = (i as f64) * du;
                let k1t = k;
                let k1k = (a - u) * det::cos(th);
                let u_mid = u + 0.5 * du;
                let k2t = k + 0.5 * du * k1k;
                let k2k = (a - u_mid) * det::cos(th + 0.5 * du * k1t);
                let k3t = k + 0.5 * du * k2k;
                let k3k = (a - u_mid) * det::cos(th + 0.5 * du * k2t);
                let k4t = k + du * k3k;
                let k4k = (a - (u + du)) * det::cos(th + du * k3t);
                let th_end = th + du * (k1t + 2.0 * k2t + 2.0 * k3t + k4t) / 6.0;
                let th_mid = th + 0.5 * du * k1t + 0.125 * du * du * k1k;
                let (s0, c0) = det::sin_cos(th);
                let (sm, cm) = det::sin_cos(th_mid);
                let (s1, c1) = det::sin_cos(th_end);
                x += du * (c0 + 4.0 * cm + c1) / 6.0;
                y += du * (s0 + 4.0 * sm + s1) / 6.0;
                th = th_end;
                k += du * (k1k + 2.0 * k2k + 2.0 * k3k + k4k) / 6.0;
            }
            (k, det::atan2(-y, x) * (180.0 / std::f64::consts::PI))
        };
        let mut lo = -4.0_f64;
        let mut hi = 0.0_f64;
        for _ in 0..42 {
            let mid = 0.5 * (lo + hi);
            if eval_k0(mid).0 < 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        eval_k0(0.5 * (lo + hi)).1
    }

    let mut lo = 0.8_f64;
    let mut hi = 4.2_f64;
    for _ in 0..42 {
        let mid = 0.5 * (lo + hi);
        if shoot_chord_deg(mid) < incline_angle_deg {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    1.0 / (0.5 * (lo + hi))
}

/// Exact Peirce cantilever bending rigidity (`N·m`) and propagated uncertainty (`N·m`) from
/// areal density (`kg/m²` ± `sigma_areal`), overhang length (`m` ± `sigma_overhang`), and angle (`deg`).
///
/// # Errors
/// Refuses non-finite or non-positive inputs or out-of-range incline angles.
pub fn peirce_bending_rigidity(
    areal_kg_m2: f64,
    sigma_areal_kg_m2: f64,
    overhang_m: f64,
    sigma_overhang_m: f64,
    incline_angle_deg: f64,
) -> Result<(f64, f64), Refusal> {
    if ![
        areal_kg_m2,
        sigma_areal_kg_m2,
        overhang_m,
        sigma_overhang_m,
        incline_angle_deg,
    ]
    .iter()
    .all(|v| v.is_finite())
        || areal_kg_m2 <= 0.0
        || sigma_areal_kg_m2 <= 0.0
        || overhang_m <= 0.0
        || sigma_overhang_m <= 0.0
        || !(30.0..=60.0).contains(&incline_angle_deg)
    {
        return Err(out_of_range(
            "Peirce bending requires finite positive areal density, overhang, positive uncertainties, and incline angle in 30..=60 deg",
        ));
    }
    let f = peirce_factor(incline_angle_deg);
    let c = overhang_m * f;
    let sigma_c = sigma_overhang_m * f;
    let g_nm = areal_kg_m2 * GRAVITY_M_S2 * c * c * c;
    let rel_a = sigma_areal_kg_m2 / areal_kg_m2;
    let rel_c = 3.0 * (sigma_c / c);
    let sigma_g = g_nm * det::sqrt(rel_a * rel_a + rel_c * rel_c);
    if !g_nm.is_finite() || !sigma_g.is_finite() || g_nm <= 0.0 || sigma_g <= 0.0 {
        return Err(out_of_range("Peirce bending rigidity overflow"));
    }
    Ok((g_nm, sigma_g))
}

fn mean_and_sd(xs: &[f64]) -> (f64, f64) {
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    let var = if xs.len() > 1 {
        xs.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1.0)
    } else {
        0.0
    };
    (mean, det::sqrt(var.max(0.0)))
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Deterministic seeded bootstrap of the sample mean (`BOOTSTRAP_RESAMPLES` draws).
/// Returns `(bootstrap_mean, bootstrap_sd, [ci95_lo, ci95_hi])`.
fn deterministic_bootstrap_mean(samples: &[f64], seed: u64) -> (f64, f64, [f64; 2]) {
    let n = samples.len();
    let mut state = seed;
    let mut means = Vec::with_capacity(BOOTSTRAP_RESAMPLES);
    for _ in 0..BOOTSTRAP_RESAMPLES {
        let mut sum = 0.0;
        for _ in 0..n {
            // Reducing before the cast keeps the same sample on wasm32 and native.
            let idx = (splitmix64(&mut state) % n as u64) as usize;
            sum += samples[idx];
        }
        means.push(sum / n as f64);
    }
    means.sort_by(f64::total_cmp);
    let (b_mean, b_sd) = mean_and_sd(&means);
    let lo_idx = ((BOOTSTRAP_RESAMPLES as f64) * 0.025) as usize;
    let hi_idx = (((BOOTSTRAP_RESAMPLES as f64) * 0.975) as usize).min(BOOTSTRAP_RESAMPLES - 1);
    (b_mean, b_sd, [means[lo_idx], means[hi_idx]])
}

fn seed_from_tag(tag: &str, values: &[f64]) -> u64 {
    let mut bytes = Vec::with_capacity(tag.len() + values.len() * 8);
    bytes.extend_from_slice(tag.as_bytes());
    for &v in values {
        bytes.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    let hex = sha256_hex(&bytes);
    u64::from_str_radix(&hex[..16], 16).unwrap_or(0x5eed_cafe_1234_5678)
}

fn render_gauge_checklist_svg(req: &BenchKitRequest, advisories: &mut Vec<String>) -> String {
    let w_mm = 210.0_f64;
    let h_mm = 297.0_f64;
    let rad = PEIRCE_ANGLE_DEG * (std::f64::consts::PI / 180.0);
    let tri_base = 80.0_f64;
    let tri_h = tri_base * det::tan(rad);
    let sw = req.strip_width_mm;
    let sg = req.strip_gauge_mm;
    // The right column reserves x=115..190, y=68..248 mm. A partial or scaled
    // gauge would change the test even when the printed ruler checks out.
    let guide = if sw <= 75.0 && sg <= 180.0 {
        format!(
            "<rect x=\"115\" y=\"68\" width=\"{sw}\" height=\"{sg}\" fill=\"none\" stroke=\"#111\" stroke-width=\"0.4\" stroke-dasharray=\"2,1.5\"/>\n\
             <text x=\"20\" y=\"175\" font-size=\"3.2\">Dashed outline shows the free gauge at 1:1.</text>"
        )
    } else {
        advisories.push(format!(
            "The {sw} mm x {sg} mm free gauge exceeds the printable strip area on A4. Mark it by hand using the stated dimensions."
        ));
        "<text x=\"20\" y=\"175\" font-size=\"3.2\" font-weight=\"bold\">No outline on A4. Mark this gauge by hand.</text>".to_owned()
    };
    let bias = if req.include_bias_45 {
        "45 deg BIAS for shear G12"
    } else {
        "45 deg bias omitted. Shear is unidentifiable."
    };
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut ticks = String::new();
    for mm in 0..=100 {
        let x = 20.0 + mm as f64;
        let len = if mm % 10 == 0 {
            6.0
        } else if mm % 5 == 0 {
            4.0
        } else {
            2.2
        };
        ticks.push_str(&format!(
            "<line x1=\"{x:.1}\" y1=\"36.0\" x2=\"{x:.1}\" y2=\"{:.1}\" stroke=\"#111\" stroke-width=\"0.25\"/>",
            36.0 + len
        ));
        if mm % 20 == 0 {
            ticks.push_str(&format!(
                "<text x=\"{x:.1}\" y=\"47.0\" font-size=\"3.2\" text-anchor=\"middle\" font-family=\"monospace\">{mm}</text>"
            ));
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w_mm}mm\" height=\"{h_mm}mm\" viewBox=\"0 0 {w_mm} {h_mm}\">\n\
  <rect x=\"0\" y=\"0\" width=\"{w_mm}\" height=\"{h_mm}\" fill=\"#fff\"/>\n\
  <rect x=\"10\" y=\"10\" width=\"190\" height=\"277\" fill=\"none\" stroke=\"#222\" stroke-width=\"0.4\"/>\n\
  <text x=\"20\" y=\"19\" font-size=\"4.2\" font-weight=\"bold\" font-family=\"sans-serif\">FrankenTextiles Bench Kit ({BENCH_KIT_SCHEMA}) — Print at 100% scale</text>\n\
  <text x=\"20\" y=\"25\" font-size=\"3.2\" font-family=\"monospace\">Material: {mat} | Lot: {lot}</text>\n\
  <text x=\"20\" y=\"30\" font-size=\"3.2\" font-family=\"monospace\">Supplier: {sup} | Date: {date}</text>\n\
  <line x1=\"20\" y1=\"36\" x2=\"120\" y2=\"36\" stroke=\"#111\" stroke-width=\"0.4\"/>\n\
  {ticks}\n\
  <text x=\"125\" y=\"40\" font-size=\"3.2\" font-family=\"monospace\">mm (100.0 mm ref)</text>\n\
  <text x=\"20\" y=\"53\" font-size=\"3.2\" font-family=\"sans-serif\">1. Verify exactly 100.0 mm before marking or photographing strips.</text>\n\
  <text x=\"20\" y=\"60\" font-size=\"3.4\" font-weight=\"bold\" font-family=\"sans-serif\">2. ASTM D1388 Peirce 41.5 deg Cantilever Incline Template (cut/fold or align ramp edge)</text>\n\
  <polygon points=\"20,{ty:.2} {tx:.2},{ty:.2} 20,{ttop:.2}\" fill=\"#f4f7fb\" stroke=\"#0b4f6c\" stroke-width=\"0.5\"/>\n\
  <text x=\"26\" y=\"{tlabel:.2}\" font-size=\"3.5\" font-family=\"monospace\" fill=\"#0b4f6c\">41.5 deg slope</text>\n\
  <g font-family=\"sans-serif\" font-size=\"3.2\">\n\
  <text x=\"20\" y=\"147\" font-weight=\"bold\">3. Strip Cut Guide</text>\n\
  <text x=\"20\" y=\"155\">Strip width {sw} mm</text>\n\
  <text x=\"20\" y=\"161\">Free gauge {sg} mm</text>\n\
  <text x=\"20\" y=\"167\">Add a 25 mm grip tab at each end.</text>\n\
  {guide}\n\
  <text x=\"20\" y=\"186\">0 deg WARP / WALE</text>\n\
  <text x=\"20\" y=\"192\">90 deg WEFT / COURSE</text>\n\
  <text x=\"20\" y=\"198\">{bias}</text>\n\
  <text x=\"20\" y=\"209\">Set aside one CHECK strip per direction.</text>\n\
  <text x=\"20\" y=\"215\">Mark mid-gauge transverse edges for nu12.</text>\n\
  <text x=\"20\" y=\"255\" font-weight=\"bold\">4. Conditioning and unit checklist</text>\n\
  <text x=\"20\" y=\"261\">[ ] Record RH (10–95%), temperature (5–45 °C) and hours conditioned flat. Aim for at least 24 h.</text>\n\
  <text x=\"20\" y=\"267\">[ ] Record mass per area in g/m2 or kg/m2 with at least {rep} FIT and one held-out CHECK reading.</text>\n\
  <text x=\"20\" y=\"273\">[ ] Take at least {rep} FIT and one CHECK reading of unloaded stack height with calipers.</text>\n\
  <text x=\"20\" y=\"279\">[ ] Tag slip angles in deg or rad. Take at least {rep} FIT and one CHECK reading per surface.</text>\n\
  </g>\n\
</svg>\n",
        mat = esc(&req.material_id),
        lot = esc(&req.lot_id),
        sup = esc(&req.supplier_id),
        date = esc(&req.test_date),
        tx = 20.0 + tri_base,
        ty = 66.0 + tri_h,
        ttop = 66.0,
        tlabel = 66.0 + 0.72 * tri_h,
        rep = req.min_repeats,
    )
}

/// Generate a deterministic `ftx-bench-kit/1` acquisition worksheet, printable SVG ruler/Peirce
/// checklist, and ready-to-fill `BenchObservations` template.
///
/// # Errors
/// Refuses invalid material metadata, non-positive geometry, unsupported `Form`, insufficient
/// repeats (`< 3`), invalid ISO date, or any PII in request metadata.
pub fn generate_bench_kit(req: &BenchKitRequest) -> Result<BenchKitWorksheet, Refusal> {
    if !non_empty(&req.material_id)
        || !non_empty(&req.name)
        || !non_empty(&req.lot_id)
        || !non_empty(&req.supplier_id)
        || !non_empty(&req.body_counterface)
    {
        return Err(invalid(
            "bench-kit requires non-empty material_id, name, lot_id, supplier_id, and body_counterface",
        ));
    }
    if !matches!(
        req.form,
        Form::Sheet | Form::Woven | Form::Knit | Form::Nonwoven | Form::Hide | Form::Laminate
    ) {
        return Err(invalid(
            "bench-kit applies only to sheet-level textiles (woven, knit, hide, nonwoven, laminate, sheet)",
        ));
    }
    check_iso_date("test_date", &req.test_date)?;
    check_no_pii("material_id", &req.material_id)?;
    check_no_pii("name", &req.name)?;
    check_no_pii("lot_id", &req.lot_id)?;
    check_no_pii("supplier_id", &req.supplier_id)?;
    check_no_pii("body_counterface", &req.body_counterface)?;
    if let Some(u) = &req.unlike_counterface {
        if !non_empty(u) {
            return Err(invalid("unlike_counterface must be non-empty when present"));
        }
        check_no_pii("unlike_counterface", u)?;
    }
    for (k, v) in &req.structure {
        check_no_pii(k, v)?;
    }
    if !req.strip_width_mm.is_finite()
        || !req.strip_gauge_mm.is_finite()
        || !(15.0..=200.0).contains(&req.strip_width_mm)
        || !(40.0..=500.0).contains(&req.strip_gauge_mm)
    {
        return Err(out_of_range(
            "strip_width_mm must lie in 15..=200 mm and strip_gauge_mm in 40..=500 mm",
        ));
    }
    if req.min_repeats < MIN_FIT_REPEATS || req.min_repeats > 64 {
        return Err(out_of_range(format!(
            "min_repeats must lie in {MIN_FIT_REPEATS}..=64 (got {})",
            req.min_repeats
        )));
    }

    let mut required_conditioning = BTreeMap::new();
    required_conditioning.insert(
        "relative_humidity_pct".into(),
        "10..=95 % RH (ISO 139 standard: 65 +/- 4 % RH)".into(),
    );
    required_conditioning.insert(
        "temperature_c".into(),
        "5..=45 C (ISO 139 standard: 20 +/- 2 C)".into(),
    );
    required_conditioning.insert(
        "conditioning_hours".into(),
        ">= 24 h flat unstretched equilibration recommended".into(),
    );
    required_conditioning.insert("lot_id".into(), req.lot_id.clone());
    required_conditioning.insert("supplier_id".into(), req.supplier_id.clone());
    required_conditioning.insert("test_date".into(), req.test_date.clone());

    let mut swatches = vec![
        SwatchCutItem {
            id: "mass_squares".into(),
            property_targets: vec!["areal_density".into()],
            orientation_deg: None,
            dimensions_mm: [100.0, 100.0],
            quantity: req.min_repeats + 2,
            instrument: "Digital gram scale (0.01 g resolution) + metal ruler".into(),
            procedure: format!("Cut exact 100x100 mm squares, weigh each individually, compute g/m2 = 100 * mass_g. Record >={} FIT repeats + >=1 held-out CHECK repeat.", req.min_repeats),
            canonical_unit: "g/m2 (converted to kg/m2)".into(),
            forbidden_units_or_modes: vec!["mg/cm2 (factor-of-10 hazard)".into(), "oz/yd2 without conversion".into()],
        },
        SwatchCutItem {
            id: "thickness_unloaded_stack".into(),
            property_targets: vec!["thickness".into()],
            orientation_deg: None,
            dimensions_mm: [50.0, 50.0],
            quantity: 8,
            instrument: "Digital caliper measuring an unloaded 4-to-8 ply flat stack with zero clamping squeeze".into(),
            procedure: format!("Stack 4-8 plies flat under a light glass/acrylic slide of known thickness, measure total stack height without compression (subtract slide). Record >={} FIT + >=1 CHECK stack repeats.", req.min_repeats),
            canonical_unit: "mm (converted to m)".into(),
            forbidden_units_or_modes: vec!["presser_foot_0_5kpa".into(), "presser_foot_1kpa".into(), "any applied_pressure_kpa > 0".into()],
        },
        SwatchCutItem {
            id: "peirce_cantilever_strips".into(),
            property_targets: vec!["bending_rigidity".into()],
            orientation_deg: Some(0.0),
            dimensions_mm: [25.0, 200.0],
            quantity: 6,
            instrument: "Printed 41.5 deg Peirce incline checklist + ruler (ASTM D1388)".into(),
            procedure: "Cut 25x200 mm strips along 0 deg (warp/wale), 90 deg (weft/course), and 45 deg (bias). Slide gently until leading edge touches the 41.5 deg plane; record overhang L_o (mm) for FIT and held-out CHECK repeats.".into(),
            canonical_unit: "mm -> bending_rigidity in N*m".into(),
            forbidden_units_or_modes: vec!["solid_plate_E_t_cubed_inference".into()],
        },
        SwatchCutItem {
            id: "inclined_plane_skin_and_self".into(),
            property_targets: vec!["friction_skin".into(), "friction_self".into()],
            orientation_deg: Some(0.0),
            dimensions_mm: [100.0, 150.0],
            quantity: 4,
            instrument: "Hinged flat board + phone inclinometer / protractor + weighted fabric-wrapped sled (100-200 g)".into(),
            procedure: format!("Wrap sled in test fabric. Measure steady-slip incline angle theta_slip on (a) {} and (b) matching test fabric face. Tag unit strictly as 'deg' or 'rad'; record >={} FIT + >=1 CHECK repeats.", req.body_counterface, req.min_repeats),
            canonical_unit: "deg or rad -> dimensionless mu = tan(theta)".into(),
            forbidden_units_or_modes: vec!["untagged angle units".into(), "inferring friction_skin from friction_self".into()],
        },
        SwatchCutItem {
            id: "weighted_strip_warp_0deg".into(),
            property_targets: vec!["warp_stiffness".into(), "poisson_warp_weft".into()],
            orientation_deg: Some(0.0),
            dimensions_mm: [req.strip_width_mm, req.strip_gauge_mm + 50.0],
            quantity: 2,
            instrument: "Clamped hang frame + calibrated dead weights + printed photo-scale ruler (ftx measure photo-scale)".into(),
            procedure: "Mark exact free gauge length and mid-gauge transverse edges. Photograph at 2-3 increasing dead-weight loads (FIT strip + held-out CHECK strip); record load (N), axial extension (mm), and mid-gauge width (mm).".into(),
            canonical_unit: "N and mm -> N/m and dimensionless nu12".into(),
            forbidden_units_or_modes: vec!["unscaled photos without ruler".into()],
        },
        SwatchCutItem {
            id: "weighted_strip_weft_90deg".into(),
            property_targets: vec!["weft_stiffness".into()],
            orientation_deg: Some(90.0),
            dimensions_mm: [req.strip_width_mm, req.strip_gauge_mm + 50.0],
            quantity: 2,
            instrument: "Clamped hang frame + calibrated dead weights + printed photo-scale ruler".into(),
            procedure: "Same procedure along 90 deg weft/course direction (1 FIT strip + 1 held-out CHECK strip).".into(),
            canonical_unit: "N and mm -> N/m".into(),
            forbidden_units_or_modes: vec!["isotropic weft=warp assumption".into()],
        },
    ];

    let mut advisories = Vec::new();
    if req.include_bias_45 {
        swatches.push(SwatchCutItem {
            id: "weighted_strip_bias_45deg".into(),
            property_targets: vec!["shear_stiffness".into()],
            orientation_deg: Some(45.0),
            dimensions_mm: [req.strip_width_mm, req.strip_gauge_mm + 50.0],
            quantity: 2,
            instrument: "Clamped hang frame + calibrated dead weights + printed photo-scale ruler".into(),
            procedure: "Cut along true 45 deg bias; record 2-3 dead-weight load stations (1 FIT + 1 CHECK strip). Required so shear_stiffness G12 is identifiable.".into(),
            canonical_unit: "N and mm -> shear_stiffness in N/m".into(),
            forbidden_units_or_modes: vec!["omitting bias cut (leaves G12 unidentifiable)".into()],
        });
    } else {
        advisories.push(
            "WARNING: include_bias_45=false omits the 45 deg bias strip; shear_stiffness will be unidentifiable and bench-ingest will refuse until a bias/shear cut is added."
                .into(),
        );
    }
    if let Some(partner) = &req.unlike_counterface {
        swatches.push(SwatchCutItem {
            id: format!("inclined_plane_unlike_{partner}"),
            property_targets: vec![format!("interface_friction:{partner}")],
            orientation_deg: Some(0.0),
            dimensions_mm: [100.0, 150.0],
            quantity: 2,
            instrument: "Inclined-plane sled against declared partner counterface".into(),
            procedure: format!("Measure steady-slip angle of this fabric against partner '{partner}' (>={} FIT + >=1 CHECK repeats).", req.min_repeats),
            canonical_unit: "deg or rad -> dimensionless mu = tan(theta)".into(),
            forbidden_units_or_modes: vec!["averaging unlike friction coefficients".into()],
        });
    }

    let svg = render_gauge_checklist_svg(req, &mut advisories);
    let svg_sha = sha256_hex(svg.as_bytes());
    let observation_template = BenchObservations {
        schema: BENCH_OBSERVATIONS_SCHEMA.into(),
        material_id: req.material_id.clone(),
        name: req.name.clone(),
        form: req.form,
        composition: req.composition.clone(),
        composition_complete: req.composition_complete,
        structure: req.structure.clone(),
        conditioning: ConditioningMetadata {
            relative_humidity_pct: 65.0,
            temperature_c: 20.0,
            conditioning_hours: 24.0,
            lot_id: req.lot_id.clone(),
            supplier_id: req.supplier_id.clone(),
            test_date: req.test_date.clone(),
            operator_uncertainty_rel: 0.02,
            notes: BTreeMap::new(),
        },
        mass: MassObservations {
            unit: "g/m2".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 1.0,
            fit_values: Vec::new(),
            check_values: Vec::new(),
            max_check_rel_residual: 0.08,
        },
        thickness: ThicknessObservations {
            acquisition_mode: "unloaded_stack_caliper".into(),
            applied_pressure_kpa: Some(0.0),
            unit: "mm".into(),
            plies: 4,
            evidence: Evidence::Measured,
            instrument_sigma: 0.05,
            fit_stack_values: Vec::new(),
            check_stack_values: Vec::new(),
            max_check_rel_residual: 0.10,
        },
        bending: PeirceBendingObservations {
            incline_angle_deg: PEIRCE_ANGLE_DEG,
            overhang_unit: "mm".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 1.0,
            samples: Vec::new(),
            max_check_rel_residual: 0.12,
        },
        friction_skin: InclinedPlaneSeries {
            counterface: req.body_counterface.clone(),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: Vec::new(),
            check_angles: Vec::new(),
            max_check_abs_mu: 0.08,
        },
        friction_self: InclinedPlaneSeries {
            counterface: format!("self:{}", req.material_id),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: Vec::new(),
            check_angles: Vec::new(),
            max_check_abs_mu: 0.08,
        },
        unlike_friction: Vec::new(),
        membrane_strips: MembraneStripObservations {
            length_unit: "mm".into(),
            evidence: Evidence::Measured,
            force_sigma_n: 0.05,
            length_sigma: 0.2,
            strips: Vec::new(),
            max_check_rel_residual: 0.15,
            max_check_abs_width: None,
        },
        allow_estimate_output: false,
        synthetic_lab_only: false,
    };

    let mut worksheet = BenchKitWorksheet {
        schema: BENCH_KIT_SCHEMA.into(),
        worksheet_sha256: String::new(),
        material_id: req.material_id.clone(),
        name: req.name.clone(),
        form: req.form,
        lot_id: req.lot_id.clone(),
        supplier_id: req.supplier_id.clone(),
        test_date: req.test_date.clone(),
        min_repeats: req.min_repeats,
        required_conditioning,
        swatches,
        advisories,
        gauge_checklist_svg: svg,
        gauge_checklist_svg_sha256: svg_sha,
        observation_template,
        fit_claim: false,
        empirical_validation_claim: false,
        hardware_execution_authorized: false,
    };
    let canonical = serde_json::to_vec(&worksheet).map_err(|e| invalid(e.to_string()))?;
    worksheet.worksheet_sha256 = sha256_hex(&canonical);
    Ok(worksheet)
}

fn check_evidence_admission(
    channel: &str,
    evidence: Evidence,
    allow_estimate_output: bool,
) -> Result<Evidence, Refusal> {
    if evidence == Evidence::Estimate && !allow_estimate_output {
        return Err(invalid(format!(
            "{channel}: refusing to promote Evidence::Estimate observation into Evidence::Measured bench output (set allow_estimate_output=true to emit as Estimate only)"
        )));
    }
    Ok(evidence)
}

fn validate_positive_vec(name: &str, xs: &[f64], min_len: usize) -> Result<(), Refusal> {
    if xs.len() < min_len || xs.len() > MAX_REPEATS {
        return Err(invalid(format!(
            "{name} requires {min_len}..={MAX_REPEATS} observations (got {})",
            xs.len()
        )));
    }
    if xs.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(out_of_range(format!(
            "{name} contains non-finite or non-positive values"
        )));
    }
    Ok(())
}

fn check_scale_readings(input: &BenchObservations) -> Result<(), Refusal> {
    let Some(raw) = input
        .conditioning
        .notes
        .get("scale_id_role_width_mm_length_mm_mass_g")
    else {
        return Ok(());
    };
    let mut fit = input.mass.fit_values.iter();
    let mut check = input.mass.check_values.iter();
    let mut ids = BTreeSet::new();
    let factor = if input.mass.unit == "g/m2" { 1e6 } else { 1e3 };
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let bad = || invalid(format!("invalid weighed square at line {}", index + 1));
        let mut cells = line.split([',', '\t']).map(str::trim);
        let id = cells.next().ok_or_else(bad)?;
        let role = cells.next().ok_or_else(bad)?;
        let expected = if role.eq_ignore_ascii_case("fit") {
            fit.next()
        } else if role.eq_ignore_ascii_case("check") {
            check.next()
        } else {
            return Err(bad());
        };
        // The kit numbers squares before assigning FIT and CHECK. Custom IDs
        // keep their original spelling, including case.
        let mut key = (false, id);
        if let Some((label, suffix)) = id.rsplit_once('_')
            && (suffix.eq_ignore_ascii_case("fit") || suffix.eq_ignore_ascii_case("check"))
        {
            if !suffix.eq_ignore_ascii_case(role) {
                return Err(invalid("keep the role printed on each weighed square"));
            }
            if let Some(number) = label.strip_prefix(['M', 'm'])
                && number.len() >= 2
                && number.bytes().all(|c| c.is_ascii_digit())
            {
                key = (true, number);
            }
        }
        if id.is_empty()
            || id.encode_utf16().count() > 2048
            || id.contains('\r')
            || !ids.insert(key)
        {
            return Err(invalid("each weighed square requires a unique ID"));
        }
        let mut reading = || {
            cells
                .next()?
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x > 0.0)
        };
        let width = reading().ok_or_else(bad)?;
        let length = reading().ok_or_else(bad)?;
        let grams = reading().ok_or_else(bad)?;
        // Match the recorder's order of operations without rounding either
        // the raw mass or the measured area to a nominal square.
        if cells.next().is_some() || expected.copied() != Some(grams * factor / (width * length)) {
            return Err(invalid(format!(
                "weighed square {id} disagrees with the recorded areal mass"
            )));
        }
    }
    if fit.next().is_some() || check.next().is_some() {
        return Err(invalid(
            "missing weighed squares for the recorded areal mass",
        ));
    }
    Ok(())
}

fn reduce_inclined_plane(
    property: &str,
    series: &InclinedPlaneSeries,
    operator_rel: f64,
    allow_estimate_output: bool,
) -> Result<(f64, f64, FrictionChannelDiagnostics), Refusal> {
    let evidence = check_evidence_admission(property, series.evidence, allow_estimate_output)?;
    if !non_empty(&series.counterface) {
        return Err(invalid(format!(
            "{property}: counterface must be non-empty"
        )));
    }
    check_no_pii(&format!("{property}.counterface"), &series.counterface)?;
    if !series.instrument_sigma.is_finite() || series.instrument_sigma <= 0.0 {
        return Err(out_of_range(format!(
            "{property}: instrument_sigma must be finite and positive"
        )));
    }
    if !series.max_check_abs_mu.is_finite() || series.max_check_abs_mu <= 0.0 {
        return Err(out_of_range(format!(
            "{property}: max_check_abs_mu must be finite and positive"
        )));
    }
    let to_rad = match series.angle_unit.as_str() {
        "deg" => std::f64::consts::PI / 180.0,
        "rad" => 1.0,
        other => {
            return Err(invalid(format!(
                "{property}: ambiguous or unsupported angle_unit '{other}'; must be strictly 'deg' or 'rad'"
            )));
        }
    };
    validate_positive_vec(
        &format!("{property}.fit_angles"),
        &series.fit_angles,
        MIN_FIT_REPEATS,
    )?;
    validate_positive_vec(&format!("{property}.check_angles"), &series.check_angles, 1)?;

    let max_rad = 85.0 * (std::f64::consts::PI / 180.0);
    let convert_angles = |vals: &[f64], part: &str| -> Result<Vec<f64>, Refusal> {
        let mut mus = Vec::with_capacity(vals.len());
        for &a in vals {
            let rad = a * to_rad;
            if !rad.is_finite() || rad <= 0.0 || rad >= max_rad {
                return Err(out_of_range(format!(
                    "{property}.{part}: slip angle {a} {} is outside (0, 85 deg) — check deg vs rad unit",
                    series.angle_unit
                )));
            }
            mus.push(det::tan(rad));
        }
        Ok(mus)
    };
    let fit_mus = convert_angles(&series.fit_angles, "fit_angles")?;
    let check_mus = convert_angles(&series.check_angles, "check_angles")?;
    let (mu_mean, repeat_sd) = mean_and_sd(&fit_mus);
    let seed = seed_from_tag(property, &fit_mus);
    let (boot_mean, boot_sd, boot_ci95) = deterministic_bootstrap_mean(&fit_mus, seed);

    let mean_angle_rad =
        series.fit_angles.iter().sum::<f64>() * to_rad / series.fit_angles.len() as f64;
    let cos_a = det::cos(mean_angle_rad);
    let inst_mu_sigma = (series.instrument_sigma * to_rad) / (cos_a * cos_a);
    let op_sigma = operator_rel * mu_mean;
    let combined_sigma =
        det::sqrt(boot_sd * boot_sd + inst_mu_sigma * inst_mu_sigma + op_sigma * op_sigma);

    let check_errs: Vec<f64> = check_mus.iter().map(|&m| (m - mu_mean).abs()).collect();
    let check_peak = check_errs.iter().copied().fold(0.0_f64, f64::max);
    let check_rms =
        det::sqrt(check_errs.iter().map(|&e| e * e).sum::<f64>() / check_errs.len() as f64);
    if check_rms > series.max_check_abs_mu || check_peak > series.max_check_abs_mu {
        return Err(invalid(format!(
            "{property}: held-out CHECK friction residual (rms={check_rms:.4}, peak={check_peak:.4}) exceeds max_check_abs_mu={:.4}",
            series.max_check_abs_mu
        )));
    }

    let diag = FrictionChannelDiagnostics {
        property: property.to_owned(),
        counterface: series.counterface.clone(),
        evidence,
        mu_mean,
        repeat_sd,
        bootstrap_mean: boot_mean,
        bootstrap_sd: boot_sd,
        bootstrap_ci95: boot_ci95,
        combined_sigma,
        bootstrap_resamples: BOOTSTRAP_RESAMPLES,
        fit_count: fit_mus.len(),
        check_count: check_mus.len(),
        check_rms_abs_mu: check_rms,
        check_peak_abs_mu: check_peak,
    };
    Ok((mu_mean, combined_sigma, diag))
}

fn angle_bucket(deg: f64) -> Option<u8> {
    if !deg.is_finite() {
        return None;
    }
    let a = deg.abs() % 180.0;
    if a < 1.0 || (180.0 - a) < 1.0 {
        Some(0)
    } else if (a - 90.0).abs() < 1.0 {
        Some(90)
    } else if (a - 45.0).abs() < 1.0 || (a - 135.0).abs() < 1.0 {
        Some(45)
    } else {
        None
    }
}

// The cut map encodes the test, orientation and independent role in these IDs.
// Preserve arbitrary lab IDs and their case-sensitive uniqueness.
fn cut_key(id: &str, test: char, angle: f64, role: Partition) -> Result<String, Refusal> {
    let id = id.trim();
    if !id.is_ascii() || !(6..=9).contains(&id.len()) {
        return Ok(id.to_owned());
    }
    let code = id.to_ascii_uppercase();
    if let Some((label, part @ ("FIT" | "CHECK"))) = code.split_once('_')
        && label.starts_with(['B', 'S'])
        && matches!(&label[1..], "0" | "45" | "90")
    {
        if !label.starts_with(test)
            || label[1..].parse::<f64>() != Ok(angle)
            || (part == "FIT") != (role == Partition::Fit)
        {
            return Err(invalid(format!(
                "keep the test, direction and FIT or CHECK role printed on {id}"
            )));
        }
        return Ok(code);
    }
    Ok(id.to_owned())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StripPhoto {
    id: String,
    strip: String,
    direction: f64,
    role: Partition,
    unit: String,
    free_gauge: f64,
    free_width: f64,
    load_n: f64,
    provenance: String,
    image_sha256: String,
    gauge_mm: f64,
    gauge_sigma_mm: f64,
    width_mm: Option<f64>,
    width_sigma_mm: Option<f64>,
}

fn check_strip_photos(input: &BenchObservations) -> Result<(), Refusal> {
    let Some(raw) = input.conditioning.notes.get("strip_photo_stations") else {
        return Ok(());
    };
    let series = &input.membrane_strips;
    if series.evidence != Evidence::Estimate || !input.allow_estimate_output {
        return Err(invalid(
            "strip_photo_stations require estimated strip evidence and allow_estimate_output=true",
        ));
    }
    let photos: Vec<StripPhoto> = serde_json::from_str(raw)
        .map_err(|e| invalid(format!("invalid strip_photo_stations: {e}")))?;
    if !(1..=4096).contains(&photos.len()) {
        return Err(invalid("expected 1–4096 strip_photo_stations"));
    }
    let mut cuts = BTreeMap::new();
    for cut in &series.strips {
        let name = cut.id.to_lowercase().replace([' ', '-'], "_");
        cuts.entry(name)
            .and_modify(|v| *v = None)
            .or_insert(Some(cut));
    }
    let mut images = BTreeSet::new();
    let mut stations = BTreeSet::new();
    let mm = if series.length_unit == "m" {
        1000.0
    } else {
        1.0
    };
    for p in &photos {
        let Some(&Some(cut)) = cuts.get(&p.strip) else {
            return Err(invalid("missing or ambiguous strip photo cut"));
        };
        let mut matches = cut.stations.iter().filter(|s| s.load_n == p.load_n);
        let station = matches
            .next()
            .ok_or_else(|| invalid("missing strip photo load"))?;
        if matches.next().is_some()
            || !stations.insert((&cut.id, p.load_n.to_bits()))
            || !images.insert(&p.image_sha256)
        {
            return Err(invalid(
                "repeated strip image or ambiguous photo load station",
            ));
        }
        // Match the recorder's exact tenth-mm subtraction without rounding a
        // finer source gauge. Inputs in this note must reproduce the saved row.
        let loaded = p.gauge_mm * 10.0;
        let free = cut.gauge * (mm * 10.0);
        let ticks = |n: f64| n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0;
        let extension = if ticks(loaded) && ticks(free) {
            (loaded - free) / (mm * 10.0)
        } else {
            (p.gauge_mm - cut.gauge * mm) / mm
        };
        if p.provenance != "PHOTO_ESTIMATED"
            || p.image_sha256.len() != 64
            || !p
                .image_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || p.id != cut.id
            || p.unit != series.length_unit
            || p.direction != cut.orientation_deg
            || p.role != cut.partition
            || p.free_gauge != cut.gauge
            || p.free_width != cut.width
            || p.gauge_sigma_mm <= 0.0
            || p.width_mm.is_some() != p.width_sigma_mm.is_some()
            || p.width_sigma_mm.is_some_and(|s| s <= 0.0)
            || station.extension != extension
            || station.mid_width_after != p.width_mm.map(|w| w / mm)
        {
            return Err(invalid(format!(
                "strip photo disagrees with {} at {} N or lacks valid evidence",
                cut.id, p.load_n
            )));
        }
    }
    Ok(())
}

/// Validate and reduce raw bench observations (`ftx-bench-observations/1`) into a source-bearing
/// [`Material`], frozen [`Selection`], and complete uncertainty/CHECK diagnostics.
///
/// # Errors
/// Fails closed on missing/invalid conditioning metadata, PII, ambiguous units (`mg/cm2`, untagged
/// angles), presser-foot thickness, non-positive uncertainties, single/two-axis strip protocols
/// lacking 45° bias/shear, failed held-out CHECK residuals, thermodynamic instability, or attempted
/// promotion of `Evidence::Estimate` into `Evidence::Measured`.
pub fn ingest_bench_observations(input: &BenchObservations) -> Result<BenchIngestReport, Refusal> {
    if input.schema != BENCH_OBSERVATIONS_SCHEMA {
        return Err(invalid(format!(
            "unsupported bench observations schema '{}'; expected '{BENCH_OBSERVATIONS_SCHEMA}'",
            input.schema
        )));
    }
    if !non_empty(&input.material_id) || !non_empty(&input.name) {
        return Err(invalid("material_id and name must be non-empty"));
    }
    if !matches!(
        input.form,
        Form::Sheet | Form::Woven | Form::Knit | Form::Nonwoven | Form::Hide | Form::Laminate
    ) {
        return Err(invalid("bench-ingest requires a sheet-level material form"));
    }

    // 1. Validate conditioning metadata & zero-PII guard.
    let cond = &input.conditioning;
    if !cond.relative_humidity_pct.is_finite()
        || !(10.0..=95.0).contains(&cond.relative_humidity_pct)
    {
        return Err(out_of_range(
            "conditioning.relative_humidity_pct must lie in 10..=95 %",
        ));
    }
    if !cond.temperature_c.is_finite() || !(5.0..=45.0).contains(&cond.temperature_c) {
        return Err(out_of_range(
            "conditioning.temperature_c must lie in 5..=45 C",
        ));
    }
    if !cond.conditioning_hours.is_finite() || cond.conditioning_hours <= 0.0 {
        return Err(out_of_range(
            "conditioning.conditioning_hours must be finite and positive",
        ));
    }
    if !non_empty(&cond.lot_id) || !non_empty(&cond.supplier_id) {
        return Err(invalid(
            "conditioning.lot_id and conditioning.supplier_id are required",
        ));
    }
    if !input.synthetic_lab_only {
        for (field, id) in [("lot_id", &cond.lot_id), ("supplier_id", &cond.supplier_id)] {
            if [
                LINEN_LOT_PENDING,
                HIDE_LOT_PENDING,
                KNIT_LOT_PENDING,
                SUPPLIER_PENDING,
            ]
            .iter()
            .any(|pending| id.trim().eq_ignore_ascii_case(pending))
            {
                return Err(invalid(format!(
                    "replace the Plan 25 worksheet placeholder in conditioning.{field} with the actual specimen identifier"
                )));
            }
        }
        if input
            .structure
            .get("specimen_origin")
            .is_some_and(|origin| {
                origin
                    .trim()
                    .eq_ignore_ascii_case("synthetic_lab_test_only")
            })
        {
            return Err(invalid(
                "synthetic specimen_origin requires synthetic_lab_only=true",
            ));
        }
    }
    check_iso_date("conditioning.test_date", &cond.test_date)?;
    if !cond.operator_uncertainty_rel.is_finite()
        || cond.operator_uncertainty_rel <= 0.0
        || cond.operator_uncertainty_rel >= 1.0
    {
        return Err(out_of_range(
            "conditioning.operator_uncertainty_rel must be finite in (0, 1)",
        ));
    }
    check_no_pii("material_id", &input.material_id)?;
    check_no_pii("name", &input.name)?;
    check_no_pii("conditioning.lot_id", &cond.lot_id)?;
    check_no_pii("conditioning.supplier_id", &cond.supplier_id)?;
    for (k, v) in &cond.notes {
        check_no_pii(&format!("conditioning.notes.{k}"), v)?;
    }
    for (k, v) in &input.structure {
        check_no_pii(&format!("structure.{k}"), v)?;
    }

    // 2. Mass -> areal_density (kg/m2) with strict g/m2 vs mg/cm2 unit guard.
    let mass_ev =
        check_evidence_admission("mass", input.mass.evidence, input.allow_estimate_output)?;
    let mass_scale_to_kg_m2 = match input.mass.unit.as_str() {
        "g/m2" => 1e-3,
        "kg/m2" => 1.0,
        "mg/cm2" => {
            return Err(invalid(
                "mass.unit 'mg/cm2' is refused to prevent silent 10x unit errors (1 mg/cm2 = 10 g/m2); convert explicitly to 'g/m2' or 'kg/m2'",
            ));
        }
        other => {
            return Err(invalid(format!(
                "mass.unit '{other}' is unsupported; must be 'g/m2' or 'kg/m2'"
            )));
        }
    };
    if !input.mass.instrument_sigma.is_finite() || input.mass.instrument_sigma <= 0.0 {
        return Err(out_of_range(
            "mass.instrument_sigma must be finite and positive",
        ));
    }
    if !input.mass.max_check_rel_residual.is_finite() || input.mass.max_check_rel_residual <= 0.0 {
        return Err(out_of_range(
            "mass.max_check_rel_residual must be finite and positive",
        ));
    }
    validate_positive_vec("mass.fit_values", &input.mass.fit_values, MIN_FIT_REPEATS)?;
    validate_positive_vec("mass.check_values", &input.mass.check_values, 1)?;
    check_scale_readings(input)?;
    let fit_mass_kg: Vec<f64> = input
        .mass
        .fit_values
        .iter()
        .map(|&v| v * mass_scale_to_kg_m2)
        .collect();
    let check_mass_kg: Vec<f64> = input
        .mass
        .check_values
        .iter()
        .map(|&v| v * mass_scale_to_kg_m2)
        .collect();
    let (areal_kg_m2, mass_repeat_sd) = mean_and_sd(&fit_mass_kg);
    let mass_inst_sd = input.mass.instrument_sigma * mass_scale_to_kg_m2;
    let mass_op_sd = cond.operator_uncertainty_rel * areal_kg_m2;
    let mass_se = mass_repeat_sd / det::sqrt(fit_mass_kg.len() as f64);
    let mass_sigma =
        det::sqrt(mass_se * mass_se + mass_inst_sd * mass_inst_sd + mass_op_sd * mass_op_sd);
    let mass_check_rel: Vec<f64> = check_mass_kg
        .iter()
        .map(|&v| ((v - areal_kg_m2) / areal_kg_m2).abs())
        .collect();
    let mass_check_peak = mass_check_rel.iter().copied().fold(0.0_f64, f64::max);
    let mass_check_rms =
        det::sqrt(mass_check_rel.iter().map(|&r| r * r).sum::<f64>() / mass_check_rel.len() as f64);
    if mass_check_rms > input.mass.max_check_rel_residual
        || mass_check_peak > input.mass.max_check_rel_residual
    {
        return Err(invalid(format!(
            "mass: held-out CHECK relative residual (rms={mass_check_rms:.4}, peak={mass_check_peak:.4}) exceeds max_check_rel_residual={:.4}",
            input.mass.max_check_rel_residual
        )));
    }
    let mass_bounds = [
        (areal_kg_m2 - 2.0 * mass_sigma).max(1e-6),
        areal_kg_m2 + 2.0 * mass_sigma,
    ];
    let mass_diag = ScalarChannelDiagnostics {
        property: "areal_density".into(),
        unit: "kg/m2".into(),
        evidence: mass_ev,
        value: areal_kg_m2,
        repeat_sd: mass_repeat_sd,
        combined_sigma: mass_sigma,
        bounds_2sigma: mass_bounds,
        fit_count: fit_mass_kg.len(),
        check_count: check_mass_kg.len(),
        check_rms_residual: mass_check_rms,
        check_peak_residual: mass_check_peak,
        check_metric: "relative".into(),
    };

    // 3. Unloaded stack thickness -> thickness (m) with strict presser-foot refusal.
    let thick_ev = check_evidence_admission(
        "thickness",
        input.thickness.evidence,
        input.allow_estimate_output,
    )?;
    if input.thickness.acquisition_mode != "unloaded_stack_caliper" {
        return Err(invalid(format!(
            "thickness.acquisition_mode '{}' is refused: contact thickness requires 'unloaded_stack_caliper' (presser-foot thicknesses such as 0.5 kPa cannot be silently promoted to unloaded contact thickness)",
            input.thickness.acquisition_mode
        )));
    }
    if let Some(p) = input.thickness.applied_pressure_kpa
        && (!p.is_finite() || p != 0.0)
    {
        return Err(invalid(format!(
            "thickness.applied_pressure_kpa={p} kPa is refused: loaded presser-foot thickness cannot be ingested as unloaded contact thickness"
        )));
    }
    let thick_scale_to_m = match input.thickness.unit.as_str() {
        "mm" => 1e-3,
        "m" => 1.0,
        other => {
            return Err(invalid(format!(
                "thickness.unit '{other}' is unsupported; must be 'mm' or 'm'"
            )));
        }
    };
    if input.thickness.plies == 0 || input.thickness.plies > 64 {
        return Err(out_of_range("thickness.plies must lie in 1..=64"));
    }
    if !input.thickness.instrument_sigma.is_finite() || input.thickness.instrument_sigma <= 0.0 {
        return Err(out_of_range(
            "thickness.instrument_sigma must be finite and positive",
        ));
    }
    if !input.thickness.max_check_rel_residual.is_finite()
        || input.thickness.max_check_rel_residual <= 0.0
    {
        return Err(out_of_range(
            "thickness.max_check_rel_residual must be finite and positive",
        ));
    }
    validate_positive_vec(
        "thickness.fit_stack_values",
        &input.thickness.fit_stack_values,
        MIN_FIT_REPEATS,
    )?;
    validate_positive_vec(
        "thickness.check_stack_values",
        &input.thickness.check_stack_values,
        1,
    )?;
    let plies = input.thickness.plies as f64;
    let fit_thick_m: Vec<f64> = input
        .thickness
        .fit_stack_values
        .iter()
        .map(|&v| (v * thick_scale_to_m) / plies)
        .collect();
    let check_thick_m: Vec<f64> = input
        .thickness
        .check_stack_values
        .iter()
        .map(|&v| (v * thick_scale_to_m) / plies)
        .collect();
    let (thickness_m, thick_repeat_sd) = mean_and_sd(&fit_thick_m);
    let thick_inst_sd = (input.thickness.instrument_sigma * thick_scale_to_m) / plies;
    let thick_op_sd = cond.operator_uncertainty_rel * thickness_m;
    let thick_se = thick_repeat_sd / det::sqrt(fit_thick_m.len() as f64);
    let thick_sigma =
        det::sqrt(thick_se * thick_se + thick_inst_sd * thick_inst_sd + thick_op_sd * thick_op_sd);
    let thick_check_rel: Vec<f64> = check_thick_m
        .iter()
        .map(|&v| ((v - thickness_m) / thickness_m).abs())
        .collect();
    let thick_check_peak = thick_check_rel.iter().copied().fold(0.0_f64, f64::max);
    let thick_check_rms = det::sqrt(
        thick_check_rel.iter().map(|&r| r * r).sum::<f64>() / thick_check_rel.len() as f64,
    );
    if thick_check_rms > input.thickness.max_check_rel_residual
        || thick_check_peak > input.thickness.max_check_rel_residual
    {
        return Err(invalid(format!(
            "thickness: held-out CHECK relative residual (rms={thick_check_rms:.4}, peak={thick_check_peak:.4}) exceeds max_check_rel_residual={:.4}",
            input.thickness.max_check_rel_residual
        )));
    }
    let thick_bounds = [
        (thickness_m - 2.0 * thick_sigma).max(1e-6),
        thickness_m + 2.0 * thick_sigma,
    ];
    let thick_diag = ScalarChannelDiagnostics {
        property: "thickness".into(),
        unit: "m".into(),
        evidence: thick_ev,
        value: thickness_m,
        repeat_sd: thick_repeat_sd,
        combined_sigma: thick_sigma,
        bounds_2sigma: thick_bounds,
        fit_count: fit_thick_m.len(),
        check_count: check_thick_m.len(),
        check_rms_residual: thick_check_rms,
        check_peak_residual: thick_check_peak,
        check_metric: "relative".into(),
    };

    // 4. Peirce 41.5° cantilever bending -> bending_rigidity (N*m).
    let bend_ev = check_evidence_admission(
        "bending",
        input.bending.evidence,
        input.allow_estimate_output,
    )?;
    if !input.bending.incline_angle_deg.is_finite()
        || !(30.0..=60.0).contains(&input.bending.incline_angle_deg)
    {
        return Err(out_of_range(
            "bending.incline_angle_deg must lie in 30..=60 deg",
        ));
    }
    let overhang_scale_to_m = match input.bending.overhang_unit.as_str() {
        "mm" => 1e-3,
        "m" => 1.0,
        other => {
            return Err(invalid(format!(
                "bending.overhang_unit '{other}' is unsupported; must be 'mm' or 'm'"
            )));
        }
    };
    if !input.bending.instrument_sigma.is_finite() || input.bending.instrument_sigma <= 0.0 {
        return Err(out_of_range(
            "bending.instrument_sigma must be finite and positive",
        ));
    }
    if !input.bending.max_check_rel_residual.is_finite()
        || input.bending.max_check_rel_residual <= 0.0
    {
        return Err(out_of_range(
            "bending.max_check_rel_residual must be finite and positive",
        ));
    }
    let mut bend_ids = BTreeSet::new();
    let mut fit_0 = Vec::new();
    let mut fit_90 = Vec::new();
    let mut fit_45 = Vec::new();
    let mut check_samples = Vec::new();
    for s in &input.bending.samples {
        if !non_empty(&s.id) || !bend_ids.insert(cut_key(&s.id, 'B', s.direction_deg, s.partition)?)
        {
            return Err(invalid(format!(
                "bending sample '{}' has empty or duplicate ID",
                s.id
            )));
        }
        if !s.overhang.is_finite() || s.overhang <= 0.0 {
            return Err(out_of_range(format!(
                "bending sample '{}' overhang must be finite and positive",
                s.id
            )));
        }
        let Some(bucket) = angle_bucket(s.direction_deg) else {
            return Err(invalid(format!(
                "bending sample '{}' direction_deg={} must be 0, 90, or 45 deg",
                s.id, s.direction_deg
            )));
        };
        let lo_m = s.overhang * overhang_scale_to_m;
        match s.partition {
            Partition::Fit => match bucket {
                0 => fit_0.push(lo_m),
                90 => fit_90.push(lo_m),
                45 => fit_45.push(lo_m),
                _ => unreachable!(),
            },
            Partition::Check => check_samples.push((bucket, lo_m)),
        }
    }
    let total_fit_bend = fit_0.len() + fit_90.len() + fit_45.len();
    if total_fit_bend < MIN_FIT_REPEATS || fit_0.is_empty() || fit_90.is_empty() {
        return Err(invalid(format!(
            "bending requires >= {MIN_FIT_REPEATS} FIT overhang samples covering both 0 deg (warp) and 90 deg (weft)"
        )));
    }
    if check_samples.is_empty() {
        return Err(invalid(
            "bending requires >= 1 held-out CHECK overhang sample",
        ));
    }
    let pf = peirce_factor(input.bending.incline_angle_deg);
    let overhang_inst_m = input.bending.instrument_sigma * overhang_scale_to_m;
    let (lo_0, _) = mean_and_sd(&fit_0);
    let (lo_90, _) = mean_and_sd(&fit_90);
    let lo_45 = (!fit_45.is_empty()).then(|| mean_and_sd(&fit_45).0);

    let (g_warp, _) = peirce_bending_rigidity(
        areal_kg_m2,
        mass_sigma,
        lo_0,
        overhang_inst_m,
        input.bending.incline_angle_deg,
    )?;
    let (g_weft, _) = peirce_bending_rigidity(
        areal_kg_m2,
        mass_sigma,
        lo_90,
        overhang_inst_m,
        input.bending.incline_angle_deg,
    )?;
    let g_bias = match lo_45 {
        Some(lo) => Some(
            peirce_bending_rigidity(
                areal_kg_m2,
                mass_sigma,
                lo,
                overhang_inst_m,
                input.bending.incline_angle_deg,
            )?
            .0,
        ),
        None => None,
    };
    // ASTM D1388 overall flexural rigidity: geometric mean of warp & weft (with all-fit sample SD).
    let g_eff = det::sqrt(g_warp * g_weft);
    let all_fit_lo: Vec<f64> = fit_0
        .iter()
        .chain(&fit_90)
        .chain(&fit_45)
        .copied()
        .collect();
    let all_fit_g: Vec<f64> = all_fit_lo
        .iter()
        .map(|&lo| {
            let c = lo * pf;
            areal_kg_m2 * GRAVITY_M_S2 * c * c * c
        })
        .collect();
    let (lo_mean, lo_sd) = mean_and_sd(&all_fit_lo);
    let (_, g_repeat_sd) = mean_and_sd(&all_fit_g);
    let lo_sigma = det::sqrt(
        (lo_sd / det::sqrt(all_fit_lo.len() as f64)).powi(2)
            + overhang_inst_m * overhang_inst_m
            + (cond.operator_uncertainty_rel * lo_mean).powi(2),
    );
    let (_, g_prop_sigma) = peirce_bending_rigidity(
        areal_kg_m2,
        mass_sigma,
        det::cbrt(g_eff / (areal_kg_m2 * GRAVITY_M_S2)) / pf,
        lo_sigma,
        input.bending.incline_angle_deg,
    )?;
    let bend_check_rel: Vec<f64> = check_samples
        .iter()
        .map(|&(bucket, lo_obs)| {
            let lo_pred = match bucket {
                0 => lo_0,
                90 => lo_90,
                45 => lo_45.unwrap_or_else(|| det::sqrt(lo_0 * lo_90)),
                _ => lo_mean,
            };
            ((lo_obs - lo_pred) / lo_pred).abs()
        })
        .collect();
    let bend_check_peak = bend_check_rel.iter().copied().fold(0.0_f64, f64::max);
    let bend_check_rms =
        det::sqrt(bend_check_rel.iter().map(|&r| r * r).sum::<f64>() / bend_check_rel.len() as f64);
    if bend_check_rms > input.bending.max_check_rel_residual
        || bend_check_peak > input.bending.max_check_rel_residual
    {
        return Err(invalid(format!(
            "bending: held-out CHECK relative overhang residual (rms={bend_check_rms:.4}, peak={bend_check_peak:.4}) exceeds max_check_rel_residual={:.4}",
            input.bending.max_check_rel_residual
        )));
    }
    let bend_diag = PeirceBendingDiagnostics {
        incline_angle_deg: input.bending.incline_angle_deg,
        peirce_factor: pf,
        effective_bending_nm: g_eff,
        warp_bending_nm: g_warp,
        weft_bending_nm: g_weft,
        bias_bending_nm: g_bias,
        propagated_sigma_nm: g_prop_sigma,
        repeat_sd_nm: g_repeat_sd,
        fit_count: all_fit_lo.len(),
        check_count: check_samples.len(),
        check_rms_rel_overhang: bend_check_rms,
        check_peak_rel_overhang: bend_check_peak,
    };

    // 5. Inclined-plane interface friction (`friction_skin`, `friction_self`, optional unlike pairs).
    let (mu_skin, _sigma_skin, skin_diag) = reduce_inclined_plane(
        "friction_skin",
        &input.friction_skin,
        cond.operator_uncertainty_rel,
        input.allow_estimate_output,
    )?;
    let (mu_self, _sigma_self, self_diag) = reduce_inclined_plane(
        "friction_self",
        &input.friction_self,
        cond.operator_uncertainty_rel,
        input.allow_estimate_output,
    )?;
    let mut unlike_diags = Vec::with_capacity(input.unlike_friction.len());
    for u in &input.unlike_friction {
        if !non_empty(&u.partner_material_id) {
            return Err(invalid(
                "unlike_friction.partner_material_id must be non-empty",
            ));
        }
        check_no_pii(
            "unlike_friction.partner_material_id",
            &u.partner_material_id,
        )?;
        let (_, _, d) = reduce_inclined_plane(
            &format!("friction_unlike:{}", u.partner_material_id),
            &u.series,
            cond.operator_uncertainty_rel,
            input.allow_estimate_output,
        )?;
        unlike_diags.push(d);
    }

    // 6. Weighted strip membrane observations (0°, 90°, 45° REQUIRED for full orthotropic identifiability!).
    let mem_ev = check_evidence_admission(
        "membrane_strips",
        input.membrane_strips.evidence,
        input.allow_estimate_output,
    )?;
    let strip_scale_to_m = match input.membrane_strips.length_unit.as_str() {
        "mm" => 1e-3,
        "m" => 1.0,
        other => {
            return Err(invalid(format!(
                "membrane_strips.length_unit '{other}' is unsupported; must be 'mm' or 'm'"
            )));
        }
    };
    if !input.membrane_strips.force_sigma_n.is_finite()
        || input.membrane_strips.force_sigma_n <= 0.0
        || !input.membrane_strips.length_sigma.is_finite()
        || input.membrane_strips.length_sigma <= 0.0
        || !input.membrane_strips.max_check_rel_residual.is_finite()
        || input.membrane_strips.max_check_rel_residual <= 0.0
    {
        return Err(out_of_range(
            "membrane_strips uncertainties and max_check_rel_residual must be finite and positive",
        ));
    }

    let width_limit = input.membrane_strips.max_check_abs_width;
    if width_limit.is_some_and(|v| !v.is_finite() || v <= 0.0) {
        return Err(out_of_range(
            "max_check_abs_width must be finite and positive",
        ));
    }
    let sigma_f = input.membrane_strips.force_sigma_n;
    let sigma_l_m = input.membrane_strips.length_sigma * strip_scale_to_m;
    let mut strip_ids = BTreeSet::new();
    // Store (strain, force_per_width_n_m, width_m, gauge_m, load_n) per FIT bucket.
    let mut fit_0_pts = Vec::new();
    let mut fit_90_pts = Vec::new();
    let mut fit_45_pts = Vec::new();
    let mut nu_samples_0 = Vec::new();
    let mut nu_samples_90 = Vec::new();
    let mut check_pts = Vec::new();

    for strip in &input.membrane_strips.strips {
        if !non_empty(&strip.id)
            || !strip_ids.insert(cut_key(
                &strip.id,
                'S',
                strip.orientation_deg,
                strip.partition,
            )?)
        {
            return Err(invalid(format!(
                "membrane strip '{}' has empty or duplicate ID",
                strip.id
            )));
        }
        let Some(bucket) = angle_bucket(strip.orientation_deg) else {
            return Err(invalid(format!(
                "membrane strip '{}' orientation_deg={} must be 0, 90, or 45 deg",
                strip.id, strip.orientation_deg
            )));
        };
        let w_m = strip.width * strip_scale_to_m;
        let g_m = strip.gauge * strip_scale_to_m;
        if !w_m.is_finite() || !g_m.is_finite() || w_m <= 0.0 || g_m <= 0.0 {
            return Err(out_of_range(format!(
                "membrane strip '{}' width and gauge must be finite and positive",
                strip.id
            )));
        }
        if strip.stations.is_empty() {
            return Err(invalid(format!(
                "membrane strip '{}' must contain at least one load station",
                strip.id
            )));
        }
        for (index, st) in strip.stations.iter().enumerate() {
            let ext_m = st.extension * strip_scale_to_m;
            if !st.load_n.is_finite() || st.load_n <= 0.0 || !ext_m.is_finite() || ext_m <= 0.0 {
                return Err(out_of_range(format!(
                    "membrane strip '{}' station load and extension must be finite and positive",
                    strip.id
                )));
            }
            let eps = ext_m / g_m;
            if eps >= 1.0 {
                return Err(out_of_range(format!(
                    "membrane strip '{}' axial engineering strain {eps:.3} exceeds small-strain bench reduction limit (< 1.0); use calibrate-strip nonlinear FE",
                    strip.id
                )));
            }
            let mid_width_m = st.mid_width_after.map(|wa| wa * strip_scale_to_m);
            if let Some(wa_m) = mid_width_m
                && (!wa_m.is_finite() || wa_m <= 0.0 || wa_m >= 1.5 * w_m)
            {
                return Err(out_of_range(format!(
                    "membrane strip '{}' mid_width_after is out of range",
                    strip.id
                )));
            }
            match strip.partition {
                Partition::Fit => {
                    let rec = (eps, st.load_n / w_m, w_m, g_m, st.load_n);
                    match bucket {
                        0 => fit_0_pts.push(rec),
                        90 => fit_90_pts.push(rec),
                        45 => fit_45_pts.push(rec),
                        _ => unreachable!(),
                    }
                    if let Some(wa_m) = mid_width_m {
                        let eps_t = (wa_m - w_m) / w_m;
                        let nu_obs = -eps_t / eps;
                        let sigma_nu = (sigma_l_m / w_m) / eps;
                        if bucket == 0 {
                            nu_samples_0.push((nu_obs, sigma_nu));
                        } else if bucket == 90 {
                            nu_samples_90.push((nu_obs, sigma_nu));
                        }
                    }
                }
                Partition::Check => check_pts.push((bucket, eps, w_m, strip, index, st)),
            }
        }
    }

    check_strip_photos(input)?;
    if fit_0_pts.is_empty() || fit_90_pts.is_empty() || fit_45_pts.is_empty() {
        return Err(invalid(
            "membrane_strips FIT protocol is rank-deficient: 0 deg (warp), 90 deg (weft), AND 45 deg (bias) FIT strips are ALL required so shear_stiffness is identifiable (run bench-kit --check-design before cutting)",
        ));
    }
    if nu_samples_0.is_empty() && nu_samples_90.is_empty() {
        return Err(invalid(
            "membrane_strips FIT protocol lacks transverse width observations (mid_width_after on a 0 deg or 90 deg strip); poisson_warp_weft cannot be invented",
        ));
    }
    if check_pts.is_empty() {
        return Err(invalid(
            "membrane_strips requires >= 1 held-out CHECK strip station",
        ));
    }

    // Weighted least squares through origin: F_i = E * w_i * eps_i with force variance sigma_f^2.
    let fit_modulus = |pts: &[(f64, f64, f64, f64, f64)]| -> (f64, f64) {
        let mut sxx = 0.0;
        let mut sxy = 0.0;
        for &(eps, _n_m, w_m, _g_m, load_n) in pts {
            let x = (w_m * eps) / sigma_f;
            let y = load_n / sigma_f;
            sxx += x * x;
            sxy += x * y;
        }
        let e = sxy / sxx;
        let crlb = 1.0 / det::sqrt(sxx);
        (e, crlb)
    };
    let (e1, crlb_e1) = fit_modulus(&fit_0_pts);
    let (e2, crlb_e2) = fit_modulus(&fit_90_pts);
    let (e45, crlb_e45) = fit_modulus(&fit_45_pts);

    // Weighted estimate of major Poisson ratio nu12 (from 0° directly and/or reciprocal 90°: nu12 = nu21 * E1 / E2).
    let mut nu_wsum = 0.0;
    let mut nu_num = 0.0;
    for &(nu, sig) in &nu_samples_0 {
        let w = 1.0 / (sig * sig);
        nu_wsum += w;
        nu_num += w * nu;
    }
    for &(nu21, sig) in &nu_samples_90 {
        let scale = e1 / e2;
        let nu12_from_90 = nu21 * scale;
        let sig12 = sig * scale;
        let w = 1.0 / (sig12 * sig12);
        nu_wsum += w;
        nu_num += w * nu12_from_90;
    }
    let nu12 = nu_num / nu_wsum;
    let crlb_nu12 = 1.0 / det::sqrt(nu_wsum);

    // Orthotropic 45° compliance relation:
    // 1/E_45 = (1/4) * (1/E1 + 1/E2 + 1/G12 - 2*nu12/E1)
    // => 1/G12 = 4/E45 - 1/E1 - 1/E2 + 2*nu12/E1
    let inv_g12 = 4.0 / e45 - 1.0 / e1 - 1.0 / e2 + 2.0 * nu12 / e1;
    let denom_stability = 1.0 - nu12 * nu12 * (e2 / e1);
    if !e1.is_finite()
        || !e2.is_finite()
        || !e45.is_finite()
        || !nu12.is_finite()
        || !inv_g12.is_finite()
        || e1 <= 0.0
        || e2 <= 0.0
        || inv_g12 <= 0.0
        || denom_stability <= 0.05
    {
        return Err(invalid(format!(
            "membrane_strips orthotropic reduction is thermodynamically unstable (E1={e1:.3}, E2={e2:.3}, E45={e45:.3}, nu12={nu12:.4}, 1/G12={inv_g12:.4e}, 1-nu12*nu21={denom_stability:.4})"
        )));
    }
    let g12 = 1.0 / inv_g12;
    // First-order error propagation for G12 Cramér–Rao sigma from independent (E1, E2, nu12, E45) CRLBs.
    let dg_de45 = 4.0 * (g12 / e45).powi(2);
    let dg_de1 = (g12 / e1).powi(2) * (2.0 * nu12 - 1.0);
    let dg_de2 = -(g12 / e2).powi(2);
    let dg_dnu = -2.0 * g12 * g12 / e1;
    let crlb_g12 = det::sqrt(
        (dg_de45 * crlb_e45).powi(2)
            + (dg_de1 * crlb_e1).powi(2)
            + (dg_de2 * crlb_e2).powi(2)
            + (dg_dnu * crlb_nu12).powi(2),
    );

    // Predict force and width independently at each observed CHECK extension.
    // At 45°, axial minus transverse compliance is 1/(2G) (spec 06).
    let mut mem_check_rel = Vec::with_capacity(check_pts.len());
    let mut widths = Vec::new();
    for &(bucket, eps, w_m, strip, index, station) in &check_pts {
        let (modulus, nu) = match bucket {
            0 => (e1, nu12),
            90 => (e2, nu12 * e2 / e1),
            45 => (e45, e45 / (2.0 * g12) - 1.0),
            _ => unreachable!(),
        };
        let load_pred = modulus * w_m * eps;
        mem_check_rel.push(((load_pred - station.load_n) / station.load_n).abs());
        let Some(observed) = station.mid_width_after else {
            if width_limit.is_some() {
                return Err(invalid(format!(
                    "max_check_abs_width requires mid_width_after on every CHECK load, missing {} station {}",
                    strip.id,
                    index + 1
                )));
            }
            continue;
        };
        let predicted = strip.width * (1.0 - nu * eps);
        if !predicted.is_finite() || predicted <= 0.0 {
            return Err(out_of_range(format!(
                "nonphysical CHECK width on {}",
                strip.id
            )));
        }
        widths.push(StripWidthResidual {
            id: strip.id.clone(),
            station: index + 1,
            load_n: station.load_n,
            observed,
            predicted,
            error: predicted - observed,
        });
    }
    let width_check = if let Some(worst) = widths
        .iter()
        .max_by(|a, b| a.error.abs().total_cmp(&b.error.abs()))
    {
        let unit = &input.membrane_strips.length_unit;
        let peak = worst.error.abs();
        if let Some(limit) = width_limit
            && peak > limit
        {
            return Err(invalid(format!(
                "CHECK width on {} station {} ({} N): predicted {} {unit}, observed {} {unit}, absolute error {peak} {unit} exceeds max_check_abs_width={limit} {unit}",
                worst.id, worst.station, worst.load_n, worst.predicted, worst.observed
            )));
        }
        let rms_error = if peak == 0.0 {
            0.0
        } else {
            let sum = widths.iter().map(|r| (r.error / peak).powi(2)).sum::<f64>();
            peak * det::sqrt(sum / widths.len() as f64)
        };
        Some(StripWidthCheck {
            length_unit: unit.clone(),
            max_abs_error: width_limit,
            rms_error,
            peak_abs_error: peak,
            readings: widths,
        })
    } else {
        None
    };
    let mem_check_peak = mem_check_rel.iter().copied().fold(0.0_f64, f64::max);
    let mem_check_rms =
        det::sqrt(mem_check_rel.iter().map(|&r| r * r).sum::<f64>() / mem_check_rel.len() as f64);
    if mem_check_rms > input.membrane_strips.max_check_rel_residual
        || mem_check_peak > input.membrane_strips.max_check_rel_residual
    {
        return Err(invalid(format!(
            "membrane_strips: held-out CHECK relative force residual (rms={mem_check_rms:.4}, peak={mem_check_peak:.4}) exceeds max_check_rel_residual={:.4}",
            input.membrane_strips.max_check_rel_residual
        )));
    }
    let mem_diag = MembraneStripDiagnostics {
        warp_stiffness_n_m: e1,
        weft_stiffness_n_m: e2,
        poisson_warp_weft: nu12,
        shear_stiffness_n_m: g12,
        bias_45_modulus_n_m: e45,
        cramer_rao_sigma: [crlb_e1, crlb_e2, crlb_nu12, crlb_g12],
        cramer_rao_rel: [
            crlb_e1 / e1,
            crlb_e2 / e2,
            crlb_nu12 / nu12.abs().max(1e-6),
            crlb_g12 / g12,
        ],
        fit_stations: fit_0_pts.len() + fit_90_pts.len() + fit_45_pts.len(),
        check_stations: check_pts.len(),
        check_rms_rel_force: mem_check_rms,
        check_peak_rel_force: mem_check_peak,
        width_check,
    };

    // 7. Assemble ordinary source-bearing Material + frozen Selection.
    let input_bytes = serde_json::to_vec(input).map_err(|e| invalid(e.to_string()))?;
    let input_sha256 = sha256_hex(&input_bytes);
    let source_key = "bench_kit_acquisition".to_owned();
    let mut sources = BTreeMap::new();
    sources.insert(
        source_key.clone(),
        Source {
            reference: format!(
                "local:{BENCH_OBSERVATIONS_SCHEMA}:lot={}:sha256={}",
                cond.lot_id,
                &input_sha256[..16]
            ),
            accessed_on: cond.test_date.clone(),
            note: format!(
                "Bench-kit protocol ({BENCH_KIT_SCHEMA}); supplier={}; lot={}; RH={:.1}%; T={:.1}C; cond={:.1}h; synthetic_lab_only={}",
                cond.supplier_id,
                cond.lot_id,
                cond.relative_humidity_pct,
                cond.temperature_c,
                cond.conditioning_hours,
                input.synthetic_lab_only
            ),
        },
    );

    let mut base_cond = BTreeMap::new();
    base_cond.insert(
        "relative_humidity_pct".into(),
        format!("{:.1}", cond.relative_humidity_pct),
    );
    base_cond.insert("temperature_c".into(), format!("{:.1}", cond.temperature_c));
    base_cond.insert("lot_id".into(), cond.lot_id.clone());
    base_cond.insert("supplier_id".into(), cond.supplier_id.clone());

    let mut properties = BTreeMap::new();
    let make_qty = |value: f64,
                    unit: &str,
                    evidence: Evidence,
                    method: String,
                    bounds: Option<[f64; 2]>,
                    extra_cond: Option<(&str, String)>|
     -> Quantity {
        let mut c = base_cond.clone();
        if let Some((k, v)) = extra_cond {
            c.insert(k.to_owned(), v);
        }
        Quantity {
            value,
            unit: unit.to_owned(),
            evidence,
            source: source_key.clone(),
            method,
            conditions: c,
            bounds,
        }
    };

    properties.insert(
        "areal_density".into(),
        make_qty(
            areal_kg_m2,
            "kg/m2",
            mass_ev,
            format!(
                "Digital gram scale ({} FIT + {} CHECK repeats, input unit {})",
                fit_mass_kg.len(),
                check_mass_kg.len(),
                input.mass.unit
            ),
            Some(mass_bounds),
            None,
        ),
    );
    properties.insert(
        "thickness".into(),
        make_qty(
            thickness_m,
            "m",
            thick_ev,
            format!(
                "Unloaded {}-ply stack caliper ({} FIT + {} CHECK repeats; zero presser-foot load)",
                input.thickness.plies,
                fit_thick_m.len(),
                check_thick_m.len()
            ),
            Some(thick_bounds),
            Some(("acquisition_mode", "unloaded_stack_caliper".into())),
        ),
    );
    properties.insert(
        "bending_rigidity".into(),
        make_qty(
            g_eff,
            "N*m",
            // G = areal mass × gravity × bending length³ inherits both inputs.
            match (mass_ev, bend_ev) {
                (Evidence::Estimate, _) | (_, Evidence::Estimate) => Evidence::Estimate,
                (Evidence::Published, _) | (_, Evidence::Published) => Evidence::Published,
                _ => Evidence::Measured,
            },
            format!(
                "ASTM D1388 Peirce {:.1} deg cantilever overhang ({} FIT + {} CHECK samples; warp={:.3e}, weft={:.3e} N*m)",
                input.bending.incline_angle_deg,
                all_fit_lo.len(),
                check_samples.len(),
                g_warp,
                g_weft
            ),
            Some([(g_eff - 2.0 * g_prop_sigma).max(1e-12), g_eff + 2.0 * g_prop_sigma]),
            None,
        ),
    );
    properties.insert(
        "friction_skin".into(),
        make_qty(
            mu_skin,
            "1",
            skin_diag.evidence,
            format!(
                "Inclined-plane sled tan(theta) against {} ({} FIT + {} CHECK repeats; 500-resample bootstrap)",
                input.friction_skin.counterface,
                skin_diag.fit_count,
                skin_diag.check_count
            ),
            Some([
                skin_diag.bootstrap_ci95[0].min(mu_skin),
                skin_diag.bootstrap_ci95[1].max(mu_skin),
            ]),
            Some(("counterface", input.friction_skin.counterface.clone())),
        ),
    );
    properties.insert(
        "friction_self".into(),
        make_qty(
            mu_self,
            "1",
            self_diag.evidence,
            format!(
                "Inclined-plane sled tan(theta) fabric-on-fabric ({} FIT + {} CHECK repeats; 500-resample bootstrap)",
                self_diag.fit_count,
                self_diag.check_count
            ),
            Some([
                self_diag.bootstrap_ci95[0].min(mu_self),
                self_diag.bootstrap_ci95[1].max(mu_self),
            ]),
            Some(("counterface", input.friction_self.counterface.clone())),
        ),
    );
    properties.insert(
        "warp_stiffness".into(),
        make_qty(
            e1,
            "N/m",
            mem_ev,
            format!(
                "0 deg weighted clamped strip ({} FIT stations)",
                fit_0_pts.len()
            ),
            Some([(e1 - 2.0 * crlb_e1).max(1e-6), e1 + 2.0 * crlb_e1]),
            Some(("direction", "warp_0deg".into())),
        ),
    );
    properties.insert(
        "weft_stiffness".into(),
        make_qty(
            e2,
            "N/m",
            mem_ev,
            format!(
                "90 deg weighted clamped strip ({} FIT stations)",
                fit_90_pts.len()
            ),
            Some([(e2 - 2.0 * crlb_e2).max(1e-6), e2 + 2.0 * crlb_e2]),
            Some(("direction", "weft_90deg".into())),
        ),
    );
    properties.insert(
        "poisson_warp_weft".into(),
        make_qty(
            nu12,
            "1",
            mem_ev,
            "Photo-scale mid-gauge transverse contraction on 0/90 deg strips".into(),
            Some([nu12 - 2.0 * crlb_nu12, nu12 + 2.0 * crlb_nu12]),
            None,
        ),
    );
    properties.insert(
        "shear_stiffness".into(),
        make_qty(
            g12,
            "N/m",
            mem_ev,
            format!(
                "45 deg bias weighted strip compliance inversion ({} FIT bias stations)",
                fit_45_pts.len()
            ),
            Some([(g12 - 2.0 * crlb_g12).max(1e-6), g12 + 2.0 * crlb_g12]),
            Some(("direction", "bias_45deg".into())),
        ),
    );

    let mut structure = input.structure.clone();
    structure.insert("bench_protocol".into(), BENCH_KIT_SCHEMA.into());
    structure.insert("lot_id".into(), cond.lot_id.clone());
    if input.synthetic_lab_only {
        structure.insert("specimen_origin".into(), "synthetic_lab_test_only".into());
    }
    let composition = input
        .composition
        .iter()
        .map(|c| Component {
            fiber: c.fiber.clone(),
            fraction: c.fraction,
            source: if sources.contains_key(&c.source) {
                c.source.clone()
            } else {
                source_key.clone()
            },
        })
        .collect();

    let material = Material {
        id: input.material_id.clone(),
        name: input.name.clone(),
        form: input.form,
        composition,
        composition_complete: input.composition_complete,
        structure,
        properties,
        membrane_response: None,
        knit_response: None,
        membrane_relaxation: None,
        thermal_response: None,
        optical_faces: None,
        sources,
    };
    material.validate()?;

    let allow_estimates = input.allow_estimate_output;
    let empty_catalog = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: Vec::new(),
    };
    let raw_selection = Selection {
        id: material.id.clone(),
        record: Some(material.clone()),
        allow_estimates,
        ..Selection::default()
    };
    let resolved = empty_catalog.resolve(&raw_selection)?;
    let frozen_selection = resolved.frozen_selection();
    let missing_mechanics: Vec<String> = material
        .missing_mechanics()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mechanics_ready = material.mechanics(allow_estimates).is_ok();

    let diagnostics = BenchDiagnostics {
        mass: mass_diag,
        thickness: thick_diag,
        bending: bend_diag,
        friction_skin: skin_diag,
        friction_self: self_diag,
        unlike_friction: unlike_diags,
        membrane: mem_diag,
    };

    // Published observations can inform mechanics, but do not attest to a measured coupon.
    let real_specimen_qualified = !input.synthetic_lab_only
        && !allow_estimates
        && (diagnostics.membrane.width_check.is_none() || width_limit.is_some())
        && material
            .properties
            .values()
            .all(|q| q.evidence == Evidence::Measured)
        && diagnostics
            .unlike_friction
            .iter()
            .all(|d| d.evidence == Evidence::Measured);
    Ok(BenchIngestReport {
        schema: BENCH_INGEST_REPORT_SCHEMA.into(),
        input_sha256,
        material_sha256: resolved.sha256().to_owned(),
        material,
        selection: frozen_selection,
        missing_mechanics,
        mechanics_ready,
        diagnostics,
        synthetic_lab_only: input.synthetic_lab_only,
        real_specimen_qualified,
        fit_claim: false,
        empirical_validation_claim: false,
        hardware_execution_authorized: false,
    })
}

/// Versioned schema for the Plan §25.1 3-archetype physical bench-kit lab binder manifest.
pub const BENCH_TRIO_BINDER_SCHEMA: &str = "ftx-bench-trio-binder/1";
/// Canonical preset identifier for the Plan §25.1 three-archetype characterization trio.
pub const PLAN_25_TRIO_PRESET: &str = "plan-25-trio";

const LINEN_LOT_PENDING: &str = "PLAN25-LINEN-LOT-PENDING";
const HIDE_LOT_PENDING: &str = "PLAN25-LEATHER-LOT-PENDING";
const KNIT_LOT_PENDING: &str = "PLAN25-KNIT-LOT-PENDING";
const SUPPLIER_PENDING: &str = "SUPPLIER-LOT-REQUIRED-BEFORE-INGEST";

/// Construction-appropriate planning preset for one of the three Plan §25.1 textile archetypes.
///
/// All nominal mechanical values here are explicitly `planning_prior_only` for pre-cut Fisher
/// information rank checks — NEVER measured textile properties, NEVER a fit claim.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan25TrioSpec {
    /// Stable archetype key (`woven_linen`, `bovine_leather`, `performance_knit`).
    pub archetype: String,
    /// Human-readable construction summary.
    pub label: String,
    /// Recommended tensile strip extension fractions (dimensionless) matched to sheet compliance.
    pub recommended_strain_stations: Vec<f64>,
    /// Planning-only nominal orthotropic membrane stiffness `[E1, E2, nu12, G12]` (N/m, -, N/m).
    pub planning_nominal_membrane: [f64; 4],
    /// Planning-only nominal areal mass (kg/m^2) for Fisher Peirce sensitivity.
    pub planning_areal_kg_m2: f64,
    /// Planning-only nominal flexural rigidity (N*m) for Fisher Peirce sensitivity.
    pub planning_bending_nm: f64,
    /// Planning-only nominal skin/form friction coefficient for inclined-plane sensitivity.
    pub planning_friction_skin: f64,
    /// Planning-only nominal self-on-self friction coefficient for inclined-plane sensitivity.
    pub planning_friction_self: f64,
    /// Acquisition request ready for [`generate_bench_kit`].
    pub request: BenchKitRequest,
}

/// Returns the deterministic Plan §25.1 three-archetype characterization specifications:
/// 1. `woven_linen` (plain-weave flax linen, stiff low-strain stations),
/// 2. `bovine_leather` (garment hide, backbone 0° / belly 90° / 45° bias, high-load stations),
/// 3. `performance_knit` (stretch jersey/interlock, higher-strain curl-safe stations).
#[must_use]
pub fn plan_25_trio_specs() -> Vec<Plan25TrioSpec> {
    let default_date = "2026-12-10";
    vec![
        Plan25TrioSpec {
            archetype: "woven_linen".into(),
            label: "Plan §25.1 Archetype 1 — Plain-weave woven linen (0° warp / 90° weft / 45° bias)"
                .into(),
            recommended_strain_stations: vec![0.02, 0.04],
            planning_nominal_membrane: [1800.0, 1400.0, 0.24, 240.0],
            planning_areal_kg_m2: 0.21,
            planning_bending_nm: 4.5e-5,
            planning_friction_skin: 0.42,
            planning_friction_self: 0.56,
            request: BenchKitRequest {
                material_id: "bench/plan25-woven-linen".into(),
                name: "Plan 25 bench lot — plain-weave flax linen".into(),
                form: Form::Woven,
                lot_id: LINEN_LOT_PENDING.into(),
                supplier_id: SUPPLIER_PENDING.into(),
                test_date: default_date.into(),
                composition: vec![Component {
                    fiber: "flax_linen".into(),
                    fraction: 1.0,
                    source: "plan_25_trio_template".into(),
                }],
                composition_complete: true,
                structure: BTreeMap::from([
                    ("archetype".into(), "woven_linen".into()),
                    ("weave".into(), "plain_1x1".into()),
                    ("axis_0deg".into(), "warp_selvedge_parallel".into()),
                    ("axis_90deg".into(), "weft_cross_grain".into()),
                ]),
                include_bias_45: true,
                body_counterface: "silicone_body_surrogate_or_forearm_skin".into(),
                unlike_counterface: Some("silk-satin-lining".into()),
                strip_width_mm: 50.0,
                strip_gauge_mm: 150.0,
                min_repeats: 5,
            },
        },
        Plan25TrioSpec {
            archetype: "bovine_leather".into(),
            label: "Plan §25.1 Archetype 2 — Garment bovine hide (0° backbone / 90° belly / 45° bias)"
                .into(),
            recommended_strain_stations: vec![0.015, 0.03],
            planning_nominal_membrane: [4500.0, 3200.0, 0.30, 1100.0],
            planning_areal_kg_m2: 0.85,
            planning_bending_nm: 6.0e-4,
            planning_friction_skin: 0.48,
            planning_friction_self: 0.62,
            request: BenchKitRequest {
                material_id: "bench/plan25-bovine-leather".into(),
                name: "Plan 25 bench lot — garment-weight bovine hide".into(),
                form: Form::Hide,
                lot_id: HIDE_LOT_PENDING.into(),
                supplier_id: SUPPLIER_PENDING.into(),
                test_date: default_date.into(),
                composition: vec![Component {
                    fiber: "bovine_hide".into(),
                    fraction: 1.0,
                    source: "plan_25_trio_template".into(),
                }],
                composition_complete: true,
                structure: BTreeMap::from([
                    ("archetype".into(), "bovine_leather".into()),
                    ("tanning".into(), "garment_hide_record_tanning_on_ingest".into()),
                    ("axis_0deg".into(), "backbone_direction".into()),
                    ("axis_90deg".into(), "neck_to_belly_perpendicular".into()),
                ]),
                include_bias_45: true,
                body_counterface: "silicone_body_surrogate_or_forearm_skin".into(),
                unlike_counterface: Some("cotton-twill-lining".into()),
                strip_width_mm: 50.0,
                strip_gauge_mm: 150.0,
                min_repeats: 5,
            },
        },
        Plan25TrioSpec {
            archetype: "performance_knit".into(),
            label: "Plan §25.1 Archetype 3 — Performance jersey/interlock knit (0° wale / 90° course / 45° bias)"
                .into(),
            recommended_strain_stations: vec![0.04, 0.08],
            planning_nominal_membrane: [260.0, 190.0, 0.34, 75.0],
            planning_areal_kg_m2: 0.24,
            planning_bending_nm: 1.2e-5,
            planning_friction_skin: 0.35,
            planning_friction_self: 0.44,
            request: BenchKitRequest {
                material_id: "bench/plan25-performance-knit".into(),
                name: "Plan 25 bench lot — performance stretch knit".into(),
                form: Form::Knit,
                lot_id: KNIT_LOT_PENDING.into(),
                supplier_id: SUPPLIER_PENDING.into(),
                test_date: default_date.into(),
                composition: vec![
                    Component {
                        fiber: "polyamide_nylon".into(),
                        fraction: 0.78,
                        source: "plan_25_trio_template".into(),
                    },
                    Component {
                        fiber: "elastane".into(),
                        fraction: 0.22,
                        source: "plan_25_trio_template".into(),
                    },
                ],
                composition_complete: true,
                structure: BTreeMap::from([
                    ("archetype".into(), "performance_knit".into()),
                    ("construction".into(), "circular_interlock_or_jersey".into()),
                    ("axis_0deg".into(), "wale_column_direction".into()),
                    ("axis_90deg".into(), "course_row_direction".into()),
                    ("curl_guard".into(), "use_low_strain_stations_avoiding_edge_roll".into()),
                ]),
                include_bias_45: true,
                body_counterface: "silicone_body_surrogate_or_forearm_skin".into(),
                unlike_counterface: Some("woven-cotton-base".into()),
                strip_width_mm: 50.0,
                strip_gauge_mm: 150.0,
                min_repeats: 5,
            },
        },
    ]
}

/// Look up a single Plan §25.1 archetype spec by key (`woven_linen`, `bovine_leather`,
/// `performance_knit`).
#[must_use]
pub fn plan_25_trio_spec_by_key(key: &str) -> Option<Plan25TrioSpec> {
    plan_25_trio_specs()
        .into_iter()
        .find(|s| s.archetype == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> BenchKitRequest {
        BenchKitRequest {
            material_id: "bench/linen-210-lot01".into(),
            name: "Synthetic-lab plain-weave linen 210 g/m2".into(),
            form: Form::Woven,
            lot_id: "LOT-2026-LINEN-01".into(),
            supplier_id: "BENCH-SWATCH-SOURCE-A".into(),
            test_date: "2026-12-09".into(),
            composition: vec![Component {
                fiber: "flax_linen".into(),
                fraction: 1.0,
                source: "bench_kit_acquisition".into(),
            }],
            composition_complete: true,
            structure: BTreeMap::from([("weave".into(), "plain_1x1".into())]),
            include_bias_45: true,
            body_counterface: "silicone_body_surrogate".into(),
            unlike_counterface: Some("silk-satin-lining".into()),
            strip_width_mm: 50.0,
            strip_gauge_mm: 150.0,
            min_repeats: 5,
        }
    }

    fn sample_observations() -> BenchObservations {
        // Known synthetic ground truth:
        // areal = 210 g/m2 (0.210 kg/m2), thickness = 0.48 mm (4-ply = 1.92 mm),
        // Peirce L_o = 64 mm warp / 58 mm weft, mu_skin = tan(22 deg) = 0.4040,
        // mu_self = tan(28 deg) = 0.5317, E1 = 1200 N/m, E2 = 900 N/m, nu12 = 0.22, G12 = 220 N/m.
        let e1 = 1200.0_f64;
        let e2 = 900.0_f64;
        let nu12 = 0.22_f64;
        let g12 = 220.0_f64;
        let e45 = 4.0 / (1.0 / e1 + 1.0 / e2 + 1.0 / g12 - 2.0 * nu12 / e1);
        let w = 0.050;
        let g = 0.150;
        let station = |e: f64, eps: f64, with_nu: Option<f64>| StripStation {
            load_n: e * w * eps,
            extension: eps * g * 1000.0,
            mid_width_after: with_nu.map(|nu| w * (1.0 - nu * eps) * 1000.0),
        };
        BenchObservations {
            schema: BENCH_OBSERVATIONS_SCHEMA.into(),
            material_id: "bench/linen-210-lot01".into(),
            name: "Synthetic-lab plain-weave linen 210 g/m2".into(),
            form: Form::Woven,
            composition: vec![Component {
                fiber: "flax_linen".into(),
                fraction: 1.0,
                source: "bench_kit_acquisition".into(),
            }],
            composition_complete: true,
            structure: BTreeMap::from([("weave".into(), "plain_1x1".into())]),
            conditioning: ConditioningMetadata {
                relative_humidity_pct: 64.5,
                temperature_c: 20.5,
                conditioning_hours: 24.0,
                lot_id: "LOT-2026-LINEN-01".into(),
                supplier_id: "BENCH-SWATCH-SOURCE-A".into(),
                test_date: "2026-12-09".into(),
                operator_uncertainty_rel: 0.02,
                notes: BTreeMap::new(),
            },
            mass: MassObservations {
                unit: "g/m2".into(),
                evidence: Evidence::Measured,
                instrument_sigma: 0.8,
                fit_values: vec![209.0, 210.5, 211.0, 209.5, 210.0],
                check_values: vec![210.2, 209.4],
                max_check_rel_residual: 0.05,
            },
            thickness: ThicknessObservations {
                acquisition_mode: "unloaded_stack_caliper".into(),
                applied_pressure_kpa: Some(0.0),
                unit: "mm".into(),
                plies: 4,
                evidence: Evidence::Measured,
                instrument_sigma: 0.04,
                fit_stack_values: vec![1.91, 1.93, 1.92, 1.90, 1.94],
                check_stack_values: vec![1.92],
                max_check_rel_residual: 0.05,
            },
            bending: PeirceBendingObservations {
                incline_angle_deg: 41.5,
                overhang_unit: "mm".into(),
                evidence: Evidence::Measured,
                instrument_sigma: 1.0,
                samples: vec![
                    PeirceSample {
                        id: "w1".into(),
                        direction_deg: 0.0,
                        overhang: 64.0,
                        partition: Partition::Fit,
                    },
                    PeirceSample {
                        id: "w2".into(),
                        direction_deg: 0.0,
                        overhang: 65.0,
                        partition: Partition::Fit,
                    },
                    PeirceSample {
                        id: "f1".into(),
                        direction_deg: 90.0,
                        overhang: 58.0,
                        partition: Partition::Fit,
                    },
                    PeirceSample {
                        id: "f2".into(),
                        direction_deg: 90.0,
                        overhang: 57.5,
                        partition: Partition::Fit,
                    },
                    PeirceSample {
                        id: "b1".into(),
                        direction_deg: 45.0,
                        overhang: 60.5,
                        partition: Partition::Fit,
                    },
                    PeirceSample {
                        id: "wc".into(),
                        direction_deg: 0.0,
                        overhang: 64.2,
                        partition: Partition::Check,
                    },
                    PeirceSample {
                        id: "fc".into(),
                        direction_deg: 90.0,
                        overhang: 58.1,
                        partition: Partition::Check,
                    },
                ],
                max_check_rel_residual: 0.08,
            },
            friction_skin: InclinedPlaneSeries {
                counterface: "silicone_body_surrogate".into(),
                angle_unit: "deg".into(),
                evidence: Evidence::Measured,
                instrument_sigma: 0.5,
                fit_angles: vec![21.5, 22.0, 22.4, 21.8, 22.3],
                check_angles: vec![22.1, 21.9],
                max_check_abs_mu: 0.05,
            },
            friction_self: InclinedPlaneSeries {
                counterface: "self:bench/linen-210-lot01".into(),
                angle_unit: "deg".into(),
                evidence: Evidence::Measured,
                instrument_sigma: 0.5,
                fit_angles: vec![27.6, 28.1, 28.4, 27.9, 28.0],
                check_angles: vec![28.2],
                max_check_abs_mu: 0.05,
            },
            unlike_friction: Vec::new(),
            membrane_strips: MembraneStripObservations {
                length_unit: "mm".into(),
                evidence: Evidence::Measured,
                force_sigma_n: 0.05,
                length_sigma: 0.15,
                strips: vec![
                    WeightedStripRecord {
                        id: "warp_fit".into(),
                        orientation_deg: 0.0,
                        width: 50.0,
                        gauge: 150.0,
                        partition: Partition::Fit,
                        stations: vec![
                            station(e1, 0.015, Some(nu12)),
                            station(e1, 0.030, Some(nu12)),
                            station(e1, 0.045, Some(nu12)),
                        ],
                    },
                    WeightedStripRecord {
                        id: "weft_fit".into(),
                        orientation_deg: 90.0,
                        width: 50.0,
                        gauge: 150.0,
                        partition: Partition::Fit,
                        stations: vec![
                            station(e2, 0.015, None),
                            station(e2, 0.030, None),
                            station(e2, 0.045, None),
                        ],
                    },
                    WeightedStripRecord {
                        id: "bias_fit".into(),
                        orientation_deg: 45.0,
                        width: 50.0,
                        gauge: 150.0,
                        partition: Partition::Fit,
                        stations: vec![station(e45, 0.020, None), station(e45, 0.040, None)],
                    },
                    WeightedStripRecord {
                        id: "bias_check".into(),
                        orientation_deg: 45.0,
                        width: 50.0,
                        gauge: 150.0,
                        partition: Partition::Check,
                        stations: vec![station(e45, 0.030, None)],
                    },
                ],
                max_check_rel_residual: 0.05,
                max_check_abs_width: None,
            },
            allow_estimate_output: false,
            synthetic_lab_only: true,
        }
    }

    #[test]
    fn worksheet_generation_is_deterministic_with_valid_svg_and_no_claims() {
        let req = sample_request();
        let w1 = generate_bench_kit(&req).unwrap();
        let w2 = generate_bench_kit(&req).unwrap();
        assert_eq!(w1.schema, BENCH_KIT_SCHEMA);
        assert_eq!(w1.worksheet_sha256, w2.worksheet_sha256);
        assert_eq!(w1.gauge_checklist_svg_sha256, w2.gauge_checklist_svg_sha256);
        assert!(
            w1.gauge_checklist_svg
                .contains("xmlns=\"http://www.w3.org/2000/svg\"")
        );
        assert!(w1.gauge_checklist_svg.contains("41.5 deg"));
        assert!(!w1.fit_claim);
        assert!(!w1.empirical_validation_claim);
        assert!(!w1.hardware_execution_authorized);
        assert!(w1.swatches.len() >= 8);
    }

    #[test]
    fn printable_strip_preserves_the_requested_gauge_or_omits_the_outline() {
        let mut req = sample_request();
        req.min_repeats = 7;
        for (width, gauge, fits) in [
            (25.25, 117.75, true),
            (75.0, 180.0, true),
            (75.01, 150.0, false),
            (50.0, 180.01, false),
            (200.0, 500.0, false),
        ] {
            req.strip_width_mm = width;
            req.strip_gauge_mm = gauge;
            let kit = generate_bench_kit(&req).unwrap();
            let svg = &kit.gauge_checklist_svg;
            assert!(svg.contains(&format!("Strip width {width} mm")));
            assert!(svg.contains(&format!("Free gauge {gauge} mm")));
            assert!(svg.contains("x1=\"20\" y1=\"36\" x2=\"120\" y2=\"36\""));
            assert!(svg.contains("41.5 deg slope"));
            assert_eq!(svg.matches("at least 7 FIT").count(), 3);
            for item in &kit.swatches[..2] {
                assert!(item.procedure.contains(">=7 FIT"));
            }
            let strip = kit
                .swatches
                .iter()
                .find(|s| s.id == "weighted_strip_warp_0deg")
                .unwrap();
            assert_eq!(strip.dimensions_mm, [width, gauge + 50.0]);
            assert_eq!(svg.contains("stroke-dasharray"), fits);
            assert_eq!(svg.contains("No outline on A4"), !fits);
            assert_eq!(
                kit.advisories.iter().any(|s| s.contains("printable strip")),
                !fits
            );
            if fits {
                assert!(svg.contains(&format!("width=\"{width}\" height=\"{gauge}\"")));
            }
        }
    }

    #[test]
    fn bootstrap_draws_use_the_full_splitmix_word() {
        // For seed zero, the first 1500 SplitMix64 outputs modulo three have
        // frequencies [516, 500, 484]. Each draw of the last slot adds one
        // to the sum of the 500 three-sample means.
        let (mean, _, _) = deterministic_bootstrap_mean(&[0.0, 0.0, 3.0], 0);
        assert_eq!(mean, 484.0 / 500.0);
    }

    #[test]
    fn peirce_overhang_and_inclined_plane_bootstrap_recover_exact_physics() {
        // Exact Peirce factor at 41.5 deg is 0.50000...
        let pf = peirce_factor(41.5);
        assert!((pf - 0.5).abs() < 5e-4, "peirce_factor(41.5) = {pf}");

        let (g_nm, sig_g) = peirce_bending_rigidity(0.210, 0.004, 0.064, 0.001, 41.5).unwrap();
        let expected_c = 0.064 * pf;
        let expected_g = 0.210 * GRAVITY_M_S2 * expected_c.powi(3);
        assert!((g_nm - expected_g).abs() < 1e-12);
        let expected_sig =
            expected_g * det::sqrt((0.004 / 0.210_f64).powi(2) + (3.0 * 0.001 / 0.064_f64).powi(2));
        assert!((sig_g - expected_sig).abs() < 1e-12);

        let obs = sample_observations();
        let rep = ingest_bench_observations(&obs).unwrap();
        assert!(rep.mechanics_ready);
        assert!(rep.missing_mechanics.is_empty());
        assert!(!rep.fit_claim);
        assert!(
            !rep.real_specimen_qualified,
            "synthetic_lab_only must keep real_specimen_qualified=false"
        );
        assert!((rep.diagnostics.mass.value - 0.210).abs() < 1e-6);
        assert!((rep.diagnostics.thickness.value - 0.00048).abs() < 1e-8);
        assert!(
            (rep.diagnostics.friction_skin.mu_mean - det::tan(22.0_f64.to_radians())).abs() < 1e-3
        );
        assert!(
            rep.diagnostics.friction_skin.bootstrap_ci95[0]
                <= rep.diagnostics.friction_skin.mu_mean
        );
        assert!(
            rep.diagnostics.friction_skin.bootstrap_ci95[1]
                >= rep.diagnostics.friction_skin.mu_mean
        );
        assert!((rep.diagnostics.membrane.warp_stiffness_n_m - 1200.0).abs() < 1e-6);
        assert!((rep.diagnostics.membrane.weft_stiffness_n_m - 900.0).abs() < 1e-6);
        assert!((rep.diagnostics.membrane.poisson_warp_weft - 0.22).abs() < 1e-6);
        assert!((rep.diagnostics.membrane.shear_stiffness_n_m - 220.0).abs() < 1e-5);
        // Radians unit matches degrees bit-identically when converted accurately.
        let mut obs_rad = sample_observations();
        obs_rad.friction_skin.angle_unit = "rad".into();
        obs_rad.friction_skin.instrument_sigma *= std::f64::consts::PI / 180.0;
        obs_rad.friction_skin.fit_angles = obs_rad
            .friction_skin
            .fit_angles
            .iter()
            .map(|d| d * std::f64::consts::PI / 180.0)
            .collect();
        obs_rad.friction_skin.check_angles = obs_rad
            .friction_skin
            .check_angles
            .iter()
            .map(|d| d * std::f64::consts::PI / 180.0)
            .collect();
        let rep_rad = ingest_bench_observations(&obs_rad).unwrap();
        assert!(
            (rep_rad.diagnostics.friction_skin.mu_mean - rep.diagnostics.friction_skin.mu_mean)
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn planning_ids_are_valid_only_for_design_or_synthetic_replay() {
        for spec in plan_25_trio_specs() {
            let template = generate_bench_kit(&spec.request)
                .unwrap()
                .observation_template;
            let mut obs = sample_observations();
            obs.conditioning.lot_id = format!(" {} ", template.conditioning.lot_id.to_lowercase());
            obs.conditioning.supplier_id = template.conditioning.supplier_id;
            let replay = ingest_bench_observations(&obs).unwrap();
            assert!(replay.mechanics_ready && !replay.real_specimen_qualified);

            obs.synthetic_lab_only = false;
            obs.conditioning.supplier_id = sample_request().supplier_id;
            let err = ingest_bench_observations(&obs).unwrap_err();
            assert!(err.message.contains("conditioning.lot_id"));
            obs.conditioning.lot_id = sample_request().lot_id;
            obs.conditioning.supplier_id = spec.request.supplier_id;
            let err = ingest_bench_observations(&obs).unwrap_err();
            assert!(err.message.contains("conditioning.supplier_id"));
        }
    }

    #[test]
    fn qualified_channels_and_frozen_bending_follow_mass_provenance() {
        // Exercise the caller's declarations using generated numbers only.
        let mut obs = sample_observations();
        obs.synthetic_lab_only = false;
        let measured = ingest_bench_observations(&obs).unwrap();
        assert!(measured.real_specimen_qualified && !measured.empirical_validation_claim);
        for evidence in [Evidence::Published, Evidence::Estimate] {
            obs.mass.evidence = evidence;
            obs.allow_estimate_output = evidence == Evidence::Estimate;
            let report = ingest_bench_observations(&obs).unwrap();
            assert!(!report.real_specimen_qualified);
            let frozen = report.selection.record.unwrap();
            assert_eq!(frozen.properties["bending_rigidity"].evidence, evidence);
            assert_eq!(
                frozen.properties["warp_stiffness"].evidence,
                Evidence::Measured
            );
            assert_ne!(report.material_sha256, measured.material_sha256);
        }
        obs.mass.evidence = Evidence::Measured;
        obs.allow_estimate_output = false;
        obs.unlike_friction.push(UnlikeFrictionSeries {
            partner_material_id: "lining".into(),
            series: InclinedPlaneSeries {
                counterface: "lining".into(),
                evidence: Evidence::Published,
                ..obs.friction_skin.clone()
            },
        });
        assert!(
            !ingest_bench_observations(&obs)
                .unwrap()
                .real_specimen_qualified
        );
        obs.structure
            .insert("specimen_origin".into(), "synthetic_lab_test_only".into());
        assert!(ingest_bench_observations(&obs).is_err());
    }

    #[test]
    fn retained_scale_rows_reproduce_the_independent_areal_masses() {
        let rows = "M01_FIT,fit,100,100,2.100\r\nD\tCHECK\t99\t100\t2.079\n\nB,fit,101,100,2.121\nC,fit,100,100,2.12";
        for (unit, factor) in [("g/m2", 1e6), ("kg/m2", 1e3)] {
            let mut obs = sample_observations();
            obs.mass.unit = unit.into();
            obs.mass.instrument_sigma = factor * 1e-6;
            obs.mass.fit_values = vec![
                2.1 * factor / 10000.0,
                2.121 * factor / 10100.0,
                2.12 * factor / 10000.0,
            ];
            obs.mass.check_values = vec![2.079 * factor / 9900.0];
            let key = "scale_id_role_width_mm_length_mm_mass_g";
            obs.conditioning.notes.insert(key.into(), rows.into());
            assert!(ingest_bench_observations(&obs).is_ok());
            for bad in [
                rows.replace("2.079", "20.79"),
                rows.replace("99", "100"),
                rows.replace("2.121", "NaN"),
                rows.replace("D\t", "m01_CHECK\t"),
                rows.replace("D\t", "B\t"),
                rows.replace("M01_FIT", "M01_CHECK"),
                rows.replace("B,fit", "B,check"),
                rows.replace("C,fit,100,100,2.12", ""),
                format!("{rows}\nE,check,100,100,2.10"),
            ] {
                obs.conditioning.notes.insert(key.into(), bad);
                assert!(ingest_bench_observations(&obs).is_err());
            }
        }
    }

    #[test]
    fn photo_stations_bind_the_load_readings_and_estimate_class() {
        for (unit, mm) in [("mm", 1.0), ("m", 1000.0)] {
            let mut obs = sample_observations();
            let mut cut = obs.membrane_strips.strips[0].clone();
            cut.id = "S0_CHECK".into();
            cut.partition = Partition::Check;
            cut.stations.truncate(1);
            cut.stations[0].extension = 2.25;
            cut.stations[0].mid_width_after = Some(49.835);
            let photo = serde_json::json!({
                "id":cut.id, "strip":"s0_check", "direction":0, "role":"check", "unit":unit,
                "free_gauge":150.0/mm, "free_width":50.0/mm, "load_n":cut.stations[0].load_n,
                "gauge_mm":152.25, "gauge_sigma_mm":0.4, "width_mm":49.835, "width_sigma_mm":0.1,
                "provenance":"PHOTO_ESTIMATED", "image_sha256":"a".repeat(64)
            });
            obs.membrane_strips.strips.push(cut);
            obs.membrane_strips.length_unit = unit.into();
            obs.membrane_strips.length_sigma /= mm;
            for s in &mut obs.membrane_strips.strips {
                s.gauge /= mm;
                s.width /= mm;
                for st in &mut s.stations {
                    st.extension /= mm;
                    st.mid_width_after = st.mid_width_after.map(|w| w / mm);
                }
            }
            let key = "strip_photo_stations";
            obs.conditioning
                .notes
                .insert(key.into(), format!("[{photo}]"));
            obs.synthetic_lab_only = false;
            assert!(ingest_bench_observations(&obs).is_err());
            obs.membrane_strips.evidence = Evidence::Estimate;
            assert!(ingest_bench_observations(&obs).is_err());
            obs.allow_estimate_output = true;
            let report = ingest_bench_observations(&obs).unwrap();
            assert!(!report.real_specimen_qualified);
            assert_eq!(
                report.material.properties["warp_stiffness"].evidence,
                Evidence::Estimate
            );
            for (field, bad) in [
                ("width_mm", "49.7"),
                ("role", "\"fit\""),
                ("image_sha256", "\"bad\""),
                ("load_n", "3"),
                ("gauge_sigma_mm", "0"),
                ("width_sigma_mm", "null"),
                ("gauge_mm", "152.2"),
                ("free_width", "49.0"),
                ("strip", "\"other\""),
            ] {
                let mut changed = photo.clone();
                changed[field] = serde_json::from_str(bad).unwrap();
                obs.conditioning
                    .notes
                    .insert(key.into(), format!("[{changed}]"));
                assert!(ingest_bench_observations(&obs).is_err(), "{field}");
            }
            for bad in ["[]".into(), "invalid".into(), format!("[{photo},{photo}]")] {
                obs.conditioning.notes.insert(key.into(), bad);
                assert!(ingest_bench_observations(&obs).is_err());
            }
        }
    }

    #[test]
    fn printed_cut_ids_keep_their_direction_test_and_partition() {
        let mut obs = sample_observations();
        obs.bending.samples[0].id = "B0_FIT".into();
        obs.membrane_strips.strips[3].id = "s45_check".into();
        assert!(ingest_bench_observations(&obs).is_ok());
        for id in ["B45_CHECK", "S0_CHECK", "S45_FIT"] {
            obs.membrane_strips.strips[3].id = id.into();
            assert!(ingest_bench_observations(&obs).is_err());
        }
        obs.membrane_strips.strips[3].id = "lab_FIT".into();
        assert!(ingest_bench_observations(&obs).is_ok());
        for id in ["b0_fit", "B90_FIT", "S0_FIT", "b0_check"] {
            obs.bending.samples[1].id = id.into();
            assert!(ingest_bench_observations(&obs).is_err());
        }
    }

    #[test]
    fn independent_widths_use_the_transformed_compliance_and_never_tune_the_fit() {
        let mut obs = sample_observations();
        obs.synthetic_lab_only = false;
        let prior = ingest_bench_observations(&obs).unwrap();
        assert!(prior.real_specimen_qualified);
        assert!(prior.diagnostics.membrane.width_check.is_none());
        obs.membrane_strips.max_check_abs_width = Some(0.2);
        assert!(ingest_bench_observations(&obs).is_err());
        // The effective 45° Poisson ratio is 1469/3031 for the sample compliance.
        let bias = 50.0 * (1.0 - 0.03 * 1469.0 / 3031.0);
        obs.membrane_strips.strips[3].stations[0].mid_width_after = Some(bias);
        for (i, observed) in [(0, 49.735), (1, 49.97625)] {
            let mut cut = obs.membrane_strips.strips[i].clone();
            cut.partition = Partition::Check;
            cut.id = format!("axis_{i}");
            cut.stations.truncate(1);
            cut.stations[0].mid_width_after = Some(observed);
            obs.membrane_strips.strips.push(cut);
        }
        let report = ingest_bench_observations(&obs).unwrap();
        assert!(report.real_specimen_qualified);
        let widths = report.diagnostics.membrane.width_check.unwrap();
        assert_eq!(widths.readings.len(), 3);
        assert!((widths.readings[0].error).abs() < 1e-12);
        assert!((widths.readings[1].error - 0.1).abs() < 1e-12);
        assert!((widths.readings[2].error + 0.1).abs() < 1e-12);
        assert!((widths.rms_error - det::sqrt(0.02 / 3.0)).abs() < 1e-12);
        obs.membrane_strips.strips[4].stations[0].mid_width_after = Some(30.0);
        let bad = ingest_bench_observations(&obs).unwrap_err();
        assert!(bad.message.contains("axis_0 station 1"));
        obs.membrane_strips.max_check_abs_width = None;
        let diagnostic = ingest_bench_observations(&obs).unwrap();
        assert!(!diagnostic.real_specimen_qualified);
        let m = diagnostic.diagnostics.membrane;
        assert_eq!(
            m.poisson_warp_weft,
            prior.diagnostics.membrane.poisson_warp_weft
        );
        assert_eq!(
            m.shear_stiffness_n_m,
            prior.diagnostics.membrane.shear_stiffness_n_m
        );
        assert!((m.width_check.unwrap().peak_abs_error - 19.835).abs() < 1e-12);
    }

    #[test]
    fn held_out_coupons_need_distinct_ids_valid_widths_and_a_calendar_date() {
        let mut obs = sample_observations();
        obs.bending.samples[5].id = " w1 ".into();
        assert!(
            ingest_bench_observations(&obs)
                .unwrap_err()
                .message
                .contains("duplicate ID")
        );
        let mut obs = sample_observations();
        obs.membrane_strips.strips[3].id = "bias_fit ".into();
        assert!(
            ingest_bench_observations(&obs)
                .unwrap_err()
                .message
                .contains("duplicate ID")
        );
        obs.membrane_strips.strips[3].id = "bias_check".into();
        obs.membrane_strips.strips[3].stations[0].mid_width_after = Some(-1.0);
        assert!(
            ingest_bench_observations(&obs)
                .unwrap_err()
                .message
                .contains("mid_width_after")
        );
        assert!(check_iso_date("test_date", "2000-02-29").is_ok());
        for date in ["1900-02-29", "2026-02-29", "2026-04-31"] {
            assert!(check_iso_date("test_date", date).is_err());
        }
    }

    #[test]
    fn negative_controls_refuse_units_presser_foot_conditioning_estimates_single_axis_and_pii() {
        // 1. mg/cm2 unit refusal (10x hazard).
        let mut mg = sample_observations();
        mg.mass.unit = "mg/cm2".into();
        let err = ingest_bench_observations(&mg).unwrap_err();
        assert!(err.message.contains("mg/cm2"));

        // 2. Ambiguous slip angle unit & deg passed as rad refusal.
        let mut bad_ang = sample_observations();
        bad_ang.friction_skin.angle_unit = "degrees".into();
        assert!(ingest_bench_observations(&bad_ang).is_err());
        let mut deg_as_rad = sample_observations();
        deg_as_rad.friction_skin.angle_unit = "rad".into(); // still holds 22.0 (> 1.48 rad)!
        assert!(ingest_bench_observations(&deg_as_rad).is_err());

        // 3. 0.5 kPa presser-foot thickness refusal.
        let mut pf = sample_observations();
        pf.thickness.acquisition_mode = "presser_foot_0_5kpa".into();
        assert!(ingest_bench_observations(&pf).is_err());
        let mut pf_p = sample_observations();
        pf_p.thickness.applied_pressure_kpa = Some(0.5);
        assert!(ingest_bench_observations(&pf_p).is_err());

        // 4. Missing conditioning metadata / non-positive uncertainty refusal.
        let mut no_lot = sample_observations();
        no_lot.conditioning.lot_id = "  ".into();
        assert!(ingest_bench_observations(&no_lot).is_err());
        let mut zero_unc = sample_observations();
        zero_unc.conditioning.operator_uncertainty_rel = 0.0;
        assert!(ingest_bench_observations(&zero_unc).is_err());

        // 5. Two-axis / single-axis protocol without 45 deg bias strip refused.
        let mut no_bias = sample_observations();
        no_bias
            .membrane_strips
            .strips
            .retain(|s| (s.orientation_deg - 45.0).abs() > 1.0);
        let err = ingest_bench_observations(&no_bias).unwrap_err();
        assert!(err.message.contains("45 deg") || err.message.contains("rank-deficient"));

        // 6. Attempted promotion of Evidence::Estimate to Measured refused.
        let mut est = sample_observations();
        est.bending.evidence = Evidence::Estimate;
        let err = ingest_bench_observations(&est).unwrap_err();
        assert!(err.message.contains("Evidence::Estimate"));

        // 7. Zero-PII privacy guard.
        let mut pii = sample_observations();
        pii.conditioning.supplier_id = "alice@example.com".into();
        assert!(ingest_bench_observations(&pii).is_err());
        let mut pii_note = sample_observations();
        pii_note
            .conditioning
            .notes
            .insert("wearer_name".into(), "Jane".into());
        assert!(ingest_bench_observations(&pii_note).is_err());
    }
}
