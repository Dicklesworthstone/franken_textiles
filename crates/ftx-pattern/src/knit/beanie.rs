//! Body-sized tubular beanie with a ribbed brim, four symmetric crown decreases per
//! shaping round and a small bound opening that must be permanently sewn closed.
//! A head tape supplies circumference only; height, ease and finishing remain design choices.

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use crate::BodyMeasure;

use super::body_draft::{BodyDimension, BodySizingBasis, check_wearer_age};
use super::draft::{HalfGaugeRounds, RibKind, is_default_rib};
use super::{
    Bed, CarrierId, GaugeSpec, KNIT_SCHEMA, KnitDoc, MachineBackendKind, MachineProfile,
    WearerAgeClass, YarnRun,
};

/// The head tape is the only body dimension consumed; no hat height is inferred from it.
pub const BEANIE_BODY_MEASUREMENTS: [&str; 1] = ["head"];
const MAX_COURSES: u32 = 5_000;
const MAX_STITCHES: u64 = 100_000;
const CROWN_STITCHES: u32 = 8;

/// Explicit measured-beanie design. All lengths describe relaxed, blocked knitting.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyBeanieSpec {
    /// Garment name.
    pub name: String,
    /// Required class; a wearable hat cannot use calibration-swatch exemptions.
    pub wearer_age_class: WearerAgeClass,
    /// Signed relaxed circumference minus the body head tape, in mm.
    pub head_ease_mm: f64,
    /// Brim-to-crown body height, including the rib courses, excluding edge finishing.
    pub body_height_mm: f64,
    /// Shaped crown depth above the body, excluding the terminal bind-off and crown seam.
    pub crown_depth_mm: f64,
    /// Rib rounds inside the authored body height; zero selects a plain brim.
    pub brim_rib_courses: u32,
    /// Rib border pattern for the brim (`rib_1x1` by default).
    #[serde(default, skip_serializing_if = "is_default_rib")]
    pub rib_kind: RibKind,
    /// Explicit machine/yarn cam setting; no stiffness or gauge is inferred from it.
    pub cam_setting: f64,
    /// Stated yarn identifier; export qualification remains independent.
    pub yarn_id: String,
    /// One available yarn supply for the whole tube.
    pub carrier_id: CarrierId,
}

impl BodyBeanieSpec {
    /// Check the explicit safety class against supplied source age.
    ///
    /// # Errors
    /// Invalid age or a classification that disagrees with the source.
    pub fn check_wearer_age(&self, age_months: Option<f64>) -> Result<(), Refusal> {
        check_wearer_age(self.wearer_age_class, age_months)
    }
}

/// Construction zone; each record describes one complete front/back round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeanieZone {
    /// Initial loops, not counted as a formed body-height round.
    CastOn,
    /// Alternating front/purl loops on each side of the tube.
    Rib,
    /// Plain body above the rib.
    Body,
    /// Crown with zero or four decreases according to the exact schedule.
    Crown,
    /// Terminal linked bind-off, not a sewn crown closure.
    BindOff,
}

/// Actual discrete round schedule, independent of display rounding.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BeanieCourse {
    /// Exact `StitchNode.course` used by both passes.
    pub course: u32,
    /// Construction zone of this round.
    pub zone: BeanieZone,
    /// Total across both sides; each side has half as many stitches.
    pub stitch_count: u32,
    /// Exact relaxed circumference from this count and stated gauge.
    pub relaxed_girth_mm: f64,
    /// Number of previous live loops consumed in addition to ordinary one-to-one knitting.
    pub decreases: u32,
}

/// Body/design source and the actual bounded crown construction.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BodyBeanieReport {
    /// Original authored design, including signed ease.
    pub design: BodyBeanieSpec,
    /// Exact body/design requests and their unrounded quantization residuals.
    pub dimensions: BTreeMap<String, BodyDimension>,
    /// Formed body rounds; does not include cast-on or bind-off.
    pub body_course_count: u32,
    /// Formed crown rounds; some are plain rounds between decreases.
    pub crown_course_count: u32,
    /// Actual shape and rib decisions for every emitted round.
    pub courses: Vec<BeanieCourse>,
    /// Width of either half of the small terminal opening, before sewing it shut.
    pub crown_seam_edge_length_mm: f64,
    /// Always true: the linked terminal bind-off leaves a small opening, not a closed cap.
    pub crown_requires_sewing: bool,
    /// Source-independent construction instructions and model limits.
    pub notes: Vec<String>,
}

/// Ordinary knitting document plus source-aware sizing and finishing instructions.
#[derive(Clone, Debug)]
pub struct BodyBeanieDraft {
    /// Canonical knitting graph, admitted by the ordinary compiler/VM.
    pub doc: KnitDoc,
    /// Separate body/design and quantization basis.
    pub report: BodyBeanieReport,
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn design_dimension(requested: f64, actual: f64) -> BodyDimension {
    BodyDimension {
        basis: BodySizingBasis::GarmentDesign,
        measurement: None,
        body_value_mm: None,
        sigma_mm: None,
        ease_mm: None,
        requested_mm: requested,
        actual_mm: actual,
        residual_mm: actual - requested,
    }
}

/// Draft a bottom-up ribbed beanie from the canonical `head` girth and explicit design.
///
/// The hat uses one half-gauge tube. A shaping round removes one edge loop at each end
/// of each side, merging it with the adjacent retained loop. At most four loops are
/// removed per round; all parents are consumed exactly once. The last eight stitches
/// are bound off in a continuous chain. Permanently sewing that small opening shut is
/// an explicit finishing operation, not a machine-generated closure or a drawstring.
///
/// # Errors
/// Missing/invalid head evidence, impossible dimensions, budget/capacity violations,
/// unavailable carrier/back bed, unsupported cam or insufficient crown shaping depth.
pub fn draft_beanie_from_body(
    body: &dyn BodyMeasure,
    basis: BodySizingBasis,
    design: &BodyBeanieSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<BodyBeanieDraft, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    if basis == BodySizingBasis::GarmentDesign {
        return Err(invalid("head girth requires a measurement or model basis"));
    }
    if design.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "a beanie is wearable and cannot use calibration-swatch exemptions",
        ));
    }
    if design.name.trim().is_empty() || design.yarn_id.trim().is_empty() {
        return Err(invalid("beanie requires non-empty name and yarn_id"));
    }
    CarrierId::new(design.carrier_id.as_str())?;
    if !profile.has_back_bed
        || (profile.backend_kind == MachineBackendKind::BrotherAyab
            && !profile.automated_carriage_control)
        || profile.needle_count > i32::MAX as u32
        || !profile.carrier_ids.contains(&design.carrier_id)
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "tubular beanie requires two addressable main beds with automated transfer/racking support (or hand-knit) and an available yarn carrier",
        ));
    }
    let head = body
        .value("head")
        .map_err(|_| invalid("measured beanie requires body measurement 'head'"))?;
    for (name, value) in [
        ("head", head),
        ("head_ease_mm", design.head_ease_mm),
        ("body_height_mm", design.body_height_mm),
        ("crown_depth_mm", design.crown_depth_mm),
        ("cam_setting", design.cam_setting),
    ] {
        Refusal::finite(name, value)?;
    }
    let girth = head + design.head_ease_mm;
    Refusal::finite("finished head girth", girth)?;
    if head <= 0.0 || girth <= 0.0 || design.body_height_mm <= 0.0 || design.crown_depth_mm <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "head, finished circumference, body height and crown depth must be positive",
        ));
    }
    let sigma = body.sigma("head");
    if sigma.is_some_and(|value| !value.is_finite() || value < 0.0) {
        return Err(invalid("invalid body uncertainty for 'head'"));
    }
    if design.cam_setting < profile.cam_setting_range[0]
        || design.cam_setting > profile.cam_setting_range[1]
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "beanie cam setting is outside the selected machine range",
        ));
    }
    let pitch = gauge.blocked_wale_pitch_mm();
    let height = gauge.blocked_course_height_mm();
    Refusal::finite("blocked wale pitch", pitch)?;
    Refusal::finite("blocked course height", height)?;
    let rounded_stitches = (girth / pitch / 4.0).round() * 4.0;
    if !rounded_stitches.is_finite() || rounded_stitches > f64::from(profile.needle_count) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "rounded beanie circumference exceeds the half-gauge bed capacity",
        ));
    }
    if rounded_stitches < 12.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "beanie circumference must provide at least twelve stitches at the selected gauge",
        ));
    }
    let stitch_count = rounded_stitches as u32;
    Refusal::finite(
        "actual beanie circumference",
        f64::from(stitch_count) * pitch,
    )?;
    let count_courses = |length: f64| -> Result<u32, Refusal> {
        let count = (length / height).round();
        if !count.is_finite() || count > f64::from(MAX_COURSES) {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "beanie height exceeds the course allocation cap",
            ));
        }
        if count < 1.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "each beanie height must provide at least one round at the selected gauge",
            ));
        }
        Ok(count as u32)
    };
    let body_courses = count_courses(design.body_height_mm)?;
    let crown_courses = count_courses(design.crown_depth_mm)?;
    Refusal::finite(
        "requested formed height",
        design.body_height_mm + design.crown_depth_mm,
    )?;
    Refusal::finite(
        "actual formed height",
        f64::from(body_courses + crown_courses) * height,
    )?;
    let decrease_rounds = (stitch_count - CROWN_STITCHES) / 4;
    if crown_courses < decrease_rounds {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "beanie crown needs at least {decrease_rounds} rounds ({:.6} mm at this gauge) to consume all loops with four decreases per shaping round; requested {crown_courses}",
                f64::from(decrease_rounds) * height,
            ),
        )
        .repair("increase the explicit crown depth or choose a qualified coarser wale gauge"));
    }
    if design.brim_rib_courses > body_courses {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "beanie brim rib must fit inside the authored body height",
        ));
    }
    if design.brim_rib_courses == 0 && design.rib_kind != RibKind::Rib1x1 {
        return Err(invalid(format!(
            "rib_kind '{}' requires brim_rib_courses > 0",
            design.rib_kind.name()
        ))
        .repair("supply brim_rib_courses > 0 or omit rib_kind"));
    }
    let terminal_course = body_courses + crown_courses + 1;
    if terminal_course > MAX_COURSES
        || u64::from(terminal_course + 1) * u64::from(stitch_count) > MAX_STITCHES
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "beanie exceeds the 5000-course or 100000-stitch allocation budget",
        ));
    }
    let mut builder = HalfGaugeRounds {
        yarn_id: &design.yarn_id,
        cam_setting: design.cam_setting,
        profile,
        loop_length_mm: 2.6 * pitch,
        stitches: Vec::new(),
        passes: Vec::new(),
    };
    let per_side = (stitch_count / 2) as i32;
    let cast_on = [Bed::Front, Bed::Back]
        .into_iter()
        .flat_map(|bed| (0..per_side).map(move |wale| ((bed, wale), Vec::new())))
        .collect();
    let mut current = builder.push_with_rib(
        0,
        &design.carrier_id,
        &cast_on,
        (design.brim_rib_courses > 0).then_some((design.rib_kind, 0)),
        false,
    )?;
    let mut courses = vec![BeanieCourse {
        course: 0,
        zone: BeanieZone::CastOn,
        stitch_count,
        relaxed_girth_mm: f64::from(stitch_count) * pitch,
        decreases: 0,
    }];
    for course in 1..=body_courses {
        let parents = current
            .iter()
            .map(|(position, id)| (*position, vec![*id]))
            .collect();
        let rib = course <= design.brim_rib_courses;
        current = builder.push_with_rib(
            course,
            &design.carrier_id,
            &parents,
            rib.then_some((design.rib_kind, course)),
            false,
        )?;
        courses.push(BeanieCourse {
            course,
            zone: if rib {
                BeanieZone::Rib
            } else {
                BeanieZone::Body
            },
            stitch_count,
            relaxed_girth_mm: f64::from(stitch_count) * pitch,
            decreases: 0,
        });
    }
    let mut previous_decreases = 0;
    for step in 1..=crown_courses {
        // Integer scheduling distributes every required four-loop decrease without
        // rounding drift and cannot introduce more than one such decrease per round.
        let completed_decreases = step * decrease_rounds / crown_courses;
        let left = completed_decreases as i32;
        let right = per_side - completed_decreases as i32 - 1;
        let mut parents = BTreeMap::new();
        for bed in [Bed::Front, Bed::Back] {
            for wale in left..=right {
                parents.insert((bed, wale), vec![current[&(bed, wale)]]);
            }
            if completed_decreases > previous_decreases {
                parents
                    .get_mut(&(bed, left))
                    .expect("retained left edge")
                    .push(current[&(bed, left - 1)]);
                parents
                    .get_mut(&(bed, right))
                    .expect("retained right edge")
                    .push(current[&(bed, right + 1)]);
            }
        }
        let course = body_courses + step;
        current = builder.push(course, &design.carrier_id, &parents, false, false)?;
        let count = stitch_count - 4 * completed_decreases;
        courses.push(BeanieCourse {
            course,
            zone: BeanieZone::Crown,
            stitch_count: count,
            relaxed_girth_mm: f64::from(count) * pitch,
            decreases: 4 * (completed_decreases - previous_decreases),
        });
        previous_decreases = completed_decreases;
    }
    let terminal = current
        .iter()
        .map(|(position, id)| (*position, vec![*id]))
        .collect();
    builder.push(terminal_course, &design.carrier_id, &terminal, false, true)?;
    courses.push(BeanieCourse {
        course: terminal_course,
        zone: BeanieZone::BindOff,
        stitch_count: CROWN_STITCHES,
        relaxed_girth_mm: f64::from(CROWN_STITCHES) * pitch,
        decreases: 0,
    });
    let mut dimensions = BTreeMap::from([
        (
            "head_girth_mm".into(),
            BodyDimension {
                basis,
                measurement: Some("head".into()),
                body_value_mm: Some(head),
                sigma_mm: sigma,
                ease_mm: Some(design.head_ease_mm),
                requested_mm: girth,
                actual_mm: f64::from(stitch_count) * pitch,
                residual_mm: f64::from(stitch_count) * pitch - girth,
            },
        ),
        (
            "body_height_mm".into(),
            design_dimension(design.body_height_mm, f64::from(body_courses) * height),
        ),
        (
            "crown_depth_mm".into(),
            design_dimension(design.crown_depth_mm, f64::from(crown_courses) * height),
        ),
    ]);
    dimensions.insert(
        "formed_height_mm".into(),
        design_dimension(
            design.body_height_mm + design.crown_depth_mm,
            f64::from(body_courses + crown_courses) * height,
        ),
    );
    let crown_seam_edge_length_mm = f64::from(CROWN_STITCHES / 2) * pitch;
    let report = BodyBeanieReport {
        design: design.clone(), dimensions, body_course_count: body_courses,
        crown_course_count: crown_courses, courses, crown_seam_edge_length_mm,
        crown_requires_sewing: true,
        notes: vec![
            "The canonical head girth supplies circumference only. Signed ease and both heights are authored design choices; relaxed gauge does not establish stretch, pressure, head passage or physical fit.".into(),
            format!("After the continuous bind-off, permanently sew the front and back crown edges together (four bound stitches on each side, {crown_seam_edge_length_mm} mm per edge at the stated gauge). Secure and weave in the final chain and seam ends. The graph retains the small open crown; sewing is a separate manual finishing step, not a drawstring or a machine-executed closure."),
            "Body and crown heights count formed rounds, excluding cast-on, terminal bind-off and seam take-up. Rib uses the same supplied blocked gauge; no separate rib contraction or folded-brim allowance is inferred.".into(),
            "Per-stitch yarn length is the existing geometric estimate 2.6 times blocked wale pitch, not a measured cam-to-yarn calibration or a physical yarn-purchase guarantee.".into(),
        ],
    };
    let yarn_m = builder
        .stitches
        .iter()
        .map(|stitch| stitch.yarn_length_mm.unwrap_or(0.0))
        .sum::<f64>()
        / 1000.0;
    let tube_structure = if design.rib_kind == RibKind::Rib1x1 {
        "half_gauge_1x1_rib".to_string()
    } else {
        format!("half_gauge_{}", design.rib_kind.name())
    };
    let mut metadata = BTreeMap::from([
        ("pathway".into(), "body_sized_tubular_beanie".into()),
        ("tube_structure".into(), tube_structure),
        ("surface_topology".into(), "annular_unplaced".into()),
        (
            "crown_closure".into(),
            "manual_permanent_sewn_seam_required".into(),
        ),
        ("manual_finishing".into(), report.notes.join("\n")),
        (
            "body_sizing".into(),
            serde_json::to_string(&report).map_err(|error| invalid(error.to_string()))?,
        ),
    ]);
    if design.rib_kind != RibKind::Rib1x1 {
        metadata.insert("rib_kind".into(), design.rib_kind.name().into());
    }
    let doc = KnitDoc {
        schema: KNIT_SCHEMA.into(),
        name: design.name.clone(),
        wearer_age_class: design.wearer_age_class,
        gauge: gauge.clone(),
        stitches: builder.stitches,
        passes: builder.passes,
        short_row_turns: Vec::new(),
        cable_groups: Vec::new(),
        yarn_runs: vec![YarnRun {
            run_id: 0,
            carrier_id: design.carrier_id.clone(),
            yarn_id: design.yarn_id.clone(),
            start_course: 0,
            end_course: terminal_course,
            total_yarn_length_m: yarn_m,
            cut_tail_mm: Some(15.0),
        }],
        has_hood_or_neck_drawstring: false,
        metadata,
    };
    doc.validate()?;
    Ok(BodyBeanieDraft { doc, report })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Measurements;
    use crate::knit::{BodyKnitInput, KnitSwatchQualification, LoopKind, compile_knit_doc};
    use crate::materials::{Evidence, Source};
    use serde_json::json;

    fn fixture(profile: &MachineProfile) -> (Measurements, BodyBeanieSpec, GaugeSpec) {
        let body = Measurements(json!({"head":480.0}));
        let design = BodyBeanieSpec {
            name: "synthetic-ribbed-beanie".into(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            head_ease_mm: -21.0,
            body_height_mm: 101.0,
            crown_depth_mm: 91.0,
            brim_rib_courses: 8,
            rib_kind: RibKind::Rib1x1,
            cam_setting: 7.0,
            yarn_id: "synthetic-100tex".into(),
            carrier_id: CarrierId("1".into()),
        };
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(100.0),
            thickness_mm: Some(1.0),
            relaxed_after_wash: true,
        };
        (body, design, gauge)
    }

    fn qualification(profile: &MachineProfile, gauge: &GaugeSpec) -> KnitSwatchQualification {
        KnitSwatchQualification {
            id: "synthetic-beanie-software-qualification".into(),
            material_sha256: "e".repeat(64),
            machine_sha256: profile.canonical_sha256().unwrap(),
            yarn_lot_id: "synthetic-no-physical-yarn".into(),
            was_washed_and_blocked: true,
            wales_per_100mm: gauge.wales_per_100mm,
            courses_per_100mm: gauge.courses_per_100mm,
            thickness_mm: 1.0,
            cam_stitch_setting: 7.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.001),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "synthetic:beanie-program".into(),
                accessed_on: "2026-11-28".into(),
                note: "Synthetic numerical fixture; no measured yarn or garment".into(),
            },
            method: "synthetic compiler/VM replay".into(),
            conditioning: BTreeMap::new(),
            allow_estimates: true,
        }
    }

    #[test]
    fn crown_consumes_every_loop_and_preserves_exact_head_and_height_residuals() {
        let profile = MachineProfile::hand_knit(4.0);
        let (body, design, gauge) = fixture(&profile);
        let draft = draft_beanie_from_body(
            &body,
            BodySizingBasis::FusedMeasurements,
            &design,
            &gauge,
            &profile,
        )
        .unwrap();
        let dimensions = &draft.report.dimensions;
        assert_eq!(
            dimensions["head_girth_mm"].measurement.as_deref(),
            Some("head")
        );
        assert_eq!(dimensions["head_girth_mm"].body_value_mm, Some(480.0));
        assert_eq!(dimensions["head_girth_mm"].ease_mm, Some(-21.0));
        assert_eq!(dimensions["head_girth_mm"].requested_mm, 459.0);
        assert_eq!(dimensions["head_girth_mm"].actual_mm, 460.0);
        assert_eq!(dimensions["head_girth_mm"].residual_mm, 1.0);
        assert_eq!(dimensions["body_height_mm"].residual_mm, -1.0);
        assert_eq!(dimensions["crown_depth_mm"].residual_mm, 1.0);
        assert_eq!(dimensions["formed_height_mm"].actual_mm, 192.0);
        assert!(draft.report.crown_requires_sewing);
        assert_eq!(draft.report.crown_seam_edge_length_mm, 20.0);
        assert_eq!(draft.report.courses.last().unwrap().relaxed_girth_mm, 40.0);
        assert!(draft.doc.metadata["manual_finishing"].contains("permanently sew"));
        let mut consumed = vec![0; draft.doc.stitches.len()];
        for stitch in &draft.doc.stitches {
            for (stack, parent) in stitch.parents.iter().enumerate() {
                assert_eq!(stack, usize::from(parent.stack_pos));
                consumed[parent.stitch_id as usize] += 1;
            }
            if stitch.kind == LoopKind::Decrease {
                assert_eq!(stitch.parents.len(), 2);
            }
        }
        assert_eq!(consumed.pop(), Some(0));
        assert!(consumed.iter().all(|&count| count == 1));
        assert_eq!(draft.doc.stitches.last().unwrap().kind, LoopKind::BindOff);
        assert_eq!(
            draft
                .report
                .courses
                .iter()
                .map(|c| c.decreases)
                .sum::<u32>(),
            84
        );
        assert!(
            draft
                .report
                .courses
                .iter()
                .all(|c| c.decreases == 0 || c.decreases == 4)
        );
        assert_eq!(
            draft
                .report
                .courses
                .iter()
                .filter(|c| c.zone == BeanieZone::Rib)
                .count(),
            8
        );
        for (round, passes) in draft
            .report
            .courses
            .iter()
            .zip(draft.doc.passes.as_chunks::<2>().0)
        {
            assert_eq!(
                passes[0].stitch_ids.len() + passes[1].stitch_ids.len(),
                round.stitch_count as usize
            );
        }
    }

    #[test]
    fn infant_beanie_compiles_on_hook_and_gripper_machines_with_unchanged_safety_gates() {
        for profile in [
            MachineProfile::generic_vbed_12e(),
            MachineProfile::kniterate_7e(),
        ] {
            let (body, design, gauge) = fixture(&profile);
            let draft = draft_beanie_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &design,
                &gauge,
                &profile,
            )
            .unwrap();
            let qual = qualification(&profile, &gauge);
            assert_eq!(
                compile_knit_doc(&draft.doc, &profile, None, None, None)
                    .unwrap_err()
                    .code,
                RefusalCode::UnqualifiedProcess
            );
            let first = compile_knit_doc(
                &draft.doc,
                &profile,
                Some(&qual),
                Some(&qual.material_sha256),
                None,
            )
            .unwrap();
            let second = compile_knit_doc(
                &draft.doc,
                &profile,
                Some(&qual),
                Some(&qual.material_sha256),
                None,
            )
            .unwrap();
            assert_eq!(
                first.program.to_knitout_text().unwrap(),
                second.program.to_knitout_text().unwrap()
            );
            assert!(!first.cert.hardware_execution_authorized);
            assert!(!first.cert.physical_knitting_validated);
            assert!(!first.cert.four_claims.fit_claimed);
        }
    }

    #[test]
    fn shared_measured_dispatch_uses_only_head_and_retains_model_basis() {
        let profile = MachineProfile::hand_knit(4.0);
        let (body, design, gauge) = fixture(&profile);
        let input = json!({"garment":"beanie", "machine":"hand-knit", "gauge":gauge, "design":design, "use_priors":false});
        let shared = BodyKnitInput::from_json(&input.to_string()).unwrap();
        assert_eq!(shared.measurement_names(), &["head"]);
        assert_eq!(shared.garment_name(), "beanie");
        shared.check_wearer_age(Some(30.0)).unwrap();
        assert!(shared.check_wearer_age(Some(36.0)).is_err());
        let (doc, report) = shared
            .draft(&body, BodySizingBasis::ModelFit, &profile)
            .unwrap();
        assert_eq!(report["dimensions"]["head_girth_mm"]["basis"], "MODEL_FIT");
        assert_eq!(
            report["dimensions"]["body_height_mm"]["basis"],
            "GARMENT_DESIGN"
        );
        compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let mut wrong = input.clone();
        wrong["garment"] = json!("unknown");
        assert!(BodyKnitInput::from_json(&wrong.to_string()).is_err());
        wrong = input.clone();
        wrong["design"]["head_circumference"] = json!(500.0);
        assert!(BodyKnitInput::from_json(&wrong.to_string()).is_err());
        wrong = input;
        wrong.as_object_mut().unwrap().remove("garment");
        assert!(BodyKnitInput::from_json(&wrong.to_string()).is_err());
    }

    #[test]
    fn crown_capacity_missing_head_and_wearable_exemptions_refuse() {
        let profile = MachineProfile::hand_knit(4.0);
        let (body, mut design, gauge) = fixture(&profile);
        let draft = |body: &dyn BodyMeasure, design: &BodyBeanieSpec| {
            draft_beanie_from_body(
                body,
                BodySizingBasis::FusedMeasurements,
                design,
                &gauge,
                &profile,
            )
        };
        design.crown_depth_mm = 4.0;
        let shallow = draft(&body, &design).unwrap_err();
        assert_eq!(shallow.code, RefusalCode::MachineStateInfeasible);
        assert!(shallow.message.contains("at least 21 rounds"));
        design.crown_depth_mm = 91.0;
        assert!(
            draft(&Measurements(json!({"chest":480.0})), &design)
                .unwrap_err()
                .message
                .contains("head")
        );
        design.head_ease_mm = -480.0;
        assert_eq!(
            draft(&body, &design).unwrap_err().code,
            RefusalCode::OutOfRange
        );
        design.head_ease_mm = f64::NAN;
        assert_eq!(
            draft(&body, &design).unwrap_err().code,
            RefusalCode::NonFinite
        );
        design.head_ease_mm = 1e20;
        assert_eq!(
            draft(&body, &design).unwrap_err().code,
            RefusalCode::MachineStateInfeasible
        );
        design.head_ease_mm = -21.0;
        design.body_height_mm = 1e20;
        assert_eq!(
            draft(&body, &design).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        design.body_height_mm = 101.0;
        design.brim_rib_courses = 26;
        assert_eq!(
            draft(&body, &design).unwrap_err().code,
            RefusalCode::OutOfRange
        );
        design.brim_rib_courses = 8;
        design.wearer_age_class = WearerAgeClass::CalibrationSwatchOnly;
        assert_eq!(
            draft(&body, &design).unwrap_err().code,
            RefusalCode::MaterialProcessHazard
        );
        design.wearer_age_class = WearerAgeClass::InfantUnder3;
        let kh930 = MachineProfile::brother_kh930_ayab();
        let mut ayab_design = design;
        ayab_design.carrier_id = CarrierId("A".into());
        ayab_design.cam_setting = 6.0;
        let mut ayab_gauge = gauge;
        ayab_gauge.needle_pitch_mm = kh930.needle_pitch_mm;
        assert_eq!(
            draft_beanie_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &ayab_design,
                &ayab_gauge,
                &kh930,
            )
            .unwrap_err()
            .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    #[test]
    fn beanie_supports_configurable_rib_kinds_and_refuses_zero_brim_non_default() {
        let profile = MachineProfile::kniterate_7e();
        let (body, design, gauge) = fixture(&profile);

        let legacy_json = serde_json::to_string(&design).unwrap();
        assert!(!legacy_json.contains("rib_kind"));
        let roundtrip: BodyBeanieSpec = serde_json::from_str(&legacy_json).unwrap();
        assert_eq!(roundtrip.rib_kind, RibKind::Rib1x1);

        let mut no_rib = design.clone();
        no_rib.brim_rib_courses = 0;
        no_rib.rib_kind = RibKind::Seed;
        let err = draft_beanie_from_body(
            &body,
            BodySizingBasis::FusedMeasurements,
            &no_rib,
            &gauge,
            &profile,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("rib_kind 'seed'"));

        let qual = qualification(&profile, &gauge);
        for rib_kind in [RibKind::Rib2x2, RibKind::Garter, RibKind::Seed] {
            let mut variant = design.clone();
            variant.rib_kind = rib_kind;
            let draft = draft_beanie_from_body(
                &body,
                BodySizingBasis::FusedMeasurements,
                &variant,
                &gauge,
                &profile,
            )
            .unwrap();
            assert_eq!(draft.doc.metadata["rib_kind"], rib_kind.name());
            assert_eq!(
                draft.doc.metadata["tube_structure"],
                format!("half_gauge_{}", rib_kind.name())
            );
            let bundle = compile_knit_doc(
                &draft.doc,
                &profile,
                Some(&qual),
                Some(&qual.material_sha256),
                None,
            )
            .unwrap_or_else(|e| panic!("beanie {:?}: {e:?}", rib_kind));
            assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
        }
    }
}
