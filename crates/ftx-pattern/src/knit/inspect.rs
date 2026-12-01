//! Knitting pattern inspector, multi-machine compatibility matrix, yarn/skein estimator,
//! shaping cadence summarizer, and actual-swatch gauge drift analyzer (`ftx-ceo6`).
//!
//! All metrics are computed deterministically from the supplied `KnitDoc` and explicit
//! `MachineProfile` parameters. Software timing and yarn totals are engineering estimates,
//! never physical machine measurements or fit claims.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::compile::compile_knit_doc;
use super::ir::{Bed, CarrierId, GaugeSpec, KnitDoc, KnitoutOp, LoopKind};
use super::profile::{MachineBackendKind, MachineProfile, WearerAgeClass};

/// Schema tag for serialized knitting pattern inspection reports.
pub const KNIT_INSPECT_SCHEMA: &str = "ftx-knit-inspect/1";

/// Default list of built-in machines evaluated in the compatibility matrix.
pub const DEFAULT_INSPECT_MACHINES: [&str; 8] = [
    "hand-knit",
    "kniterate-7e",
    "brother-kh930-ayab",
    "brother-kh270-ayab",
    "generic-vbed-12e",
    "generic-slider-12e",
    "shima-seiki-12e-handoff",
    "stoll-12e-handoff",
];

/// Optional user-supplied parameters for pattern inspection and swatch re-scaling.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitInspectOptions {
    /// Optional actual washed swatch gauge to compute dimension drift and recommended rescaling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_gauge: Option<GaugeSpec>,
    /// Optional skein length in metres for skein count calculation (`> 0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skein_length_m: Option<f64>,
    /// Optional skein weight in grams for weight-based skein count when `yarn_tex` is known (`> 0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skein_weight_g: Option<f64>,
    /// Optional explicit yarn waste / swatch / tail margin percentage (`0.0..=100.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waste_factor_pct: Option<f64>,
    /// Optional subset of machine profile IDs to evaluate (empty = all 8 built-in profiles).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub machines: Vec<String>,
}

impl KnitInspectOptions {
    /// Validate optional numeric bounds before running inspection.
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`], [`RefusalCode::OutOfRange`], or [`RefusalCode::InvalidDocument`].
    pub fn validate(&self) -> Result<(), Refusal> {
        if let Some(gauge) = &self.actual_gauge {
            gauge.validate()?;
        }
        if let Some(len) = self.skein_length_m {
            Refusal::finite("skein_length_m", len)?;
            if len <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("skein_length_m must be strictly positive (got {len})"),
                ));
            }
        }
        if let Some(wt) = self.skein_weight_g {
            Refusal::finite("skein_weight_g", wt)?;
            if wt <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("skein_weight_g must be strictly positive (got {wt})"),
                ));
            }
        }
        if let Some(waste) = self.waste_factor_pct {
            Refusal::finite("waste_factor_pct", waste)?;
            if !(0.0..=100.0).contains(&waste) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("waste_factor_pct must lie in 0..=100 (got {waste})"),
                ));
            }
        }
        Ok(())
    }
}

/// Geometry and physical dimension metrics at the document's stated gauge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnitDimensionsSummary {
    /// Total distinct courses (`max_course - min_course + 1`).
    pub course_count: u32,
    /// Horizontal needle span across the full document (`max_wale - min_wale + 1`).
    pub needle_span: u32,
    /// Minimum active stitch count in any single course (across all beds).
    pub min_course_stitches: usize,
    /// Maximum active stitch count in any single course (across all beds).
    pub max_course_stitches: usize,
    /// Beds occupied in this document (`"front"`, `"back"`, etc.).
    pub beds_used: Vec<String>,
    /// True if any course occupies both main beds at the same wale (tubular/circular fabric).
    pub is_tubular: bool,
    /// True if the document contains explicit short-row turns.
    pub has_short_rows: bool,
    /// True if the document contains cable crossings.
    pub has_cables: bool,
    /// True if the document contains split/increase stitches.
    pub has_splits: bool,
    /// True if the document contains slip stitches.
    pub has_slips: bool,
    /// Minimum flat width or tube half-width across courses at stated gauge, in mm.
    pub width_min_mm: f64,
    /// Maximum flat width or tube half-width across courses at stated gauge, in mm.
    pub width_max_mm: f64,
    /// Maximum full circumference for tubular documents, in mm (`None` for flat panels).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circumference_max_mm: Option<f64>,
    /// Total height at stated gauge (`course_count * blocked_course_height_mm`), in mm.
    pub height_mm: f64,
}

/// Condensed shaping phase over consecutive courses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapingPhase {
    /// One-based inclusive starting course.
    pub start_course_1based: u32,
    /// One-based inclusive ending course.
    pub end_course_1based: u32,
    /// Number of courses in this phase.
    pub courses: u32,
    /// Stitch count at start of phase.
    pub start_stitches: usize,
    /// Stitch count at end of phase.
    pub end_stitches: usize,
    /// Trend label (`"straight"`, `"widening"`, `"narrowing"`, `"cast_on"`, `"bind_off"`).
    pub trend: String,
    /// Number of courses within this phase where stitch count changed.
    pub shaping_events: u32,
}

/// Per-carrier / per-yarn bill-of-materials entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct YarnBomEntry {
    /// Carrier identifier.
    pub carrier_id: CarrierId,
    /// Catalog yarn identifier.
    pub yarn_id: String,
    /// Total stitches formed with this carrier and yarn.
    pub stitch_count: usize,
    /// Inclusive zero-based course range `[first, last]`.
    pub course_span: [u32; 2],
    /// Estimated yarn length in metres (`None` when neither `yarn_runs` nor `yarn_length_mm` provides it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_yarn_m: Option<f64>,
    /// Length including requested `waste_factor_pct` allowance, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_with_waste_m: Option<f64>,
    /// Estimated mass in grams, computed only when `gauge.yarn_tex` is supplied (`tex * m / 1000`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_weight_g: Option<f64>,
    /// Estimated whole skeins needed, when a skein length or weight is provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_skeins: Option<u32>,
    /// Source of the length value (`"declared_yarn_runs"`, `"stitch_yarn_lengths"`, or `"unavailable"`).
    pub estimate_basis: String,
}

/// Aggregated yarn bill of materials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct YarnBomSummary {
    /// Per-(carrier, yarn) breakdown.
    pub entries: Vec<YarnBomEntry>,
    /// Sum of known yarn lengths across all entries, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_yarn_m: Option<f64>,
    /// Total length including waste allowance, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_with_waste_m: Option<f64>,
    /// Total mass in grams when `gauge.yarn_tex` is present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_weight_g: Option<f64>,
    /// Total skeins (sum of per-entry ceiling counts, because distinct colors cannot share a skein).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_skeins: Option<u32>,
    /// Waste percentage applied (`0.0` when omitted).
    pub waste_factor_pct: f64,
}

/// Dimension drift and rescaling guidance when an actual washed swatch gauge differs from target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GaugeDriftReport {
    /// Original target gauge in the document.
    pub target_gauge: GaugeSpec,
    /// Actual washed swatch gauge supplied by the user.
    pub actual_gauge: GaugeSpec,
    /// Maximum width at target gauge, in mm.
    pub target_width_mm: f64,
    /// Resulting width if knitted unchanged at actual gauge, in mm.
    pub actual_width_mm: f64,
    /// Signed width difference (`actual - target`), in mm.
    pub width_delta_mm: f64,
    /// Signed width percentage difference.
    pub width_delta_pct: f64,
    /// Total height at target gauge, in mm.
    pub target_height_mm: f64,
    /// Resulting height if knitted unchanged at actual gauge, in mm.
    pub actual_height_mm: f64,
    /// Signed height difference (`actual - target`), in mm.
    pub height_delta_mm: f64,
    /// Signed height percentage difference.
    pub height_delta_pct: f64,
    /// Recommended stitch count per bed to reproduce `target_width_mm` at `actual_gauge`.
    pub recommended_max_stitches: u32,
    /// Residual (`recommended_max_stitches * actual_wale_pitch - target_width_mm`), in mm.
    pub recommended_width_residual_mm: f64,
    /// Recommended course count to reproduce `target_height_mm` at `actual_gauge`.
    pub recommended_courses: u32,
    /// Residual (`recommended_courses * actual_course_height - target_height_mm`), in mm.
    pub recommended_height_residual_mm: f64,
    /// Explicit honesty note.
    pub note: String,
}

/// Software-scheduled execution timing breakdown from `MachineTimingKinematics`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EstimatedMachineTime {
    /// Always true: derived purely from nominal `MachineTimingKinematics`, not hardware timing.
    pub software_estimate_only: bool,
    /// Estimated carriage linear travel time, in seconds.
    pub carriage_travel_s: f64,
    /// Estimated direction-reversal dwell time, in seconds.
    pub reversal_dwell_s: f64,
    /// Estimated bed-to-bed transfer/split cycle time, in seconds.
    pub transfer_s: f64,
    /// Estimated racking time, in seconds.
    pub racking_s: f64,
    /// Estimated operator pause budget, in seconds.
    pub pause_s: f64,
    /// Sum of all components, in seconds.
    pub total_s: f64,
    /// Total estimated minutes (`total_s / 60.0`).
    pub total_min: f64,
    /// Total Knitout operations analyzed.
    pub op_count: usize,
    /// Total transfers executed.
    pub transfer_count: usize,
    /// Total distinct rack changes executed.
    pub rack_count: usize,
}

/// Compatibility verdict for one machine profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineCompatibilityRow {
    /// Canonical machine profile ID.
    pub machine_id: String,
    /// Human-readable machine name.
    pub machine_name: String,
    /// Backend kind.
    pub backend_kind: MachineBackendKind,
    /// True if all static hardware/safety checks pass (compilation may still require a washed swatch).
    pub hardware_compatible: bool,
    /// True if compiling the unmodified document without a swatch qualification succeeds directly
    /// (for profiles that require a washed swatch, `dry_run_compiled` reports whether topology/VM passes
    /// when static checks pass).
    pub requires_washed_swatch: bool,
    /// True for Tier-B proprietary handoff targets (Knitout v2 handoff only).
    pub proprietary_handoff_only: bool,
    /// Bed utilization fraction (`needle_span / needle_count`).
    pub bed_utilization_pct: f64,
    /// Exact blocking issues preventing execution on this machine (empty when compatible).
    pub blockers: Vec<String>,
    /// Non-blocking advisories (e.g. carrier remapping needed, washed swatch required, manual carriage).
    pub advisories: Vec<String>,
    /// Software-estimated knit duration when a Knitout dry-run succeeded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_time: Option<EstimatedMachineTime>,
}

/// Complete inspection report for one `KnitDoc`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnitInspectReport {
    /// Schema tag (`ftx-knit-inspect/1`).
    pub schema: String,
    /// Document name.
    pub name: String,
    /// Canonical SHA-256 digest of the source document.
    pub pattern_sha256: String,
    /// Wearer age classification governing safety gates.
    pub wearer_age_class: WearerAgeClass,
    /// Total stitch nodes in the document.
    pub total_stitches: usize,
    /// Count of each `LoopKind` present.
    pub stitch_counts_by_kind: BTreeMap<String, usize>,
    /// Geometry and gauge dimensions.
    pub dimensions: KnitDimensionsSummary,
    /// Condensed shaping cadence across courses.
    pub shaping_phases: Vec<ShapingPhase>,
    /// Yarn and skein bill of materials.
    pub yarn_bom: YarnBomSummary,
    /// Optional actual-swatch gauge drift analysis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gauge_drift: Option<GaugeDriftReport>,
    /// Compatibility matrix across evaluated knitting machines.
    pub machine_compatibility: Vec<MachineCompatibilityRow>,
    /// Explicit Four-Claims honesty boundary.
    pub physical_knitting_validated: bool,
    /// Explicit Four-Claims honesty boundary.
    pub fit_claimed: bool,
}

fn loop_kind_key(kind: LoopKind) -> &'static str {
    match kind {
        LoopKind::Knit => "knit",
        LoopKind::Purl => "purl",
        LoopKind::Tuck => "tuck",
        LoopKind::Slip => "slip",
        LoopKind::CastOn => "cast_on",
        LoopKind::BindOff => "bind_off",
        LoopKind::Increase => "increase",
        LoopKind::Decrease => "decrease",
        LoopKind::Split => "split",
        LoopKind::Cable => "cable",
    }
}

fn bed_name(bed: Bed) -> &'static str {
    match bed {
        Bed::Front => "front",
        Bed::Back => "back",
        Bed::FrontSlider => "front_slider",
        Bed::BackSlider => "back_slider",
    }
}

/// Estimate nominal machine runtime from a compiled Knitout program and `MachineProfile::timing`.
#[must_use]
pub fn estimate_knitout_time(
    ops: &[KnitoutOp],
    profile: &MachineProfile,
) -> EstimatedMachineTime {
    let timing = profile.timing_kinematics();
    let pitch_m = profile.needle_pitch_mm * 0.001;
    let mut carriage_travel_s = 0.0;
    let mut reversal_dwell_s = 0.0;
    let mut transfer_s = 0.0;
    let mut racking_s = 0.0;
    let mut pause_s = 0.0;
    let mut transfer_count = 0usize;
    let mut rack_count = 0usize;
    let mut current_rack = 0i32;
    let mut last_dir = None;
    let mut last_needle: Option<i32> = None;

    for op in ops {
        match op {
            KnitoutOp::Knit { dir, needle, .. }
            | KnitoutOp::Tuck { dir, needle, .. }
            | KnitoutOp::Miss { dir, needle, .. } => {
                if last_dir.is_some_and(|prev| prev != *dir) {
                    reversal_dwell_s += timing.reversal_dwell_s;
                }
                if let Some(prev_idx) = last_needle {
                    let dist_m = (i64::from(needle.index) - i64::from(prev_idx)).abs() as f64
                        * pitch_m;
                    carriage_travel_s += dist_m / timing.carriage_speed_m_s;
                } else {
                    carriage_travel_s += pitch_m / timing.carriage_speed_m_s;
                }
                last_dir = Some(*dir);
                last_needle = Some(needle.index);
            }
            KnitoutOp::Split { dir, from, .. } => {
                if last_dir.is_some_and(|prev| prev != *dir) {
                    reversal_dwell_s += timing.reversal_dwell_s;
                }
                if let Some(prev_idx) = last_needle {
                    let dist_m =
                        (i64::from(from.index) - i64::from(prev_idx)).abs() as f64 * pitch_m;
                    carriage_travel_s += dist_m / timing.carriage_speed_m_s;
                }
                transfer_s += timing.xfer_cycle_s;
                transfer_count += 1;
                last_dir = Some(*dir);
                last_needle = Some(from.index);
            }
            KnitoutOp::Xfer { .. } => {
                transfer_s += timing.xfer_cycle_s;
                transfer_count += 1;
            }
            KnitoutOp::Rack { quarter_pitches } => {
                let delta_pitches =
                    (i64::from(*quarter_pitches) - i64::from(current_rack)).abs() as f64 / 4.0;
                if delta_pitches > 0.0 {
                    racking_s += timing.rack_cycle_s * delta_pitches.max(1.0);
                    rack_count += 1;
                    current_rack = *quarter_pitches;
                }
            }
            KnitoutOp::Pause { .. } => {
                pause_s += timing.pause_budget_s;
            }
            _ => {}
        }
    }
    let total_s = carriage_travel_s + reversal_dwell_s + transfer_s + racking_s + pause_s;
    EstimatedMachineTime {
        software_estimate_only: true,
        carriage_travel_s,
        reversal_dwell_s,
        transfer_s,
        racking_s,
        pause_s,
        total_s,
        total_min: total_s / 60.0,
        op_count: ops.len(),
        transfer_count,
        rack_count,
    }
}

/// Inspect a validated [`KnitDoc`], producing dimensions, stitch counts, shaping cadence,
/// yarn/skein BOM, optional actual-swatch gauge drift, and a multi-machine compatibility matrix.
///
/// # Errors
/// Invalid document, invalid inspection options, or unknown machine ID in `options.machines`.
pub fn inspect_knit_doc(
    doc: &KnitDoc,
    options: &KnitInspectOptions,
) -> Result<KnitInspectReport, Refusal> {
    doc.validate()?;
    options.validate()?;

    let pattern_sha256 = doc.canonical_sha256()?;
    let mut stitch_counts_by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut beds_set: BTreeSet<Bed> = BTreeSet::new();
    let mut by_course: BTreeMap<u32, Vec<&super::ir::StitchNode>> = BTreeMap::new();
    let mut min_wale = i32::MAX;
    let mut max_wale = i32::MIN;
    let mut has_splits = false;
    let mut has_slips = false;

    for st in &doc.stitches {
        *stitch_counts_by_kind
            .entry(loop_kind_key(st.kind).to_string())
            .or_insert(0) += 1;
        beds_set.insert(st.bed);
        by_course.entry(st.course).or_default().push(st);
        min_wale = min_wale.min(st.wale);
        max_wale = max_wale.max(st.wale);
        if let Some(dst) = st.split_to {
            min_wale = min_wale.min(dst.wale);
            max_wale = max_wale.max(dst.wale);
            has_splits = true;
        }
        if st.kind == LoopKind::Slip {
            has_slips = true;
        }
    }

    let first_course = *by_course.first_key_value().expect("nonempty").0;
    let last_course = *by_course.last_key_value().expect("nonempty").0;
    let course_count = last_course.saturating_sub(first_course).saturating_add(1);
    let needle_span = (i64::from(max_wale) - i64::from(min_wale) + 1) as u32;

    let mut is_tubular = false;
    let mut min_course_stitches = usize::MAX;
    let mut max_course_stitches = 0usize;
    let mut min_half_width_sts = usize::MAX;
    let mut max_half_width_sts = 0usize;
    let mut course_series: Vec<(u32, usize, bool, bool)> = Vec::with_capacity(by_course.len());

    for (&course, nodes) in &by_course {
        let mut front_wales = BTreeSet::new();
        let mut back_wales = BTreeSet::new();
        for node in nodes {
            match node.bed {
                Bed::Front => {
                    front_wales.insert(node.wale);
                }
                Bed::Back => {
                    back_wales.insert(node.wale);
                }
                _ => {}
            }
        }
        if !front_wales.is_disjoint(&back_wales) {
            is_tubular = true;
        }
        let count = nodes.len();
        min_course_stitches = min_course_stitches.min(count);
        max_course_stitches = max_course_stitches.max(count);
        let all_cast_on = nodes.iter().all(|n| n.kind == LoopKind::CastOn);
        let all_bind_off = nodes.iter().all(|n| n.kind == LoopKind::BindOff);
        course_series.push((course, count, all_cast_on, all_bind_off));
    }
    if doc
        .metadata
        .get("tube_structure")
        .is_some_and(|v| v.contains("half_gauge"))
    {
        is_tubular = true;
    }

    for (_, nodes) in &by_course {
        let half = if is_tubular {
            nodes.len().div_ceil(2)
        } else {
            nodes.len()
        };
        min_half_width_sts = min_half_width_sts.min(half);
        max_half_width_sts = max_half_width_sts.max(half);
    }

    let wale_pitch_mm = doc.gauge.blocked_wale_pitch_mm();
    let course_height_mm = doc.gauge.blocked_course_height_mm();
    let width_min_mm = min_half_width_sts as f64 * wale_pitch_mm;
    let width_max_mm = max_half_width_sts as f64 * wale_pitch_mm;
    let circumference_max_mm = is_tubular.then_some(max_course_stitches as f64 * wale_pitch_mm);
    let height_mm = f64::from(course_count) * course_height_mm;

    let dimensions = KnitDimensionsSummary {
        course_count,
        needle_span,
        min_course_stitches,
        max_course_stitches,
        beds_used: beds_set.iter().map(|&b| bed_name(b).to_string()).collect(),
        is_tubular,
        has_short_rows: !doc.short_row_turns.is_empty(),
        has_cables: !doc.cable_groups.is_empty(),
        has_splits,
        has_slips,
        width_min_mm,
        width_max_mm,
        circumference_max_mm,
        height_mm,
    };

    // Build condensed shaping cadence phases
    let shaping_phases = summarize_shaping_phases(&course_series);

    // Build Yarn BOM
    let yarn_bom = build_yarn_bom(doc, options);

    // Optional actual-swatch gauge drift report
    let gauge_drift = options.actual_gauge.as_ref().map(|actual| {
        let ref_sts = if is_tubular {
            max_course_stitches as u32
        } else {
            max_half_width_sts as u32
        };
        let target_width_mm = f64::from(ref_sts) * wale_pitch_mm;
        let actual_wale_pitch = actual.blocked_wale_pitch_mm();
        let actual_course_height = actual.blocked_course_height_mm();
        let actual_width_mm = f64::from(ref_sts) * actual_wale_pitch;
        let width_delta_mm = actual_width_mm - target_width_mm;
        let width_delta_pct = (width_delta_mm / target_width_mm) * 100.0;
        let target_height_mm = height_mm;
        let actual_height_mm = f64::from(course_count) * actual_course_height;
        let height_delta_mm = actual_height_mm - target_height_mm;
        let height_delta_pct = (height_delta_mm / target_height_mm) * 100.0;
        let mut recommended_max_stitches =
            (target_width_mm / actual_wale_pitch).round().max(1.0) as u32;
        if is_tubular && !recommended_max_stitches.is_multiple_of(2) {
            recommended_max_stitches += 1;
        }
        let recommended_width_residual_mm =
            f64::from(recommended_max_stitches) * actual_wale_pitch - target_width_mm;
        let recommended_courses = (target_height_mm / actual_course_height)
            .round()
            .max(1.0) as u32;
        let recommended_height_residual_mm =
            f64::from(recommended_courses) * actual_course_height - target_height_mm;
        GaugeDriftReport {
            target_gauge: doc.gauge.clone(),
            actual_gauge: actual.clone(),
            target_width_mm,
            actual_width_mm,
            width_delta_mm,
            width_delta_pct,
            target_height_mm,
            actual_height_mm,
            height_delta_mm,
            height_delta_pct,
            recommended_max_stitches,
            recommended_width_residual_mm,
            recommended_courses,
            recommended_height_residual_mm,
            note: "Geometric gauge comparison only; redraft through the pattern generator and verify a washed swatch before production.".to_string(),
        }
    });

    // Multi-machine compatibility matrix
    let machine_ids: Vec<String> = if options.machines.is_empty() {
        DEFAULT_INSPECT_MACHINES
            .iter()
            .map(|id| (*id).to_string())
            .collect()
    } else {
        options.machines.clone()
    };
    let mut profiles = Vec::with_capacity(machine_ids.len());
    for id in &machine_ids {
        let profile = MachineProfile::from_id(id).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unknown knitting machine profile '{id}'"),
            )
        })?;
        profiles.push(profile);
    }

    let machine_compatibility = profiles
        .iter()
        .map(|profile| evaluate_machine_compatibility(doc, profile, &dimensions))
        .collect();

    Ok(KnitInspectReport {
        schema: KNIT_INSPECT_SCHEMA.to_string(),
        name: doc.name.clone(),
        pattern_sha256,
        wearer_age_class: doc.wearer_age_class,
        total_stitches: doc.stitches.len(),
        stitch_counts_by_kind,
        dimensions,
        shaping_phases,
        yarn_bom,
        gauge_drift,
        machine_compatibility,
        physical_knitting_validated: false,
        fit_claimed: false,
    })
}

fn summarize_shaping_phases(course_series: &[(u32, usize, bool, bool)]) -> Vec<ShapingPhase> {
    let mut phases: Vec<ShapingPhase> = Vec::new();
    let mut prev_count: Option<usize> = None;

    for &(course, count, is_cast_on, is_bind_off) in course_series {
        let c1 = course + 1;
        let trend = if is_cast_on {
            "cast_on"
        } else if is_bind_off {
            "bind_off"
        } else if let Some(prev) = prev_count {
            match count.cmp(&prev) {
                std::cmp::Ordering::Greater => "widening",
                std::cmp::Ordering::Less => "narrowing",
                std::cmp::Ordering::Equal => "straight",
            }
        } else {
            "straight"
        };
        let changed = prev_count.is_some_and(|prev| prev != count);

        let can_merge = if let Some(last) = phases.last() {
            if last.trend == "cast_on" || last.trend == "bind_off" || trend == "cast_on" || trend == "bind_off" {
                last.trend == trend && c1 == last.end_course_1based + 1
            } else if trend == "straight" {
                last.trend == "straight" && last.end_stitches == count && c1 == last.end_course_1based + 1
            } else {
                // Keep widening or narrowing runs together even when plain courses separate shaping rows
                (last.trend == trend) && c1 == last.end_course_1based + 1
            }
        } else {
            false
        };

        if can_merge {
            let last = phases.last_mut().expect("checked");
            last.end_course_1based = c1;
            last.courses += 1;
            last.end_stitches = count;
            if changed {
                last.shaping_events += 1;
            }
        } else {
            phases.push(ShapingPhase {
                start_course_1based: c1,
                end_course_1based: c1,
                courses: 1,
                start_stitches: count,
                end_stitches: count,
                trend: trend.to_string(),
                shaping_events: u32::from(changed),
            });
        }
        prev_count = Some(count);
    }

    // Coalesce alternating single-row shaping + short straight-rest intervals into one widening/narrowing cadence
    let mut coalesced: Vec<ShapingPhase> = Vec::new();
    let mut i = 0usize;
    while i < phases.len() {
        let current = phases[i].clone();
        if current.trend == "widening" || current.trend == "narrowing" {
            let mut merged = current;
            let mut j = i + 1;
            while j + 1 < phases.len()
                && phases[j].trend == "straight"
                && phases[j].courses <= 12
                && phases[j + 1].trend == merged.trend
            {
                merged.end_course_1based = phases[j + 1].end_course_1based;
                merged.courses += phases[j].courses + phases[j + 1].courses;
                merged.end_stitches = phases[j + 1].end_stitches;
                merged.shaping_events += phases[j + 1].shaping_events;
                j += 2;
            }
            coalesced.push(merged);
            i = j;
        } else {
            coalesced.push(current);
            i += 1;
        }
    }
    coalesced
}

fn build_yarn_bom(doc: &KnitDoc, options: &KnitInspectOptions) -> YarnBomSummary {
    let waste_pct = options.waste_factor_pct.unwrap_or(0.0);
    let waste_mult = 1.0 + waste_pct / 100.0;

    // Group stitches by (carrier_id, yarn_id)
    #[derive(Default)]
    struct Acc {
        stitch_count: usize,
        min_course: u32,
        max_course: u32,
        stitch_len_mm: f64,
        has_stitch_len: bool,
    }
    let mut map: BTreeMap<(CarrierId, String), Acc> = BTreeMap::new();
    for st in &doc.stitches {
        if st.kind == LoopKind::Slip {
            continue;
        }
        for cid in &st.carrier_ids {
            let entry = map
                .entry((cid.clone(), st.yarn_id.clone()))
                .or_insert_with(|| Acc {
                    stitch_count: 0,
                    min_course: st.course,
                    max_course: st.course,
                    stitch_len_mm: 0.0,
                    has_stitch_len: false,
                });
            entry.stitch_count += 1;
            entry.min_course = entry.min_course.min(st.course);
            entry.max_course = entry.max_course.max(st.course);
            if let Some(mm) = st.yarn_length_mm {
                entry.stitch_len_mm += mm;
                entry.has_stitch_len = true;
            }
        }
    }

    let mut run_totals: BTreeMap<(CarrierId, String), f64> = BTreeMap::new();
    for run in &doc.yarn_runs {
        *run_totals
            .entry((run.carrier_id.clone(), run.yarn_id.clone()))
            .or_insert(0.0) += run.total_yarn_length_m;
    }

    let mut entries = Vec::with_capacity(map.len());
    let mut total_yarn_m = 0.0;
    let mut all_have_length = !map.is_empty();
    let mut total_skeins = 0u32;
    let mut any_skeins = false;

    for ((carrier_id, yarn_id), acc) in map {
        let (estimated_yarn_m, estimate_basis) =
            if let Some(&run_m) = run_totals.get(&(carrier_id.clone(), yarn_id.clone())) {
                (Some(run_m), "declared_yarn_runs".to_string())
            } else if acc.has_stitch_len {
                (
                    Some(acc.stitch_len_mm * 0.001),
                    "stitch_yarn_lengths".to_string(),
                )
            } else {
                all_have_length = false;
                (None, "unavailable".to_string())
            };
        if let Some(m) = estimated_yarn_m {
            total_yarn_m += m;
        }
        let length_with_waste_m = estimated_yarn_m.map(|m| m * waste_mult);
        let estimated_weight_g = length_with_waste_m
            .and_then(|m| doc.gauge.yarn_tex.map(|tex| m * tex / 1000.0));
        let estimated_skeins = if let (Some(m), Some(sk_m)) =
            (length_with_waste_m, options.skein_length_m)
        {
            Some((m / sk_m).ceil().max(1.0) as u32)
        } else if let (Some(g), Some(sk_g)) = (estimated_weight_g, options.skein_weight_g) {
            Some((g / sk_g).ceil().max(1.0) as u32)
        } else {
            None
        };
        if let Some(s) = estimated_skeins {
            total_skeins += s;
            any_skeins = true;
        }
        entries.push(YarnBomEntry {
            carrier_id,
            yarn_id,
            stitch_count: acc.stitch_count,
            course_span: [acc.min_course, acc.max_course],
            estimated_yarn_m,
            length_with_waste_m,
            estimated_weight_g,
            estimated_skeins,
            estimate_basis,
        });
    }

    let total_yarn_m = all_have_length.then_some(total_yarn_m);
    let total_with_waste_m = total_yarn_m.map(|m| m * waste_mult);
    let total_weight_g =
        total_with_waste_m.and_then(|m| doc.gauge.yarn_tex.map(|tex| m * tex / 1000.0));

    YarnBomSummary {
        entries,
        total_yarn_m,
        total_with_waste_m,
        total_weight_g,
        total_skeins: any_skeins.then_some(total_skeins),
        waste_factor_pct: waste_pct,
    }
}

fn evaluate_machine_compatibility(
    doc: &KnitDoc,
    profile: &MachineProfile,
    dimensions: &KnitDimensionsSummary,
) -> MachineCompatibilityRow {
    let mut blockers = Vec::new();
    let mut advisories = Vec::new();

    let bed_utilization_pct =
        (f64::from(dimensions.needle_span) / f64::from(profile.needle_count)) * 100.0;
    if dimensions.needle_span > profile.needle_count {
        blockers.push(format!(
            "pattern spans {} needles, exceeding {} bed limit ({})",
            dimensions.needle_span, profile.id, profile.needle_count
        ));
    }

    let uses_back = dimensions.beds_used.iter().any(|b| b == "back");
    if uses_back && !profile.has_back_bed {
        blockers.push(format!(
            "pattern uses back-bed stitches, but {} is single-bed only",
            profile.id
        ));
    }

    if profile.backend_kind == MachineBackendKind::BrotherAyab && dimensions.is_tubular {
        blockers.push(
            "tubular circular knitting is not supported on manual-carriage Brother AYAB profiles"
                .to_string(),
        );
    }

    let doc_carriers: BTreeSet<&str> = doc
        .stitches
        .iter()
        .filter(|s| s.kind != LoopKind::Slip)
        .flat_map(|s| s.carrier_ids.iter().map(CarrierId::as_str))
        .collect();
    if doc_carriers.len() > profile.carrier_ids.len() {
        blockers.push(format!(
            "pattern uses {} carriers, exceeding {} capacity ({})",
            doc_carriers.len(),
            profile.id,
            profile.carrier_ids.len()
        ));
    } else {
        let missing_names: Vec<&str> = doc_carriers
            .iter()
            .copied()
            .filter(|cid| !profile.carrier_ids.iter().any(|p| p.as_str() == *cid))
            .collect();
        if !missing_names.is_empty() {
            advisories.push(format!(
                "carrier IDs {:?} require remapping to {} carriers ({:?})",
                missing_names,
                profile.id,
                profile
                    .carrier_ids
                    .iter()
                    .map(CarrierId::as_str)
                    .collect::<Vec<_>>()
            ));
        }
    }

    if let Some(tex) = doc.gauge.yarn_tex
        && (tex < profile.recommended_tex_range[0] || tex > profile.recommended_tex_range[1])
    {
        blockers.push(format!(
            "yarn_tex {tex:.1} lies outside {} recommended range [{:.1}, {:.1}] tex",
            profile.id, profile.recommended_tex_range[0], profile.recommended_tex_range[1]
        ));
    }

    let mut cam_out_of_range = false;
    for st in &doc.stitches {
        let s = st.cam_stitch_setting.setting;
        if s < profile.cam_setting_range[0] || s > profile.cam_setting_range[1] {
            cam_out_of_range = true;
            break;
        }
    }
    if cam_out_of_range {
        advisories.push(format!(
            "one or more cam settings fall outside {} range [{:.1}, {:.1}] and require recalibration for this machine",
            profile.id, profile.cam_setting_range[0], profile.cam_setting_range[1]
        ));
    }

    if doc.wearer_age_class.is_child() && doc.has_hood_or_neck_drawstring {
        blockers.push(
            "EN 14682 child-safety refusal: hood or neck drawstrings are forbidden on child/infant knitwear"
                .to_string(),
        );
    }
    if doc.wearer_age_class.is_infant() && doc.short_row_turns.iter().any(|t| !t.anchored) {
        blockers.push(
            "infant-safety refusal: unanchored short-row turns risk eyelet apertures".to_string(),
        );
    }

    if profile.requires_calibration_swatch
        && doc.wearer_age_class != WearerAgeClass::CalibrationSwatchOnly
    {
        advisories.push(
            "production export requires a washed KnitSwatchQualification and material SHA-256"
                .to_string(),
        );
    }
    if profile.backend_kind.is_opaque_proprietary() {
        advisories.push(
            "Tier-B proprietary target: exports verified Knitout v2 handoff only (no native binary)"
                .to_string(),
        );
    }
    if !profile.automated_carriage_control
        && profile.backend_kind != MachineBackendKind::HandKnitChart
    {
        advisories.push(
            "manual carriage: operator advances carriage and performs shaping transfers per checklist"
                .to_string(),
        );
    }

    // Attempt a dry-run compilation on a non-swatch-gated copy of the profile when static checks pass
    // and carrier names/cam settings already match, to surface exact transfer/float/VM checks and timing!
    let mut estimated_time = None;
    if blockers.is_empty() && !cam_out_of_range && doc_carriers.iter().all(|cid| {
        profile.carrier_ids.iter().any(|p| p.as_str() == *cid)
    }) {
        let mut dry_profile = profile.clone();
        dry_profile.requires_calibration_swatch = false;
        let mut dry_doc = doc.clone();
        dry_doc.metadata.remove("material_sha256");
        dry_doc.metadata.remove("qualification_sha256");
        dry_doc.metadata.remove("yarn_lot_id");
        match compile_knit_doc(&dry_doc, &dry_profile, None, None, None) {
            Ok(compiled) => {
                estimated_time = Some(estimate_knitout_time(&compiled.program.ops, profile));
            }
            Err(refusal) => {
                blockers.push(format!("{:?}: {}", refusal.code, refusal.message));
            }
        }
    }

    MachineCompatibilityRow {
        machine_id: profile.id.clone(),
        machine_name: profile.name.clone(),
        backend_kind: profile.backend_kind,
        hardware_compatible: blockers.is_empty(),
        requires_washed_swatch: profile.requires_calibration_swatch,
        proprietary_handoff_only: profile.backend_kind.is_opaque_proprietary(),
        bed_utilization_pct,
        blockers,
        advisories,
        estimated_time,
    }
}

/// Format a deterministic human-readable report for CLI or UI display.
#[must_use]
pub fn format_knit_inspection_text(report: &KnitInspectReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Knit Pattern Inspection: {}", report.name);
    let _ = writeln!(
        out,
        "Pattern SHA-256: {} | Wearer: {:?}",
        report.pattern_sha256, report.wearer_age_class
    );
    let _ = writeln!(
        out,
        "Stitches: {} | Courses: {} | Needle span: {} | Tubular: {}",
        report.total_stitches,
        report.dimensions.course_count,
        report.dimensions.needle_span,
        report.dimensions.is_tubular
    );
    if let Some(circ) = report.dimensions.circumference_max_mm {
        let _ = writeln!(
            out,
            "Dimensions at stated gauge: half-width {:.1}..{:.1} mm (max circ {:.1} mm) x height {:.1} mm",
            report.dimensions.width_min_mm,
            report.dimensions.width_max_mm,
            circ,
            report.dimensions.height_mm
        );
    } else {
        let _ = writeln!(
            out,
            "Dimensions at stated gauge: width {:.1}..{:.1} mm x height {:.1} mm",
            report.dimensions.width_min_mm,
            report.dimensions.width_max_mm,
            report.dimensions.height_mm
        );
    }

    let kinds: Vec<String> = report
        .stitch_counts_by_kind
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let _ = writeln!(out, "Stitch breakdown: {}", kinds.join(", "));

    if !report.shaping_phases.is_empty() {
        let _ = writeln!(out, "\nShaping Cadence:");
        for phase in &report.shaping_phases {
            let range = if phase.start_course_1based == phase.end_course_1based {
                format!("Course {}", phase.start_course_1based)
            } else {
                format!(
                    "Courses {}-{} ({} courses)",
                    phase.start_course_1based, phase.end_course_1based, phase.courses
                )
            };
            let _ = writeln!(
                out,
                "  - {range}: {} ({} -> {} sts, {} shaping row(s))",
                phase.trend, phase.start_stitches, phase.end_stitches, phase.shaping_events
            );
        }
    }

    let _ = writeln!(out, "\nYarn Bill of Materials:");
    for entry in &report.yarn_bom.entries {
        let len_str = entry
            .length_with_waste_m
            .map_or_else(|| "unknown".to_string(), |m| format!("{m:.2} m"));
        let wt_str = entry
            .estimated_weight_g
            .map_or_else(|| "unknown g".to_string(), |g| format!("{g:.1} g"));
        let sk_str = entry
            .estimated_skeins
            .map_or_else(String::new, |s| format!(" ({s} skein(s))"));
        let _ = writeln!(
            out,
            "  - Carrier {} ({}): {} sts, courses {}..={}, {} / {}{} [{}]",
            entry.carrier_id.as_str(),
            entry.yarn_id,
            entry.stitch_count,
            entry.course_span[0] + 1,
            entry.course_span[1] + 1,
            len_str,
            wt_str,
            sk_str,
            entry.estimate_basis
        );
    }

    if let Some(drift) = &report.gauge_drift {
        let _ = writeln!(out, "\nActual-Swatch Gauge Drift:");
        let _ = writeln!(
            out,
            "  - Width: {:.1} mm -> {:.1} mm ({:+.1} mm / {:+.1}%)",
            drift.target_width_mm,
            drift.actual_width_mm,
            drift.width_delta_mm,
            drift.width_delta_pct
        );
        let _ = writeln!(
            out,
            "  - Height: {:.1} mm -> {:.1} mm ({:+.1} mm / {:+.1}%)",
            drift.target_height_mm,
            drift.actual_height_mm,
            drift.height_delta_mm,
            drift.height_delta_pct
        );
        let _ = writeln!(
            out,
            "  - Recommended redraft at actual gauge: {} sts (residual {:+.2} mm) x {} courses (residual {:+.2} mm)",
            drift.recommended_max_stitches,
            drift.recommended_width_residual_mm,
            drift.recommended_courses,
            drift.recommended_height_residual_mm
        );
    }

    let _ = writeln!(out, "\nMachine Compatibility Matrix:");
    for row in &report.machine_compatibility {
        let status = if row.hardware_compatible {
            "COMPATIBLE"
        } else {
            "BLOCKED"
        };
        let time_str = row.estimated_time.as_ref().map_or_else(
            String::new,
            |t| format!(" | est {:.1} min (software)", t.total_min),
        );
        let _ = writeln!(
            out,
            "  - [{}] {} (bed {:.1}%{})",
            status, row.machine_id, row.bed_utilization_pct, time_str
        );
        for b in &row.blockers {
            let _ = writeln!(out, "      BLOCKER: {b}");
        }
        for a in &row.advisories {
            let _ = writeln!(out, "      note: {a}");
        }
    }
    let _ = writeln!(
        out,
        "\nHonesty: physical_knitting_validated=false, fit_claimed=false (software analysis only)"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knit::draft::{ParametricPanelSpec, draft_shaped_panel};

    fn sample_panel_doc() -> KnitDoc {
        let profile = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(1.6),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "inspect_test_panel".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            hem_width_mm: 200.0,
            chest_width_mm: 240.0,
            length_mm: 180.0,
            armhole_depth_mm: 60.0,
            armhole_inset_total_mm: 30.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 6,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        draft_shaped_panel(&spec, &gauge, &profile).unwrap()
    }

    #[test]
    fn inspect_reports_dimensions_bom_gauge_drift_and_machine_matrix() {
        let doc = sample_panel_doc();
        let options = KnitInspectOptions {
            actual_gauge: Some(GaugeSpec {
                wales_per_100mm: 21.0,
                courses_per_100mm: 29.0,
                needle_pitch_mm: doc.gauge.needle_pitch_mm,
                yarn_tex: Some(200.0),
                thickness_mm: Some(1.6),
                relaxed_after_wash: true,
            }),
            skein_length_m: Some(100.0),
            skein_weight_g: None,
            waste_factor_pct: Some(10.0),
            machines: Vec::new(),
        };
        let report = inspect_knit_doc(&doc, &options).unwrap();
        assert_eq!(report.schema, KNIT_INSPECT_SCHEMA);
        assert!(!report.physical_knitting_validated);
        assert!(!report.fit_claimed);
        assert_eq!(report.machine_compatibility.len(), 8);
        assert!(!report.shaping_phases.is_empty());

        // Yarn BOM must report meterage, +10% waste, weight (from yarn_tex=200), and skeins
        let total_m = report.yarn_bom.total_yarn_m.unwrap();
        assert!(total_m > 0.0);
        let waste_m = report.yarn_bom.total_with_waste_m.unwrap();
        assert!((waste_m - total_m * 1.10).abs() < 1e-9);
        assert!(report.yarn_bom.total_weight_g.unwrap() > 0.0);
        assert!(report.yarn_bom.total_skeins.unwrap() >= 1);

        // Actual gauge is looser (21 < 24 wales/100mm), so unchanged knitting comes out WIDER (+delta)
        let drift = report.gauge_drift.as_ref().unwrap();
        assert!(drift.width_delta_mm > 0.0);
        assert!(drift.height_delta_mm > 0.0);
        assert!(drift.recommended_max_stitches < report.dimensions.max_course_stitches as u32);

        // Single-bed Brother KH-270 must block rib hem (back-bed stitches), while Kniterate & Hand-Knit pass!
        let kh270 = report
            .machine_compatibility
            .iter()
            .find(|r| r.machine_id == "brother-kh270-ayab")
            .unwrap();
        assert!(!kh270.hardware_compatible);
        assert!(kh270.blockers.iter().any(|b| b.contains("single-bed")));

        let kniterate = report
            .machine_compatibility
            .iter()
            .find(|r| r.machine_id == "kniterate-7e")
            .unwrap();
        assert!(kniterate.hardware_compatible);
        assert!(kniterate.estimated_time.as_ref().unwrap().total_s > 0.0);
        assert!(kniterate.estimated_time.as_ref().unwrap().software_estimate_only);

        let text = format_knit_inspection_text(&report);
        assert!(text.contains("Knit Pattern Inspection: inspect_test_panel"));
        assert!(text.contains("Actual-Swatch Gauge Drift:"));
        assert!(text.contains("Machine Compatibility Matrix:"));
    }

    #[test]
    fn inspect_refuses_invalid_options_and_keeps_unknown_yarn_weight_absent() {
        let mut doc = sample_panel_doc();
        doc.gauge.yarn_tex = None;
        let report = inspect_knit_doc(&doc, &KnitInspectOptions::default()).unwrap();
        assert!(report.yarn_bom.total_weight_g.is_none());

        let bad_waste = KnitInspectOptions {
            waste_factor_pct: Some(150.0),
            ..KnitInspectOptions::default()
        };
        assert_eq!(
            inspect_knit_doc(&doc, &bad_waste).unwrap_err().code,
            RefusalCode::OutOfRange
        );

        let bad_machine = KnitInspectOptions {
            machines: vec!["nonexistent-machine".to_string()],
            ..KnitInspectOptions::default()
        };
        assert_eq!(
            inspect_knit_doc(&doc, &bad_machine).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
}
