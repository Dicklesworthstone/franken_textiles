//! Bounded measured trousers: two independently carried half-gauge leg tubes join
//! on both beds, then narrow through an explicit hip station to a ribbed waist.
//! Body girths, authored lengths, discrete knitting and physical fit stay separate.

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use crate::BodyMeasure;

use super::body_draft::{BodyDimension, BodySizingBasis, check_wearer_age};
use super::draft::{HalfGaugeRounds, RibKind, connect_half_gauge_increases, is_default_rib};
use super::{
    Bed, CarrierId, GaugeSpec, KNIT_SCHEMA, KnitDoc, MachineBackendKind, MachineProfile,
    WearerAgeClass, YarnRun,
};

/// The exact body definitions consumed; garment rise and leg length remain authored.
pub const TROUSERS_BODY_MEASUREMENTS: [&str; 4] = ["waist", "hip", "thigh", "ankle"];
const MAX_COURSES: u32 = 5_000;
const MAX_STITCHES: u64 = 1_000_000;

/// Finished, relaxed dimensions for symmetric trousers with two real leg branches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchedTrousersSpec {
    /// Garment name.
    pub name: String,
    /// Required wearable classification; calibration exemptions are forbidden.
    pub wearer_age_class: WearerAgeClass,
    /// Finished waist circumference, including signed ease, in mm.
    pub waist_girth_mm: f64,
    /// Finished hip circumference at the authored hip station, in mm.
    pub hip_girth_mm: f64,
    /// Finished circumference of each leg just below the crotch join, in mm.
    pub thigh_girth_mm: f64,
    /// Finished circumference of each ankle cuff, in mm.
    pub cuff_girth_mm: f64,
    /// Formed cuff-to-crotch leg length, including cuff rib, excluding cast-on finishing.
    pub leg_length_below_crotch_mm: f64,
    /// Formed rise from the final separate leg round to the hip station, including the join round.
    pub crotch_to_hip_mm: f64,
    /// Formed height from the hip station to the waist, excluding added waist rib and bind-off.
    pub hip_to_waist_mm: f64,
    /// Rib rounds inside the authored leg length; zero selects plain cuffs.
    pub cuff_rib_courses: u32,
    /// Additional rib rounds above the waist station, before one terminal bind-off round.
    pub waist_rib_courses: u32,
    /// Rib border pattern for ankle cuffs and waistband (`rib_1x1` by default).
    #[serde(default, skip_serializing_if = "is_default_rib")]
    pub rib_kind: RibKind,
    /// Stated machine/yarn cam setting.
    pub cam_setting: f64,
    /// Yarn identifier; qualification remains an independent export requirement.
    pub yarn_id: String,
    /// Left leg's independent supply, continued through the crotch, hip and waist.
    pub left_leg_carrier: CarrierId,
    /// Right leg's independent supply, retired before the joined rounds.
    pub right_leg_carrier: CarrierId,
}

/// Source-aware design for the shared native/portable measured-garment entry point.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyTrousersSpec {
    /// Garment name.
    pub name: String,
    /// Explicit source-age classification.
    pub wearer_age_class: WearerAgeClass,
    /// Finished waist minus canonical body waist, in mm.
    pub waist_ease_mm: f64,
    /// Finished hip minus canonical body hip, in mm.
    pub hip_ease_mm: f64,
    /// Finished thigh minus canonical body thigh, in mm.
    pub thigh_ease_mm: f64,
    /// Finished cuff minus canonical body ankle, in mm.
    pub ankle_ease_mm: f64,
    /// Explicit garment cuff-to-crotch length, including cuff rib, in mm.
    pub leg_length_below_crotch_mm: f64,
    /// Explicit garment crotch-to-hip height, including the join round, in mm.
    pub crotch_to_hip_mm: f64,
    /// Explicit garment hip-to-waist height, excluding additional rib/bind-off, in mm.
    pub hip_to_waist_mm: f64,
    /// Rib rounds included in the authored leg length.
    pub cuff_rib_courses: u32,
    /// Rib rounds added above the waist station.
    pub waist_rib_courses: u32,
    /// Rib border pattern for ankle cuffs and waistband (`rib_1x1` by default).
    #[serde(default, skip_serializing_if = "is_default_rib")]
    pub rib_kind: RibKind,
    /// Stated machine/yarn cam setting.
    pub cam_setting: f64,
    /// Explicit yarn identifier.
    pub yarn_id: String,
    /// Independent supply for the left leg, continued through the upper garment.
    pub left_leg_carrier: CarrierId,
    /// Independent supply for the right leg, retired before joining.
    pub right_leg_carrier: CarrierId,
}

impl BodyTrousersSpec {
    /// Check the explicit safety class against original source age.
    ///
    /// # Errors
    /// Invalid age or a source/design classification disagreement.
    pub fn check_wearer_age(&self, age_months: Option<f64>) -> Result<(), Refusal> {
        check_wearer_age(self.wearer_age_class, age_months)
    }
}

/// Exact source/design requests and the actual connected two-branch construction.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BodyTrousersReport {
    /// Finished dimensions passed to the bounded garment drafter.
    pub resolved_spec: BranchedTrousersSpec,
    /// Consumed body definitions, signed ease and unrounded gauge residuals.
    pub dimensions: BTreeMap<String, BodyDimension>,
    /// Actual circumference immediately after the two both-bed crotch decreases.
    pub crotch_join_girth_mm: f64,
    /// Actual cuff-to-waist height plus the separately requested waistband rib.
    /// Cast-on finishing and the final bind-off round are excluded.
    pub total_length_with_waist_rib_mm: f64,
    /// One additional linked bind-off round, expressed at the stated relaxed gauge.
    pub bind_off_height_mm: f64,
    /// Limits relevant to passage, rise fit, source equivalence and construction.
    pub notes: Vec<String>,
}

/// Canonical garment graph and its separate source-aware sizing explanation.
#[derive(Clone, Debug)]
pub struct BodyTrousersDraft {
    /// Canonical knitting graph; compiler, VM and qualification gates remain mandatory.
    pub doc: KnitDoc,
    /// Exact sizing and additional finishing dimensions.
    pub report: BodyTrousersReport,
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn machine(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::MachineStateInfeasible, message)
}

/// Gather every old loop into its own or nearest retained edge hook, in defined
/// bottom-to-top order. One logical wale per edge/round bounds both stack and travel.
fn narrowed_parents(
    current: &BTreeMap<(Bed, i32), u32>,
    left: i32,
    width: i32,
) -> Result<BTreeMap<(Bed, i32), Vec<u32>>, Refusal> {
    let right = left + width - 1;
    let mut parents = BTreeMap::new();
    for bed in [Bed::Front, Bed::Back] {
        let old_left = current
            .keys()
            .filter(|(home, _)| *home == bed)
            .map(|(_, wale)| *wale)
            .min()
            .ok_or_else(|| invalid("trousers shaping lost one side of its tube"))?;
        let old_right = current
            .keys()
            .filter(|(home, _)| *home == bed)
            .map(|(_, wale)| *wale)
            .max()
            .ok_or_else(|| invalid("trousers shaping lost one side of its tube"))?;
        if left < old_left || right > old_right || left - old_left > 1 || old_right - right > 1 {
            return Err(machine(
                "trousers narrowing requires at most one logical wale per edge and round",
            )
            .repair("increase the explicit crotch-to-hip or hip-to-waist height"));
        }
        for wale in left..=right {
            let own = current
                .get(&(bed, wale))
                .copied()
                .ok_or_else(|| invalid("trousers narrowing encountered a missing interior loop"))?;
            parents.insert((bed, wale), vec![own]);
        }
        for (&(home, wale), &id) in current {
            if home == bed && wale < left {
                parents.get_mut(&(bed, left)).expect("left hook").push(id);
            }
        }
        for (&(home, wale), &id) in current.iter().rev() {
            if home == bed && wale > right {
                parents.get_mut(&(bed, right)).expect("right hook").push(id);
            }
        }
    }
    Ok(parents)
}

/// Draft two connected cuff-to-thigh tubes and merge their inner edges on both beds.
/// The left carrier continues through separately quantized hip and waist stations.
/// The bounded upper shape only narrows: waist <= hip <= the actual crotch join girth.
/// No source-surface fitting, crotch gusset, asymmetric seat rise or physical fit is inferred.
///
/// # Errors
/// Invalid dimensions, calibration exemptions, missing beds/carriers, exceeded allocation,
/// insufficient half-gauge width or shaping depth, and unsupported upper-body expansion.
pub fn draft_branched_trousers(
    spec: &BranchedTrousersSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<KnitDoc, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    if spec.name.trim().is_empty() || spec.yarn_id.trim().is_empty() {
        return Err(invalid("trousers require non-empty name and yarn_id"));
    }
    if spec.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "trousers are wearable and cannot use calibration-swatch exemptions",
        ));
    }
    if !profile.has_back_bed
        || (profile.backend_kind == MachineBackendKind::BrotherAyab
            && !profile.automated_carriage_control)
        || profile.needle_count > i32::MAX as u32
    {
        return Err(machine(
            "branched trousers require two addressable main needle beds with automated split/racking support (or hand-knit)",
        ));
    }
    let carriers = [&spec.left_leg_carrier, &spec.right_leg_carrier];
    for (index, carrier) in carriers.iter().enumerate() {
        CarrierId::new(carrier.as_str())?;
        if !profile.carrier_ids.contains(carrier) || carriers[..index].contains(carrier) {
            return Err(machine(
                "two leg branches require two distinct available yarn carriers",
            ));
        }
    }
    for (name, value) in [
        ("waist_girth_mm", spec.waist_girth_mm),
        ("hip_girth_mm", spec.hip_girth_mm),
        ("thigh_girth_mm", spec.thigh_girth_mm),
        ("cuff_girth_mm", spec.cuff_girth_mm),
        (
            "leg_length_below_crotch_mm",
            spec.leg_length_below_crotch_mm,
        ),
        ("crotch_to_hip_mm", spec.crotch_to_hip_mm),
        ("hip_to_waist_mm", spec.hip_to_waist_mm),
    ] {
        Refusal::finite(name, value)?;
        if value <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("{name} must be positive"),
            ));
        }
    }
    Refusal::finite("cam_setting", spec.cam_setting)?;
    if spec.waist_girth_mm > spec.hip_girth_mm
        || spec.cuff_girth_mm > spec.thigh_girth_mm
        || spec.cam_setting < profile.cam_setting_range[0]
        || spec.cam_setting > profile.cam_setting_range[1]
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "trousers need waist <= hip, cuff <= thigh and a supported cam setting",
        ));
    }
    let pitch = gauge.blocked_wale_pitch_mm();
    let height = gauge.blocked_course_height_mm();
    Refusal::finite("blocked wale pitch", pitch)?;
    Refusal::finite("blocked course height", height)?;
    let count_stitches = |mm: f64| -> Result<u32, Refusal> {
        let count = (mm / pitch / 4.0).round() * 4.0;
        if !count.is_finite() || count > f64::from(profile.needle_count) {
            return Err(machine(
                "rounded trousers circumference exceeds half-gauge bed capacity",
            ));
        }
        if count < 8.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "every trousers circumference must provide at least eight stitches at the stated gauge",
            ));
        }
        Refusal::finite("actual trousers girth", count * pitch)?;
        Ok(count as u32)
    };
    let waist_st = count_stitches(spec.waist_girth_mm)?;
    let hip_st = count_stitches(spec.hip_girth_mm)?;
    let thigh_st = count_stitches(spec.thigh_girth_mm)?;
    let cuff_st = count_stitches(spec.cuff_girth_mm)?;
    let span = 2 * u64::from(thigh_st);
    if span > u64::from(profile.needle_count) {
        return Err(machine(format!(
            "two half-gauge leg branches need {span} needle positions, but '{}' has {}",
            profile.id, profile.needle_count,
        )));
    }
    let crotch_st = 2 * thigh_st - 2;
    if hip_st > crotch_st {
        return Err(machine(format!(
            "bounded trousers require hip count {hip_st} <= actual crotch join count {crotch_st}"
        ))
        .repair("author compatible finished thigh/hip ease or use a garment construction with a separately designed crotch gusset"));
    }
    let count_courses = |mm: f64| -> Result<u32, Refusal> {
        let count = (mm / height).round();
        if !count.is_finite() || count > f64::from(MAX_COURSES) {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "trousers length exceeds the course allocation cap",
            ));
        }
        if count < 4.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "each authored trousers length must provide at least four rounds",
            ));
        }
        Refusal::finite("actual trousers length", count * height)?;
        Ok(count as u32)
    };
    let leg_courses = count_courses(spec.leg_length_below_crotch_mm)?;
    let lower_rise_courses = count_courses(spec.crotch_to_hip_mm)?;
    let upper_rise_courses = count_courses(spec.hip_to_waist_mm)?;
    if spec.cuff_rib_courses.saturating_add(2) > leg_courses {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "cuff rib must leave at least two plain rounds inside the authored leg length",
        ));
    }
    if spec.cuff_rib_courses == 0 && spec.waist_rib_courses == 0 && spec.rib_kind != RibKind::Rib1x1
    {
        return Err(invalid(format!(
            "rib_kind '{}' requires cuff_rib_courses > 0 or waist_rib_courses > 0",
            spec.rib_kind.name()
        ))
        .repair("supply cuff_rib_courses > 0 or waist_rib_courses > 0, or omit rib_kind"));
    }
    let terminal = u64::from(leg_courses)
        + u64::from(lower_rise_courses)
        + u64::from(upper_rise_courses)
        + u64::from(spec.waist_rib_courses)
        + 1;
    if terminal > u64::from(MAX_COURSES) || (terminal + 1) * span > MAX_STITCHES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "trousers exceed the 5000-course or 1000000-stitch allocation budget",
        ));
    }
    let terminal = terminal as u32;
    Refusal::finite("actual total trousers length", f64::from(terminal) * height)?;
    let join_course = leg_courses + 1;
    let hip_course = leg_courses + lower_rise_courses;
    let waist_course = hip_course + upper_rise_courses;
    let leg_width = (thigh_st / 2) as i32;
    let cuff_width = (cuff_st / 2) as i32;
    let first_plain = spec.cuff_rib_courses + 1;
    let growth_rounds = leg_courses - first_plain;
    if leg_width - cuff_width > 2 * growth_rounds as i32 {
        return Err(
            machine("connected leg increases exceed one logical wale per edge and round").repair(
                "increase the explicit leg length or reduce the cuff-to-thigh width change",
            ),
        );
    }
    let mut builder = HalfGaugeRounds {
        yarn_id: &spec.yarn_id,
        cam_setting: spec.cam_setting,
        profile,
        loop_length_mm: 2.6 * pitch,
        stitches: Vec::new(),
        passes: Vec::new(),
    };
    let mut previous: [BTreeMap<(Bed, i32), u32>; 2] = std::array::from_fn(|_| BTreeMap::new());
    for course in 0..=leg_courses {
        let growth = course.saturating_sub(first_plain);
        let width = cuff_width
            + (f64::from(leg_width - cuff_width) * f64::from(growth) / f64::from(growth_rounds))
                .round() as i32;
        for (index, carrier) in carriers.iter().enumerate() {
            let left = index as i32 * leg_width + (leg_width - width) / 2;
            let parents = [Bed::Front, Bed::Back]
                .into_iter()
                .flat_map(|bed| (left..left + width).map(move |wale| (bed, wale)))
                .map(|address| {
                    let ids = previous[index].get(&address).copied().into_iter().collect();
                    (address, ids)
                })
                .collect();
            previous[index] = builder.push_with_rib(
                course,
                carrier,
                &parents,
                (course > 0 && course <= spec.cuff_rib_courses).then_some((spec.rib_kind, course)),
                false,
            )?;
        }
    }
    // Retain the right leg at its hooks; shift the left inward by one logical
    // wale. The two adjacent inner edge pairs merge, one on each main bed.
    // Stationary parents are bottommost so the transfer order is unambiguous.
    let mut joined = BTreeMap::<(Bed, i32), Vec<u32>>::new();
    for index in [1, 0] {
        for (&(bed, wale), &id) in &previous[index] {
            let target = wale + i32::from(index == 0);
            joined.entry((bed, target)).or_default().push(id);
        }
    }
    let mut current = builder.push(join_course, &spec.left_leg_carrier, &joined, false, false)?;
    let joined_width = (crotch_st / 2) as i32;
    let hip_width = (hip_st / 2) as i32;
    for step in 1..lower_rise_courses {
        let reduction = (f64::from(joined_width - hip_width) * f64::from(step)
            / f64::from(lower_rise_courses - 1))
        .round() as i32;
        let parents = narrowed_parents(&current, 1 + reduction / 2, joined_width - reduction)?;
        current = builder.push(
            join_course + step,
            &spec.left_leg_carrier,
            &parents,
            false,
            false,
        )?;
    }
    let hip_left = 1 + (joined_width - hip_width) / 2;
    let waist_width = (waist_st / 2) as i32;
    for step in 1..=upper_rise_courses {
        let reduction = (f64::from(hip_width - waist_width) * f64::from(step)
            / f64::from(upper_rise_courses))
        .round() as i32;
        let parents = narrowed_parents(&current, hip_left + reduction / 2, hip_width - reduction)?;
        current = builder.push(
            hip_course + step,
            &spec.left_leg_carrier,
            &parents,
            false,
            false,
        )?;
    }
    for rib in 1..=spec.waist_rib_courses {
        let parents = current
            .iter()
            .map(|(address, id)| (*address, vec![*id]))
            .collect();
        current = builder.push_with_rib(
            waist_course + rib,
            &spec.left_leg_carrier,
            &parents,
            Some((spec.rib_kind, rib)),
            false,
        )?;
    }
    let parents = current
        .iter()
        .map(|(address, id)| (*address, vec![*id]))
        .collect();
    builder.push(terminal, &spec.left_leg_carrier, &parents, false, true)?;
    let yarn_runs = carriers
        .iter()
        .enumerate()
        .map(|(index, carrier)| YarnRun {
            run_id: index as u32,
            carrier_id: (*carrier).clone(),
            yarn_id: spec.yarn_id.clone(),
            start_course: 0,
            end_course: if index == 0 { terminal } else { leg_courses },
            total_yarn_length_m: builder
                .stitches
                .iter()
                .filter(|node| node.carrier_ids[0] == **carrier)
                .filter_map(|node| node.yarn_length_mm)
                .sum::<f64>()
                / 1000.0,
            cut_tail_mm: Some(15.0),
        })
        .collect();
    let mut metadata = BTreeMap::new();
    for (key, value) in [
        ("pathway", "bottom_up_two_leg_trousers".to_string()),
        ("boundary_rings", "left_ankle_cuff,right_ankle_cuff,waist".to_string()),
        ("tube_structure", "interleaved_half_gauge".to_string()),
        ("left_leg_carrier", spec.left_leg_carrier.0.clone()),
        ("right_leg_carrier", spec.right_leg_carrier.0.clone()),
        ("upper_body_carrier", spec.left_leg_carrier.0.clone()),
        ("join_course", join_course.to_string()),
        ("hip_course", hip_course.to_string()),
        ("waist_course", waist_course.to_string()),
        ("bind_off_course", terminal.to_string()),
        ("formed_course_count", terminal.to_string()),
        ("cuff_stitch_count", cuff_st.to_string()),
        ("thigh_stitch_count", thigh_st.to_string()),
        ("crotch_stitch_count", crotch_st.to_string()),
        ("hip_stitch_count", hip_st.to_string()),
        ("waist_stitch_count", waist_st.to_string()),
        ("leg_course_count", leg_courses.to_string()),
        ("crotch_to_hip_course_count", lower_rise_courses.to_string()),
        ("hip_to_waist_course_count", upper_rise_courses.to_string()),
        ("cuff_rib_courses", spec.cuff_rib_courses.to_string()),
        ("waist_rib_courses", spec.waist_rib_courses.to_string()),
        ("construction_scope", "Symmetric legs with connected plain-round split increases; two both-bed crotch decreases; narrowing hip and waist. No gusset, asymmetric seat rise, elastic insert, drawstring, source-shell fit or physical passage claim.".to_string()),
        ("manual_finishing", format!(
            "Work separate cuff and leg tubes through course {leg_courses}: left-leg carrier {}, right-leg carrier {}. Make the crotch join at course {join_course} with the specified paired inner-edge decreases on both beds, then continue the joined tube with carrier {}. Shape the hip at course {hip_course} and waist at course {waist_course}; work the stated waist rib before bind-off at course {terminal}. Secure both cast-on edges, the retired right-leg yarn tail and the terminal waist tail. No elastic insert or drawstring is included.",
            spec.left_leg_carrier.0,
            spec.right_leg_carrier.0,
            spec.left_leg_carrier.0,
        )),
    ] {
        metadata.insert(key.to_string(), value);
    }
    if spec.rib_kind != RibKind::Rib1x1 {
        metadata.insert("rib_kind".to_string(), spec.rib_kind.name().to_string());
    }
    for (key, actual, requested) in [
        (
            "waist_girth_residual_mm",
            f64::from(waist_st) * pitch,
            spec.waist_girth_mm,
        ),
        (
            "hip_girth_residual_mm",
            f64::from(hip_st) * pitch,
            spec.hip_girth_mm,
        ),
        (
            "thigh_girth_residual_mm",
            f64::from(thigh_st) * pitch,
            spec.thigh_girth_mm,
        ),
        (
            "cuff_girth_residual_mm",
            f64::from(cuff_st) * pitch,
            spec.cuff_girth_mm,
        ),
        (
            "leg_length_residual_mm",
            f64::from(leg_courses) * height,
            spec.leg_length_below_crotch_mm,
        ),
        (
            "crotch_to_hip_residual_mm",
            f64::from(lower_rise_courses) * height,
            spec.crotch_to_hip_mm,
        ),
        (
            "hip_to_waist_residual_mm",
            f64::from(upper_rise_courses) * height,
            spec.hip_to_waist_mm,
        ),
    ] {
        metadata.insert(key.to_string(), (actual - requested).to_string());
    }
    let mut split_count = 0;
    for carrier in [&spec.left_leg_carrier, &spec.right_leg_carrier] {
        split_count += connect_half_gauge_increases(
            &mut builder.stitches,
            carrier,
            0,
            first_plain,
            leg_courses,
        )?;
    }
    let mut doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: spec.name.clone(),
        wearer_age_class: spec.wearer_age_class,
        gauge: gauge.clone(),
        stitches: builder.stitches,
        passes: builder.passes,
        short_row_turns: Vec::new(),
        cable_groups: Vec::new(),
        yarn_runs,
        has_hood_or_neck_drawstring: false,
        metadata,
    };
    doc.metadata.insert(
        "increase_construction".into(),
        "connected_split_increases".into(),
    );
    doc.metadata
        .insert("connected_split_count".into(), split_count.to_string());
    doc.validate()?;
    Ok(doc)
}

/// Resolve canonical body girths plus signed ease into a complete trousers program.
/// Explicit garment lengths are never substituted with inseam-to-floor or seated-rise tapes.
///
/// # Errors
/// Missing/invalid body evidence, invalid signed ease/uncertainty, non-body basis, or a
/// refusal from the bounded connected-leg drafter.
pub fn draft_trousers_from_body(
    body: &dyn BodyMeasure,
    basis: BodySizingBasis,
    design: &BodyTrousersSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<BodyTrousersDraft, Refusal> {
    if basis == BodySizingBasis::GarmentDesign {
        return Err(invalid(
            "trousers body girths require a measurement or model basis",
        ));
    }
    let mut dimensions = BTreeMap::new();
    for (target, measurement, ease) in [
        ("waist_girth_mm", "waist", design.waist_ease_mm),
        ("hip_girth_mm", "hip", design.hip_ease_mm),
        ("thigh_girth_mm", "thigh", design.thigh_ease_mm),
        ("cuff_girth_mm", "ankle", design.ankle_ease_mm),
    ] {
        let value = body.value(measurement).map_err(|_| {
            invalid(format!(
                "measured trousers require body measurement '{measurement}'"
            ))
        })?;
        Refusal::finite(measurement, value)?;
        Refusal::finite(&format!("{measurement} ease"), ease)?;
        let requested = value + ease;
        Refusal::finite(target, requested)?;
        if value <= 0.0 || requested <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("{measurement} and its finished girth after signed ease must be positive"),
            ));
        }
        let sigma = body.sigma(measurement);
        if sigma.is_some_and(|value| !value.is_finite() || value < 0.0) {
            return Err(invalid(format!(
                "invalid body uncertainty for '{measurement}'"
            )));
        }
        dimensions.insert(
            target.into(),
            BodyDimension {
                basis,
                measurement: Some(measurement.into()),
                body_value_mm: Some(value),
                sigma_mm: sigma,
                ease_mm: Some(ease),
                requested_mm: requested,
                actual_mm: 0.0,
                residual_mm: 0.0,
            },
        );
    }
    let spec = BranchedTrousersSpec {
        name: design.name.clone(),
        wearer_age_class: design.wearer_age_class,
        waist_girth_mm: dimensions["waist_girth_mm"].requested_mm,
        hip_girth_mm: dimensions["hip_girth_mm"].requested_mm,
        thigh_girth_mm: dimensions["thigh_girth_mm"].requested_mm,
        cuff_girth_mm: dimensions["cuff_girth_mm"].requested_mm,
        leg_length_below_crotch_mm: design.leg_length_below_crotch_mm,
        crotch_to_hip_mm: design.crotch_to_hip_mm,
        hip_to_waist_mm: design.hip_to_waist_mm,
        cuff_rib_courses: design.cuff_rib_courses,
        waist_rib_courses: design.waist_rib_courses,
        rib_kind: design.rib_kind,
        cam_setting: design.cam_setting,
        yarn_id: design.yarn_id.clone(),
        left_leg_carrier: design.left_leg_carrier.clone(),
        right_leg_carrier: design.right_leg_carrier.clone(),
    };
    let mut doc = draft_branched_trousers(&spec, gauge, profile)?;
    let count = |key: &str| -> Result<u32, Refusal> {
        doc.metadata
            .get(key)
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| invalid(format!("trousers draft omitted actual count '{key}'")))
    };
    for (target, key) in [
        ("waist_girth_mm", "waist_stitch_count"),
        ("hip_girth_mm", "hip_stitch_count"),
        ("thigh_girth_mm", "thigh_stitch_count"),
        ("cuff_girth_mm", "cuff_stitch_count"),
    ] {
        let dim = dimensions.get_mut(target).expect("four girths inserted");
        dim.actual_mm = f64::from(count(key)?) * gauge.blocked_wale_pitch_mm();
        dim.residual_mm = dim.actual_mm - dim.requested_mm;
    }
    for (target, requested, key) in [
        (
            "leg_length_below_crotch_mm",
            design.leg_length_below_crotch_mm,
            "leg_course_count",
        ),
        (
            "crotch_to_hip_mm",
            design.crotch_to_hip_mm,
            "crotch_to_hip_course_count",
        ),
        (
            "hip_to_waist_mm",
            design.hip_to_waist_mm,
            "hip_to_waist_course_count",
        ),
    ] {
        let actual = f64::from(count(key)?) * gauge.blocked_course_height_mm();
        dimensions.insert(
            target.into(),
            BodyDimension {
                basis: BodySizingBasis::GarmentDesign,
                measurement: None,
                body_value_mm: None,
                sigma_mm: None,
                ease_mm: None,
                requested_mm: requested,
                actual_mm: actual,
                residual_mm: actual - requested,
            },
        );
    }
    let report = BodyTrousersReport {
        crotch_join_girth_mm: f64::from(count("crotch_stitch_count")?) * gauge.blocked_wale_pitch_mm(),
        total_length_with_waist_rib_mm: f64::from(count("bind_off_course")? - 1) * gauge.blocked_course_height_mm(),
        bind_off_height_mm: gauge.blocked_course_height_mm(),
        resolved_spec: spec,
        dimensions,
        notes: vec![
            "The waist, hip, thigh and ankle retain their original body evidence. Model predictions and priors do not become tape measurements or establish fit readiness.".into(),
            "Legs are symmetric; cuff-to-crotch, crotch-to-hip and hip-to-waist lengths are authored garment dimensions. Inseam-to-floor and seated body-rise tapes are not substituted.".into(),
            "The crotch joins two tubes with one decrease on each bed; no gusset or asymmetric seat-rise shaping is inferred. Hip and waist must fit the bounded narrowing schedule.".into(),
            "Relaxed circumference does not prove foot passage, waist passage over the seat, stretch under load, physical knitability or wearer fit. Waist rib has no inserted elastic or drawstring.".into(),
            "Cuff rib is included in leg length. Waist rib and one linked bind-off round add their separately reported heights; cast-on finishing is not inferred.".into(),
        ],
    };
    doc.metadata.insert(
        "body_sizing".into(),
        serde_json::to_string(&report).map_err(|error| invalid(error.to_string()))?,
    );
    Ok(BodyTrousersDraft { doc, report })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use crate::Measurements;
    use crate::knit::{
        BodyKnitInput, KnitSwatchQualification, KnitoutOp, KnitoutProgram, LoopKind, Needle,
        SplitDestination, compile_knit_doc, parse_knitout,
    };
    use crate::materials::{Evidence, Source};
    use serde_json::json;

    fn fixture() -> (BranchedTrousersSpec, GaugeSpec, MachineProfile) {
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(120.0), // Admitted by both Kniterate and the hooked 12E profile.
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let spec = BranchedTrousersSpec {
            name: "synthetic two-leg trousers".into(),
            wearer_age_class: WearerAgeClass::Adult,
            waist_girth_mm: 160.0,
            hip_girth_mm: 200.0,
            thigh_girth_mm: 120.0,
            cuff_girth_mm: 80.0,
            leg_length_below_crotch_mm: 80.0,
            crotch_to_hip_mm: 40.0,
            hip_to_waist_mm: 40.0,
            cuff_rib_courses: 2,
            waist_rib_courses: 2,
            rib_kind: RibKind::Rib1x1,
            cam_setting: 4.0,
            yarn_id: "synthetic-test-yarn".into(),
            left_leg_carrier: CarrierId("1".into()),
            right_leg_carrier: CarrierId("2".into()),
        };
        (spec, gauge, profile)
    }

    fn body_design() -> (Measurements, BodyTrousersSpec) {
        let body = Measurements(json!({
            "waist": 150.0, "hip": 180.0, "thigh": 100.0, "ankle": 81.0
        }));
        let design = BodyTrousersSpec {
            name: "synthetic measured trousers".into(),
            wearer_age_class: WearerAgeClass::Adult,
            waist_ease_mm: 11.0,
            hip_ease_mm: 21.0,
            thigh_ease_mm: 21.0,
            ankle_ease_mm: -2.0,
            leg_length_below_crotch_mm: 81.0,
            crotch_to_hip_mm: 41.0,
            hip_to_waist_mm: 39.0,
            cuff_rib_courses: 2,
            waist_rib_courses: 2,
            rib_kind: RibKind::Rib1x1,
            cam_setting: 4.0,
            yarn_id: "synthetic-test-yarn".into(),
            left_leg_carrier: CarrierId("1".into()),
            right_leg_carrier: CarrierId("2".into()),
        };
        (body, design)
    }

    // Independent operation replay: knitting consumes the declared ordered parents;
    // splits preserve the old identity, transfers reverse each crossed hook stack,
    // and the final operator drop leaves no live loops or discarded leg ancestry.
    fn replay_parentage(doc: &KnitDoc, program: &KnitoutProgram) {
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        let order: Vec<_> = doc
            .passes
            .iter()
            .flat_map(|pass| pass.stitch_ids.iter().copied())
            .collect();
        let mut hooks = BTreeMap::<Needle, Vec<u32>>::new();
        let mut formed = 0;
        for operation in &program.ops {
            match operation {
                KnitoutOp::Knit { needle, .. } | KnitoutOp::Tuck { needle, .. } => {
                    let node = nodes[&order[formed]];
                    let actual = hooks.remove(needle).unwrap_or_default();
                    let expected: Vec<_> =
                        node.parents.iter().map(|parent| parent.stitch_id).collect();
                    assert_eq!(actual, expected, "ordered parents for node {}", node.id);
                    assert_eq!(
                        matches!(operation, KnitoutOp::Tuck { .. }),
                        node.kind == LoopKind::CastOn
                    );
                    hooks.insert(*needle, vec![node.id]);
                    formed += 1;
                }
                KnitoutOp::Split { from, to, .. } => {
                    let node = nodes[&order[formed]];
                    assert_eq!(node.kind, LoopKind::Increase);
                    let old = hooks.remove(from).expect("split source is live");
                    assert_eq!(old, vec![node.parents[0].stitch_id]);
                    assert!(
                        !hooks.contains_key(to),
                        "split cannot overwrite another leg loop"
                    );
                    hooks.insert(*to, old);
                    hooks.insert(*from, vec![node.id]);
                    formed += 1;
                }
                KnitoutOp::Xfer { from, to } => {
                    let mut stack = hooks.remove(from).expect("transfer source is live");
                    stack.reverse();
                    hooks.entry(*to).or_default().extend(stack);
                }
                KnitoutOp::Drop { needle } => {
                    assert!(
                        hooks.remove(needle).is_some(),
                        "only the live final loop may drop"
                    );
                }
                _ => {}
            }
        }
        assert_eq!(formed, doc.stitches.len());
        assert!(
            hooks.is_empty(),
            "no leg, retained split or waist loop may remain stranded"
        );
    }

    #[test]
    fn trousers_join_real_leg_ancestors_and_bind_every_retained_split_loop() {
        let (spec, gauge, profile) = fixture();
        let doc = draft_branched_trousers(&spec, &gauge, &profile).unwrap();
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        assert_eq!(
            doc.metadata["boundary_rings"],
            "left_ankle_cuff,right_ankle_cuff,waist"
        );
        assert_eq!(doc.metadata["connected_split_count"], "16");
        assert_eq!(doc.metadata["join_course"], "21");
        assert_eq!(doc.metadata["hip_course"], "30");
        assert_eq!(doc.metadata["waist_course"], "40");
        assert_eq!(doc.metadata["bind_off_course"], "43");
        assert_eq!(doc.metadata["crotch_stitch_count"], "46");
        // At the last left-inner-edge increase, both neighboring leg hooks
        // exist. The left split must still use its own independently carried edge.
        assert!(doc.stitches.iter().any(|node| {
            node.course == 17
                && node.bed == Bed::Front
                && node.wale == 20
                && node.carrier_ids == vec![spec.left_leg_carrier.clone()]
                && node.split_to
                    == Some(SplitDestination {
                        bed: Bed::Front,
                        wale: 22,
                    })
        }));
        let joins: Vec<_> = doc
            .stitches
            .iter()
            .filter(|node| node.course == 21 && node.parents.len() == 2)
            .collect();
        assert_eq!(joins.len(), 2);
        assert_eq!(
            joins.iter().map(|node| node.bed).collect::<BTreeSet<_>>(),
            BTreeSet::from([Bed::Front, Bed::Back])
        );
        for join in joins {
            assert_eq!(join.kind, LoopKind::Decrease);
            assert_eq!(
                nodes[&join.parents[0].stitch_id].carrier_ids,
                vec![spec.right_leg_carrier.clone()]
            );
            assert_eq!(
                nodes[&join.parents[1].stitch_id].carrier_ids,
                vec![spec.left_leg_carrier.clone()]
            );
        }
        let cast_ons: Vec<_> = doc
            .stitches
            .iter()
            .filter(|node| node.kind == LoopKind::CastOn)
            .collect();
        assert_eq!(cast_ons.len(), 32);
        assert!(cast_ons.iter().all(|node| node.course == 0));
        let mut consumed = BTreeMap::<u32, usize>::new();
        for node in &doc.stitches {
            for (index, parent) in node.parents.iter().enumerate() {
                assert_eq!(usize::from(parent.stack_pos), index);
                if node.kind != LoopKind::Increase {
                    *consumed.entry(parent.stitch_id).or_default() += 1;
                }
            }
            if let Some(destination) = node.split_to {
                assert!(node.course > spec.cuff_rib_courses && node.course < 20);
                assert_eq!(node.bed, destination.bed);
                assert_eq!((node.wale - destination.wale).abs(), 2);
            }
        }
        let final_id = doc.stitches.last().unwrap().id;
        for node in &doc.stitches {
            assert_eq!(
                consumed.get(&node.id).copied().unwrap_or(0),
                usize::from(node.id != final_id),
                "loop {} consumed exactly once",
                node.id
            );
        }
        assert_eq!(doc.stitches.last().unwrap().kind, LoopKind::BindOff);
        assert_eq!(doc.yarn_runs[0].end_course, 43);
        assert_eq!(doc.yarn_runs[1].end_course, 20);
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let readback = parse_knitout(&bundle.program.to_knitout_text().unwrap()).unwrap();
        replay_parentage(&doc, &readback);
        assert!(!bundle.cert.four_claims.fit_claimed);
        assert!(!bundle.cert.physical_knitting_validated);
        assert!(!bundle.cert.hardware_execution_authorized);
    }

    #[test]
    fn trousers_compile_connected_half_gauge_splits_for_gripper_and_hooked_profiles() {
        let (spec, mut gauge, _) = fixture();
        let mut hooked = MachineProfile::shima_seiki_12e_handoff();
        hooked.id = "synthetic-trousers-hooked-vbed".into();
        hooked.backend_kind = crate::knit::MachineBackendKind::KnitoutV2;
        hooked.has_sliders = false;
        for profile in [MachineProfile::kniterate_7e(), hooked] {
            gauge.needle_pitch_mm = profile.needle_pitch_mm;
            gauge.yarn_tex = Some(100.0);
            let qualification = KnitSwatchQualification {
                id: "synthetic-trousers-qualification".into(),
                material_sha256: "synthetic-trousers-material".into(),
                machine_sha256: profile.canonical_sha256().unwrap(),
                yarn_lot_id: "synthetic-test-lot".into(),
                was_washed_and_blocked: true,
                wales_per_100mm: gauge.wales_per_100mm,
                courses_per_100mm: gauge.courses_per_100mm,
                thickness_mm: gauge.thickness_mm.unwrap(),
                cam_stitch_setting: spec.cam_setting,
                wick_dispersion_mm: None,
                shrinkage_axial_pct: None,
                yarn_intake_drift_eps: Some(0.0),
                yarn_intake_drift_sigma_eta: Some(0.01),
                evidence: Evidence::Measured,
                source: Source {
                    reference: "test:synthetic-trousers-qualification".into(),
                    accessed_on: "2026-11-28".into(),
                    note: "Synthetic software admission fixture; no physical machine experiment."
                        .into(),
                },
                method: "synthetic test values".into(),
                conditioning: BTreeMap::new(),
                allow_estimates: false,
            };
            let doc = draft_branched_trousers(&spec, &gauge, &profile).unwrap();
            let bundle = compile_knit_doc(
                &doc,
                &profile,
                Some(&qualification),
                Some("synthetic-trousers-material"),
                None,
            )
            .unwrap();
            let readback = parse_knitout(&bundle.program.to_knitout_text().unwrap()).unwrap();
            replay_parentage(&doc, &readback);
            assert_eq!(
                readback
                    .ops
                    .iter()
                    .filter(|op| matches!(op, KnitoutOp::Split { .. }))
                    .count(),
                16
            );
            assert!(
                readback
                    .ops
                    .iter()
                    .any(|op| if profile.has_yarn_inserting_hooks {
                        matches!(op, KnitoutOp::InHook { .. })
                    } else {
                        matches!(op, KnitoutOp::In { .. })
                    })
            );
            assert!(!bundle.cert.physical_knitting_validated);
            assert!(!bundle.cert.hardware_execution_authorized);
            let mut reordered = doc.clone();
            reordered.stitches.reverse();
            let second = compile_knit_doc(
                &reordered,
                &profile,
                Some(&qualification),
                Some("synthetic-trousers-material"),
                None,
            )
            .unwrap();
            assert_eq!(
                bundle.program.to_knitout_text().unwrap(),
                second.program.to_knitout_text().unwrap()
            );
        }
    }

    #[test]
    fn trousers_body_dispatch_preserves_signed_ease_exact_residuals_and_model_basis() {
        let (_, gauge, profile) = fixture();
        let (body, design) = body_design();
        let input_json = json!({
            "garment": "trousers", "machine": profile.id, "gauge": gauge,
            "use_priors": false, "design": design,
        })
        .to_string();
        let input = BodyKnitInput::from_json(&input_json).unwrap();
        assert_eq!(input.garment_name(), "trousers");
        assert_eq!(input.measurement_names(), TROUSERS_BODY_MEASUREMENTS);
        for basis in [
            BodySizingBasis::FusedMeasurements,
            BodySizingBasis::ModelFit,
        ] {
            let (doc, value) = input.draft(&body, basis, &profile).unwrap();
            let report: BodyTrousersReport = serde_json::from_value(value).unwrap();
            for (key, actual, residual) in [
                ("waist_girth_mm", 160.0, -1.0),
                ("hip_girth_mm", 200.0, -1.0),
                ("thigh_girth_mm", 120.0, -1.0),
                ("cuff_girth_mm", 80.0, 1.0),
            ] {
                let dimension = &report.dimensions[key];
                assert_eq!(dimension.actual_mm, actual);
                assert_eq!(dimension.residual_mm, residual);
                assert_eq!(dimension.basis, basis);
                assert_eq!(dimension.sigma_mm, None);
            }
            assert_eq!(report.dimensions["cuff_girth_mm"].ease_mm, Some(-2.0));
            assert_eq!(
                report.dimensions["leg_length_below_crotch_mm"].residual_mm,
                -1.0
            );
            assert_eq!(report.dimensions["crotch_to_hip_mm"].residual_mm, -1.0);
            assert_eq!(report.dimensions["hip_to_waist_mm"].residual_mm, 1.0);
            assert_eq!(
                report.dimensions["hip_to_waist_mm"].basis,
                BodySizingBasis::GarmentDesign
            );
            assert_eq!(report.crotch_join_girth_mm, 230.0);
            assert_eq!(report.total_length_with_waist_rib_mm, 168.0);
            assert_eq!(report.bind_off_height_mm, 4.0);
            assert_eq!(
                doc.metadata["body_sizing"],
                serde_json::to_string(&report).unwrap()
            );
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            assert!(!bundle.cert.four_claims.fit_claimed);
        }
        let mut unknown: serde_json::Value = serde_json::from_str(&input_json).unwrap();
        unknown["design"]["inseam_mm"] = json!(81.0);
        assert!(BodyKnitInput::from_json(&unknown.to_string()).is_err());
        assert!(input.check_wearer_age(Some(30.0)).is_err());
    }

    #[test]
    fn trousers_refuse_unformable_growth_join_shaping_capacity_and_budget() {
        let (spec, gauge, profile) = fixture();
        let mut narrow = profile.clone();
        narrow.needle_count = 47;
        assert_eq!(
            draft_branched_trousers(&spec, &gauge, &narrow)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let mut single = profile.clone();
        single.has_back_bed = false;
        assert!(draft_branched_trousers(&spec, &gauge, &single).is_err());
        let kh930 = MachineProfile::brother_kh930_ayab();
        let mut kh930_spec = spec.clone();
        kh930_spec.left_leg_carrier = CarrierId("A".into());
        kh930_spec.right_leg_carrier = CarrierId("B".into());
        assert_eq!(
            draft_branched_trousers(&kh930_spec, &gauge, &kh930)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let mut hooks = profile.clone();
        hooks.max_loops_per_hook = 1;
        assert!(draft_branched_trousers(&spec, &gauge, &hooks).is_err());
        let mut repeated_carrier = spec.clone();
        repeated_carrier.right_leg_carrier = repeated_carrier.left_leg_carrier.clone();
        assert!(draft_branched_trousers(&repeated_carrier, &gauge, &profile).is_err());
        let mut bad = spec.clone();
        bad.hip_girth_mm = 240.0;
        assert!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .message
                .contains("crotch")
        );
        bad = spec.clone();
        bad.thigh_girth_mm = 400.0;
        bad.leg_length_below_crotch_mm = 16.0;
        bad.cuff_rib_courses = 0;
        assert!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .message
                .contains("increases")
        );
        bad = spec.clone();
        bad.thigh_girth_mm = 400.0;
        bad.crotch_to_hip_mm = 16.0;
        assert!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .message
                .contains("narrowing")
        );
        bad = spec.clone();
        bad.cuff_rib_courses = 19;
        assert!(draft_branched_trousers(&bad, &gauge, &profile).is_err());
        bad = spec.clone();
        bad.waist_rib_courses = u32::MAX;
        assert_eq!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
        bad = spec.clone();
        bad.leg_length_below_crotch_mm = f64::MAX;
        assert_eq!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
        bad = spec.clone();
        bad.thigh_girth_mm = f64::NAN;
        assert_eq!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
        bad = spec;
        bad.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;
        assert_eq!(
            draft_branched_trousers(&bad, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );
    }

    #[test]
    fn trousers_missing_body_evidence_and_invalid_signed_ease_refuse() {
        let (_, gauge, profile) = fixture();
        let (mut body, mut design) = body_design();
        body.0.as_object_mut().unwrap().remove("ankle");
        assert!(
            draft_trousers_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &design,
                &gauge,
                &profile
            )
            .unwrap_err()
            .message
            .contains("ankle")
        );
        body.0["ankle"] = json!(81.0);
        design.ankle_ease_mm = -81.0;
        assert!(
            draft_trousers_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &design,
                &gauge,
                &profile
            )
            .is_err()
        );
        design.ankle_ease_mm = f64::NAN;
        assert_eq!(
            draft_trousers_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &design,
                &gauge,
                &profile
            )
            .unwrap_err()
            .code,
            RefusalCode::NonFinite
        );
        design.ankle_ease_mm = 0.0;
        assert!(
            draft_trousers_from_body(
                &body,
                BodySizingBasis::GarmentDesign,
                &design,
                &gauge,
                &profile
            )
            .is_err()
        );
    }

    #[test]
    fn trousers_support_configurable_rib_kinds_and_refuse_zero_rib_non_default() {
        let (spec, gauge, profile) = fixture();
        let (body, design) = body_design();

        let legacy_spec = serde_json::to_string(&spec).unwrap();
        assert!(!legacy_spec.contains("rib_kind"));
        let roundtrip_spec: BranchedTrousersSpec = serde_json::from_str(&legacy_spec).unwrap();
        assert_eq!(roundtrip_spec.rib_kind, RibKind::Rib1x1);

        let legacy_design = serde_json::to_string(&design).unwrap();
        assert!(!legacy_design.contains("rib_kind"));
        let roundtrip_design: BodyTrousersSpec = serde_json::from_str(&legacy_design).unwrap();
        assert_eq!(roundtrip_design.rib_kind, RibKind::Rib1x1);

        let mut no_rib = spec.clone();
        no_rib.cuff_rib_courses = 0;
        no_rib.waist_rib_courses = 0;
        no_rib.rib_kind = RibKind::Garter;
        let err = draft_branched_trousers(&no_rib, &gauge, &profile).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("rib_kind 'garter'"));

        for rib_kind in [RibKind::Rib2x2, RibKind::Garter, RibKind::Seed] {
            let mut variant = design.clone();
            variant.rib_kind = rib_kind;
            let draft = draft_trousers_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &variant,
                &gauge,
                &profile,
            )
            .unwrap();
            assert_eq!(draft.doc.metadata["rib_kind"], rib_kind.name());
            assert_eq!(draft.report.resolved_spec.rib_kind, rib_kind);
            compile_knit_doc(&draft.doc, &profile, None, None, None)
                .unwrap_or_else(|e| panic!("trousers {:?}: {e:?}", rib_kind));
        }
    }
}
