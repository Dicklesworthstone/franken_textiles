//! Pathway 1 measured knitting drafters (`FTX-K05`):
//! - Hard-capped stepped calibration swatch generator (`CalibrationSwatchOnly`),
//! - Measured flat panel drafter (ribbed hem, side taper, armholes, separate shoulders and held neck),
//! - Top-down shaped torso tube drafter with half-gauge tubular collar and hem rib.
//!
//! All drafters report exact per-section mm quantization residuals honestly.

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::ir::{
    Bed, CableGroup, CamStitchSetting, CarrierId, CourseDir, GaugeSpec, KNIT_SCHEMA, KnitDoc,
    KnitPass, LoopKind, ParentRef, ShortRowTurn, SplitDestination, StitchNode, YarnRun,
};
use super::profile::{CalibrationSwatchCaps, MachineBackendKind, MachineProfile, WearerAgeClass};

/// Hard upper bound on drafted courses to prevent unbounded allocation on extreme dimensions.
const MAX_DRAFT_COURSES: u32 = 5_000;

/// Stitch pattern used for knitted rib borders (hem, cuff, and collar).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RibKind {
    /// Classic 1x1 rib alternating front and back beds every wale (default).
    #[default]
    #[serde(rename = "rib_1x1", alias = "rib1x1")]
    Rib1x1,
    /// 2x2 rib alternating 2-wale front/back blocks.
    #[serde(rename = "rib_2x2", alias = "rib2x2")]
    Rib2x2,
    /// Garter border alternating knit and purl rows every course.
    Garter,
    /// Seed / moss border alternating front and back beds in a 1x1 checkerboard.
    Seed,
}

impl RibKind {
    /// Canonical lowercase identifier for metadata and reporting.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rib1x1 => "rib_1x1",
            Self::Rib2x2 => "rib_2x2",
            Self::Garter => "garter",
            Self::Seed => "seed",
        }
    }

    /// True if a stitch at logical `(wale, course_in_rib)` sits on the opposite bed
    /// from its home bed (purl face on a flat front-bed panel, or opposite-bed purl wale
    /// on a half-gauge tubular side).
    #[must_use]
    pub const fn is_opposite_bed(self, wale: i32, course_in_rib: u32) -> bool {
        match self {
            Self::Rib1x1 => wale.rem_euclid(2) != 0,
            Self::Rib2x2 => wale.rem_euclid(4) >= 2,
            Self::Garter => course_in_rib % 2 == 1,
            Self::Seed => (wale.rem_euclid(2) as u32 + course_in_rib) % 2 == 1,
        }
    }

    /// Parse a CLI or user string (`"rib_1x1"`/`"1x1"`, `"rib_2x2"`/`"2x2"`, `"garter"`, `"seed"`).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] for unrecognized rib kind names.
    pub fn parse(raw: &str) -> Result<Self, Refusal> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rib_1x1" | "1x1" => Ok(Self::Rib1x1),
            "rib_2x2" | "2x2" => Ok(Self::Rib2x2),
            "garter" => Ok(Self::Garter),
            "seed" | "moss" => Ok(Self::Seed),
            other => Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unknown rib kind '{other}' (expected rib_1x1, rib_2x2, garter, or seed)"),
            )),
        }
    }
}

pub(crate) fn is_default_rib(kind: &RibKind) -> bool {
    *kind == RibKind::Rib1x1
}

pub(crate) fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

/// Parameters for drafting a measured fully-fashioned flat knitted panel (front/back bodice or sleeve).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParametricPanelSpec {
    /// Panel name (e.g. `"toddler_sweater_front"`).
    pub name: String,
    /// Required wearer age class (non-defaulting).
    pub wearer_age_class: WearerAgeClass,
    /// Target finished hem width (including wearing ease), in mm.
    pub hem_width_mm: f64,
    /// Target finished chest/upper width (including wearing ease), in mm.
    pub chest_width_mm: f64,
    /// Target total panel length from hem to shoulder, in mm.
    pub length_mm: f64,
    /// Armhole height from underarm bind-off to shoulder, in mm (`0.0` for simple rectangle).
    pub armhole_depth_mm: f64,
    /// Armhole total width reduction across both sides combined, in mm (`>= 0`).
    pub armhole_inset_total_mm: f64,
    /// Width of the held center neckline, in mm (`0.0` for a closed straight top).
    pub neck_width_mm: f64,
    /// Neck drop below the shoulder line, in mm (`0.0` for a closed straight top).
    pub neck_depth_mm: f64,
    /// Number of 1x1 rib courses at the bottom hem (`0` for plain stockinette).
    pub rib_hem_courses: u32,
    /// Dimensionless stitch cam setting for main jersey body.
    pub cam_setting: f64,
    /// Catalog yarn identifier.
    pub yarn_id: String,
    /// Primary yarn carrier. An open neckline uses a second available carrier for the other
    /// shoulder, recorded in the drafted yarn runs and construction instructions.
    pub carrier_id: CarrierId,
    /// True if panel design includes a hood/neck drawstring (refused for child garments).
    #[serde(default)]
    pub has_hood_or_neck_drawstring: bool,
}

/// Parameters for a top-down shaped torso tube. Sleeve branches are not drafted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaglanPulloverSpec {
    /// Garment name.
    pub name: String,
    /// Required wearer age class (non-defaulting).
    pub wearer_age_class: WearerAgeClass,
    /// Neck opening circumference (finished, including ease), in mm.
    pub neck_girth_mm: f64,
    /// Finished chest circumference (including wearing ease), in mm.
    pub chest_girth_mm: f64,
    /// Raglan yoke vertical depth (collar to underarm), in mm.
    pub yoke_depth_mm: f64,
    /// Torso length below underarm to hem, in mm.
    pub body_length_below_arm_mm: f64,
    /// Collar rib course count. Ribbed tubes use interleaved half-gauge needles.
    pub collar_rib_courses: u32,
    /// Bottom hem rib course count, before the terminal bind-off pass.
    pub hem_rib_courses: u32,
    /// Rib border stitch pattern used for collar, hem, and cuffs (`rib_1x1` by default).
    #[serde(default, skip_serializing_if = "is_default_rib")]
    pub rib_kind: RibKind,
    /// Optional infant-safe tuck-anchored back-neck short-row pairs raising the back neckline
    /// relative to the front (`0` = level circular neck). Each pair plus its rejoin adds
    /// `2 * pairs + 2` back-bed courses.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub back_neck_short_row_pairs: u32,
    /// Dimensionless cam stitch setting.
    pub cam_setting: f64,
    /// Catalog yarn identifier.
    pub yarn_id: String,
    /// Active yarn carrier identifier.
    pub carrier_id: CarrierId,
    /// True if hood/neck drawstring is present.
    #[serde(default)]
    pub has_hood_or_neck_drawstring: bool,
}

/// A symmetric bottom-up pullover built from three independently fed tubes, joined
/// on both beds before the yoke narrows to the neck. Measurements include ease.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchedPulloverSpec {
    /// Neck, torso, yoke, rib, yarn, and body carrier settings.
    pub torso: RaglanPulloverSpec,
    /// Finished circumference of each wrist cuff, in mm.
    pub sleeve_cuff_girth_mm: f64,
    /// Finished circumference of each upper arm at the underarm, in mm.
    pub sleeve_upper_arm_girth_mm: f64,
    /// Sleeve length below the underarm, excluding cuff rib, in mm.
    pub sleeve_length_mm: f64,
    /// 1x1 rib courses at each wrist before sleeve shaping.
    pub cuff_rib_courses: u32,
    /// Separate yarn supply for the left sleeve, continued through the joined yoke.
    pub left_sleeve_carrier: CarrierId,
    /// Separate yarn supply for the right sleeve, removed after the underarm join.
    pub right_sleeve_carrier: CarrierId,
}

/// Drafts a hard-capped stepped calibration swatch (`WearerAgeClass::CalibrationSwatchOnly`)
/// stepping across `cam_settings` zones so the operator can wash, block, and measure real gauge & drift.
///
/// # Errors
/// [`RefusalCode::OutOfRange`] or [`RefusalCode::MaterialProcessHazard`] if caps are exceeded.
pub fn draft_calibration_swatch(
    profile: &MachineProfile,
    yarn_id: &str,
    needles: u32,
    courses_per_zone: u32,
    cam_settings: &[f64],
) -> Result<KnitDoc, Refusal> {
    profile.validate()?;
    if yarn_id.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "calibration swatch requires a non-empty yarn_id",
        ));
    }
    if cam_settings.is_empty() || courses_per_zone == 0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "calibration swatch requires at least one cam_setting zone and courses_per_zone >= 1",
        ));
    }
    let total_courses = courses_per_zone
        .checked_mul(u32::try_from(cam_settings.len()).unwrap_or(u32::MAX))
        .and_then(|c| c.checked_add(2)) // cast-on + bind-off
        .ok_or_else(|| Refusal::new(RefusalCode::OutOfRange, "swatch course count overflow"))?;
    if !(4..=CalibrationSwatchCaps::MAX_NEEDLES).contains(&needles)
        || needles > profile.needle_count
    {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "calibration swatch width {needles} must be in 4..={}",
                CalibrationSwatchCaps::MAX_NEEDLES.min(profile.needle_count)
            ),
        ));
    }
    if total_courses > CalibrationSwatchCaps::MAX_COURSES {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "calibration swatch total courses {total_courses} exceeds hard cap {}",
                CalibrationSwatchCaps::MAX_COURSES
            ),
        ));
    }
    for &s in cam_settings {
        Refusal::finite("cam_setting", s)?;
        if s < profile.cam_setting_range[0] || s > profile.cam_setting_range[1] {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "swatch cam setting {s} outside machine profile range {:?}",
                    profile.cam_setting_range
                ),
            ));
        }
    }

    let carrier = profile.carrier_ids[0].clone();
    let est_loop_mm = 2.6 * profile.needle_pitch_mm;
    let total_yarn_m = f64::from(needles) * f64::from(total_courses) * est_loop_mm / 1000.0;
    if total_yarn_m > CalibrationSwatchCaps::MAX_YARN_M {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "calibration swatch yarn estimate {total_yarn_m:.2} m exceeds hard cap {} m",
                CalibrationSwatchCaps::MAX_YARN_M
            ),
        ));
    }

    let mut stitches = Vec::with_capacity((needles as usize) * (total_courses as usize));
    let mut prev_row: Vec<u32> = Vec::with_capacity(needles as usize);
    let mut next_id = 0u32;

    // Course 0: Cast-on
    for w in 0..needles {
        stitches.push(StitchNode {
            id: next_id,
            course: 0,
            wale: w as i32,
            bed: Bed::Front,
            kind: LoopKind::CastOn,
            parents: vec![],
            split_to: None,
            carrier_ids: vec![carrier.clone()],
            yarn_id: yarn_id.to_string(),
            cam_stitch_setting: CamStitchSetting {
                setting: cam_settings[0],
                machine_family: profile.id.clone(),
            },
            yarn_length_mm: Some(est_loop_mm),
        });
        prev_row.push(next_id);
        next_id += 1;
    }

    // Stepped cam-setting stockinette zones
    let mut course_idx = 1u32;
    for &setting in cam_settings {
        for _ in 0..courses_per_zone {
            let mut cur_row = Vec::with_capacity(needles as usize);
            for w in 0..needles {
                let pid = prev_row[w as usize];
                stitches.push(StitchNode {
                    id: next_id,
                    course: course_idx,
                    wale: w as i32,
                    bed: Bed::Front,
                    kind: LoopKind::Knit,
                    parents: vec![ParentRef {
                        stitch_id: pid,
                        stack_pos: 0,
                    }],
                    split_to: None,
                    carrier_ids: vec![carrier.clone()],
                    yarn_id: yarn_id.to_string(),
                    cam_stitch_setting: CamStitchSetting {
                        setting,
                        machine_family: profile.id.clone(),
                    },
                    yarn_length_mm: Some(est_loop_mm),
                });
                cur_row.push(next_id);
                next_id += 1;
            }
            prev_row = cur_row;
            course_idx += 1;
        }
    }

    // Keep the final course on the needles for an explicit manual bind-off. An automatic
    // chain bind-off needs transfers, which unqualified calibration swatches forbid.
    for w in 0..needles {
        let pid = prev_row[w as usize];
        stitches.push(StitchNode {
            id: next_id,
            course: course_idx,
            wale: w as i32,
            bed: Bed::Front,
            kind: LoopKind::Knit,
            parents: vec![ParentRef {
                stitch_id: pid,
                stack_pos: 0,
            }],
            split_to: None,
            carrier_ids: vec![carrier.clone()],
            yarn_id: yarn_id.to_string(),
            cam_stitch_setting: CamStitchSetting {
                setting: *cam_settings.last().unwrap(),
                machine_family: profile.id.clone(),
            },
            yarn_length_mm: Some(est_loop_mm),
        });
        next_id += 1;
    }

    let mut metadata = BTreeMap::new();
    metadata.insert("calibration_swatch_only".to_string(), "true".to_string());
    metadata.insert("completion".to_string(), "manual_bind_off".to_string());
    metadata.insert(
        "max_speed_fraction".to_string(),
        format!("{:.2}", CalibrationSwatchCaps::MAX_SPEED_FRACTION),
    );
    metadata.insert(
        "max_takedown_fraction".to_string(),
        format!("{:.2}", CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION),
    );
    metadata.insert(
        "cam_zones".to_string(),
        cam_settings
            .iter()
            .map(|s| format!("{s:.2}"))
            .collect::<Vec<_>>()
            .join(","),
    );

    let doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: format!("calibration_swatch_{}", profile.id),
        wearer_age_class: WearerAgeClass::CalibrationSwatchOnly,
        gauge: GaugeSpec {
            wales_per_100mm: 100.0 / profile.needle_pitch_mm,
            courses_per_100mm: 140.0 / profile.needle_pitch_mm,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: None,
            thickness_mm: None,
            relaxed_after_wash: false,
        },
        stitches,
        passes: Vec::new(),
        short_row_turns: vec![],
        cable_groups: vec![],
        yarn_runs: vec![YarnRun {
            run_id: 0,
            carrier_id: carrier,
            yarn_id: yarn_id.to_string(),
            start_course: 0,
            end_course: course_idx,
            total_yarn_length_m: total_yarn_m,
            cut_tail_mm: Some(15.0),
        }],
        has_hood_or_neck_drawstring: false,
        metadata,
    };
    doc.validate()?;
    Ok(doc)
}

/// Drafts a measured flat panel with hem rib, side taper, armhole decreases, and explicit
/// chain bind-off on automated V-bed / hand-knit profiles (or live top loops for explicit manual
/// flatbed bind-off on manual-carriage Brother AYAB profiles). An open neckline holds its center
/// loops while two separate yarn carriers form the shoulder sections and their independent top
/// finishes. The held neck loops require manual finishing; no anchored short-row construction is
/// claimed.
///
/// # Errors
/// [`RefusalCode::OutOfRange`], [`RefusalCode::NonFinite`], or [`RefusalCode::MaterialProcessHazard`].
pub fn draft_shaped_panel(
    spec: &ParametricPanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<KnitDoc, Refusal> {
    draft_panel_with_shaping(spec, gauge, profile, false)
}

fn draft_panel_with_shaping(
    spec: &ParametricPanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
    connected_increases: bool,
) -> Result<KnitDoc, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    if spec.name.trim().is_empty() || spec.yarn_id.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "panel spec requires non-empty name and yarn_id",
        ));
    }
    CarrierId::new(spec.carrier_id.as_str())?;
    if !profile.carrier_ids.contains(&spec.carrier_id) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "panel carrier '{}' is not available on machine '{}'",
                spec.carrier_id.as_str(),
                profile.id
            ),
        ));
    }
    for (name, val) in [
        ("hem_width_mm", spec.hem_width_mm),
        ("chest_width_mm", spec.chest_width_mm),
        ("length_mm", spec.length_mm),
        ("armhole_depth_mm", spec.armhole_depth_mm),
        ("armhole_inset_total_mm", spec.armhole_inset_total_mm),
        ("neck_width_mm", spec.neck_width_mm),
        ("neck_depth_mm", spec.neck_depth_mm),
        ("cam_setting", spec.cam_setting),
    ] {
        Refusal::finite(name, val)?;
    }
    if spec.hem_width_mm <= 0.0 || spec.chest_width_mm <= 0.0 || spec.length_mm <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "panel widths and length must be positive",
        ));
    }
    if spec.armhole_inset_total_mm < 0.0 || spec.neck_width_mm < 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "armhole_inset_total_mm and neck_width_mm cannot be negative",
        ));
    }
    if spec.cam_setting < profile.cam_setting_range[0]
        || spec.cam_setting > profile.cam_setting_range[1]
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "panel cam setting {} outside machine profile range {:?}",
                spec.cam_setting, profile.cam_setting_range
            ),
        ));
    }
    if spec.armhole_depth_mm < 0.0
        || spec.armhole_depth_mm >= spec.length_mm
        || spec.neck_depth_mm < 0.0
        || spec.neck_depth_mm > spec.armhole_depth_mm.max(spec.length_mm * 0.4)
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "armhole_depth_mm or neck_depth_mm is inconsistent with panel length",
        ));
    }

    let wale_pitch = gauge.blocked_wale_pitch_mm();
    let course_height = gauge.blocked_course_height_mm();

    let max_needles_f64 = f64::from(profile.needle_count);
    for (label, mm) in [
        ("hem_width_mm", spec.hem_width_mm),
        ("chest_width_mm", spec.chest_width_mm),
    ] {
        let est = (mm / wale_pitch).round();
        if !est.is_finite() || est > max_needles_f64 + 2.0 {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "panel {label} ({mm:.1} mm, ~{est:.0} needles) exceeds machine '{}' limit {}",
                    profile.id, profile.needle_count
                ),
            ));
        }
    }

    // Round stitch counts to even integers for symmetric shaping around center 0
    let round_even = |mm: f64| -> i32 {
        let raw = (mm / wale_pitch).round().max(4.0) as i32;
        if raw % 2 == 0 { raw } else { raw + 1 }
    };
    let hem_wales = round_even(spec.hem_width_mm);
    let chest_wales = round_even(spec.chest_width_mm);
    let max_wales = hem_wales.max(chest_wales) as u32;
    if max_wales > profile.needle_count {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "panel requires {max_wales} needles but machine '{}' has only {}",
                profile.id, profile.needle_count
            ),
        ));
    }

    let total_courses_f64 = (spec.length_mm / course_height).round();
    if !total_courses_f64.is_finite() || total_courses_f64 > f64::from(MAX_DRAFT_COURSES) {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "panel length {:.1} mm ({total_courses_f64:.0} courses) exceeds course cap {MAX_DRAFT_COURSES}",
                spec.length_mm
            ),
        ));
    }
    let total_courses = total_courses_f64.max(6.0) as u32;
    if spec.rib_hem_courses.saturating_add(2) > total_courses {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "rib_hem_courses ({}) leaves insufficient body courses for panel length ({total_courses} courses)",
                spec.rib_hem_courses
            ),
        ));
    }
    let armhole_courses = (spec.armhole_depth_mm / course_height).round() as u32;
    // Finish width shaping before the terminal chain, so every bind-off starts with its own loop.
    let last_body_course = total_courses - 1;
    let armhole_start = last_body_course
        .saturating_sub(armhole_courses)
        .max(spec.rib_hem_courses + 1);
    if spec.armhole_inset_total_mm >= spec.chest_width_mm {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "armhole_inset_total_mm must be strictly smaller than chest_width_mm",
        ));
    }
    let armhole_inset_per_side = ((spec.armhole_inset_total_mm * 0.5) / wale_pitch)
        .round()
        .max(0.0) as i32;
    let min_shoulder_half = chest_wales / 2 - armhole_inset_per_side;
    if min_shoulder_half < 2 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "armhole_inset_total_mm ({:.1} mm) leaves fewer than 4 shoulder stitches at chest width {:.1} mm",
                spec.armhole_inset_total_mm, spec.chest_width_mm
            ),
        ));
    }
    if (spec.neck_width_mm > 0.0) != (spec.neck_depth_mm > 0.0) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "an open panel neckline requires both positive neck_width_mm and neck_depth_mm",
        ));
    }
    let neck_courses = (spec.neck_depth_mm / course_height).round() as u32;
    // The real terminal bind-off is a formed course. Stop the center neck_courses below
    // it, so the two shoulders receive exactly the requested quantized additional height.
    let neck_start = total_courses.saturating_sub(neck_courses) + 1;
    if spec.neck_depth_mm > 0.0 && (neck_courses == 0 || neck_start <= spec.rib_hem_courses + 1) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "neck drop must span at least one course and leave body fabric above the hem rib",
        ));
    }
    let neck_half = if neck_courses > 0 {
        let half = ((spec.neck_width_mm * 0.5) / wale_pitch).round() as i32;
        if half < 1 || half >= min_shoulder_half {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "neck opening must fit strictly inside the remaining shoulder span",
            ));
        }
        half
    } else {
        0
    };
    let shoulder_carrier = if neck_courses > 0 {
        Some(
            profile
                .carrier_ids
                .iter()
                .find(|carrier| **carrier != spec.carrier_id)
                .cloned()
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        "separate shoulders require a second yarn carrier to avoid a float across the neckline",
                    )
                    .repair("use a profile with two carriers or draft a closed straight top")
                })?,
        )
    } else {
        None
    };
    let primary_on_left = neck_start.is_multiple_of(2);
    if spec.rib_hem_courses > 0 && !profile.has_back_bed {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "a ribbed panel requires independently controlled front and back beds",
        )
        .repair("use a double-bed machine or request zero rib_hem_courses"));
    }
    if armhole_inset_per_side > 0 && (armhole_courses == 0 || armhole_start >= last_body_course) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "panel has no knitted courses available for the requested armhole decrease",
        )
        .repair("increase the panel or armhole depth, or reduce the rib course count"));
    }

    let manual_brother_ayab = profile.backend_kind == MachineBackendKind::BrotherAyab
        && !profile.automated_carriage_control;
    let est_loop_mm = 2.6 * wale_pitch;
    let mut stitches = Vec::new();
    let mut held_neck_stitches = Vec::new();
    let mut prev_map: BTreeMap<i32, u32> = BTreeMap::new();
    let mut next_id = 0u32;

    let linear_half_wales_at = |c: u32| -> i32 {
        let c = c.min(last_body_course);
        if c <= spec.rib_hem_courses {
            hem_wales / 2
        } else if c < armhole_start {
            let span = armhole_start - spec.rib_hem_courses;
            let elapsed = c - spec.rib_hem_courses;
            let growth = (chest_wales - hem_wales) / 2;
            let ideal = |row| {
                let t = f64::from(row) / f64::from(span);
                let w = f64::from(hem_wales) + t * f64::from(chest_wales - hem_wales);
                (w * 0.5).round() as i32
            };
            if connected_increases && growth > 0 && growth as u32 <= span / 2 {
                // Preserve the taper, delaying an early increase by at most one course
                // so the first split source is a plain course above the cast-on/rib.
                ideal(elapsed).min(hem_wales / 2 + (elapsed / 2) as i32)
            } else if connected_increases && growth > 0 && growth as u32 <= span {
                // A steep taper needs some cast-ons. Group pairs of shaping courses
                // so the inside new wale can split and additional wales can cast on.
                // The edge moves by at most one wale from the rounded linear taper.
                ideal(elapsed - elapsed % 2)
            } else {
                ideal(elapsed)
            }
        } else {
            let span = (last_body_course - armhole_start).max(1) as f64;
            let t = (f64::from(c - armhole_start) / span).min(1.0);
            let dec = (t * f64::from(armhole_inset_per_side)).round() as i32;
            chest_wales / 2 - dec
        }
    };

    // When connected split increases are requested, preserve byte-exact linear shaping whenever
    // the linear schedule already lands on admissible courses (at most +1 wale per side, at least
    // 2 courses apart, strictly after an established stockinette course). Otherwise reschedule
    // the widening steps onto admissible courses when capacity permits.
    let mut rescheduled_increase_courses: Option<Vec<u32>> = None;
    if connected_increases && chest_wales > hem_wales {
        let first_admissible = spec.rib_hem_courses.saturating_add(2);
        let mut linear_admissible = true;
        let mut prev_inc_course: Option<u32> = None;
        for c in 1..=last_body_course {
            let diff = linear_half_wales_at(c) - linear_half_wales_at(c - 1);
            if diff > 0 {
                if diff > 1
                    || c < first_admissible
                    || (neck_courses > 0 && c >= neck_start)
                    || prev_inc_course.is_some_and(|prev| c < prev.saturating_add(2))
                {
                    linear_admissible = false;
                    break;
                }
                prev_inc_course = Some(c);
            }
        }
        if !linear_admissible {
            let delta_half = (chest_wales - hem_wales) / 2;
            let mut last_admissible = armhole_start.min(last_body_course);
            if neck_courses > 0 {
                last_admissible = last_admissible.min(neck_start.saturating_sub(1));
            }
            let max_connected_steps = if last_admissible >= first_admissible {
                ((last_admissible - first_admissible) / 2 + 1) as i32
            } else {
                0
            };
            if delta_half > 0 && delta_half <= max_connected_steps {
                let courses = if delta_half == 1 {
                    vec![first_admissible + (last_admissible - first_admissible) / 2]
                } else {
                    let avail = u64::from(last_admissible - first_admissible);
                    let intervals = (delta_half - 1) as u64;
                    let excess = avail - 2 * intervals;
                    (0..delta_half as u64)
                        .map(|k| first_admissible + (2 * k + (k * excess) / intervals) as u32)
                        .collect()
                };
                rescheduled_increase_courses = Some(courses);
            }
        }
    }

    let half_wales_at = |c: u32| -> i32 {
        let c = c.min(last_body_course);
        if let Some(ref inc_courses) = rescheduled_increase_courses
            && c < armhole_start
        {
            if c <= spec.rib_hem_courses {
                hem_wales / 2
            } else {
                hem_wales / 2 + inc_courses.partition_point(|&ic| ic <= c) as i32
            }
        } else {
            linear_half_wales_at(c)
        }
    };

    for c in 0..=total_courses {
        let half = half_wales_at(c);
        let left = -half;
        let right = half - 1;
        let mut cur_map = BTreeMap::new();
        let is_rib = c > 0 && c <= spec.rib_hem_courses;
        let separate_shoulders = neck_courses > 0 && c >= neck_start;
        if separate_shoulders && half <= neck_half {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "neck opening leaves no shoulder stitches at the requested shaping course",
            ));
        }
        if neck_courses > 0 && c == neck_start {
            held_neck_stitches.extend(prev_map.range(-neck_half..neck_half).map(|(_, &id)| id));
        }
        let wales = if separate_shoulders {
            // Both shoulders begin at their outer edge and then alternate independently.
            let mut left_wales: Vec<i32> = (left..-neck_half).collect();
            let mut right_wales: Vec<i32> = (neck_half..=right).collect();
            if (c - neck_start).is_multiple_of(2) {
                right_wales.reverse();
            } else {
                left_wales.reverse();
            }
            left_wales.extend(right_wales);
            left_wales
        } else {
            let mut wales: Vec<i32> = (left..=right).collect();
            if !c.is_multiple_of(2) {
                wales.reverse();
            }
            wales
        };
        let mut bind_chains = BTreeMap::new();

        for w in wales {
            let carrier = if separate_shoulders && ((w < 0) != primary_on_left) {
                shoulder_carrier
                    .as_ref()
                    .expect("open neck has second carrier")
            } else {
                &spec.carrier_id
            };
            let bed = if is_rib && (w.rem_euclid(2) == 1) {
                Bed::Back
            } else {
                Bed::Front
            };
            let mut parents = Vec::new();
            if let Some(&pid) = prev_map.get(&w) {
                append_parent(&mut parents, pid, profile)?;
            }
            // Every disappearing edge loop belongs to the retained edge's decrease. Never
            // lose a loop when a coarse course removes more than one needle on either side.
            if w == left {
                for (_, &pid) in prev_map.range(..left) {
                    append_parent(&mut parents, pid, profile)?;
                }
            } else if w == right {
                for (&old_wale, &pid) in prev_map.iter().rev() {
                    if old_wale <= right {
                        break;
                    }
                    append_parent(&mut parents, pid, profile)?;
                }
            }
            let kind = if c == total_courses && !manual_brother_ayab {
                if let Some(&pid) = bind_chains.get(carrier) {
                    append_parent(&mut parents, pid, profile)?;
                }
                bind_chains.insert(carrier.clone(), next_id);
                LoopKind::BindOff
            } else if parents.is_empty() {
                // Edge widening casts on a new loop; it must not consume a neighbor's loop
                // already used by that neighbor in this course.
                LoopKind::CastOn
            } else if parents.len() >= 2 {
                LoopKind::Decrease
            } else if bed == Bed::Back {
                LoopKind::Purl
            } else {
                LoopKind::Knit
            };
            stitches.push(StitchNode {
                id: next_id,
                course: c,
                wale: w,
                bed,
                kind,
                parents,
                split_to: None,
                carrier_ids: vec![carrier.clone()],
                yarn_id: spec.yarn_id.clone(),
                cam_stitch_setting: CamStitchSetting {
                    setting: spec.cam_setting,
                    machine_family: profile.id.clone(),
                },
                yarn_length_mm: Some(est_loop_mm),
            });
            cur_map.insert(w, next_id);
            next_id += 1;
        }
        prev_map = cur_map;
    }

    let hem_residual_mm = f64::from(hem_wales) * wale_pitch - spec.hem_width_mm;
    let chest_residual_mm = f64::from(chest_wales) * wale_pitch - spec.chest_width_mm;
    let length_residual_mm = f64::from(total_courses) * course_height - spec.length_mm;

    let mut metadata = BTreeMap::new();
    metadata.insert(
        "pathway".to_string(),
        "measured_fully_fashioned_panel".to_string(),
    );
    if manual_brother_ayab {
        metadata.insert(
            "bind_off_mode".to_string(),
            "manual_flatbed_bind_off".to_string(),
        );
    }
    if rescheduled_increase_courses.is_some() {
        metadata.insert(
            "connected_increase_schedule".to_string(),
            "rescheduled_admissible_courses".to_string(),
        );
    }
    metadata.insert(
        "hem_width_residual_mm".to_string(),
        format!("{hem_residual_mm:+.2}"),
    );
    metadata.insert(
        "chest_width_residual_mm".to_string(),
        format!("{chest_residual_mm:+.2}"),
    );
    metadata.insert(
        "length_residual_mm".to_string(),
        format!("{length_residual_mm:+.2}"),
    );
    for (key, value) in [
        ("hem_stitch_count", hem_wales.to_string()),
        ("chest_stitch_count", chest_wales.to_string()),
        ("formed_course_count", total_courses.to_string()),
        ("source_stitch_count", stitches.len().to_string()),
        (
            "shoulder_stitch_count_at_top",
            (2 * (min_shoulder_half - neck_half)).to_string(),
        ),
    ] {
        metadata.insert(key.to_string(), value);
    }
    for (key, residual) in [
        (
            "armhole_inset_total_residual_mm",
            f64::from(2 * armhole_inset_per_side) * wale_pitch - spec.armhole_inset_total_mm,
        ),
        (
            "neck_width_residual_mm",
            f64::from(2 * neck_half) * wale_pitch - spec.neck_width_mm,
        ),
        (
            "neck_depth_residual_mm",
            f64::from(neck_courses) * course_height - spec.neck_depth_mm,
        ),
    ] {
        metadata.insert(key.to_string(), format!("{residual:+.2}"));
    }
    let primary_count = stitches
        .iter()
        .filter(|stitch| stitch.carrier_ids[0] == spec.carrier_id)
        .count();
    let mut yarn_runs = vec![YarnRun {
        run_id: 0,
        carrier_id: spec.carrier_id.clone(),
        yarn_id: spec.yarn_id.clone(),
        start_course: 0,
        end_course: total_courses,
        total_yarn_length_m: primary_count as f64 * est_loop_mm / 1000.0,
        cut_tail_mm: Some(15.0),
    }];
    if let Some(second) = shoulder_carrier {
        let (left_carrier, right_carrier) = if primary_on_left {
            (&spec.carrier_id, &second)
        } else {
            (&second, &spec.carrier_id)
        };
        metadata.insert("shoulder_start_course".to_string(), neck_start.to_string());
        metadata.insert("left_shoulder_carrier".to_string(), left_carrier.0.clone());
        metadata.insert(
            "right_shoulder_carrier".to_string(),
            right_carrier.0.clone(),
        );
        metadata.insert(
            format!("shoulder_initial_direction_{}", left_carrier.as_str()),
            "plus".to_string(),
        );
        metadata.insert(
            format!("shoulder_initial_direction_{}", right_carrier.as_str()),
            "minus".to_string(),
        );
        let held_ids = held_neck_stitches
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        metadata.insert("held_neck_stitch_ids".to_string(), held_ids.clone());
        metadata.insert(
            "neckline_construction".to_string(),
            "center_loops_held_separate_shoulder_carriers".to_string(),
        );
        metadata.insert(
            "completion".to_string(),
            "manual_neckline_finishing".to_string(),
        );
        let bind_off_note = if manual_brother_ayab {
            "The shoulders end with live loops on the needles for manual flatbed bind-off; secure them and finish the held neckline manually."
        } else {
            "The shoulders have independent bind-off chains; secure their final loops and finish the held neckline manually."
        };
        metadata.insert(
            "manual_finishing".to_string(),
            format!(
                "Neckline stitch IDs [{held_ids}] remain on hold after chart course {}. Work the left/right shoulders with carriers {}/{} using separate supplies of the stated yarn. {bind_off_note} No anchored short-row construction is claimed.",
                neck_start,
                left_carrier.as_str(),
                right_carrier.as_str(),
            ),
        );
        yarn_runs.push(YarnRun {
            run_id: 1,
            carrier_id: second,
            yarn_id: spec.yarn_id.clone(),
            start_course: neck_start,
            end_course: total_courses,
            total_yarn_length_m: (stitches.len() - primary_count) as f64 * est_loop_mm / 1000.0,
            cut_tail_mm: Some(15.0),
        });
    }

    let doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: spec.name.clone(),
        wearer_age_class: spec.wearer_age_class,
        gauge: gauge.clone(),
        stitches,
        passes: Vec::new(),
        short_row_turns: vec![],
        cable_groups: vec![],
        yarn_runs,
        has_hood_or_neck_drawstring: spec.has_hood_or_neck_drawstring,
        metadata,
    };
    doc.validate()?;
    Ok(doc)
}

/// Drafts the same measured panel with connected split increases at widening edges.
///
/// An established edge loop is split in the preceding course: its new loop stays
/// on the original wale and its retained parent moves to the new edge wale. The
/// next course knits both separately. When the linear widening schedule would
/// place an increase before an established plain course, on consecutive courses,
/// or by more than one wale, and every increase still fits on admissible courses
/// (at most one per side every second course after an established stockinette
/// course), those increases are rescheduled and the document records
/// `connected_increase_schedule = "rescheduled_admissible_courses"`. Growth that
/// cannot use an established edge uses a cast-on, counted separately. A panel
/// whose widening exceeds that capacity keeps the splits that have a parent and
/// cast-ons the rest (`connected_splits_and_cast_ons`). When no edge can be
/// split, the construction is `cast_on_increases` and `increase_fallback_reason`
/// records why. A split needs an empty opposing hook during compilation.
///
/// # Errors
/// Propagates ordinary panel and hardware refusals (single-bed or manual-carriage
/// Brother AYAB profiles refuse connected split increases). The compiler checks
/// the resulting graph against the actual machine constraints.
pub fn draft_connected_panel(
    spec: &ParametricPanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<KnitDoc, Refusal> {
    draft_connected_neckline_panel(spec, gauge, profile, 0)
}

/// Drafts a connected-edge panel with optional tuck-anchored shoulder short rows.
/// The shoulder schedule is built first, so the edge splits refer to final stitch
/// identities and leave the held neckline, turn anchors, and pass order intact.
/// Widening that cannot fit on admissible connected-increase courses falls back
/// to cast-on edge increases with the choice recorded in `doc.metadata`.
///
/// # Errors
/// Propagates panel, shoulder and machine-bed capability refusals.
pub fn draft_connected_neckline_panel(
    spec: &ParametricPanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
    shoulder_short_row_pairs: u32,
) -> Result<KnitDoc, Refusal> {
    if !profile.has_back_bed
        || (profile.backend_kind == MachineBackendKind::BrotherAyab
            && !profile.automated_carriage_control)
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "connected panel increases require a second main bed with automated split/racking support (or hand-knit)",
        ));
    }
    let panel = draft_panel_with_shaping(spec, gauge, profile, true)?;
    let mut doc = shape_shoulders(panel, profile, shoulder_short_row_pairs)?;
    let locations: BTreeMap<_, _> = doc
        .stitches
        .iter()
        .enumerate()
        .map(|(index, node)| ((node.course, node.bed, node.wale), index))
        .collect();
    let new_edges: Vec<_> = doc
        .stitches
        .iter()
        .enumerate()
        .filter(|(_, node)| node.course > 0 && node.kind == LoopKind::CastOn)
        .map(|(index, _)| index)
        .collect();
    let mut splits = 0;
    // Visit later courses first: a newly connected wale cannot itself be the
    // established edge for another increase on the very next course.
    for &index in new_edges.iter().rev() {
        let edge = &doc.stitches[index];
        let bed = edge.bed;
        let wale = edge.wale;
        let source_course = edge.course - 1;
        let inward = if wale < 0 { wale + 1 } else { wale - 1 };
        let Some(&source_index) = locations.get(&(source_course, bed, inward)) else {
            continue;
        };
        let source = &doc.stitches[source_index];
        if source_course <= spec.rib_hem_courses
            || !matches!(source.kind, LoopKind::Knit | LoopKind::Purl)
            || source.parents.len() != 1
            || source.split_to.is_some()
        {
            continue;
        }
        splits += 1;
        let retained = source.parents[0];
        doc.stitches[source_index].kind = LoopKind::Increase;
        doc.stitches[source_index].split_to = Some(super::ir::SplitDestination { bed, wale });
        doc.stitches[index].kind = if bed == Bed::Front {
            LoopKind::Knit
        } else {
            LoopKind::Purl
        };
        doc.stitches[index].parents = vec![retained];
    }
    let cast_ons = new_edges.len() - splits;
    let construction = if cast_ons == 0 {
        "connected_split_increases"
    } else if splits == 0 {
        "cast_on_increases"
    } else {
        "connected_splits_and_cast_ons"
    };
    doc.metadata
        .insert("increase_construction".into(), construction.into());
    doc.metadata
        .insert("connected_split_count".into(), splits.to_string());
    doc.metadata
        .insert("cast_on_increase_count".into(), cast_ons.to_string());
    // A total miss still explains itself. Mixed panels keep origin's three
    // construction names and do not pretend every edge was abandoned.
    if splits == 0 && !new_edges.is_empty() {
        doc.metadata.remove("connected_increase_schedule");
        doc.metadata.insert(
            "increase_fallback_reason".to_string(),
            format!(
                "no established stockinette edge could be split; fell back to {cast_ons} cast-on edge increases"
            ),
        );
    }
    doc.validate()?;
    Ok(doc)
}

/// Drafts a top-down shaped body tube with distinct front/back loops and chain bind-off.
/// This tube does not include sleeve openings or a branched raglan garment.
///
/// # Errors
/// [`RefusalCode::OutOfRange`] or [`RefusalCode::MachineStateInfeasible`].
pub fn draft_seamless_raglan_tube(
    spec: &RaglanPulloverSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<KnitDoc, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    if spec.name.trim().is_empty() || spec.yarn_id.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "raglan spec requires non-empty name and yarn_id",
        ));
    }
    CarrierId::new(spec.carrier_id.as_str())?;
    if !profile.carrier_ids.contains(&spec.carrier_id) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "raglan carrier '{}' is not available on machine '{}'",
                spec.carrier_id.as_str(),
                profile.id
            ),
        ));
    }
    if !profile.has_back_bed {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "seamless tubular raglan requires a back bed, which '{}' lacks",
                profile.id
            ),
        ));
    }
    for (name, val) in [
        ("neck_girth_mm", spec.neck_girth_mm),
        ("chest_girth_mm", spec.chest_girth_mm),
        ("yoke_depth_mm", spec.yoke_depth_mm),
        ("body_length_below_arm_mm", spec.body_length_below_arm_mm),
        ("cam_setting", spec.cam_setting),
    ] {
        Refusal::finite(name, val)?;
    }
    if spec.neck_girth_mm <= 0.0
        || spec.chest_girth_mm < spec.neck_girth_mm
        || spec.yoke_depth_mm <= 0.0
        || spec.body_length_below_arm_mm <= 0.0
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "invalid raglan girths or lengths",
        ));
    }
    if spec.cam_setting < profile.cam_setting_range[0]
        || spec.cam_setting > profile.cam_setting_range[1]
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "raglan cam setting {} outside machine profile range {:?}",
                spec.cam_setting, profile.cam_setting_range
            ),
        ));
    }

    let half_gauge = spec.collar_rib_courses != 0 || spec.hem_rib_courses != 0;
    if !half_gauge && spec.rib_kind != RibKind::Rib1x1 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "rib_kind '{}' requires collar_rib_courses > 0 or hem_rib_courses > 0",
                spec.rib_kind.name()
            ),
        )
        .repair("supply collar_rib_courses > 0 or hem_rib_courses > 0, or omit rib_kind"));
    }

    let wale_pitch = gauge.blocked_wale_pitch_mm();
    let course_height = gauge.blocked_course_height_mm();
    let max_tube_st_f64 = f64::from(profile.needle_count) * if half_gauge { 1.0 } else { 2.0 };
    for (label, girth) in [
        ("neck_girth_mm", spec.neck_girth_mm),
        ("chest_girth_mm", spec.chest_girth_mm),
    ] {
        let est = (girth / wale_pitch).round();
        if !est.is_finite() || est > max_tube_st_f64 + 4.0 {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "raglan {label} ({girth:.1} mm, ~{est:.0} stitches) exceeds tubular capacity of machine '{}' ({} needles/bed)",
                    profile.id, profile.needle_count
                ),
            ));
        }
    }
    let round_mult4 = |girth: f64| -> i32 {
        let s = (girth / wale_pitch).round().max(8.0) as i32;
        ((s + 3) / 4) * 4
    };
    let neck_st = round_mult4(spec.neck_girth_mm);
    let chest_st = round_mult4(spec.chest_girth_mm);
    let max_per_bed = (chest_st / 2) as u32;
    let required_span = max_per_bed * if half_gauge { 2 } else { 1 };
    if required_span > profile.needle_count {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "tubular chest requires a {required_span}-needle span (half-gauge: {half_gauge}), exceeding {}",
                profile.needle_count
            ),
        ));
    }

    let yoke_f64 = (spec.yoke_depth_mm / course_height).round();
    let body_f64 = (spec.body_length_below_arm_mm / course_height).round();
    if !yoke_f64.is_finite()
        || !body_f64.is_finite()
        || yoke_f64 > f64::from(MAX_DRAFT_COURSES)
        || body_f64 > f64::from(MAX_DRAFT_COURSES)
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("raglan vertical dimensions exceed course cap {MAX_DRAFT_COURSES}"),
        ));
    }
    let yoke_courses = yoke_f64.max(4.0) as u32;
    let body_courses = body_f64.max(4.0) as u32;
    if spec.hem_rib_courses > body_courses {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "hem rib must fit inside the requested underarm-to-hem body length",
        ));
    }
    let back_neck_courses = back_neck_short_row_courses(spec.back_neck_short_row_pairs)?;
    let total_courses = spec
        .collar_rib_courses
        .checked_add(back_neck_courses)
        .and_then(|c| c.checked_add(yoke_courses))
        .and_then(|c| c.checked_add(body_courses))
        .ok_or_else(|| Refusal::new(RefusalCode::OutOfRange, "raglan course count overflow"))?;
    if total_courses > MAX_DRAFT_COURSES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("raglan total courses {total_courses} exceeds course cap {MAX_DRAFT_COURSES}"),
        ));
    }
    let est_loop_mm = 2.6 * wale_pitch;
    let emit_passes = half_gauge || spec.back_neck_short_row_pairs > 0;
    let effective_wale_pitch_mm = profile.needle_pitch_mm.max(wale_pitch);
    // On half-gauge child tubes, widening the left edge leftward (`left = prev_left - 1`)
    // jumps the Back->Front turnaround from `b(2*prev_left + 1)` to `f(2*(prev_left - 1))`,
    // creating a 2-needle skipped interior float (`2 * effective_wale_pitch_mm`). Whenever that
    // exceeds `profile.child_float_cap_mm` (coarse 7E/hand-knit gauges with pitch > 6.0 mm),
    // keep `left` pinned at `-(chest_st / 4)` so widening grows strictly on the right edge
    // (turnaround span 0, knit/tuck step span <= 1) while staying within the same `required_span`.
    let pin_left_for_child_float = half_gauge
        && spec.wearer_age_class.is_child()
        && 2.0 * effective_wale_pitch_mm > profile.child_float_cap_mm;
    let pinned_left = -((chest_st / 2) / 2);

    let mut stitches = Vec::new();
    let mut passes = Vec::new();
    let mut short_row_turns = Vec::new();
    let mut prev_front: BTreeMap<i32, u32> = BTreeMap::new();
    let mut prev_back: BTreeMap<i32, u32> = BTreeMap::new();
    let mut next_id = 0u32;

    let emit_round = |c: u32,
                      per_bed: i32,
                      rib_course_offset: Option<u32>,
                      bind_off: bool,
                      stitches: &mut Vec<StitchNode>,
                      passes: &mut Vec<KnitPass>,
                      prev_front: &mut BTreeMap<i32, u32>,
                      prev_back: &mut BTreeMap<i32, u32>,
                      next_id: &mut u32|
     -> Result<(), Refusal> {
        let half = per_bed / 2;
        let left = if pin_left_for_child_float {
            pinned_left
        } else {
            -half
        };
        let right = left + per_bed - 1;
        let mut cur_front = BTreeMap::new();
        let mut cur_back = BTreeMap::new();
        let mut bind_chain = None;
        for (home_bed, prev_bed, cur_bed) in [
            (Bed::Front, &*prev_front, &mut cur_front),
            (Bed::Back, &*prev_back, &mut cur_back),
        ] {
            let mut wales: Vec<i32> = (left..=right).collect();
            let direction = if home_bed == Bed::Front {
                CourseDir::Plus
            } else {
                wales.reverse();
                CourseDir::Minus
            };
            let mut pass_ids = Vec::new();
            for w in wales {
                // The two logical tube sides occupy disjoint needle indices. Moving
                // selected loops to the opposite bed forms rib without exchanging
                // the sides or changing their opposite yarn traversal directions.
                let wale = if half_gauge {
                    2 * w + i32::from(home_bed == Bed::Back)
                } else {
                    w
                };
                let bed = if half_gauge
                    && let Some(rib_off) = rib_course_offset
                    && spec.rib_kind.is_opposite_bed(w, rib_off)
                {
                    home_bed.opposite()
                } else {
                    home_bed
                };
                let mut parents = Vec::new();
                if let Some(&pid) = prev_bed.get(&w) {
                    append_parent(&mut parents, pid, profile)?;
                }
                let kind = if bind_off {
                    if let Some(pid) = bind_chain {
                        append_parent(&mut parents, pid, profile)?;
                    }
                    bind_chain = Some(*next_id);
                    LoopKind::BindOff
                } else if parents.is_empty() {
                    LoopKind::CastOn
                } else if bed == Bed::Back {
                    LoopKind::Purl
                } else {
                    LoopKind::Knit
                };
                stitches.push(StitchNode {
                    id: *next_id,
                    course: c,
                    wale,
                    bed,
                    kind,
                    parents,
                    split_to: None,
                    carrier_ids: vec![spec.carrier_id.clone()],
                    yarn_id: spec.yarn_id.clone(),
                    cam_stitch_setting: CamStitchSetting {
                        setting: spec.cam_setting,
                        machine_family: profile.id.clone(),
                    },
                    yarn_length_mm: Some(est_loop_mm),
                });
                pass_ids.push(*next_id);
                cur_bed.insert(w, *next_id);
                *next_id += 1;
            }
            if emit_passes {
                passes.push(KnitPass {
                    direction,
                    stitch_ids: pass_ids,
                });
            }
        }
        *prev_front = cur_front;
        *prev_back = cur_back;
        Ok(())
    };

    for c in 0..=spec.collar_rib_courses {
        let rib_off = (spec.collar_rib_courses > 0).then_some(c);
        emit_round(
            c,
            neck_st / 2,
            rib_off,
            false,
            &mut stitches,
            &mut passes,
            &mut prev_front,
            &mut prev_back,
            &mut next_id,
        )?;
    }

    let pre_short_row_neck_rounds =
        u32::from(spec.collar_rib_courses == 0 && spec.back_neck_short_row_pairs > 0);
    if pre_short_row_neck_rounds > 0 {
        // Knit one plain foundation round off the cast-on tucks before anchoring back-neck
        // short-row tucks so hook tuck depth stays <= 1 on every needle.
        emit_round(
            1,
            neck_st / 2,
            None,
            false,
            &mut stitches,
            &mut passes,
            &mut prev_front,
            &mut prev_back,
            &mut next_id,
        )?;
    }

    if spec.back_neck_short_row_pairs > 0 {
        let mut back_live: BTreeMap<i32, Vec<u32>> =
            prev_back.iter().map(|(&w, &id)| (w, vec![id])).collect();
        push_back_neck_short_rows(
            &mut stitches,
            &mut passes,
            &mut short_row_turns,
            &mut back_live,
            spec.collar_rib_courses + pre_short_row_neck_rounds + 1,
            spec.back_neck_short_row_pairs,
            half_gauge,
            &spec.carrier_id,
            &spec.yarn_id,
            spec.cam_setting,
            est_loop_mm,
            profile,
        )?;
        prev_back = back_live
            .into_iter()
            .map(|(w, stack)| (w, *stack.last().expect("single live loop after rejoin")))
            .collect();
        next_id = u32::try_from(stitches.len()).map_err(|_| {
            Refusal::new(
                RefusalCode::BudgetExceeded,
                "tubular draft exceeds the stitch identity range",
            )
        })?;
    }

    let yoke_base = spec.collar_rib_courses + pre_short_row_neck_rounds + back_neck_courses;
    let remaining_yoke_courses = yoke_courses - pre_short_row_neck_rounds;
    for c in (yoke_base + 1)..=total_courses {
        let per_bed = if c <= yoke_base + remaining_yoke_courses {
            let t = f64::from(c - yoke_base) / f64::from(remaining_yoke_courses);
            let cur = f64::from(neck_st) + t * f64::from(chest_st - neck_st);
            ((cur * 0.5).round() as i32).max(4)
        } else {
            chest_st / 2
        };
        let hem_start = total_courses - spec.hem_rib_courses;
        let rib_off = (c < total_courses && spec.hem_rib_courses > 0 && c >= hem_start)
            .then(|| c - hem_start);
        emit_round(
            c,
            per_bed,
            rib_off,
            c == total_courses,
            &mut stitches,
            &mut passes,
            &mut prev_front,
            &mut prev_back,
            &mut next_id,
        )?;
    }

    let total_yarn_m = stitches.len() as f64 * est_loop_mm / 1000.0;
    let mut metadata = BTreeMap::new();
    metadata.insert(
        "pathway".to_string(),
        "top_down_shaped_torso_tube".to_string(),
    );
    if half_gauge {
        let tube_structure = if spec.rib_kind == RibKind::Rib1x1 {
            "half_gauge_1x1_rib".to_string()
        } else {
            format!("half_gauge_{}", spec.rib_kind.name())
        };
        metadata.insert("tube_structure".to_string(), tube_structure);
        if spec.rib_kind != RibKind::Rib1x1 {
            metadata.insert("rib_kind".to_string(), spec.rib_kind.name().to_string());
        }
        metadata.insert(
            "collar_rib_courses".to_string(),
            spec.collar_rib_courses.to_string(),
        );
        metadata.insert(
            "hem_rib_courses".to_string(),
            spec.hem_rib_courses.to_string(),
        );
        metadata.insert(
            "physical_needle_layout".to_string(),
            "front side: even indices; back side: odd indices; rib alternates beds".to_string(),
        );
    }
    if spec.back_neck_short_row_pairs > 0 {
        metadata.insert(
            "back_neck_short_row_pairs".to_string(),
            spec.back_neck_short_row_pairs.to_string(),
        );
        metadata.insert(
            "back_neck_extra_courses".to_string(),
            back_neck_courses.to_string(),
        );
        metadata.insert(
            "back_neck_raise_mm".to_string(),
            format!("{:.2}", f64::from(back_neck_courses) * course_height),
        );
    }
    metadata.insert(
        "neck_girth_residual_mm".to_string(),
        format!(
            "{:+.2}",
            f64::from(neck_st) * wale_pitch - spec.neck_girth_mm
        ),
    );
    metadata.insert(
        "chest_girth_residual_mm".to_string(),
        format!(
            "{:+.2}",
            f64::from(chest_st) * wale_pitch - spec.chest_girth_mm
        ),
    );

    let doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: spec.name.clone(),
        wearer_age_class: spec.wearer_age_class,
        gauge: gauge.clone(),
        stitches,
        passes,
        short_row_turns,
        cable_groups: vec![],
        yarn_runs: vec![YarnRun {
            run_id: 0,
            carrier_id: spec.carrier_id.clone(),
            yarn_id: spec.yarn_id.clone(),
            start_course: 0,
            end_course: total_courses,
            total_yarn_length_m: total_yarn_m,
            cut_tail_mm: Some(15.0),
        }],
        has_hood_or_neck_drawstring: spec.has_hood_or_neck_drawstring,
        metadata,
    };
    doc.validate()?;
    Ok(doc)
}

pub(crate) struct HalfGaugeRounds<'a> {
    pub(crate) yarn_id: &'a str,
    pub(crate) cam_setting: f64,
    pub(crate) profile: &'a MachineProfile,
    pub(crate) loop_length_mm: f64,
    pub(crate) stitches: Vec<StitchNode>,
    pub(crate) passes: Vec<KnitPass>,
}

/// Connect new half-gauge edge wales to this branch's established loops. The
/// source split forms its new loop in place and retains the old parent for the
/// new edge in the next round. Only the branch's first round may cast on.
pub(crate) fn connect_half_gauge_increases(
    stitches: &mut [StitchNode],
    carrier: &CarrierId,
    cast_on_course: u32,
    first_plain_course: u32,
    last_plain_course: u32,
) -> Result<usize, Refusal> {
    let locations: BTreeMap<_, _> = stitches
        .iter()
        .enumerate()
        .map(|(index, node)| ((node.course, node.bed, node.wale), index))
        .collect();
    let mut edges: Vec<_> = stitches
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            node.carrier_ids.as_slice() == std::slice::from_ref(carrier)
                && node.course != cast_on_course
                && node.kind == LoopKind::CastOn
        })
        .map(|(index, node)| ((node.course, node.wale, node.bed), index))
        .collect();
    edges.sort_unstable();
    for &(_, index) in &edges {
        let edge = &stitches[index];
        let (course, bed, wale) = (edge.course, edge.bed, edge.wale);
        let refusal = || {
            Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "connected increase for carrier {} at course {course}, wale {wale} requires one established plain half-gauge edge",
                    carrier.as_str(),
                ),
            )
            .repair("leave one plain round after cast-on or rib and lengthen the shaping interval so each edge grows by at most one logical wale per round")
        };
        if course <= first_plain_course || course > last_plain_course {
            return Err(refusal());
        }
        let adjacent: Vec<_> = [wale.checked_sub(2), wale.checked_add(2)]
            .into_iter()
            .flatten()
            .filter_map(|neighbor| locations.get(&(course - 1, bed, neighbor)).copied())
            // Neighboring independently fed tubes can meet across this gap.
            // Their loops must not become a sleeve or leg increase's parent.
            .filter(|&candidate| stitches[candidate].carrier_ids == edge.carrier_ids)
            .collect();
        if adjacent.len() != 1 {
            return Err(refusal());
        }
        let source_index = adjacent[0];
        let source = &stitches[source_index];
        if !matches!(source.kind, LoopKind::Knit | LoopKind::Purl)
            || source.parents.len() != 1
            || source.split_to.is_some()
            || source.yarn_id != edge.yarn_id
        {
            return Err(refusal());
        }
        let retained = source.parents[0];
        stitches[source_index].kind = LoopKind::Increase;
        stitches[source_index].split_to = Some(SplitDestination { bed, wale });
        stitches[index].kind = if bed == Bed::Front {
            LoopKind::Knit
        } else {
            LoopKind::Purl
        };
        stitches[index].parents = vec![retained];
    }
    Ok(edges.len())
}

fn back_neck_short_row_courses(pairs: u32) -> Result<u32, Refusal> {
    if pairs == 0 {
        return Ok(0);
    }
    pairs
        .checked_mul(2)
        .and_then(|c| c.checked_add(2))
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::OutOfRange,
                "back_neck_short_row_pairs course count overflow",
            )
        })
}

/// Append `pairs` tuck-anchored back-neck short-row wedges plus 2 full back-bed rejoin passes
/// (`2 * pairs + 2` courses total) raising the center back neckline relative to the front bed.
///
/// Every turn tucks onto a live hook (`max_tuck_stack = 1`, `max_loops_per_hook = 2`,
/// `anchored = true`), every consecutive stitch steps by exactly one logical wale (zero gap
/// floats), and both rejoin passes knit off all anchors and return the carrier to the left edge
/// with `CourseDir::Plus` ready for the next full tube round.
#[allow(clippy::too_many_arguments)]
fn push_back_neck_short_rows(
    stitches: &mut Vec<StitchNode>,
    passes: &mut Vec<KnitPass>,
    short_row_turns: &mut Vec<ShortRowTurn>,
    back_live: &mut BTreeMap<i32, Vec<u32>>,
    start_course: u32,
    pairs: u32,
    half_gauge: bool,
    carrier: &CarrierId,
    yarn_id: &str,
    cam_setting: f64,
    loop_length_mm: f64,
    profile: &MachineProfile,
) -> Result<(), Refusal> {
    if pairs == 0 {
        return Ok(());
    }
    if profile.max_tuck_stack < 1 || profile.max_loops_per_hook < 2 {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "anchored back-neck short rows require max_tuck_stack >= 1 and max_loops_per_hook >= 2 on '{}'",
                profile.id
            ),
        ));
    }
    let wales: Vec<i32> = back_live.keys().copied().collect();
    let min_width = usize::try_from(pairs)
        .ok()
        .and_then(|p| p.checked_mul(2))
        .and_then(|v| v.checked_add(3))
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::OutOfRange,
                "back_neck_short_row_pairs overflow",
            )
        })?;
    if wales.len() < min_width {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "back_neck_short_row_pairs ({pairs}) requires at least {min_width} back-neck stitches (got {})",
                wales.len()
            ),
        )
        .repair("reduce back_neck_short_row_pairs or widen neck_girth_mm"));
    }
    let left = wales[0];
    let right = wales[wales.len() - 1];
    if i64::from(right) - i64::from(left) + 1 != wales.len() as i64 {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "back-neck short rows require contiguous logical back-bed wales",
        ));
    }

    let phys_wale = |w: i32| -> i32 { if half_gauge { 2 * w + 1 } else { w } };

    let mut emit_back_pass = |course: u32,
                              direction: CourseDir,
                              pass_wales: Vec<i32>,
                              anchor_wale: Option<i32>|
     -> Result<(), Refusal> {
        let mut stitch_ids = Vec::with_capacity(pass_wales.len());
        for w in pass_wales {
            let id = u32::try_from(stitches.len()).map_err(|_| {
                Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "tubular draft exceeds the stitch identity range",
                )
            })?;
            let old = back_live.remove(&w).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!("back-neck short row missing live back loop at wale {w}"),
                )
            })?;
            let mut parent_refs = Vec::with_capacity(old.len());
            for &parent in &old {
                append_parent(&mut parent_refs, parent, profile)?;
            }
            let is_anchor = anchor_wale == Some(w);
            let kind = if is_anchor {
                if old.is_empty() {
                    return Err(Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        "short-row anchor tuck requires an existing live loop",
                    ));
                }
                LoopKind::Tuck
            } else if old.len() > 1 {
                LoopKind::Decrease
            } else {
                LoopKind::Purl
            };
            stitches.push(StitchNode {
                id,
                course,
                wale: phys_wale(w),
                bed: Bed::Back,
                kind,
                parents: parent_refs,
                split_to: None,
                carrier_ids: vec![carrier.clone()],
                yarn_id: yarn_id.to_string(),
                cam_stitch_setting: CamStitchSetting {
                    setting: cam_setting,
                    machine_family: profile.id.clone(),
                },
                yarn_length_mm: Some(loop_length_mm),
            });
            let next_stack = if is_anchor {
                let mut stack = old;
                stack.push(id);
                stack
            } else {
                vec![id]
            };
            back_live.insert(w, next_stack);
            stitch_ids.push(id);
        }
        if let Some(aw) = anchor_wale {
            short_row_turns.push(ShortRowTurn {
                course,
                turn_wale: phys_wale(aw),
                dir_after: direction.reversed(),
                anchored: true,
            });
        }
        passes.push(KnitPass {
            direction,
            stitch_ids,
        });
        Ok(())
    };

    for k in 0..pairs as i32 {
        let out_start = if k == 0 { left } else { left + k + 1 };
        let right_anchor = right - k - 1;
        emit_back_pass(
            start_course + (2 * k) as u32,
            CourseDir::Plus,
            (out_start..=right_anchor).collect(),
            Some(right_anchor),
        )?;

        let ret_start = right - k - 2;
        let left_anchor = left + k + 1;
        emit_back_pass(
            start_course + (2 * k + 1) as u32,
            CourseDir::Minus,
            (left_anchor..=ret_start).rev().collect(),
            Some(left_anchor),
        )?;
    }

    // Rejoin Pass A (Plus): knit off all right-side anchor tucks through `right`.
    let rejoin_a_start = left + pairs as i32 + 1;
    emit_back_pass(
        start_course + 2 * pairs,
        CourseDir::Plus,
        (rejoin_a_start..=right).collect(),
        None,
    )?;

    // Rejoin Pass B (Minus): sweep `right..=left`, knitting off all left-side anchor tucks
    // and returning the carrier to `left` ready for the next full tube round.
    emit_back_pass(
        start_course + 2 * pairs + 1,
        CourseDir::Minus,
        (left..=right).rev().collect(),
        None,
    )?;

    Ok(())
}

impl HalfGaugeRounds<'_> {
    pub(crate) fn push(
        &mut self,
        course: u32,
        carrier: &CarrierId,
        parents: &BTreeMap<(Bed, i32), Vec<u32>>,
        rib: bool,
        bind_off: bool,
    ) -> Result<BTreeMap<(Bed, i32), u32>, Refusal> {
        self.push_with_rib(
            course,
            carrier,
            parents,
            rib.then_some((RibKind::Rib1x1, 0)),
            bind_off,
        )
    }

    pub(crate) fn push_with_rib(
        &mut self,
        course: u32,
        carrier: &CarrierId,
        parents: &BTreeMap<(Bed, i32), Vec<u32>>,
        rib: Option<(RibKind, u32)>,
        bind_off: bool,
    ) -> Result<BTreeMap<(Bed, i32), u32>, Refusal> {
        let mut current = BTreeMap::new();
        let mut bind_chain = None;
        for (home, direction) in [(Bed::Front, CourseDir::Plus), (Bed::Back, CourseDir::Minus)] {
            let mut positions: Vec<_> = parents
                .iter()
                .filter(|((bed, _), _)| *bed == home)
                .collect();
            if direction == CourseDir::Minus {
                positions.reverse();
            }
            let mut stitch_ids = Vec::new();
            for (&(_, wale), old) in positions {
                let id = u32::try_from(self.stitches.len()).map_err(|_| {
                    Refusal::new(
                        RefusalCode::BudgetExceeded,
                        "tubular draft exceeds the stitch identity range",
                    )
                })?;
                let mut parent_refs = Vec::new();
                for &parent in old {
                    append_parent(&mut parent_refs, parent, self.profile)?;
                }
                let bed = if let Some((rib_kind, rib_course)) = rib
                    && rib_kind.is_opposite_bed(wale, rib_course)
                {
                    home.opposite()
                } else {
                    home
                };
                let kind = if bind_off {
                    if old.is_empty() {
                        return Err(Refusal::new(
                            RefusalCode::MachineStateInfeasible,
                            "terminal tubular bind-off cannot create an unparented loop",
                        ));
                    }
                    if let Some(parent) = bind_chain {
                        append_parent(&mut parent_refs, parent, self.profile)?;
                    }
                    bind_chain = Some(id);
                    LoopKind::BindOff
                } else if old.is_empty() {
                    LoopKind::CastOn
                } else if old.len() > 1 {
                    LoopKind::Decrease
                } else if bed == Bed::Back {
                    LoopKind::Purl
                } else {
                    LoopKind::Knit
                };
                self.stitches.push(StitchNode {
                    id,
                    course,
                    wale: 2 * wale + i32::from(home == Bed::Back),
                    bed,
                    kind,
                    parents: parent_refs,
                    split_to: None,
                    carrier_ids: vec![carrier.clone()],
                    yarn_id: self.yarn_id.into(),
                    cam_stitch_setting: CamStitchSetting {
                        setting: self.cam_setting,
                        machine_family: self.profile.id.clone(),
                    },
                    yarn_length_mm: Some(self.loop_length_mm),
                });
                stitch_ids.push(id);
                current.insert((home, wale), id);
            }
            self.passes.push(KnitPass {
                direction,
                stitch_ids,
            });
        }
        Ok(current)
    }
}

/// Drafts actual cuff, torso, and sleeve branches and joins their edge loops on both
/// beds. Sleeve and torso lengths start at different courses so their underarms meet
/// together. Sleeve widening uses connected splits after one plain round beyond
/// the cuff; the left sleeve's continuous yarn forms the narrowed yoke and collar.
///
/// # Errors
/// Refuses insufficient carriers, half-gauge bed width, extreme course counts, or
/// growth beyond one logical wale per edge/round, or a shaping step that would
/// exceed the machine hook-stack capacity.
pub fn draft_branched_raglan_pullover(
    spec: &BranchedPulloverSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<KnitDoc, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    let torso = &spec.torso;
    if torso.name.trim().is_empty() || torso.yarn_id.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "branched pullover needs a name and yarn",
        ));
    }
    if !profile.has_back_bed || profile.needle_count > i32::MAX as u32 {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "branched pullover requires two addressable main needle beds",
        ));
    }
    let carriers = [
        &spec.left_sleeve_carrier,
        &torso.carrier_id,
        &spec.right_sleeve_carrier,
    ];
    for (index, carrier) in carriers.iter().enumerate() {
        CarrierId::new(carrier.as_str())?;
        if !profile.carrier_ids.contains(carrier) || carriers[..index].contains(carrier) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "branched pullover requires three distinct available yarn carriers",
            ));
        }
    }
    for (name, value) in [
        ("neck_girth_mm", torso.neck_girth_mm),
        ("chest_girth_mm", torso.chest_girth_mm),
        ("yoke_depth_mm", torso.yoke_depth_mm),
        ("body_length_below_arm_mm", torso.body_length_below_arm_mm),
        ("sleeve_cuff_girth_mm", spec.sleeve_cuff_girth_mm),
        ("sleeve_upper_arm_girth_mm", spec.sleeve_upper_arm_girth_mm),
        ("sleeve_length_mm", spec.sleeve_length_mm),
    ] {
        Refusal::finite(name, value)?;
        if value <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("{name} must be positive"),
            ));
        }
    }
    Refusal::finite("cam_setting", torso.cam_setting)?;
    if torso.chest_girth_mm < torso.neck_girth_mm
        || spec.sleeve_upper_arm_girth_mm < spec.sleeve_cuff_girth_mm
        || torso.cam_setting < profile.cam_setting_range[0]
        || torso.cam_setting > profile.cam_setting_range[1]
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "branched pullover needs neck <= chest, cuff <= upper arm, and a supported cam setting",
        ));
    }
    let pitch = gauge.blocked_wale_pitch_mm();
    let height = gauge.blocked_course_height_mm();
    let stitch_count = |mm: f64| -> Result<i32, Refusal> {
        let estimate = (mm / pitch).round();
        if estimate < 8.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "each branch circumference must provide at least eight stitches at the selected gauge",
            ));
        }
        if !estimate.is_finite() || estimate > f64::from(profile.needle_count) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "branch circumference exceeds the half-gauge bed capacity",
            ));
        }
        let rounded = (estimate as u32).div_ceil(4) * 4;
        if rounded > profile.needle_count || rounded > i32::MAX as u32 {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "rounded branch circumference exceeds the half-gauge bed capacity",
            ));
        }
        Ok(rounded as i32)
    };
    let course_count = |mm: f64| -> Result<u32, Refusal> {
        let estimate = (mm / height).round();
        if estimate < 4.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "each branched garment length must provide at least four courses at the selected gauge",
            ));
        }
        if !estimate.is_finite() || estimate > f64::from(MAX_DRAFT_COURSES) {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "branched pullover dimension exceeds the course allocation cap",
            ));
        }
        Ok(estimate as u32)
    };
    let neck_st = stitch_count(torso.neck_girth_mm)?;
    let chest_st = stitch_count(torso.chest_girth_mm)?;
    let cuff_st = stitch_count(spec.sleeve_cuff_girth_mm)?;
    let arm_st = stitch_count(spec.sleeve_upper_arm_girth_mm)?;
    let required_span = i64::from(chest_st) + 2 * i64::from(arm_st);
    if required_span > i64::from(profile.needle_count) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "three half-gauge branches need {required_span} needle positions, but '{}' has {}",
                profile.id, profile.needle_count,
            ),
        ));
    }
    let body_courses = course_count(torso.body_length_below_arm_mm)?;
    let sleeve_courses = course_count(spec.sleeve_length_mm)?;
    let yoke_courses = course_count(torso.yoke_depth_mm)?;
    let overflow = || {
        Refusal::new(
            RefusalCode::BudgetExceeded,
            "branched pullover exceeds the course allocation cap",
        )
    };
    if torso.hem_rib_courses > body_courses {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "hem rib must fit inside the requested underarm-to-hem body length",
        ));
    }
    if torso.collar_rib_courses == 0
        && torso.hem_rib_courses == 0
        && spec.cuff_rib_courses == 0
        && torso.rib_kind != RibKind::Rib1x1
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "rib_kind '{}' requires collar_rib_courses > 0, hem_rib_courses > 0, or cuff_rib_courses > 0",
                torso.rib_kind.name()
            ),
        )
        .repair("supply at least one non-zero rib course count (collar, hem, or cuff), or omit rib_kind"));
    }
    let body_rounds = body_courses;
    let sleeve_rounds = sleeve_courses
        .checked_add(spec.cuff_rib_courses)
        .ok_or_else(overflow)?;
    let lower_rounds = body_rounds.max(sleeve_rounds);
    let join_course = lower_rounds.checked_add(1).ok_or_else(overflow)?;
    let back_neck_courses = back_neck_short_row_courses(torso.back_neck_short_row_pairs)?;
    let end_course = join_course
        .checked_add(yoke_courses)
        .and_then(|value| value.checked_add(back_neck_courses))
        .and_then(|value| value.checked_add(torso.collar_rib_courses))
        .ok_or_else(overflow)?;
    if end_course > MAX_DRAFT_COURSES {
        return Err(overflow());
    }
    let arm_width = arm_st / 2;
    let body_width = chest_st / 2;
    let full_width = body_width + 2 * arm_width;
    let sleeve_growth_rounds = sleeve_courses - 1;
    if arm_width - cuff_st / 2 > 2 * sleeve_growth_rounds as i32 {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "connected sleeve increases exceed one logical wale per edge and round",
        )
        .repair("lengthen the plain sleeve or reduce the cuff-to-upper-arm circumference change"));
    }
    struct Branch<'a> {
        carrier: &'a CarrierId,
        left: i32,
        width: i32,
        initial_width: i32,
        start: u32,
        rib: u32,
        growth: u32,
    }
    let branches = [
        Branch {
            carrier: &spec.left_sleeve_carrier,
            left: 0,
            width: arm_width,
            initial_width: cuff_st / 2,
            start: lower_rounds - sleeve_rounds,
            rib: spec.cuff_rib_courses,
            growth: sleeve_growth_rounds,
        },
        Branch {
            carrier: &torso.carrier_id,
            left: arm_width,
            width: body_width,
            initial_width: body_width,
            start: lower_rounds - body_rounds,
            rib: torso.hem_rib_courses,
            growth: body_courses,
        },
        Branch {
            carrier: &spec.right_sleeve_carrier,
            left: arm_width + body_width,
            width: arm_width,
            initial_width: cuff_st / 2,
            start: lower_rounds - sleeve_rounds,
            rib: spec.cuff_rib_courses,
            growth: sleeve_growth_rounds,
        },
    ];
    let mut builder = HalfGaugeRounds {
        yarn_id: &torso.yarn_id,
        cam_setting: torso.cam_setting,
        profile,
        loop_length_mm: 2.6 * pitch,
        stitches: Vec::new(),
        passes: Vec::new(),
    };
    let effective_wale_pitch_mm = profile.needle_pitch_mm.max(pitch);
    // On coarse-gauge half-gauge child sleeves (`2 * effective_wale_pitch_mm > child_float_cap_mm`),
    // widening leftward produces a 2-needle Back->Front turnaround float above the 12 mm cap.
    // When right-edge-only growth stays within <= 1 logical wale/round (so connected split
    // increases remain single-edge), pin each sleeve's left edge at `branch.left`.
    let pin_left_for_child_float = torso.wearer_age_class.is_child()
        && 2.0 * effective_wale_pitch_mm > profile.child_float_cap_mm
        && arm_width - cuff_st / 2 <= sleeve_growth_rounds as i32;
    let mut previous: [BTreeMap<(Bed, i32), u32>; 3] = std::array::from_fn(|_| BTreeMap::new());
    for course in 0..=lower_rounds {
        for (index, branch) in branches.iter().enumerate() {
            if course < branch.start {
                continue;
            }
            let local = course - branch.start;
            let t = f64::from(local.saturating_sub(branch.rib + 1)) / f64::from(branch.growth);
            let width = branch.initial_width
                + (f64::from(branch.width - branch.initial_width) * t).round() as i32;
            let left = if pin_left_for_child_float {
                branch.left
            } else {
                branch.left + (branch.width - width) / 2
            };
            let mut parents = BTreeMap::new();
            for bed in [Bed::Front, Bed::Back] {
                for wale in left..left + width {
                    parents.insert(
                        (bed, wale),
                        previous[index]
                            .get(&(bed, wale))
                            .copied()
                            .into_iter()
                            .collect(),
                    );
                }
            }
            previous[index] = builder.push_with_rib(
                course,
                branch.carrier,
                &parents,
                (branch.rib > 0 && local <= branch.rib).then_some((torso.rib_kind, local)),
                false,
            )?;
        }
    }
    // Both torso edge loops stay at their own hooks. Each adjacent sleeve moves
    // inward by one logical wale, making two real underarm decreases on each bed.
    // Processing torso parents first defines the bottom-to-top decrease order.
    let mut joined = BTreeMap::<(Bed, i32), Vec<u32>>::new();
    for index in [1, 0, 2] {
        for (&(bed, wale), &id) in &previous[index] {
            let target = match index {
                0 => wale + 1,
                2 => wale - 1,
                _ => wale,
            };
            joined.entry((bed, target)).or_default().push(id);
        }
    }
    let mut current = builder.push(
        join_course,
        &spec.left_sleeve_carrier,
        &joined,
        false,
        false,
    )?;
    let joined_width = full_width - 2;
    let neck_width = neck_st / 2;
    let child_coarse_half_gauge = torso.wearer_age_class.is_child()
        && 2.0 * effective_wale_pitch_mm > profile.child_float_cap_mm;
    let mut prev_yoke_left = 1_i32;
    let mut prev_yoke_width = joined_width;
    for step in 1..yoke_courses {
        let reduction = (f64::from(joined_width - neck_width) * f64::from(step)
            / f64::from(yoke_courses - 1))
        .round() as i32;
        let width = joined_width - reduction;
        let left = if child_coarse_half_gauge {
            // Keep left-edge inward shift <= 1 logical wale/round so Back->Front turnaround
            // `b(2*prev_left + 1) -> f(2*left)` stays span 0 (`|2*delta - 1| - 1 == 0`) instead of
            // jumping 2+ skipped needles across `profile.child_float_cap_mm`.
            let d = (prev_yoke_width - width).max(0);
            (1 + reduction / 2).clamp(prev_yoke_left, prev_yoke_left + d.min(1))
        } else {
            1 + reduction / 2
        };
        prev_yoke_left = left;
        prev_yoke_width = width;
        let right = left + width - 1;
        let mut parents = BTreeMap::new();
        for bed in [Bed::Front, Bed::Back] {
            for wale in left..=right {
                let own = current
                    .get(&(bed, wale))
                    .copied()
                    .into_iter()
                    .collect::<Vec<_>>();
                parents.insert((bed, wale), own);
            }
            for (&(old_bed, wale), &id) in &current {
                if old_bed == bed && wale < left {
                    parents.get_mut(&(bed, left)).expect("left target").push(id);
                }
            }
            for (&(old_bed, wale), &id) in current.iter().rev() {
                if old_bed == bed && wale > right {
                    parents
                        .get_mut(&(bed, right))
                        .expect("right target")
                        .push(id);
                }
            }
        }
        current = builder.push(
            join_course + step,
            &spec.left_sleeve_carrier,
            &parents,
            false,
            false,
        )?;
    }
    let mut short_row_turns = Vec::new();
    if torso.back_neck_short_row_pairs > 0 {
        let mut back_live: BTreeMap<i32, Vec<u32>> = current
            .iter()
            .filter_map(|(&(bed, w), &id)| (bed == Bed::Back).then_some((w, vec![id])))
            .collect();
        push_back_neck_short_rows(
            &mut builder.stitches,
            &mut builder.passes,
            &mut short_row_turns,
            &mut back_live,
            join_course + yoke_courses,
            torso.back_neck_short_row_pairs,
            true,
            &spec.left_sleeve_carrier,
            &torso.yarn_id,
            torso.cam_setting,
            builder.loop_length_mm,
            profile,
        )?;
        for (w, stack) in back_live {
            current.insert(
                (Bed::Back, w),
                *stack.last().expect("single live loop after rejoin"),
            );
        }
    }
    for collar in 0..torso.collar_rib_courses {
        let parents = current
            .iter()
            .map(|(address, id)| (*address, vec![*id]))
            .collect();
        current = builder.push_with_rib(
            join_course + yoke_courses + back_neck_courses + collar,
            &spec.left_sleeve_carrier,
            &parents,
            Some((torso.rib_kind, collar)),
            false,
        )?;
    }
    let terminal = current
        .iter()
        .map(|(address, id)| (*address, vec![*id]))
        .collect();
    builder.push(
        end_course,
        &spec.left_sleeve_carrier,
        &terminal,
        false,
        true,
    )?;
    let mut split_count = 0;
    for branch in [&branches[0], &branches[2]] {
        split_count += connect_half_gauge_increases(
            &mut builder.stitches,
            branch.carrier,
            branch.start,
            branch.start + branch.rib + 1,
            lower_rounds,
        )?;
    }
    let mut yarn_runs = Vec::new();
    for (index, branch) in branches.iter().enumerate() {
        let yarn_m = builder
            .stitches
            .iter()
            .filter(|node| node.carrier_ids[0] == *branch.carrier)
            .filter_map(|node| node.yarn_length_mm)
            .sum::<f64>()
            / 1000.0;
        yarn_runs.push(YarnRun {
            run_id: index as u32,
            carrier_id: branch.carrier.clone(),
            yarn_id: torso.yarn_id.clone(),
            start_course: branch.start,
            end_course: if index == 0 { end_course } else { lower_rounds },
            total_yarn_length_m: yarn_m,
            cut_tail_mm: Some(15.0),
        });
    }
    let mut metadata = BTreeMap::new();
    for (key, value) in [
        ("pathway", "bottom_up_three_tube_raglan".to_string()),
        (
            "increase_construction",
            "connected_split_increases".to_string(),
        ),
        ("connected_split_count", split_count.to_string()),
        (
            "boundary_rings",
            "waist_hem,neck,left_wrist_cuff,right_wrist_cuff".to_string(),
        ),
        ("tube_structure", "interleaved_half_gauge".to_string()),
        ("join_course", join_course.to_string()),
        ("upper_yoke_carrier", spec.left_sleeve_carrier.0.clone()),
        ("left_sleeve_carrier", spec.left_sleeve_carrier.0.clone()),
        ("right_sleeve_carrier", spec.right_sleeve_carrier.0.clone()),
        ("body_start_course", branches[1].start.to_string()),
        ("sleeve_start_course", branches[0].start.to_string()),
        ("source_stitch_count", builder.stitches.len().to_string()),
        ("neck_stitch_count", neck_st.to_string()),
        ("chest_stitch_count", chest_st.to_string()),
        ("cuff_stitch_count", cuff_st.to_string()),
        ("upper_arm_stitch_count", arm_st.to_string()),
        ("body_course_count", body_courses.to_string()),
        ("sleeve_plain_course_count", sleeve_courses.to_string()),
        ("yoke_course_count", yoke_courses.to_string()),
        ("hem_rib_courses", torso.hem_rib_courses.to_string()),
        ("cuff_rib_courses", spec.cuff_rib_courses.to_string()),
        ("collar_rib_courses", torso.collar_rib_courses.to_string()),
        (
            "body_total_length_mm",
            format!("{:.2}", f64::from(body_rounds) * height),
        ),
        (
            "sleeve_total_length_mm",
            format!("{:.2}", f64::from(sleeve_rounds) * height),
        ),
    ] {
        metadata.insert(key.to_string(), value);
    }
    for (key, actual, requested) in [
        (
            "neck_girth_residual_mm",
            f64::from(neck_st) * pitch,
            torso.neck_girth_mm,
        ),
        (
            "chest_girth_residual_mm",
            f64::from(chest_st) * pitch,
            torso.chest_girth_mm,
        ),
        (
            "sleeve_cuff_girth_residual_mm",
            f64::from(cuff_st) * pitch,
            spec.sleeve_cuff_girth_mm,
        ),
        (
            "sleeve_upper_arm_girth_residual_mm",
            f64::from(arm_st) * pitch,
            spec.sleeve_upper_arm_girth_mm,
        ),
        (
            "sleeve_length_residual_mm",
            f64::from(sleeve_courses) * height,
            spec.sleeve_length_mm,
        ),
        (
            "body_length_residual_mm",
            f64::from(body_courses) * height,
            torso.body_length_below_arm_mm,
        ),
        (
            "yoke_depth_residual_mm",
            f64::from(yoke_courses) * height,
            torso.yoke_depth_mm,
        ),
    ] {
        metadata.insert(key.to_string(), format!("{:+.2}", actual - requested));
    }
    if torso.rib_kind != RibKind::Rib1x1 {
        metadata.insert("rib_kind".to_string(), torso.rib_kind.name().to_string());
    }
    if torso.back_neck_short_row_pairs > 0 {
        metadata.insert(
            "back_neck_short_row_pairs".to_string(),
            torso.back_neck_short_row_pairs.to_string(),
        );
        metadata.insert(
            "back_neck_extra_courses".to_string(),
            back_neck_courses.to_string(),
        );
        metadata.insert(
            "back_neck_raise_mm".to_string(),
            format!("{:.2}", f64::from(back_neck_courses) * height),
        );
    }
    let doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: torso.name.clone(),
        wearer_age_class: torso.wearer_age_class,
        gauge: gauge.clone(),
        stitches: builder.stitches,
        passes: builder.passes,
        short_row_turns,
        cable_groups: Vec::new(),
        yarn_runs,
        has_hood_or_neck_drawstring: torso.has_hood_or_neck_drawstring,
        metadata,
    };
    doc.validate()?;
    Ok(doc)
}

/// Drafts an open-neck panel with tuck-anchored short-row wedges on both shoulders.
/// Outer shoulder edges retain the requested panel height; inner stitches remain
/// held for progressively shorter intervals, then all shoulder loops are rejoined
/// before the two independent bind-off chains. Center neck loops still need finishing.
///
/// # Errors
/// Refuses insufficient neck depth/shoulder width or shaping beyond the hook capacity.
pub fn draft_short_row_neckline_panel(
    spec: &ParametricPanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
    shoulder_short_row_pairs: u32,
) -> Result<KnitDoc, Refusal> {
    let panel = draft_shaped_panel(spec, gauge, profile)?;
    shape_shoulders(panel, profile, shoulder_short_row_pairs)
}

fn shape_shoulders(
    original: KnitDoc,
    profile: &MachineProfile,
    shoulder_short_row_pairs: u32,
) -> Result<KnitDoc, Refusal> {
    if shoulder_short_row_pairs == 0 {
        return Ok(original);
    }
    let invalid = || {
        Refusal::new(
            RefusalCode::OutOfRange,
            "anchored neckline short rows require an open neck, sufficient shoulder width, and 2*pairs+1 forming courses",
        )
    };
    let start: u32 = original
        .metadata
        .get("shoulder_start_course")
        .and_then(|value| value.parse().ok())
        .ok_or_else(invalid)?;
    let end: u32 = original.metadata["formed_course_count"]
        .parse()
        .map_err(|_| invalid())?;
    let required = shoulder_short_row_pairs
        .checked_mul(2)
        .and_then(|value| value.checked_add(1))
        .ok_or_else(invalid)?;
    if end.saturating_sub(start) < required {
        return Err(invalid());
    }
    let left_carrier = CarrierId::new(original.metadata["left_shoulder_carrier"].clone())?;
    let right_carrier = CarrierId::new(original.metadata["right_shoulder_carrier"].clone())?;
    let mut by_course: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
    for node in &original.stitches {
        by_course.entry(node.course).or_default().push(node);
    }
    let left_inner = by_course[&start]
        .iter()
        .filter(|node| node.carrier_ids[0] == left_carrier)
        .map(|node| node.wale)
        .max()
        .ok_or_else(invalid)?;
    let right_inner = by_course[&start]
        .iter()
        .filter(|node| node.carrier_ids[0] == right_carrier)
        .map(|node| node.wale)
        .min()
        .ok_or_else(invalid)?;
    let mut live: BTreeMap<i32, Vec<u32>> = by_course[&(start - 1)]
        .iter()
        .filter(|node| node.wale <= left_inner || node.wale >= right_inner)
        .map(|node| (node.wale, vec![node.id]))
        .collect();
    let mut result = original.clone();
    result.stitches.retain(|node| node.course < start);
    result.passes.clear();
    let mut next_id = result
        .stitches
        .iter()
        .map(|node| node.id)
        .max()
        .unwrap_or(0)
        + 1;
    for (&course, nodes) in by_course.range(..start) {
        let direction = if course.is_multiple_of(2) {
            CourseDir::Plus
        } else {
            CourseDir::Minus
        };
        let mut sorted = nodes.clone();
        sorted.sort_by_key(|node| node.wale);
        if direction == CourseDir::Minus {
            sorted.reverse();
        }
        result.passes.push(KnitPass {
            direction,
            stitch_ids: sorted.iter().map(|node| node.id).collect(),
        });
    }
    let mut last_direction = result.passes.last().map(|pass| pass.direction);
    for course in start..=end {
        let row = course - start;
        let partial = row < shoulder_short_row_pairs * 2;
        let outgoing = row.is_multiple_of(2);
        let mut sides = [
            (
                if outgoing {
                    CourseDir::Plus
                } else {
                    CourseDir::Minus
                },
                &left_carrier,
                true,
            ),
            (
                if outgoing {
                    CourseDir::Minus
                } else {
                    CourseDir::Plus
                },
                &right_carrier,
                false,
            ),
        ];
        sides.sort_by_key(|(direction, _, _)| last_direction == Some(*direction));
        for (direction, carrier, is_left) in sides {
            let mut templates: Vec<_> = by_course[&course]
                .iter()
                .copied()
                .filter(|node| node.carrier_ids[0] == *carrier)
                .collect();
            templates.sort_by_key(|node| node.wale);
            let min = templates.first().ok_or_else(invalid)?.wale;
            let max = templates.last().ok_or_else(invalid)?.wale;
            let outer = if is_left { min } else { max };
            let mut removed = Vec::new();
            let old_wales: Vec<_> = live
                .keys()
                .copied()
                .filter(|wale| {
                    let on_side = if is_left {
                        *wale <= left_inner
                    } else {
                        *wale >= right_inner
                    };
                    on_side && (*wale < min || *wale > max)
                })
                .collect();
            for wale in old_wales {
                removed.extend(live.remove(&wale).expect("enumerated live hook"));
            }
            if !is_left {
                removed.reverse();
            }
            let anchor = if partial {
                let held_inner = (shoulder_short_row_pairs - 1 - row / 2) as i32;
                if is_left {
                    max - held_inner
                } else {
                    min + held_inner
                }
            } else {
                outer
            };
            if partial && (anchor <= min || anchor >= max) {
                // An endpoint anchor is allowed at the inner edge, but at least
                // one ordinary stitch must remain toward the outer edge.
                if (is_left && anchor <= min) || (!is_left && anchor >= max) {
                    return Err(invalid());
                }
            }
            if partial {
                templates.retain(|node| {
                    if is_left {
                        node.wale < anchor || (outgoing && node.wale == anchor)
                    } else {
                        node.wale > anchor || (outgoing && node.wale == anchor)
                    }
                });
            }
            if templates.is_empty() {
                return Err(invalid());
            }
            if direction == CourseDir::Minus {
                templates.reverse();
            }
            let manual_brother_ayab = profile.backend_kind == MachineBackendKind::BrotherAyab
                && !profile.automated_carriage_control;
            let mut ids = Vec::new();
            let mut bind_chain = None;
            for template in templates {
                let mut node = template.clone();
                node.id = next_id;
                node.parents.clear();
                let old = live.remove(&node.wale).unwrap_or_default();
                for &id in &old {
                    append_parent(&mut node.parents, id, profile)?;
                }
                if node.wale == outer {
                    for &id in &removed {
                        append_parent(&mut node.parents, id, profile)?;
                    }
                }
                let is_anchor = partial && outgoing && node.wale == anchor;
                node.kind = if course == end && !manual_brother_ayab {
                    if let Some(id) = bind_chain {
                        append_parent(&mut node.parents, id, profile)?;
                    }
                    bind_chain = Some(next_id);
                    LoopKind::BindOff
                } else if is_anchor {
                    if old.is_empty() {
                        return Err(invalid());
                    }
                    LoopKind::Tuck
                } else if node.parents.is_empty() {
                    LoopKind::CastOn
                } else if node.parents.len() > 1 {
                    LoopKind::Decrease
                } else {
                    LoopKind::Knit
                };
                node.bed = Bed::Front;
                let stack = if is_anchor {
                    let mut stack = old;
                    stack.push(next_id);
                    stack
                } else {
                    vec![next_id]
                };
                live.insert(node.wale, stack);
                ids.push(next_id);
                result.stitches.push(node);
                next_id += 1;
            }
            if partial && outgoing {
                result.short_row_turns.push(super::ir::ShortRowTurn {
                    course,
                    turn_wale: anchor,
                    dir_after: direction.reversed(),
                    anchored: true,
                });
            }
            result.passes.push(KnitPass {
                direction,
                stitch_ids: ids,
            });
            last_direction = Some(direction);
        }
    }
    for run in &mut result.yarn_runs {
        run.total_yarn_length_m = result
            .stitches
            .iter()
            .filter(|node| node.carrier_ids.contains(&run.carrier_id))
            .filter_map(|node| node.yarn_length_mm)
            .sum::<f64>()
            / 1000.0;
    }
    result.metadata.insert(
        "source_stitch_count".to_string(),
        result.stitches.len().to_string(),
    );
    result.metadata.insert(
        "shoulder_short_row_pairs".to_string(),
        shoulder_short_row_pairs.to_string(),
    );
    result.metadata.insert(
        "neckline_construction".to_string(),
        "held_center_tuck_anchored_shoulders".to_string(),
    );
    result.metadata.insert("manual_finishing".to_string(),
        "Each short-row turn tucks into a held shoulder loop and is knitted off before shoulder bind-off. Secure both terminal chains and finish the separately held center neckline loops manually.".to_string());
    result.validate()?;
    Ok(result)
}

/// Adds explicit front-bed cable crossings to ordinary single-parent stockinette
/// rows. The stitch identities at each destination remain stable for later courses;
/// their incoming parents are exchanged, preserving the complete garment graph.
///
/// # Errors
/// Refuses overlapping/irregular blocks or a crossing through shaping, tucks, or rib.
pub fn apply_cable_crossings(doc: &KnitDoc, groups: &[CableGroup]) -> Result<KnitDoc, Refusal> {
    doc.validate()?;
    let mut result = doc.clone();
    for cable in groups {
        cable.validate()?;
        let positions: BTreeMap<_, _> = result
            .stitches
            .iter()
            .enumerate()
            .filter(|(_, node)| node.course == cable.course && node.bed == Bed::Front)
            .map(|(index, node)| (node.wale, index))
            .collect();
        // Capture all incoming identities before applying the block permutation.
        // Unequal block widths form cycles longer than a pairwise swap.
        let index = |wale: i32| {
            positions.get(&wale).copied().ok_or_else(|| {
                Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    "cable drafting requires an existing front-bed stitch at every crossing wale",
                )
            })
        };
        let mut assignments = Vec::new();
        for (from, to) in cable.transfers() {
            let source = &result.stitches[index(from)?];
            if source.kind != LoopKind::Knit || source.parents.len() != 1 {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    "cable drafting requires ordinary single-parent front-bed stockinette stitches",
                ));
            }
            assignments.push((index(to)?, source.parents[0]));
        }
        for (position, parent) in assignments {
            let node = &mut result.stitches[position];
            node.parents[0] = parent;
            node.kind = LoopKind::Cable;
        }
        result.cable_groups.push(cable.clone());
    }
    result.validate()?;
    Ok(result)
}

fn append_parent(
    parents: &mut Vec<ParentRef>,
    stitch_id: u32,
    profile: &MachineProfile,
) -> Result<(), Refusal> {
    if parents.len() >= usize::from(profile.max_loops_per_hook) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "drafted decrease or bind-off exceeds the machine hook-stack capacity",
        )
        .repair("spread the width change over more courses or reduce the armhole inset"));
    }
    parents.push(ParentRef {
        stitch_id,
        stack_pos: parents.len() as u8,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn assert_consumed_once(doc: &KnitDoc) {
        let mut uses: BTreeMap<u32, usize> = doc.stitches.iter().map(|st| (st.id, 0)).collect();
        for st in &doc.stitches {
            for (index, parent) in st.parents.iter().enumerate() {
                assert_eq!(usize::from(parent.stack_pos), index);
                *uses.get_mut(&parent.stitch_id).unwrap() += 1;
            }
            if st.kind == LoopKind::CastOn {
                assert!(st.parents.is_empty());
            }
        }
        let final_id = doc.stitches.last().unwrap().id;
        for st in &doc.stitches {
            assert_eq!(
                uses[&st.id],
                usize::from(st.id != final_id),
                "loop {}",
                st.id
            );
        }
        assert_eq!(doc.stitches.last().unwrap().kind, LoopKind::BindOff);
    }

    #[test]
    fn open_neck_has_real_separate_shoulders_exact_parents_and_independent_bind_offs() {
        let profile = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.2),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "toddler_front_with_neck".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            hem_width_mm: 280.0,
            chest_width_mm: 300.0,
            length_mm: 360.0,
            armhole_depth_mm: 120.0,
            armhole_inset_total_mm: 40.0,
            neck_width_mm: 110.0,
            neck_depth_mm: 40.0,
            rib_hem_courses: 8,
            cam_setting: 8.0,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = draft_shaped_panel(&spec, &gauge, &profile).unwrap();
        let neck_start: u32 = doc.metadata["shoulder_start_course"].parse().unwrap();
        let formed: u32 = doc.metadata["formed_course_count"].parse().unwrap();
        let held: BTreeSet<u32> = doc.metadata["held_neck_stitch_ids"]
            .split(',')
            .map(|id| id.parse().unwrap())
            .collect();
        assert_eq!(held.len(), 26);
        assert_eq!(formed, 115);
        assert_eq!(neck_start, 103);
        assert!(doc.short_row_turns.is_empty());
        assert_eq!(doc.wearer_age_class, spec.wearer_age_class);
        assert_eq!(doc.yarn_runs.len(), 2);
        assert_ne!(
            doc.metadata["left_shoulder_carrier"],
            doc.metadata["right_shoulder_carrier"]
        );
        let by_id: BTreeMap<_, _> = doc
            .stitches
            .iter()
            .map(|stitch| (stitch.id, stitch))
            .collect();
        let mut uses = BTreeMap::<u32, usize>::new();
        let mut terminal_chains = BTreeMap::<CarrierId, u32>::new();
        for stitch in &doc.stitches {
            for (position, parent) in stitch.parents.iter().enumerate() {
                assert_eq!(usize::from(parent.stack_pos), position);
                *uses.entry(parent.stitch_id).or_default() += 1;
            }
            if stitch.parents.is_empty() {
                assert_eq!(stitch.kind, LoopKind::CastOn);
            }
            if held.contains(&stitch.id) {
                assert_eq!(stitch.course, neck_start - 1);
                assert!((-13..13).contains(&stitch.wale));
            }
            if stitch.course >= neck_start {
                assert!(!(-13..13).contains(&stitch.wale));
                let key = if stitch.wale < 0 {
                    "left_shoulder_carrier"
                } else {
                    "right_shoulder_carrier"
                };
                assert_eq!(stitch.carrier_ids[0].as_str(), doc.metadata[key]);
            } else {
                assert_eq!(stitch.carrier_ids, vec![spec.carrier_id.clone()]);
            }
            if stitch.kind == LoopKind::BindOff {
                assert_eq!(stitch.course, formed);
                let previous = terminal_chains.insert(stitch.carrier_ids[0].clone(), stitch.id);
                assert_eq!(stitch.parents.len(), if previous.is_some() { 2 } else { 1 });
                assert_eq!(by_id[&stitch.parents[0].stitch_id].wale, stitch.wale);
                assert_eq!(by_id[&stitch.parents[0].stitch_id].course, formed - 1);
                if let Some(id) = previous {
                    assert_eq!(stitch.parents[1].stitch_id, id);
                }
            }
        }
        assert_eq!(terminal_chains.len(), 2);
        for stitch in &doc.stitches {
            let remains =
                held.contains(&stitch.id) || terminal_chains.values().any(|id| *id == stitch.id);
            assert_eq!(
                uses.get(&stitch.id).copied().unwrap_or(0),
                usize::from(!remains),
                "stitch {}",
                stitch.id
            );
        }
        assert!(
            doc.stitches
                .iter()
                .any(|stitch| stitch.course > 0 && stitch.kind == LoopKind::CastOn)
        );
        assert!(
            doc.stitches
                .iter()
                .any(|stitch| stitch.kind == LoopKind::Decrease)
        );
        let actual_drop = f64::from(formed - (neck_start - 1)) * gauge.blocked_course_height_mm();
        let depth_residual: f64 = doc.metadata["neck_depth_residual_mm"].parse().unwrap();
        let width_residual: f64 = doc.metadata["neck_width_residual_mm"].parse().unwrap();
        assert!((actual_drop - spec.neck_depth_mm - depth_residual).abs() <= 0.0051);
        assert!(
            (held.len() as f64 * gauge.blocked_wale_pitch_mm()
                - spec.neck_width_mm
                - width_residual)
                .abs()
                <= 0.0051
        );
        assert_eq!(
            doc.metadata["source_stitch_count"],
            doc.stitches.len().to_string()
        );
        assert!(doc.metadata["manual_finishing"].contains("remain on hold"));
        let yarn_total: f64 = doc
            .yarn_runs
            .iter()
            .map(|run| run.total_yarn_length_m)
            .sum();
        let expected_yarn =
            doc.stitches.len() as f64 * 2.6 * gauge.blocked_wale_pitch_mm() / 1000.0;
        assert!((yarn_total - expected_yarn).abs() < 1.0e-9);

        let mut one_carrier = profile.clone();
        one_carrier.carrier_ids.truncate(1);
        assert_eq!(
            draft_shaped_panel(&spec, &gauge, &one_carrier)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let mut inconsistent = spec.clone();
        inconsistent.neck_depth_mm = 0.0;
        assert_eq!(
            draft_shaped_panel(&inconsistent, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        inconsistent.neck_depth_mm = 0.1;
        assert_eq!(
            draft_shaped_panel(&inconsistent, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn coarse_taper_retains_every_removed_edge_loop_and_declared_dimensions() {
        let prof = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "coarse_taper".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: 200.0,
            chest_width_mm: 100.0,
            length_mm: 80.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 8.0,
            yarn_id: "synthetic-yarn".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = draft_shaped_panel(&spec, &gauge, &prof).unwrap();
        assert_consumed_once(&doc);
        assert_eq!(doc.stitches.iter().filter(|st| st.course == 0).count(), 40);
        assert_eq!(doc.stitches.iter().filter(|st| st.course == 8).count(), 20);
        assert!(
            doc.stitches
                .iter()
                .any(|st| st.kind == LoopKind::Decrease && st.parents.len() >= 3)
        );
        let mut tight_hook = prof;
        tight_hook.max_loops_per_hook = 2;
        assert_eq!(
            draft_shaped_panel(&spec, &gauge, &tight_hook)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    #[test]
    fn calibration_swatch_enforces_hard_caps() {
        let prof = MachineProfile::kniterate_7e();
        let doc =
            draft_calibration_swatch(&prof, "wool-200tex", 40, 20, &[6.0, 8.0, 10.0]).unwrap();
        assert_eq!(doc.wearer_age_class, WearerAgeClass::CalibrationSwatchOnly);
        assert_eq!(doc.stitches.len(), 40 * (60 + 2));
        assert!(doc.stitches.iter().all(|st| st.kind != LoopKind::BindOff));
        assert_eq!(doc.metadata["completion"], "manual_bind_off");

        // Exceeding 80 needles is refused fail-closed
        let err = draft_calibration_swatch(&prof, "wool-200tex", 90, 20, &[8.0]).unwrap_err();
        assert_eq!(err.code, RefusalCode::MaterialProcessHazard);
    }

    #[test]
    fn shaped_panel_and_raglan_draft_with_residuals() {
        let prof = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.2),
            relaxed_after_wash: true,
        };
        let panel = draft_shaped_panel(
            &ParametricPanelSpec {
                name: "toddler_front".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 280.0,
                chest_width_mm: 300.0,
                length_mm: 360.0,
                armhole_depth_mm: 120.0,
                armhole_inset_total_mm: 40.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 8,
                cam_setting: 8.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &prof,
        )
        .unwrap();
        assert!(panel.metadata.contains_key("chest_width_residual_mm"));
        assert!(panel.short_row_turns.is_empty());
        assert_consumed_once(&panel);

        let raglan = draft_seamless_raglan_tube(
            &RaglanPulloverSpec {
                name: "toddler_torso_tube".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                neck_girth_mm: 280.0,
                chest_girth_mm: 580.0,
                yoke_depth_mm: 130.0,
                body_length_below_arm_mm: 200.0,
                collar_rib_courses: 0,
                hem_rib_courses: 0,
                rib_kind: RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 8.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &prof,
        )
        .unwrap();
        assert!(raglan.metadata.contains_key("chest_girth_residual_mm"));
        assert_consumed_once(&raglan);
        let last_course = raglan.stitches.last().unwrap().course;
        let terminal: Vec<_> = raglan
            .stitches
            .iter()
            .filter(|st| st.course == last_course)
            .collect();
        assert_eq!(terminal.first().unwrap().bed, Bed::Front);
        assert_eq!(terminal.last().unwrap().bed, Bed::Back);
        for pair in terminal.windows(2) {
            assert_eq!(pair[1].parents.last().unwrap().stitch_id, pair[0].id);
        }

        // Non-finite raglan inputs and out-of-range panel inputs fail closed instead of clamping.
        let nan_raglan = draft_seamless_raglan_tube(
            &RaglanPulloverSpec {
                name: "bad_raglan".to_string(),
                wearer_age_class: WearerAgeClass::Adult,
                neck_girth_mm: f64::NAN,
                chest_girth_mm: 580.0,
                yoke_depth_mm: 130.0,
                body_length_below_arm_mm: 200.0,
                collar_rib_courses: 6,
                hem_rib_courses: 8,
                rib_kind: RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 8.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &prof,
        )
        .unwrap_err();
        assert_eq!(nan_raglan.code, RefusalCode::NonFinite);

        let neg_inset = draft_shaped_panel(
            &ParametricPanelSpec {
                name: "bad_panel".to_string(),
                wearer_age_class: WearerAgeClass::Adult,
                hem_width_mm: 280.0,
                chest_width_mm: 300.0,
                length_mm: 360.0,
                armhole_depth_mm: 120.0,
                armhole_inset_total_mm: -10.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 8,
                cam_setting: 8.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &prof,
        )
        .unwrap_err();
        assert_eq!(neg_inset.code, RefusalCode::OutOfRange);

        assert_eq!(
            draft_calibration_swatch(&prof, "wool-200tex", 40, 0, &[8.0])
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn drafters_refuse_impossible_shaping_overflow_and_invalid_ids() {
        let prof = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.2),
            relaxed_after_wash: true,
        };
        assert_eq!(
            draft_calibration_swatch(&prof, "   ", 24, 4, &[8.0])
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );

        let base_panel = ParametricPanelSpec {
            name: "front".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: 280.0,
            chest_width_mm: 300.0,
            length_mm: 360.0,
            armhole_depth_mm: 120.0,
            armhole_inset_total_mm: 40.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 8,
            cam_setting: 8.0,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };

        // Impossible armhole inset >= chest_width must refuse OutOfRange (no silent clamp).
        let mut bad_inset = base_panel.clone();
        bad_inset.armhole_inset_total_mm = 300.0;
        assert_eq!(
            draft_shaped_panel(&bad_inset, &gauge, &prof)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        // A requested neckline must not silently become a rectangular straight top.
        let mut bad_neck = base_panel.clone();
        bad_neck.neck_width_mm = 280.0;
        assert_eq!(
            draft_shaped_panel(&bad_neck, &gauge, &prof)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        // Extreme panel length must refuse BudgetExceeded (no OOM).
        let mut huge_len = base_panel.clone();
        huge_len.length_mm = 1.0e8;
        assert_eq!(
            draft_shaped_panel(&huge_len, &gauge, &prof)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );

        // Extreme width must refuse MachineStateInfeasible without i32 overflow.
        let mut huge_w = base_panel.clone();
        huge_w.chest_width_mm = 1.0e15;
        assert_eq!(
            draft_shaped_panel(&huge_w, &gauge, &prof).unwrap_err().code,
            RefusalCode::MachineStateInfeasible
        );

        // Unknown carrier must refuse MachineStateInfeasible.
        let mut bad_car = base_panel;
        bad_car.carrier_id = CarrierId("99".to_string());
        assert_eq!(
            draft_shaped_panel(&bad_car, &gauge, &prof)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // Extreme raglan girth & height refuse cleanly without overflow or OOM.
        let base_raglan = RaglanPulloverSpec {
            name: "torso_tube".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            neck_girth_mm: 280.0,
            chest_girth_mm: 580.0,
            yoke_depth_mm: 130.0,
            body_length_below_arm_mm: 200.0,
            collar_rib_courses: 0,
            hem_rib_courses: 0,
            rib_kind: RibKind::Rib1x1,
            back_neck_short_row_pairs: 0,
            cam_setting: 8.0,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let mut ribbed = base_raglan.clone();
        ribbed.collar_rib_courses = 2;
        ribbed.hem_rib_courses = 3;
        let rib_doc = draft_seamless_raglan_tube(&ribbed, &gauge, &prof).unwrap();
        assert_eq!(rib_doc.metadata["tube_structure"], "half_gauge_1x1_rib");
        assert_consumed_once(&rib_doc);
        assert!(!rib_doc.passes.is_empty());
        let mut too_narrow = prof.clone();
        too_narrow.needle_count = 128;
        assert!(draft_seamless_raglan_tube(&base_raglan, &gauge, &too_narrow).is_ok());
        assert_eq!(
            draft_seamless_raglan_tube(&ribbed, &gauge, &too_narrow)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        let mut huge_girth = base_raglan.clone();
        huge_girth.chest_girth_mm = 1.0e15;
        assert_eq!(
            draft_seamless_raglan_tube(&huge_girth, &gauge, &prof)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let mut huge_yoke = base_raglan;
        huge_yoke.yoke_depth_mm = 1.0e8;
        assert_eq!(
            draft_seamless_raglan_tube(&huge_yoke, &gauge, &prof)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
    }

    #[test]
    fn connected_panel_refuses_single_bed_and_manual_brother_ayab() {
        for profile in [
            MachineProfile::brother_kh930_ayab(),
            MachineProfile::brother_kh270_ayab(),
        ] {
            let gauge = GaugeSpec {
                wales_per_100mm: 20.0,
                courses_per_100mm: 25.0,
                needle_pitch_mm: profile.needle_pitch_mm,
                yarn_tex: Some(150.0),
                thickness_mm: Some(2.0),
                relaxed_after_wash: true,
            };
            let spec = ParametricPanelSpec {
                name: "ayab_connected".to_string(),
                wearer_age_class: WearerAgeClass::Adult,
                hem_width_mm: 160.0,
                chest_width_mm: 200.0,
                length_mm: 200.0,
                armhole_depth_mm: 50.0,
                armhole_inset_total_mm: 20.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-150tex".to_string(),
                carrier_id: CarrierId("A".to_string()),
                has_hood_or_neck_drawstring: false,
            };
            assert_eq!(
                draft_connected_panel(&spec, &gauge, &profile)
                    .unwrap_err()
                    .code,
                RefusalCode::MachineStateInfeasible,
                "{} must refuse connected split increases",
                profile.id
            );
        }
    }

    #[test]
    fn pullovers_support_configurable_rib_kinds_and_infant_anchored_back_neck_short_rows() {
        use crate::knit::compile_knit_doc;
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 25.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };

        // 1) Top-down raglan tube with Rib2x2, Garter, Seed and 2 infant-safe anchored
        //    back-neck short-row pairs compiles and passes full V-bed VM verification.
        for rib_kind in [RibKind::Rib2x2, RibKind::Garter, RibKind::Seed] {
            let spec = RaglanPulloverSpec {
                name: format!("infant_topdown_{}", rib_kind.name()),
                wearer_age_class: WearerAgeClass::InfantUnder3,
                neck_girth_mm: 96.0, // 24 sts -> 12 back stitches (>= 2*2 + 3 = 7)
                chest_girth_mm: 128.0,
                yoke_depth_mm: 30.0,
                body_length_below_arm_mm: 30.0,
                collar_rib_courses: 4,
                hem_rib_courses: 4,
                rib_kind,
                back_neck_short_row_pairs: 2,
                cam_setting: 4.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            };
            let doc = draft_seamless_raglan_tube(&spec, &gauge, &profile).unwrap();
            assert_eq!(doc.metadata["rib_kind"], rib_kind.name());
            assert_eq!(doc.metadata["back_neck_short_row_pairs"], "2");
            assert_eq!(doc.metadata["back_neck_extra_courses"], "6");
            assert_eq!(doc.short_row_turns.len(), 4);
            assert!(doc.short_row_turns.iter().all(|t| t.anchored));
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            assert!(bundle.vm_report.max_tuck_depth <= 1);
            assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);

            // Without short rows, every non-terminal loop is consumed exactly once across rib kinds.
            let mut plain_rib = spec.clone();
            plain_rib.back_neck_short_row_pairs = 0;
            let plain_doc = draft_seamless_raglan_tube(&plain_rib, &gauge, &profile).unwrap();
            assert_consumed_once(&plain_doc);
            compile_knit_doc(&plain_doc, &profile, None, None, None).unwrap();
        }

        // 2) Bottom-up three-tube branched pullover with Rib2x2 and 2 infant-safe anchored
        //    back-neck short-row pairs compiles cleanly and raises center back relative to front.
        let branched = BranchedPulloverSpec {
            torso: RaglanPulloverSpec {
                name: "infant_branched_back_neck".to_string(),
                wearer_age_class: WearerAgeClass::InfantUnder3,
                neck_girth_mm: 96.0,
                chest_girth_mm: 128.0,
                yoke_depth_mm: 30.0,
                body_length_below_arm_mm: 30.0,
                collar_rib_courses: 4,
                hem_rib_courses: 4,
                rib_kind: RibKind::Rib2x2,
                back_neck_short_row_pairs: 2,
                cam_setting: 4.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            sleeve_cuff_girth_mm: 48.0,
            sleeve_upper_arm_girth_mm: 64.0,
            sleeve_length_mm: 30.0,
            cuff_rib_courses: 4,
            left_sleeve_carrier: CarrierId("2".to_string()),
            right_sleeve_carrier: CarrierId("3".to_string()),
        };
        let bdoc = draft_branched_raglan_pullover(&branched, &gauge, &profile).unwrap();
        assert_eq!(bdoc.metadata["rib_kind"], "rib_2x2");
        assert_eq!(bdoc.metadata["back_neck_short_row_pairs"], "2");
        assert_eq!(bdoc.short_row_turns.len(), 4);
        assert!(bdoc.short_row_turns.iter().all(|t| t.anchored));
        let bbundle = compile_knit_doc(&bdoc, &profile, None, None, None).unwrap();
        assert!(bbundle.vm_report.max_tuck_depth <= 1);
        assert!(bbundle.vm_report.max_float_mm <= profile.child_float_cap_mm);

        // 3) Requesting more back-neck short-row pairs than the neck width supports refuses cleanly.
        let mut too_many = branched.clone();
        too_many.torso.back_neck_short_row_pairs = 6; // needs 15 back stitches, only 12 exist
        let err = draft_branched_raglan_pullover(&too_many, &gauge, &profile).unwrap_err();
        assert_eq!(err.code, RefusalCode::OutOfRange);

        // 4) Non-default rib_kind with zero rib courses must refuse instead of silently ignoring
        //    or stamping false rib_kind metadata onto a plain garment. Default Rib1x1 with zero
        //    rib courses remains allowed.
        let plain_zero_rib = RaglanPulloverSpec {
            name: "plain_full_gauge_back_neck".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            neck_girth_mm: 96.0,
            chest_girth_mm: 128.0,
            yoke_depth_mm: 30.0,
            body_length_below_arm_mm: 30.0,
            collar_rib_courses: 0,
            hem_rib_courses: 0,
            rib_kind: RibKind::Rib1x1,
            back_neck_short_row_pairs: 2,
            cam_setting: 4.0,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let full_gauge_doc = draft_seamless_raglan_tube(&plain_zero_rib, &gauge, &profile).unwrap();
        assert!(!full_gauge_doc.metadata.contains_key("rib_kind"));
        assert_eq!(full_gauge_doc.short_row_turns.len(), 4);
        assert!(full_gauge_doc.short_row_turns.iter().all(|t| t.anchored));
        let fg_bundle = compile_knit_doc(&full_gauge_doc, &profile, None, None, None).unwrap();
        assert!(fg_bundle.vm_report.max_tuck_depth <= 1);
        assert!(fg_bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);

        let mut bad_zero_rib_tube = plain_zero_rib;
        bad_zero_rib_tube.rib_kind = RibKind::Seed;
        assert_eq!(
            draft_seamless_raglan_tube(&bad_zero_rib_tube, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );

        let mut zero_rib_branched = branched.clone();
        zero_rib_branched.torso.collar_rib_courses = 0;
        zero_rib_branched.torso.hem_rib_courses = 0;
        zero_rib_branched.cuff_rib_courses = 0;
        assert_eq!(
            draft_branched_raglan_pullover(&zero_rib_branched, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        zero_rib_branched.torso.rib_kind = RibKind::Rib1x1;
        let plain_branched =
            draft_branched_raglan_pullover(&zero_rib_branched, &gauge, &profile).unwrap();
        assert!(!plain_branched.metadata.contains_key("rib_kind"));
        compile_knit_doc(&plain_branched, &profile, None, None, None).unwrap();

        // 5) Odd collar_rib_courses (Garter / Seed) and odd right_anchor (Rib1x1 / Rib2x2 at
        //    28 neck stitches -> per_bed=14 -> right_anchor=5) place the anchor's parent loop on
        //    the opposite bed before back-neck short rows; compilation must transfer cleanly on
        //    both hand-knit and V-bed machines.
        let mut kniterate = MachineProfile::kniterate_7e();
        kniterate.requires_calibration_swatch = false;
        let kniterate_gauge = GaugeSpec {
            wales_per_100mm: 100.0 / kniterate.needle_pitch_mm,
            courses_per_100mm: 30.0,
            needle_pitch_mm: kniterate.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        for (rib_kind, collar_rib, neck_sts) in [
            (RibKind::Garter, 3, 24),
            (RibKind::Seed, 3, 24),
            (RibKind::Rib1x1, 4, 28),
            (RibKind::Rib2x2, 4, 28),
        ] {
            for (prof, g, cam) in [(&profile, &gauge, 4.0), (&kniterate, &kniterate_gauge, 6.0)] {
                let pitch = g.blocked_wale_pitch_mm();
                let spec = RaglanPulloverSpec {
                    name: format!("opp_bed_anchor_{}_{}", rib_kind.name(), prof.id),
                    wearer_age_class: WearerAgeClass::InfantUnder3,
                    neck_girth_mm: f64::from(neck_sts) * pitch,
                    chest_girth_mm: f64::from(neck_sts + 8) * pitch,
                    yoke_depth_mm: 30.0,
                    body_length_below_arm_mm: 30.0,
                    collar_rib_courses: collar_rib,
                    hem_rib_courses: collar_rib,
                    rib_kind,
                    back_neck_short_row_pairs: 2,
                    cam_setting: cam,
                    yarn_id: "merino-180tex".to_string(),
                    carrier_id: CarrierId("1".to_string()),
                    has_hood_or_neck_drawstring: false,
                };
                let doc = draft_seamless_raglan_tube(&spec, g, prof).unwrap();
                let bundle = compile_knit_doc(&doc, prof, None, None, None).unwrap();
                assert!(bundle.vm_report.max_tuck_depth <= 1);
                assert!(bundle.vm_report.max_float_mm <= prof.child_float_cap_mm);
            }
        }
    }

    #[test]
    fn brother_ayab_rectangular_panel_omits_motorized_chain_bind_off_and_compiles() {
        use crate::knit::{
            KnitoutOp, StitchTexture, TextureZone, apply_stitch_texture, compile_knit_doc,
        };

        for mut profile in [
            MachineProfile::brother_kh930_ayab(),
            MachineProfile::brother_kh270_ayab(),
        ] {
            profile.requires_calibration_swatch = false;
            let pitch = profile.needle_pitch_mm;
            let gauge = GaugeSpec {
                wales_per_100mm: 100.0 / pitch,
                courses_per_100mm: 100.0 / (pitch * 0.8),
                needle_pitch_mm: pitch,
                yarn_tex: Some(240.0),
                thickness_mm: Some(2.0),
                relaxed_after_wash: true,
            };
            let spec = ParametricPanelSpec {
                name: format!("ayab_rect_{}", profile.id),
                wearer_age_class: WearerAgeClass::InfantUnder3,
                hem_width_mm: 12.0 * pitch,
                chest_width_mm: 12.0 * pitch,
                length_mm: 10.0 * pitch * 0.8,
                armhole_depth_mm: 0.0,
                armhole_inset_total_mm: 0.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 0,
                cam_setting: 6.0,
                yarn_id: "merino-main".to_string(),
                carrier_id: CarrierId("A".to_string()),
                has_hood_or_neck_drawstring: false,
            };
            let plain = draft_shaped_panel(&spec, &gauge, &profile).unwrap();
            assert!(
                plain.stitches.iter().all(|s| s.kind != LoopKind::BindOff),
                "{} must leave live top loops for manual flatbed bind-off",
                profile.id
            );
            assert_eq!(
                plain.metadata.get("bind_off_mode").map(String::as_str),
                Some("manual_flatbed_bind_off")
            );
            let plain_bundle = compile_knit_doc(&plain, &profile, None, None, None).unwrap();
            assert!(
                !plain_bundle
                    .program
                    .ops
                    .iter()
                    .any(|op| matches!(op, KnitoutOp::Xfer { .. } | KnitoutOp::Rack { .. })),
                "{} plain panel must emit zero motorized xfer/rack ops",
                profile.id
            );
            assert!(
                plain_bundle
                    .program
                    .ops
                    .iter()
                    .any(|op| matches!(op, KnitoutOp::Pause { .. })),
                "{} plain panel must emit an explicit manual bind-off pause",
                profile.id
            );

            // 2-color horizontal stripes (2+2 even cadence) compile cleanly with zero transfers.
            let striped = apply_stitch_texture(
                &plain,
                &StitchTexture::HorizontalStripes {
                    secondary_carrier: CarrierId("B".to_string()),
                    secondary_yarn_id: "merino-contrast".to_string(),
                    primary_courses: 2,
                    secondary_courses: 2,
                },
                &TextureZone::default(),
                &profile,
            )
            .unwrap();
            let striped_bundle =
                compile_knit_doc(&striped.doc, &profile, None, None, None).unwrap();
            assert!(
                !striped_bundle
                    .program
                    .ops
                    .iter()
                    .any(|op| matches!(op, KnitoutOp::Xfer { .. } | KnitoutOp::Rack { .. }))
            );

            // 2-color Fair Isle: trapped floats stay <= child_float_cap_mm and compile cleanly
            // with zero transfers on both KH-930 (4.5 mm) and KH-270 (9.0 mm); untrapped infant
            // floats refuse fail-closed with MaterialProcessHazard.
            let fair_isle_tex = StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("B".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#......#".to_string(), ".#....#.".to_string()],
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats: true,
            };
            let fair_isle =
                apply_stitch_texture(&plain, &fair_isle_tex, &TextureZone::default(), &profile)
                    .unwrap();
            assert!(fair_isle.report.trapped_float_cells > 0);
            assert!(fair_isle.report.max_float_mm <= profile.child_float_cap_mm);
            let fi_bundle = compile_knit_doc(&fair_isle.doc, &profile, None, None, None).unwrap();
            assert!(
                !fi_bundle
                    .program
                    .ops
                    .iter()
                    .any(|op| matches!(op, KnitoutOp::Xfer { .. } | KnitoutOp::Rack { .. }))
            );
            assert!(fi_bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);

            let untrapped = apply_stitch_texture(
                &plain,
                &StitchTexture::StrandedFairIsle {
                    secondary_carrier: CarrierId("B".to_string()),
                    secondary_yarn_id: "merino-contrast".to_string(),
                    motif_rows: vec!["#......#".to_string(), ".#....#.".to_string()],
                    tile_wales: true,
                    tile_courses: true,
                    max_float_stitches: None,
                    trap_long_floats: false,
                },
                &TextureZone::default(),
                &profile,
            )
            .unwrap();
            assert_eq!(
                compile_knit_doc(&untrapped.doc, &profile, None, None, None)
                    .unwrap_err()
                    .code,
                RefusalCode::MaterialProcessHazard
            );
        }
    }

    #[test]
    fn rib_kind_serde_uses_canonical_underscored_names_and_accepts_legacy_aliases() {
        assert_eq!(
            serde_json::to_string(&RibKind::Rib1x1).unwrap(),
            "\"rib_1x1\""
        );
        assert_eq!(
            serde_json::to_string(&RibKind::Rib2x2).unwrap(),
            "\"rib_2x2\""
        );
        assert_eq!(
            serde_json::to_string(&RibKind::Garter).unwrap(),
            "\"garter\""
        );
        assert_eq!(serde_json::to_string(&RibKind::Seed).unwrap(), "\"seed\"");
        assert_eq!(
            serde_json::from_str::<RibKind>("\"rib_1x1\"").unwrap(),
            RibKind::Rib1x1
        );
        assert_eq!(
            serde_json::from_str::<RibKind>("\"rib_2x2\"").unwrap(),
            RibKind::Rib2x2
        );
        assert_eq!(
            serde_json::from_str::<RibKind>("\"rib1x1\"").unwrap(),
            RibKind::Rib1x1
        );
        assert_eq!(
            serde_json::from_str::<RibKind>("\"rib2x2\"").unwrap(),
            RibKind::Rib2x2
        );
    }

    #[test]
    fn coarse_gauge_child_half_gauge_rib_and_pullover_respect_child_float_cap() {
        use crate::knit::{KnitSwatchQualification, compile_knit_doc};
        use crate::materials::{Evidence, Source};

        // Hand-knit (4 mm pitch -> uncalibrated 15 w/100mm -> 6.67 mm wale pitch) and Kniterate 7E
        // (16.5 w/100mm -> 6.06 mm wale pitch) both have `2 * wale_pitch > 12.0 mm`; child
        // half-gauge ribbed tubes and branched pullovers must avoid 2-needle leftward turnaround
        // floats so they compile cleanly within the 12.0 mm child-safety finger-snag cap.
        let hand = MachineProfile::hand_knit(4.0);
        let hand_gauge = hand.default_uncalibrated_gauge();
        let rib_spec = RaglanPulloverSpec {
            name: "child_hand_rib".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            neck_girth_mm: 200.0,
            chest_girth_mm: 320.0,
            yoke_depth_mm: 60.0,
            body_length_below_arm_mm: 80.0,
            collar_rib_courses: 8,
            hem_rib_courses: 8,
            rib_kind: RibKind::Rib1x1,
            back_neck_short_row_pairs: 0,
            cam_setting: 7.0,
            yarn_id: "merino-2ply".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let rib_doc = draft_seamless_raglan_tube(&rib_spec, &hand_gauge, &hand).unwrap();
        let rib_bundle = compile_knit_doc(&rib_doc, &hand, None, None, None).unwrap();
        assert!(
            rib_bundle.vm_report.max_float_mm <= hand.child_float_cap_mm,
            "hand-knit child rib max_float_mm {:.2} exceeded {:.2}",
            rib_bundle.vm_report.max_float_mm,
            hand.child_float_cap_mm
        );

        let k7 = MachineProfile::kniterate_7e();
        let mut k7_gauge = k7.default_uncalibrated_gauge();
        k7_gauge.relaxed_after_wash = true;
        let k7_qual = KnitSwatchQualification {
            id: "sw-merino-7e".to_string(),
            material_sha256: "a".repeat(64),
            machine_sha256: k7.canonical_sha256().unwrap(),
            yarn_lot_id: "lot-7e".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: k7_gauge.wales_per_100mm,
            courses_per_100mm: k7_gauge.courses_per_100mm,
            thickness_mm: 2.0,
            cam_stitch_setting: 7.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.002),
            yarn_intake_drift_sigma_eta: Some(0.015),
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:sw-merino-7e".to_string(),
                accessed_on: "2026-12-11".to_string(),
                note: "washed 7e test swatch".to_string(),
            },
            method: "flat dry 24h".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        let k7_rib_doc = draft_seamless_raglan_tube(&rib_spec, &k7_gauge, &k7).unwrap();
        let k7_rib_bundle = compile_knit_doc(
            &k7_rib_doc,
            &k7,
            Some(&k7_qual),
            Some(&k7_qual.material_sha256),
            None,
        )
        .unwrap();
        assert!(
            k7_rib_bundle.vm_report.max_float_mm <= k7.child_float_cap_mm,
            "kniterate-7e child rib max_float_mm {:.2} exceeded {:.2}",
            k7_rib_bundle.vm_report.max_float_mm,
            k7.child_float_cap_mm
        );

        let pullover_spec = BranchedPulloverSpec {
            torso: RaglanPulloverSpec {
                name: "child_7e_pullover".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                neck_girth_mm: 240.0,
                chest_girth_mm: 520.0,
                yoke_depth_mm: 110.0,
                body_length_below_arm_mm: 180.0,
                collar_rib_courses: 4,
                hem_rib_courses: 4,
                rib_kind: RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 7.0,
                yarn_id: "merino-7e".to_string(),
                carrier_id: CarrierId("2".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            sleeve_cuff_girth_mm: 130.0,
            sleeve_upper_arm_girth_mm: 190.0,
            sleeve_length_mm: 200.0,
            cuff_rib_courses: 4,
            left_sleeve_carrier: CarrierId("1".to_string()),
            right_sleeve_carrier: CarrierId("3".to_string()),
        };
        let po_doc = draft_branched_raglan_pullover(&pullover_spec, &k7_gauge, &k7).unwrap();
        let po_bundle = compile_knit_doc(
            &po_doc,
            &k7,
            Some(&k7_qual),
            Some(&k7_qual.material_sha256),
            None,
        )
        .unwrap();
        assert!(
            po_bundle.vm_report.max_float_mm <= k7.child_float_cap_mm,
            "kniterate-7e child pullover max_float_mm {:.2} exceeded {:.2}",
            po_bundle.vm_report.max_float_mm,
            k7.child_float_cap_mm
        );
    }
}
