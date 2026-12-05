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
use super::receipts::KnitSwatchQualification;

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
    /// Original source-bound washed-swatch qualification for actual compilation admission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualification: Option<KnitSwatchQualification>,
    /// Independently selected active material digest; never copied out of source metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_sha256: Option<String>,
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
        if let Some(qualification) = &self.qualification {
            qualification.validate_for_production(
                &qualification.material_sha256,
                &qualification.machine_sha256,
            )?;
        }
        if self
            .material_sha256
            .as_ref()
            .is_some_and(|id| id.trim().is_empty())
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "inspection material_sha256 must be nonempty when supplied",
            ));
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
    /// Distinct formed courses; pure bind-off and held-only rows add no fabric height.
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
    /// Nominal source-course height at stated gauge, in mm; see the supported-scope flag.
    pub height_mm: f64,
    /// True only for declared unbranched panels/tubes without short-row shaping.
    #[serde(default)]
    pub finished_dimensions_supported: bool,
    /// Distinguishes nominal finished estimates from unresolved garment-layout extents.
    #[serde(default)]
    pub dimension_note: String,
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
    /// Length basis or explicit incomplete/overlapping/unavailable evidence reason.
    pub estimate_basis: String,
}

/// Aggregated yarn bill of materials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct YarnBomSummary {
    /// Per-(carrier, yarn) breakdown.
    pub entries: Vec<YarnBomEntry>,
    /// Total yarn length only when every supply has complete length evidence, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_yarn_m: Option<f64>,
    /// Total length including waste allowance, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_with_waste_m: Option<f64>,
    /// Total mass in grams when `gauge.yarn_tex` is present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_weight_g: Option<f64>,
    /// Total skeins only when every supply has a count; distinct supplies are rounded separately.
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
    /// True only when the unchanged source/evidence passes target checks and actual compilation.
    pub hardware_compatible: bool,
    /// True when this production target requires a washed-swatch qualification.
    pub requires_washed_swatch: bool,
    /// True for Tier-B proprietary handoff targets (Knitout v2 handoff only).
    pub proprietary_handoff_only: bool,
    /// Bed utilization fraction (`needle_span / needle_count`).
    pub bed_utilization_pct: f64,
    /// Exact blocking issues preventing execution on this machine (empty when compatible).
    pub blockers: Vec<String>,
    /// Non-blocking scope advisories, including manual carriage and vendor handoff.
    pub advisories: Vec<String>,
    /// Software-estimated duration only when original source/evidence compilation succeeds.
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
    /// Always false: inspection does not authorize hardware execution.
    #[serde(default)]
    pub hardware_execution_authorized: bool,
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
pub fn estimate_knitout_time(ops: &[KnitoutOp], profile: &MachineProfile) -> EstimatedMachineTime {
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
                    let dist_m =
                        (i64::from(needle.index) - i64::from(prev_idx)).abs() as f64 * pitch_m;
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
    if doc.stitches.len() > 100_000
        || doc.yarn_runs.len() > 100_000
        || options.machines.len() > 16
        || doc
            .stitches
            .len()
            .saturating_mul(options.machines.len().max(8))
            > 1_000_000
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit inspection exceeds its 100000-stitch, 16-machine, or one-million stitch-by-machine work budget",
        ));
    }
    doc.validate()?;
    options.validate()?;
    if doc.stitches.iter().any(|node| node.course == u32::MAX)
        || doc.yarn_runs.iter().any(|run| run.end_course == u32::MAX)
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "knit inspection cannot represent a one-based course beyond u32::MAX",
        ));
    }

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
            beds_set.insert(dst.bed);
            has_splits = true;
        }
        if st.kind == LoopKind::Slip {
            has_slips = true;
        }
    }

    let needle_span =
        u32::try_from(i64::from(max_wale) - i64::from(min_wale) + 1).map_err(|_| {
            Refusal::new(
                RefusalCode::OutOfRange,
                "knit needle span exceeds the supported integer range",
            )
        })?;
    let mut formed_course_stitches = BTreeMap::new();

    let mut is_tubular = false;
    let mut has_noncontiguous_formed_course = false;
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
        if nodes
            .iter()
            .any(|node| !matches!(node.kind, LoopKind::BindOff | LoopKind::Slip))
        {
            let occupied: BTreeSet<_> = nodes
                .iter()
                .filter(|node| node.kind != LoopKind::BindOff)
                .map(|node| (node.bed, node.wale))
                .collect();
            let formed_wales: BTreeSet<i32> = occupied.iter().map(|&(_, wale)| wale).collect();
            if let (Some(&first_w), Some(&last_w)) = (formed_wales.first(), formed_wales.last())
                && i64::from(last_w) - i64::from(first_w) + 1 != formed_wales.len() as i64
            {
                has_noncontiguous_formed_course = true;
            }
            let formed_count = occupied.len();
            min_course_stitches = min_course_stitches.min(formed_count);
            max_course_stitches = max_course_stitches.max(formed_count);
            formed_course_stitches.insert(course, formed_count);
        }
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

    for &count in formed_course_stitches.values() {
        let half = if is_tubular { count.div_ceil(2) } else { count };
        min_half_width_sts = min_half_width_sts.min(half);
        max_half_width_sts = max_half_width_sts.max(half);
    }
    let has_any_bind_off = doc
        .stitches
        .iter()
        .any(|node| node.kind == LoopKind::BindOff);
    let manual_flatbed_cast_on_zero_height = doc.metadata.get("bind_off_mode").map(String::as_str)
        == Some("manual_flatbed_bind_off")
        && !has_any_bind_off
        && course_series
            .first()
            .is_some_and(|&(course, _, all_cast_on, _)| {
                all_cast_on && formed_course_stitches.contains_key(&course)
            })
        && formed_course_stitches.len() > 1;
    let course_count =
        (formed_course_stitches.len() - usize::from(manual_flatbed_cast_on_zero_height)) as u32;
    if course_count == 0 {
        min_course_stitches = 0;
        min_half_width_sts = 0;
    }
    let pathway = doc.metadata.get("pathway").map(String::as_str);
    let outline_unbranched = pathway == Some("outline_fully_fashioned_panel")
        && !has_noncontiguous_formed_course
        && !doc.metadata.contains_key("hem_join_course")
        && !doc.metadata.contains_key("shoulder_start_course")
        && !doc.metadata.contains_key("upper_branch_carriers")
        && !doc.metadata.contains_key("left_branch_bind_off_course")
        && !doc.metadata.contains_key("right_branch_bind_off_course")
        && !doc.metadata.contains_key("held_gap_finishing")
        && !doc.metadata.contains_key("held_neck_stitch_ids");
    let known_surface = matches!(
        pathway,
        Some(
            "measured_fully_fashioned_panel"
                | "top_down_shaped_torso_tube"
                | "body_sized_tubular_beanie"
                | "autoknit_annular_intrinsic_harmonic"
        )
    ) || outline_unbranched
        || doc
            .metadata
            .get("calibration_swatch_only")
            .map(String::as_str)
            == Some("true");
    let finished_dimensions_supported =
        course_count > 0 && known_surface && doc.short_row_turns.is_empty();
    let dimension_note = if finished_dimensions_supported {
        if manual_flatbed_cast_on_zero_height {
            "Nominal dimensions from the unchanged source graph and stated gauge. Manual flatbed cast-on and held-only rows add no height; live top loops require manual bind-off, and rib/cable relaxation, finishing and dressed fit are not separately modeled."
        } else {
            "Nominal dimensions from the unchanged source graph and stated gauge. Bind-off and held-only rows add no height; rib/cable relaxation, finishing and dressed fit are not separately modeled."
        }
    } else {
        "Source stitch-layout extents only: branches, short rows or undeclared surface topology do not identify one finished garment width or height. Use the original component sizing report; no whole-garment gauge-redraft recommendation is inferred."
    };

    let wale_pitch_mm = doc.gauge.blocked_wale_pitch_mm();
    let course_height_mm = doc.gauge.blocked_course_height_mm();
    let width_min_mm = Refusal::finite(
        "minimum gauge width",
        min_half_width_sts as f64 * wale_pitch_mm,
    )?;
    let width_max_mm = Refusal::finite(
        "maximum gauge width",
        max_half_width_sts as f64 * wale_pitch_mm,
    )?;
    let circumference_max_mm = is_tubular
        .then(|| {
            Refusal::finite(
                "gauge circumference",
                max_course_stitches as f64 * wale_pitch_mm,
            )
        })
        .transpose()?;
    let height_mm = Refusal::finite("gauge height", f64::from(course_count) * course_height_mm)?;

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
        finished_dimensions_supported,
        dimension_note: dimension_note.to_string(),
    };

    // Build condensed shaping cadence phases
    let shaping_phases = summarize_shaping_phases(&course_series);

    // Build Yarn BOM
    let yarn_bom = build_yarn_bom(doc, options)?;

    // Optional actual-swatch gauge drift report
    let gauge_drift = options
        .actual_gauge
        .as_ref()
        .filter(|_| finished_dimensions_supported)
        .map(|actual| -> Result<GaugeDriftReport, Refusal> {
        let ref_sts = if is_tubular {
            max_course_stitches as u32
        } else {
            max_half_width_sts as u32
        };
        let target_width_mm =
            Refusal::finite("target gauge width", f64::from(ref_sts) * wale_pitch_mm)?;
        let actual_wale_pitch = actual.blocked_wale_pitch_mm();
        let actual_course_height = actual.blocked_course_height_mm();
        let actual_width_mm =
            Refusal::finite("actual gauge width", f64::from(ref_sts) * actual_wale_pitch)?;
        let width_delta_mm = actual_width_mm - target_width_mm;
        let width_delta_pct =
            Refusal::finite("gauge width drift percent", (width_delta_mm / target_width_mm) * 100.0)?;
        let target_height_mm = height_mm;
        let actual_height_mm =
            Refusal::finite("actual gauge height", f64::from(course_count) * actual_course_height)?;
        let height_delta_mm = actual_height_mm - target_height_mm;
        let height_delta_pct =
            Refusal::finite("gauge height drift percent", (height_delta_mm / target_height_mm) * 100.0)?;
        let recommended_max_stitches =
            checked_gauge_count(target_width_mm / actual_wale_pitch, is_tubular)?;
        let recommended_width_residual_mm = Refusal::finite(
            "recommended gauge width residual",
            f64::from(recommended_max_stitches) * actual_wale_pitch - target_width_mm,
        )?;
        let recommended_courses =
            checked_gauge_count(target_height_mm / actual_course_height, false)?;
        let recommended_height_residual_mm = Refusal::finite(
            "recommended gauge height residual",
            f64::from(recommended_courses) * actual_course_height - target_height_mm,
        )?;
        Ok(GaugeDriftReport {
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
        })
    }).transpose()?;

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
    let mut seen_profiles = BTreeSet::new();
    for id in &machine_ids {
        let profile = MachineProfile::from_id(id).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unknown knitting machine profile '{id}'"),
            )
        })?;
        if seen_profiles.insert(profile.id.clone()) {
            profiles.push(profile);
        }
    }

    let machine_compatibility = profiles
        .iter()
        .map(|profile| evaluate_machine_compatibility(doc, profile, &dimensions, options))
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
        hardware_execution_authorized: false,
        physical_knitting_validated: false,
        fit_claimed: false,
    })
}

fn checked_gauge_count(value: f64, even: bool) -> Result<u32, Refusal> {
    let rounded = Refusal::finite("recommended gauge count", value.round())?;
    if rounded < 1.0 || rounded > f64::from(u32::MAX) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "actual gauge requires an unrepresentable positive stitch/course count",
        ));
    }
    let count = rounded as u32;
    if even && !count.is_multiple_of(2) {
        count.checked_add(1).ok_or_else(|| {
            Refusal::new(
                RefusalCode::OutOfRange,
                "even tubular stitch count exceeds u32 range",
            )
        })
    } else {
        Ok(count)
    }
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
            if last.trend == "cast_on"
                || last.trend == "bind_off"
                || trend == "cast_on"
                || trend == "bind_off"
            {
                last.trend == trend && c1 == last.end_course_1based + 1
            } else if trend == "straight" {
                last.trend == "straight"
                    && last.end_stitches == count
                    && c1 == last.end_course_1based + 1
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

fn checked_skein_count(length: f64, package: f64) -> Result<u32, Refusal> {
    let count = (length / package).ceil();
    Refusal::finite("skein count", count)?;
    if count > f64::from(u32::MAX) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "skein count exceeds the supported integer range",
        ));
    }
    Ok(count as u32)
}

fn build_yarn_bom(doc: &KnitDoc, options: &KnitInspectOptions) -> Result<YarnBomSummary, Refusal> {
    let waste_pct = options.waste_factor_pct.unwrap_or(0.0);
    let waste_mult = 1.0 + waste_pct / 100.0;

    #[derive(Default)]
    struct Acc {
        stitch_count: usize,
        min_course: u32,
        max_course: u32,
        stitch_len_mm: f64,
        known_stitch_lengths: usize,
        courses: BTreeSet<u32>,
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
                    min_course: st.course,
                    max_course: st.course,
                    ..Acc::default()
                });
            entry.stitch_count += 1;
            entry.min_course = entry.min_course.min(st.course);
            entry.max_course = entry.max_course.max(st.course);
            entry.courses.insert(st.course);
            if let Some(mm) = st.yarn_length_mm {
                entry.stitch_len_mm =
                    Refusal::finite("total stitch yarn length", entry.stitch_len_mm + mm)?;
                entry.known_stitch_lengths += 1;
            }
        }
    }

    type Supply = (CarrierId, String);
    let mut run_totals: BTreeMap<Supply, f64> = BTreeMap::new();
    let mut run_ranges: BTreeMap<Supply, Vec<(u32, u32)>> = BTreeMap::new();
    for run in &doc.yarn_runs {
        let key = (run.carrier_id.clone(), run.yarn_id.clone());
        let total = run_totals.entry(key.clone()).or_default();
        *total = Refusal::finite(
            "total declared yarn length",
            *total + run.total_yarn_length_m,
        )?;
        run_ranges
            .entry(key.clone())
            .or_default()
            .push((run.start_course, run.end_course));
        map.entry(key).or_insert_with(|| Acc {
            min_course: run.start_course,
            max_course: run.end_course,
            ..Acc::default()
        });
    }
    for ranges in run_ranges.values_mut() {
        ranges.sort_unstable();
    }

    let mut entries = Vec::with_capacity(map.len());
    let mut total_yarn_m = 0.0;
    let mut all_have_length = !map.is_empty();
    let mut total_skeins = 0_u32;
    let mut all_have_skeins = !map.is_empty();

    for ((carrier_id, yarn_id), acc) in map {
        let key = (carrier_id.clone(), yarn_id.clone());
        let (estimated_yarn_m, estimate_basis) = if let Some(&run_m) = run_totals.get(&key) {
            let ranges = &run_ranges[&key];
            let overlap = ranges.windows(2).any(|pair| pair[0].1 >= pair[1].0);
            let covered = acc.stitch_count > 0
                && acc.courses.iter().all(|course| {
                    let index = ranges.partition_point(|(start, _)| start <= course);
                    index > 0 && *course <= ranges[index - 1].1
                });
            if overlap {
                (None, "overlapping_yarn_runs")
            } else if !covered {
                (None, "incomplete_or_unused_yarn_runs")
            } else {
                (Some(run_m), "declared_yarn_runs")
            }
        } else if acc.stitch_count > 0 && acc.known_stitch_lengths == acc.stitch_count {
            (Some(acc.stitch_len_mm * 0.001), "stitch_yarn_lengths")
        } else if acc.known_stitch_lengths > 0 {
            (None, "incomplete_stitch_yarn_lengths")
        } else {
            (None, "unavailable")
        };
        all_have_length &= estimated_yarn_m.is_some();
        if let Some(m) = estimated_yarn_m {
            total_yarn_m = Refusal::finite("total yarn length", total_yarn_m + m)?;
        }
        let length_with_waste_m = estimated_yarn_m
            .map(|m| Refusal::finite("yarn length with waste", m * waste_mult))
            .transpose()?;
        let estimated_weight_g = length_with_waste_m
            .zip(doc.gauge.yarn_tex)
            .map(|(m, tex)| Refusal::finite("yarn weight", m * (tex / 1000.0)))
            .transpose()?;
        let estimated_skeins =
            if let (Some(m), Some(sk_m)) = (length_with_waste_m, options.skein_length_m) {
                Some(checked_skein_count(m, sk_m)?)
            } else if let (Some(g), Some(sk_g)) = (estimated_weight_g, options.skein_weight_g) {
                Some(checked_skein_count(g, sk_g)?)
            } else {
                None
            };
        all_have_skeins &= estimated_skeins.is_some();
        if let Some(s) = estimated_skeins {
            total_skeins = total_skeins.checked_add(s).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::OutOfRange,
                    "total skein count exceeds u32 range",
                )
            })?;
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
            estimate_basis: estimate_basis.to_string(),
        });
    }

    let total_yarn_m = all_have_length.then_some(total_yarn_m);
    let total_with_waste_m = total_yarn_m
        .map(|m| Refusal::finite("total yarn with waste", m * waste_mult))
        .transpose()?;
    let total_weight_g = total_with_waste_m
        .zip(doc.gauge.yarn_tex)
        .map(|(m, tex)| Refusal::finite("total yarn weight", m * (tex / 1000.0)))
        .transpose()?;

    Ok(YarnBomSummary {
        entries,
        total_yarn_m,
        total_with_waste_m,
        total_weight_g,
        total_skeins: all_have_skeins.then_some(total_skeins),
        waste_factor_pct: waste_pct,
    })
}

fn evaluate_machine_compatibility(
    doc: &KnitDoc,
    profile: &MachineProfile,
    dimensions: &KnitDimensionsSummary,
    options: &KnitInspectOptions,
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

    let is_divided_hem = doc.metadata.contains_key("hem_join_course")
        || doc.metadata.contains_key("hem_left_carrier")
        || doc.metadata.contains_key("hem_right_carrier");
    let has_plated_stitches = doc.stitches.iter().any(|st| st.carrier_ids.len() > 1);
    let ayab_unsupported_kinds: Vec<&str> = doc
        .stitches
        .iter()
        .filter(|st| {
            !matches!(
                st.kind,
                LoopKind::CastOn | LoopKind::Knit | LoopKind::Decrease | LoopKind::BindOff
            ) && !(st.kind == LoopKind::Purl && st.bed == Bed::Back)
        })
        .map(|st| loop_kind_key(st.kind))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    if profile.backend_kind == MachineBackendKind::BrotherAyab && dimensions.is_tubular {
        blockers.push(
            "tubular circular knitting is not supported on manual-carriage Brother AYAB profiles"
                .to_string(),
        );
    }
    if profile.backend_kind == MachineBackendKind::BrotherAyab && is_divided_hem {
        blockers.push(
            "Brother AYAB manual carriage workflow does not support divided-hem outlines (hem_join_course) with two simultaneous lower hem carriers"
                .to_string(),
        );
    }
    if profile.backend_kind == MachineBackendKind::BrotherAyab && has_plated_stitches {
        blockers.push(
            "Brother AYAB 1-bit PNG can encode at most one yarn carrier per stitch (plated multi-carrier stitches are unsupported)"
                .to_string(),
        );
    }
    if profile.backend_kind == MachineBackendKind::BrotherAyab && !ayab_unsupported_kinds.is_empty()
    {
        blockers.push(format!(
            "Brother AYAB single-bed stockinette / 2-color Fair Isle workflow does not support {} stitch operation(s)",
            ayab_unsupported_kinds.join(", ")
        ));
    }
    if profile.backend_kind == MachineBackendKind::KniterateKc && has_plated_stitches {
        advisories.push(
            "Kniterate KCode (.kc) supports one carrier per pass; plated multi-carrier stitches export as verified Knitout v2 with a KCode refusal instead of program.kc"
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
            blockers.push(format!(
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
    let mut has_fractional_kniterate_cam = false;
    for st in &doc.stitches {
        let s = st.cam_stitch_setting.setting;
        if s < profile.cam_setting_range[0] || s > profile.cam_setting_range[1] {
            cam_out_of_range = true;
            break;
        }
        let tenths = s * 10.0;
        if (tenths - tenths.round()).abs() <= 1e-6 && ((tenths.round() as i32).rem_euclid(10) != 0)
        {
            has_fractional_kniterate_cam = true;
        }
    }
    if cam_out_of_range {
        blockers.push(format!(
            "one or more cam settings fall outside {} range [{:.1}, {:.1}] and require recalibration for this machine",
            profile.id, profile.cam_setting_range[0], profile.cam_setting_range[1]
        ));
    } else if profile.backend_kind == MachineBackendKind::KniterateKc
        && has_fractional_kniterate_cam
    {
        advisories.push(
            "Kniterate KCode (.kc) requires whole-number cam dials 0..=15; fractional cam settings export as verified Knitout v2 with a KCode refusal instead of program.kc"
                .to_string(),
        );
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

    if profile.backend_kind == MachineBackendKind::BrotherAyab
        && doc.metadata.contains_key("upper_branch_carriers")
    {
        blockers.push(
            "Brother AYAB manual carriage workflow supports at most two split shoulders (3+ upper branches via upper_branch_carriers are unsupported)"
                .to_string(),
        );
    }
    if profile.backend_kind == MachineBackendKind::BrotherAyab
        && !dimensions.is_tubular
        && !uses_back
        && !is_divided_hem
        && !has_plated_stitches
        && ayab_unsupported_kinds.is_empty()
    {
        let mut bad_shoulder_start = false;
        let shoulder_start = match doc.metadata.get("shoulder_start_course") {
            Some(raw) => match raw.parse::<u32>() {
                Ok(v) if v > 0 => Some(v),
                _ => {
                    bad_shoulder_start = true;
                    blockers.push(format!(
                        "Brother AYAB split-shoulder schedule requires a valid positive shoulder_start_course (got '{raw}')"
                    ));
                    None
                }
            },
            None => None,
        };
        let mut course_state: BTreeMap<u32, (BTreeSet<&str>, BTreeSet<i32>)> = BTreeMap::new();
        for stitch in &doc.stitches {
            if stitch.kind == LoopKind::Slip || shoulder_start.is_some_and(|sh| stitch.course >= sh)
            {
                continue;
            }
            let (carriers, wales) = course_state.entry(stitch.course).or_default();
            wales.insert(stitch.wale);
            for carrier in &stitch.carrier_ids {
                carriers.insert(carrier.as_str());
            }
        }
        let fair_isle_courses = course_state
            .values()
            .filter(|(carriers, wales)| {
                carriers.len() == 2
                    && wales
                        .first()
                        .zip(wales.last())
                        .is_some_and(|(&first, &last)| {
                            i64::from(last) - i64::from(first) + 1 == wales.len() as i64
                        })
            })
            .count();
        let ayab_has_short_rows = !doc.short_row_turns.is_empty();
        if fair_isle_courses > 0 {
            if doc.passes.is_empty() {
                blockers.push(
                    "Brother AYAB 2-color Fair Isle requires explicit source carrier passes (doc.passes) to synchronize Feeder A and Feeder B"
                        .to_string(),
                );
            }
            if ayab_has_short_rows {
                blockers.push(
                    "Brother AYAB 2-color Fair Isle does not support short-row turns without a verified holding-cam schedule"
                        .to_string(),
                );
            }
            if !doc.passes.is_empty()
                && !ayab_has_short_rows
                && !bad_shoulder_start
                && !doc.metadata.contains_key("upper_branch_carriers")
            {
                advisories.push(format!(
                    "2-color Fair Isle detected ({fair_isle_courses} courses): Brother AYAB exports a 1-bit needle-selection PNG and checklist for KC-I + MC carriage mode (Feeder A primary, Feeder B contrast)"
                ));
            }
        } else if ayab_has_short_rows && doc.passes.is_empty() {
            blockers.push(
                "Brother AYAB short-row turns require explicit source carrier passes (doc.passes) with one endpoint per course"
                    .to_string(),
            );
        }
    }

    if dimensions
        .beds_used
        .iter()
        .any(|bed| bed.ends_with("_slider"))
        && !profile.has_sliders
    {
        blockers.push(format!(
            "source uses transfer sliders unavailable on {}",
            profile.id
        ));
    }
    // A hand knitter has no needle bed and no cams: the hand profile's `needle_pitch_mm` is the needle's diameter,
    // and the chart is knitted stitch for stitch at whatever gauge the knitter's swatch reaches. So a source drafted
    // for a machine is not blocked for hand knitting by its bed pitch or cam settings; the knitter must match the
    // source's stitch gauge instead, which is stated.
    let hand = profile.backend_kind == MachineBackendKind::HandKnitChart;
    if hand {
        advisories.push(format!(
            "hand knitting: knit and wash a swatch to {:.1} stitches and {:.1} rows per 100 mm before casting on; \
             at another gauge the piece comes out a different size",
            doc.gauge.wales_per_100mm, doc.gauge.courses_per_100mm
        ));
    }
    if !hand && doc.gauge.needle_pitch_mm != profile.needle_pitch_mm {
        blockers.push(format!(
            "source needle pitch {} mm differs from {} pitch {} mm; redraft and qualify this process",
            doc.gauge.needle_pitch_mm, profile.id, profile.needle_pitch_mm
        ));
    }
    if let Some(stitch) = doc
        .stitches
        .iter()
        .find(|node| !hand && node.cam_stitch_setting.machine_family != profile.id)
    {
        blockers.push(format!(
            "stitch {} cam family '{}' differs from target '{}'",
            stitch.id, stitch.cam_stitch_setting.machine_family, profile.id
        ));
    }

    // Inspection never weakens the target profile or removes source-bound material/lot evidence.
    let mut estimated_time = None;
    match compile_knit_doc(
        doc,
        profile,
        options.qualification.as_ref(),
        options.material_sha256.as_deref(),
        None,
    ) {
        Ok(compiled) if blockers.is_empty() => {
            if profile.backend_kind == MachineBackendKind::HandKnitChart {
                advisories.push(
                    "carriage kinematics do not estimate human hand-knitting time".to_string(),
                );
            } else {
                estimated_time = Some(estimate_knitout_time(&compiled.program.ops, profile));
            }
        }
        Ok(_) => {}
        Err(refusal) => {
            blockers.push(format!("{}: {}", refusal.code, refusal.message));
        }
    }

    MachineCompatibilityRow {
        machine_id: profile.id.clone(),
        machine_name: profile.name.clone(),
        backend_kind: profile.backend_kind,
        hardware_compatible: blockers.is_empty(),
        requires_washed_swatch: profile.requires_calibration_swatch
            && doc.wearer_age_class != WearerAgeClass::CalibrationSwatchOnly,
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
    let _ = writeln!(out, "Dimension scope: {}", report.dimensions.dimension_note);
    if !report.dimensions.finished_dimensions_supported {
        let _ = writeln!(
            out,
            "Source layout: {:.1}..{:.1} mm x {:.1} mm (not finished garment dimensions)",
            report.dimensions.width_min_mm,
            report.dimensions.width_max_mm,
            report.dimensions.height_mm
        );
    } else if let Some(circ) = report.dimensions.circumference_max_mm {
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
        let time_str = row.estimated_time.as_ref().map_or_else(String::new, |t| {
            format!(" | est {:.1} min (software)", t.total_min)
        });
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
        "\nHonesty: hardware_execution_authorized=false, physical_knitting_validated=false, fit_claimed=false (software analysis only)"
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
            ..KnitInspectOptions::default()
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

        // Single-bed Brother KH-270 blocks rib; production Kniterate still needs source qualification.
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
        assert!(!kniterate.hardware_compatible);
        assert!(
            kniterate
                .blockers
                .iter()
                .any(|reason| reason.contains("unqualified_process"))
        );
        assert!(kniterate.estimated_time.is_none());

        let text = format_knit_inspection_text(&report);
        assert!(text.contains("Knit Pattern Inspection: inspect_test_panel"));
        assert!(text.contains("Actual-Swatch Gauge Drift:"));
        assert!(text.contains("Machine Compatibility Matrix:"));
    }

    #[test]
    fn hand_knitting_a_machine_drafted_panel_is_not_blocked_by_bed_pitch_or_cams() {
        // The panel is drafted on the Kniterate 7E (its bed pitch, its cam family). A hand knitter has neither, so
        // the hand row states the gauge to match instead of blocking; a machine row keeps both blockers.
        let doc = sample_panel_doc();
        let options = KnitInspectOptions {
            machines: vec![
                "hand-knit-4.0mm".to_string(),
                "brother-kh930-ayab".to_string(),
            ],
            ..KnitInspectOptions::default()
        };
        let report = inspect_knit_doc(&doc, &options).unwrap();
        let row = |id: &str| {
            report
                .machine_compatibility
                .iter()
                .find(|r| r.machine_id == id)
                .unwrap()
        };
        let hand = row("hand-knit-4.0mm");
        assert!(hand.hardware_compatible, "{:?}", hand.blockers);
        assert!(
            hand.advisories
                .iter()
                .any(|a| a.contains("24.0 stitches and 32.0 rows per 100 mm")),
            "{:?}",
            hand.advisories
        );
        let kh930 = row("brother-kh930-ayab");
        assert!(!kh930.hardware_compatible);
        assert!(kh930.blockers.iter().any(|b| b.contains("needle pitch")));
        assert!(kh930.blockers.iter().any(|b| b.contains("cam family")));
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

    #[test]
    fn inspection_excludes_bind_off_and_held_only_rows_from_height() {
        let doc = sample_panel_doc();
        let report = inspect_knit_doc(&doc, &KnitInspectOptions::default()).unwrap();
        let formed: u32 = doc.metadata["formed_course_count"].parse().unwrap();
        assert_eq!(report.dimensions.course_count, formed);
        assert_eq!(
            report.dimensions.height_mm,
            f64::from(formed) * doc.gauge.blocked_course_height_mm()
        );

        let profile = MachineProfile::generic_vbed_12e();
        let mut swatch =
            crate::knit::draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[4.0])
                .unwrap();
        let before = inspect_knit_doc(&swatch, &KnitInspectOptions::default()).unwrap();
        let last_course = swatch
            .stitches
            .iter()
            .map(|node| node.course)
            .max()
            .unwrap();
        let mut held: Vec<_> = swatch
            .stitches
            .iter()
            .filter(|node| node.course == last_course)
            .cloned()
            .collect();
        let next_id = swatch.stitches.iter().map(|node| node.id).max().unwrap() + 1;
        for (offset, node) in held.iter_mut().enumerate() {
            node.parents = vec![super::super::ir::ParentRef {
                stitch_id: node.id,
                stack_pos: 0,
            }];
            node.id = next_id + offset as u32;
            node.course += 7;
            node.kind = LoopKind::Slip;
            node.carrier_ids.clear();
            node.yarn_length_mm = None;
        }
        swatch.stitches.extend(held);
        let after = inspect_knit_doc(&swatch, &KnitInspectOptions::default()).unwrap();
        assert_eq!(
            before.dimensions.course_count,
            after.dimensions.course_count
        );
        assert_eq!(before.dimensions.height_mm, after.dimensions.height_mm);
        assert_eq!(
            before.dimensions.width_max_mm,
            after.dimensions.width_max_mm
        );
    }

    #[test]
    fn inspection_does_not_redraft_branches_as_one_rectangle() {
        let mut doc = sample_panel_doc();
        doc.metadata
            .insert("pathway".into(), "bottom_up_three_tube_raglan".into());
        let options = KnitInspectOptions {
            actual_gauge: Some(doc.gauge.clone()),
            ..KnitInspectOptions::default()
        };
        let report = inspect_knit_doc(&doc, &options).unwrap();
        assert!(!report.dimensions.finished_dimensions_supported);
        assert!(report.gauge_drift.is_none());
        assert!(format_knit_inspection_text(&report).contains("not finished garment dimensions"));
    }

    #[test]
    fn inspection_keeps_partial_stitch_lengths_and_partial_skein_totals_unknown() {
        let mut doc = sample_panel_doc();
        doc.yarn_runs.clear();
        doc.stitches[0].yarn_length_mm = None;
        let options = KnitInspectOptions {
            skein_length_m: Some(100.0),
            ..KnitInspectOptions::default()
        };
        let bom = build_yarn_bom(&doc, &options).unwrap();
        assert!(bom.total_yarn_m.is_none());
        assert!(bom.total_skeins.is_none());
        assert_eq!(
            bom.entries[0].estimate_basis,
            "incomplete_stitch_yarn_lengths"
        );

        let mut doc = sample_panel_doc();
        let last = doc.stitches.last_mut().unwrap();
        last.carrier_ids = vec![CarrierId("2".into())];
        last.yarn_id = "synthetic-unknown-second-yarn".into();
        last.yarn_length_mm = None;
        let bom = build_yarn_bom(&doc, &options).unwrap();
        assert_eq!(bom.entries.len(), 2);
        assert!(
            bom.entries
                .iter()
                .any(|entry| entry.estimated_skeins.is_some())
        );
        assert!(bom.total_yarn_m.is_none());
        assert!(bom.total_with_waste_m.is_none());
        assert!(bom.total_weight_g.is_none());
        assert!(bom.total_skeins.is_none());
    }

    #[test]
    fn inspection_requires_nonoverlapping_complete_yarn_run_coverage() {
        let mut doc = sample_panel_doc();
        doc.yarn_runs[0].end_course = 0;
        let bom = build_yarn_bom(&doc, &KnitInspectOptions::default()).unwrap();
        assert!(bom.total_yarn_m.is_none());
        assert_eq!(
            bom.entries[0].estimate_basis,
            "incomplete_or_unused_yarn_runs"
        );

        let mut doc = sample_panel_doc();
        let mut repeated = doc.yarn_runs[0].clone();
        repeated.run_id = doc.yarn_runs.iter().map(|run| run.run_id).max().unwrap() + 1;
        doc.yarn_runs.push(repeated);
        let bom = build_yarn_bom(&doc, &KnitInspectOptions::default()).unwrap();
        assert!(bom.total_yarn_m.is_none());
        assert_eq!(bom.entries[0].estimate_basis, "overlapping_yarn_runs");
    }

    #[test]
    fn inspection_refuses_overflows_instead_of_wrapping_or_clamping() {
        let mut doc = sample_panel_doc();
        doc.stitches[0].wale = i32::MIN;
        doc.stitches.last_mut().unwrap().wale = i32::MAX;
        assert_eq!(
            inspect_knit_doc(&doc, &KnitInspectOptions::default())
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        assert_eq!(checked_skein_count(0.0, 100.0).unwrap(), 0);
        assert_eq!(
            checked_skein_count(f64::from(u32::MAX) + 1.0, 1.0)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        assert_eq!(
            checked_gauge_count(f64::from(u32::MAX), true)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let options = KnitInspectOptions {
            machines: vec!["hand-knit".into(); 17],
            ..KnitInspectOptions::default()
        };
        assert_eq!(
            inspect_knit_doc(&sample_panel_doc(), &options)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
    }

    fn qualified_inspection_swatch() -> (KnitDoc, KnitSwatchQualification, MachineProfile) {
        let profile = MachineProfile::generic_vbed_12e();
        let mut doc =
            crate::knit::draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[4.0])
                .unwrap();
        doc.wearer_age_class = WearerAgeClass::Adult;
        doc.gauge.relaxed_after_wash = true;
        let qualification = KnitSwatchQualification {
            id: "synthetic-inspection-qualification".into(),
            material_sha256: "synthetic-inspection-material".into(),
            machine_sha256: profile.canonical_sha256().unwrap(),
            yarn_lot_id: "synthetic-inspection-lot".into(),
            was_washed_and_blocked: true,
            wales_per_100mm: doc.gauge.wales_per_100mm,
            courses_per_100mm: doc.gauge.courses_per_100mm,
            thickness_mm: 1.0,
            cam_stitch_setting: 4.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: None,
            yarn_intake_drift_sigma_eta: None,
            evidence: crate::materials::Evidence::Estimate,
            source: crate::materials::Source {
                reference: "test:synthetic-inspection".into(),
                accessed_on: "2026-11-30".into(),
                note: "Synthetic software fixture; no physical knitting experiment.".into(),
            },
            method: "synthetic software admission".into(),
            conditioning: BTreeMap::new(),
            allow_estimates: true,
        };
        (doc, qualification, profile)
    }

    #[test]
    fn inspection_preserves_source_bindings_and_admits_only_the_qualified_machine() {
        let (mut doc, qualification, profile) = qualified_inspection_swatch();
        doc.metadata.insert(
            "material_sha256".into(),
            qualification.material_sha256.clone(),
        );
        doc.metadata
            .insert("yarn_lot_id".into(), qualification.yarn_lot_id.clone());
        doc.metadata.insert(
            "qualification_sha256".into(),
            qualification.canonical_sha256().unwrap(),
        );
        let before = doc.canonical_sha256().unwrap();
        let options = KnitInspectOptions {
            machines: vec![profile.id.clone()],
            ..KnitInspectOptions::default()
        };
        let report = inspect_knit_doc(&doc, &options).unwrap();
        assert!(!report.machine_compatibility[0].hardware_compatible);
        assert!(report.machine_compatibility[0].estimated_time.is_none());
        assert!(
            report.machine_compatibility[0]
                .blockers
                .iter()
                .any(|reason| { reason.contains("verification_mismatch") })
        );

        let options = KnitInspectOptions {
            machines: vec![profile.id.clone(), "kniterate-7e".into()],
            material_sha256: Some(qualification.material_sha256.clone()),
            qualification: Some(qualification),
            ..KnitInspectOptions::default()
        };
        let report = inspect_knit_doc(&doc, &options).unwrap();
        assert!(report.machine_compatibility[0].hardware_compatible);
        assert!(
            report.machine_compatibility[0]
                .estimated_time
                .as_ref()
                .unwrap()
                .total_s
                > 0.0
        );
        assert!(!report.machine_compatibility[1].hardware_compatible);
        assert!(!report.hardware_execution_authorized);
        assert!(!report.physical_knitting_validated);
        assert!(!report.fit_claimed);
        assert_eq!(report.pattern_sha256, before);
        assert_eq!(doc.canonical_sha256().unwrap(), before);
    }

    #[test]
    fn inspection_blocks_unknown_carriers_and_invalid_cam_values_without_dry_run_bypass() {
        let profile = MachineProfile::generic_vbed_12e();
        let mut doc =
            crate::knit::draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[4.0])
                .unwrap();
        for node in &mut doc.stitches {
            node.carrier_ids = vec![CarrierId("unmapped".into())];
            node.cam_stitch_setting.setting = 1000.0;
        }
        let report = inspect_knit_doc(
            &doc,
            &KnitInspectOptions {
                machines: vec![profile.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let row = &report.machine_compatibility[0];
        assert!(!row.hardware_compatible);
        assert!(row.estimated_time.is_none());
        assert!(
            row.blockers
                .iter()
                .any(|reason| reason.contains("carrier IDs"))
        );
        assert!(
            row.blockers
                .iter()
                .any(|reason| reason.contains("cam settings"))
        );
    }

    #[test]
    fn inspection_reports_brother_ayab_fair_isle_kc_mc_advisory_only_for_two_color_courses() {
        use crate::knit::texture::{StitchTexture, TextureZone, apply_stitch_texture};

        let profile = MachineProfile::brother_kh930_ayab();
        let base = crate::knit::draft_calibration_swatch(&profile, "synthetic-main", 8, 8, &[6.0])
            .unwrap();
        let mut fair_isle = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("B".into()),
                secondary_yarn_id: "synthetic-contrast".into(),
                motif_rows: vec!["#.".into(), ".#".into()],
                max_float_stitches: Some(4),
                trap_long_floats: true,
                tile_wales: true,
                tile_courses: true,
            },
            &TextureZone {
                start_course: Some(2),
                end_course: Some(5),
                start_wale: None,
                end_wale: None,
                preserve_selvedge_wales: 0,
            },
            &profile,
        )
        .unwrap()
        .doc;
        fair_isle.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;
        let report = inspect_knit_doc(
            &fair_isle,
            &KnitInspectOptions {
                machines: vec![profile.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let row = &report.machine_compatibility[0];
        assert!(row.hardware_compatible, "blockers: {:?}", row.blockers);
        assert!(
            row.advisories.iter().any(|note| note
                .contains("2-color Fair Isle detected (4 courses)")
                && note.contains("KC-I + MC")),
            "expected AYAB Fair Isle advisory, got {:?}",
            row.advisories
        );

        let base_report = inspect_knit_doc(
            &base,
            &KnitInspectOptions {
                machines: vec![profile.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(
            !base_report.machine_compatibility[0]
                .advisories
                .iter()
                .any(|note| note.contains("KC-I + MC")),
            "single-color panel should not report Fair Isle KC-I + MC advisory"
        );
    }

    #[test]
    fn inspection_accounts_manual_flatbed_bind_off_height_and_skips_split_shoulder_fair_isle_false_positive()
     {
        let profile = MachineProfile::brother_kh930_ayab();
        let pitch = profile.needle_pitch_mm;
        let height = pitch * 0.8;
        let gauge = GaugeSpec {
            wales_per_100mm: 100.0 / pitch,
            courses_per_100mm: 100.0 / height,
            needle_pitch_mm: pitch,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let straight = draft_shaped_panel(
            &ParametricPanelSpec {
                name: "ayab_height_check".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 12.0 * pitch,
                chest_width_mm: 16.0 * pitch,
                length_mm: 14.0 * height,
                armhole_depth_mm: 0.0,
                armhole_inset_total_mm: 0.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("A".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
        )
        .unwrap();
        assert_eq!(
            straight.metadata.get("bind_off_mode").map(String::as_str),
            Some("manual_flatbed_bind_off")
        );
        let formed: u32 = straight.metadata["formed_course_count"].parse().unwrap();
        assert_eq!(formed, 14);
        let report = inspect_knit_doc(
            &straight,
            &KnitInspectOptions {
                machines: vec![profile.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert_eq!(report.dimensions.course_count, formed);
        assert!(
            (report.dimensions.height_mm - f64::from(formed) * height).abs() < 1e-9,
            "manual flatbed panel height {} must match formed courses ({} mm)",
            report.dimensions.height_mm,
            f64::from(formed) * height
        );
        assert!(
            (report.dimensions.width_min_mm - 12.0 * pitch).abs() < 1e-9,
            "cast-on hem width must remain accounted in width_min_mm"
        );
        assert!(
            report
                .dimensions
                .dimension_note
                .contains("Manual flatbed cast-on")
        );

        // An open-neck Brother panel uses carriers A and B for separate shoulders across held
        // center loops; inspection must NOT misclassify split shoulders as 2-color Fair Isle.
        let open_neck = draft_shaped_panel(
            &ParametricPanelSpec {
                name: "ayab_open_neck_check".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 16.0 * pitch,
                chest_width_mm: 16.0 * pitch,
                length_mm: 14.0 * height,
                armhole_depth_mm: 0.0,
                armhole_inset_total_mm: 0.0,
                neck_width_mm: 4.0 * pitch,
                neck_depth_mm: 3.0 * height,
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("A".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
        )
        .unwrap();
        let neck_report = inspect_knit_doc(
            &open_neck,
            &KnitInspectOptions {
                machines: vec![profile.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(
            !neck_report.machine_compatibility[0]
                .advisories
                .iter()
                .any(|note| note.contains("KC-I + MC") || note.contains("Fair Isle")),
            "split-shoulder open neck must not trigger Fair Isle advisory: {:?}",
            neck_report.machine_compatibility[0].advisories
        );
    }

    #[test]
    fn inspection_supports_unbranched_outline_dimensions_and_refuses_branched_outlines() {
        use super::super::outline::{OutlinePanelSpec, draft_outline_panel};

        // 1. Unbranched trapezoid on kniterate-7e: finished_dimensions_supported = true + gauge_drift.
        let kniterate = MachineProfile::kniterate_7e();
        let g = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: kniterate.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let flat_outline = draft_outline_panel(
            &OutlinePanelSpec {
                name: "outline_trapezoid".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm: vec![[-40.0, 0.0], [40.0, 0.0], [50.0, 60.0], [-50.0, 60.0]],
                rib_hem_courses: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &g,
            &kniterate,
        )
        .unwrap();
        let actual_gauge = GaugeSpec {
            wales_per_100mm: 18.0,
            courses_per_100mm: 24.0,
            ..g.clone()
        };
        let flat_report = inspect_knit_doc(
            &flat_outline.doc,
            &KnitInspectOptions {
                machines: vec![kniterate.id.clone()],
                actual_gauge: Some(actual_gauge.clone()),
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(flat_report.dimensions.finished_dimensions_supported);
        assert_eq!(
            flat_report.dimensions.course_count,
            flat_outline.fidelity.formed_courses
        );
        assert!(
            (flat_report.dimensions.height_mm
                - f64::from(flat_outline.fidelity.formed_courses)
                    * flat_outline.fidelity.course_height_mm)
                .abs()
                < 1e-9
        );
        assert!(
            (flat_report.dimensions.width_max_mm
                - f64::from(flat_outline.fidelity.max_wales) * flat_outline.fidelity.wale_pitch_mm)
                .abs()
                < 1e-9
        );
        assert!(
            flat_report.gauge_drift.is_some(),
            "unbranched outline panel must produce gauge drift"
        );

        // 2. Unbranched outline on manual Brother AYAB: cast-on adds zero height, height matches fidelity.
        let ayab = MachineProfile::brother_kh930_ayab();
        let ayab_g = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: ayab.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let ayab_outline = draft_outline_panel(
            &OutlinePanelSpec {
                name: "outline_ayab_rect".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 48.0], [0.0, 48.0]],
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("A".to_string()),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &ayab_g,
            &ayab,
        )
        .unwrap();
        let ayab_report = inspect_knit_doc(
            &ayab_outline.doc,
            &KnitInspectOptions {
                machines: vec![ayab.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(ayab_report.dimensions.finished_dimensions_supported);
        assert_eq!(
            ayab_report.dimensions.course_count,
            ayab_outline.fidelity.formed_courses
        );
        assert!(
            (ayab_report.dimensions.height_mm
                - f64::from(ayab_outline.fidelity.formed_courses)
                    * ayab_outline.fidelity.course_height_mm)
                .abs()
                < 1e-9
        );

        // 3. Split-shoulder / branched outline must stay honestly unsupported (no whole-garment drift).
        let split_outline = draft_outline_panel(
            &OutlinePanelSpec {
                name: "outline_u_neck".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm: vec![
                    [-50.0, 0.0],
                    [50.0, 0.0],
                    [50.0, 100.0],
                    [15.0, 100.0],
                    [15.0, 60.0],
                    [-15.0, 60.0],
                    [-15.0, 100.0],
                    [-50.0, 100.0],
                ],
                rib_hem_courses: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &g,
            &kniterate,
        )
        .unwrap();
        let split_report = inspect_knit_doc(
            &split_outline.doc,
            &KnitInspectOptions {
                machines: vec![kniterate.id.clone()],
                actual_gauge: Some(actual_gauge.clone()),
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(!split_report.dimensions.finished_dimensions_supported);
        assert!(split_report.gauge_drift.is_none());

        // 4. Divided-hem outline must also stay honestly unsupported.
        let divided_outline = draft_outline_panel(
            &OutlinePanelSpec {
                name: "outline_divided_hem".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm: vec![
                    [-50.0, 0.0],
                    [-15.0, 0.0],
                    [-15.0, 40.0],
                    [15.0, 40.0],
                    [15.0, 0.0],
                    [50.0, 0.0],
                    [50.0, 100.0],
                    [-50.0, 100.0],
                ],
                rib_hem_courses: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &g,
            &kniterate,
        )
        .unwrap();
        let divided_report = inspect_knit_doc(
            &divided_outline.doc,
            &KnitInspectOptions {
                machines: vec![kniterate.id],
                actual_gauge: Some(actual_gauge),
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(!divided_report.dimensions.finished_dimensions_supported);
        assert!(divided_report.gauge_drift.is_none());
    }

    #[test]
    fn inspection_blocks_brother_ayab_on_divided_hem_and_plated_stitches() {
        use super::super::outline::{OutlinePanelSpec, draft_outline_panel};

        let ayab = MachineProfile::brother_kh930_ayab();
        let gauge = GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: ayab.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let mut divided = draft_outline_panel(
            &OutlinePanelSpec {
                name: "ayab_divided_hem_inspect".to_string(),
                wearer_age_class: WearerAgeClass::CalibrationSwatchOnly,
                outline_mm: vec![
                    [0.0, 0.0],
                    [40.0, 0.0],
                    [40.0, 40.0],
                    [80.0, 40.0],
                    [80.0, 0.0],
                    [120.0, 0.0],
                    [120.0, 100.0],
                    [0.0, 100.0],
                ],
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-main".to_string(),
                carrier_id: ayab.carrier_ids[0].clone(),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &gauge,
            &ayab,
        )
        .unwrap()
        .doc;
        divided.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;

        let report = inspect_knit_doc(
            &divided,
            &KnitInspectOptions {
                machines: vec![ayab.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let ayab_row = &report.machine_compatibility[0];
        assert_eq!(ayab_row.machine_id, "brother-kh930-ayab");
        assert!(!ayab_row.hardware_compatible);
        assert!(ayab_row.estimated_time.is_none());
        assert_eq!(
            ayab_row.blockers.len(),
            1,
            "expected only the Brother AYAB divided-hem blocker, got {:?}",
            ayab_row.blockers
        );
        assert!(
            ayab_row.blockers[0].contains("divided-hem")
                && ayab_row.blockers[0].contains("hem_join_course"),
            "expected Brother AYAB divided-hem blocker, got {:?}",
            ayab_row.blockers
        );
        assert!(
            !ayab_row
                .advisories
                .iter()
                .any(|a| a.contains("KC-I + MC") || a.contains("Fair Isle")),
            "divided-hem outline must not emit AYAB Fair Isle advisory: {:?}",
            ayab_row.advisories
        );

        // Non-AYAB hand-knit profile remains compatible for its own divided-hem outline.
        let hand = MachineProfile::hand_knit(4.0);
        let hand_gauge = GaugeSpec {
            needle_pitch_mm: hand.needle_pitch_mm,
            ..gauge
        };
        let hand_divided = draft_outline_panel(
            &OutlinePanelSpec {
                name: "hand_divided_hem_inspect".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm: vec![
                    [0.0, 0.0],
                    [40.0, 0.0],
                    [40.0, 40.0],
                    [80.0, 40.0],
                    [80.0, 0.0],
                    [120.0, 0.0],
                    [120.0, 100.0],
                    [0.0, 100.0],
                ],
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-main".to_string(),
                carrier_id: hand.carrier_ids[0].clone(),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &hand_gauge,
            &hand,
        )
        .unwrap()
        .doc;
        let hand_report = inspect_knit_doc(
            &hand_divided,
            &KnitInspectOptions {
                machines: vec!["hand-knit".to_string()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let hand_row = &hand_report.machine_compatibility[0];
        assert!(
            hand_row.hardware_compatible,
            "blockers: {:?}",
            hand_row.blockers
        );

        // Plated multi-carrier stitches must also block Brother AYAB in inspection.
        let mut plated =
            crate::knit::draft_calibration_swatch(&ayab, "synthetic-main", 6, 4, &[6.0]).unwrap();
        let target = plated
            .stitches
            .iter_mut()
            .find(|st| st.course == 2 && st.kind == LoopKind::Knit)
            .unwrap();
        target.carrier_ids = vec![CarrierId("A".into()), CarrierId("B".into())];
        let plated_report = inspect_knit_doc(
            &plated,
            &KnitInspectOptions {
                machines: vec![ayab.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let plated_row = &plated_report.machine_compatibility[0];
        assert!(!plated_row.hardware_compatible);
        assert!(
            plated_row
                .blockers
                .iter()
                .any(|b| b.contains("plated multi-carrier")),
            "expected Brother AYAB plated-stitch blocker, got {:?}",
            plated_row.blockers
        );
        assert!(
            !plated_row
                .advisories
                .iter()
                .any(|a| a.contains("KC-I + MC") || a.contains("Fair Isle")),
            "plated stitch must not emit AYAB Fair Isle advisory: {:?}",
            plated_row.advisories
        );

        // Kniterate KCode also accepts only one carrier per pass, so plated swatches surface a
        // Knitout-only KCode advisory up front rather than surprising the operator at export time.
        let kniterate = MachineProfile::kniterate_7e();
        let mut kn_plated =
            crate::knit::draft_calibration_swatch(&kniterate, "synthetic-main", 6, 4, &[7.0])
                .unwrap();
        let kn_target = kn_plated
            .stitches
            .iter_mut()
            .find(|st| st.course == 2 && st.kind == LoopKind::Knit)
            .unwrap();
        kn_target.carrier_ids = vec![CarrierId("1".into()), CarrierId("2".into())];
        let kn_report = inspect_knit_doc(
            &kn_plated,
            &KnitInspectOptions {
                machines: vec![kniterate.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let kn_row = &kn_report.machine_compatibility[0];
        assert!(
            kn_row.hardware_compatible,
            "Kniterate Knitout compilation remains valid for plated stitches: {:?}",
            kn_row.blockers
        );
        assert!(
            kn_row
                .advisories
                .iter()
                .any(|a| a.contains("Kniterate KCode (.kc)") && a.contains("plated multi-carrier")),
            "expected Kniterate plated KCode advisory, got {:?}",
            kn_row.advisories
        );
    }

    #[test]
    fn inspect_blocks_ayab_tuck_and_slip_and_warns_kniterate_fractional_cam_dials() {
        use super::super::texture::{StitchTexture, TextureZone, apply_stitch_texture};

        // Front-bed waffle_tuck and linen_slip compile to Knitout v2 on Brother KH-930, but
        // Brother AYAB 1-bit PNG only exports stockinette / 2-color Fair Isle knit/decrease ops.
        let kh930 = MachineProfile::brother_kh930_ayab();
        let base =
            crate::knit::draft_calibration_swatch(&kh930, "synthetic-main", 10, 8, &[6.0]).unwrap();
        for (tex, expected_kind) in [
            (StitchTexture::WaffleTuck, "tuck"),
            (StitchTexture::LinenSlip, "slip"),
        ] {
            let mut doc = apply_stitch_texture(&base, &tex, &TextureZone::default(), &kh930)
                .unwrap()
                .doc;
            doc.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;
            let report = inspect_knit_doc(
                &doc,
                &KnitInspectOptions {
                    machines: vec![kh930.id.clone()],
                    ..KnitInspectOptions::default()
                },
            )
            .unwrap();
            let row = &report.machine_compatibility[0];
            assert!(
                !row.hardware_compatible,
                "{expected_kind} must block Brother AYAB compatibility"
            );
            assert!(
                row.blockers
                    .iter()
                    .any(|b| b.contains("Brother AYAB") && b.contains(expected_kind)),
                "expected Brother AYAB blocker naming {expected_kind}, got {:?}",
                row.blockers
            );
        }

        // Kniterate KCode requires whole-number cam dials 0..=15; fractional tenths (7.5) still
        // compile to Knitout v2 cleanly but fall back to backend_export_refusal.json instead of .kc.
        let kniterate = MachineProfile::kniterate_7e();
        let whole =
            crate::knit::draft_calibration_swatch(&kniterate, "synthetic-main", 6, 4, &[7.0])
                .unwrap();
        let whole_report = inspect_knit_doc(
            &whole,
            &KnitInspectOptions {
                machines: vec![kniterate.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        assert!(
            !whole_report.machine_compatibility[0]
                .advisories
                .iter()
                .any(|a| a.contains("fractional cam settings")),
            "whole-number dial 7.0 must not emit fractional KCode advisory: {:?}",
            whole_report.machine_compatibility[0].advisories
        );

        let frac =
            crate::knit::draft_calibration_swatch(&kniterate, "synthetic-main", 6, 4, &[7.5])
                .unwrap();
        let frac_report = inspect_knit_doc(
            &frac,
            &KnitInspectOptions {
                machines: vec![kniterate.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let frac_row = &frac_report.machine_compatibility[0];
        assert!(
            frac_row.hardware_compatible,
            "fractional tenth dial 7.5 remains Knitout-compatible: {:?}",
            frac_row.blockers
        );
        assert!(
            frac_row
                .advisories
                .iter()
                .any(|a| a.contains("Kniterate KCode (.kc)")
                    && a.contains("fractional cam settings")),
            "expected Kniterate fractional cam KCode advisory, got {:?}",
            frac_row.advisories
        );
    }

    #[test]
    fn inspection_blocks_ayab_fair_isle_short_rows_missing_passes_bad_shoulder_and_three_branches()
    {
        use super::super::ir::{CourseDir, ShortRowTurn};
        use super::super::texture::{StitchTexture, TextureZone, apply_stitch_texture};

        let kh930 = MachineProfile::brother_kh930_ayab();
        let base =
            crate::knit::draft_calibration_swatch(&kh930, "synthetic-main", 8, 6, &[6.0]).unwrap();
        let mut fair_isle = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("B".into()),
                secondary_yarn_id: "synthetic-contrast".into(),
                motif_rows: vec!["#.".into(), ".#".into()],
                max_float_stitches: Some(4),
                trap_long_floats: true,
                tile_wales: true,
                tile_courses: true,
            },
            &TextureZone {
                start_course: Some(2),
                end_course: Some(5),
                start_wale: None,
                end_wale: None,
                preserve_selvedge_wales: 0,
            },
            &kh930,
        )
        .unwrap()
        .doc;
        fair_isle.wearer_age_class = WearerAgeClass::Adult;

        // 1) Fair Isle with an adult unanchored short-row turn must block Brother AYAB and omit KC-I + MC advisory.
        let mut fi_short_row = fair_isle.clone();
        fi_short_row.short_row_turns.push(ShortRowTurn {
            course: 3,
            turn_wale: 4,
            dir_after: CourseDir::Minus,
            anchored: false,
        });
        let r1 = inspect_knit_doc(
            &fi_short_row,
            &KnitInspectOptions {
                machines: vec![kh930.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let row1 = &r1.machine_compatibility[0];
        assert!(!row1.hardware_compatible);
        assert!(
            row1.blockers
                .iter()
                .any(|b| b.contains("Fair Isle") && b.contains("short-row")),
            "expected Fair Isle short-row blocker, got {:?}",
            row1.blockers
        );
        assert!(
            !row1.advisories.iter().any(|a| a.contains("KC-I + MC")),
            "blocked Fair Isle short-row doc must not emit KC-I + MC advisory: {:?}",
            row1.advisories
        );

        // 2) Fair Isle with missing doc.passes must block Brother AYAB.
        let mut fi_no_passes = fair_isle.clone();
        fi_no_passes.passes.clear();
        let r2 = inspect_knit_doc(
            &fi_no_passes,
            &KnitInspectOptions {
                machines: vec![kh930.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let row2 = &r2.machine_compatibility[0];
        assert!(!row2.hardware_compatible);
        assert!(
            row2.blockers.iter().any(|b| b.contains("doc.passes")),
            "expected missing doc.passes blocker, got {:?}",
            row2.blockers
        );

        // 3) Malformed shoulder_start_course metadata must block Brother AYAB fail-closed.
        let mut bad_shoulder = fair_isle.clone();
        bad_shoulder
            .metadata
            .insert("shoulder_start_course".into(), "not-a-course".into());
        let r3 = inspect_knit_doc(
            &bad_shoulder,
            &KnitInspectOptions {
                machines: vec![kh930.id.clone()],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let row3 = &r3.machine_compatibility[0];
        assert!(!row3.hardware_compatible);
        assert!(
            row3.blockers
                .iter()
                .any(|b| b.contains("shoulder_start_course")),
            "expected malformed shoulder_start_course blocker, got {:?}",
            row3.blockers
        );

        // 4) 3+ upper branches (upper_branch_carriers) must block Brother AYAB explicitly.
        let mut three_branches = base;
        three_branches
            .metadata
            .insert("upper_branch_carriers".into(), "A,B,A".into());
        let r4 = inspect_knit_doc(
            &three_branches,
            &KnitInspectOptions {
                machines: vec![kh930.id],
                ..KnitInspectOptions::default()
            },
        )
        .unwrap();
        let row4 = &r4.machine_compatibility[0];
        assert!(!row4.hardware_compatible);
        assert!(
            row4.blockers
                .iter()
                .any(|b| b.contains("upper_branch_carriers")),
            "expected upper_branch_carriers blocker, got {:?}",
            row4.blockers
        );
    }
}
