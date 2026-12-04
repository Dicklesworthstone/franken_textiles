//! Brother KH-930 / KH-270 open AYAB backend (`FTX-K07`, `ftx-n4ao`):
//! emits a 1-bit PNG (`<= 200` px KH-930 / `<= 114` px KH-270) and certified manual carriage
//! controls, ordered stops, printable instructions and CSV for both single-bed stockinette
//! (`automated_needle_selection: false`) and single-bed 2-color Fair Isle (`KC-I` + `MC`,
//! `automated_needle_selection: true`, white/0 = Feeder A, black/1 = Feeder B).
//! Held-needle passes, tuck/slip selection modes and two-bed ribber/circular schedules refuse.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ftx_core::receipt::sha256_hex;
use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::knit::{
    Bed, CalibrationSwatchCaps, CompiledKnitBundle, CourseDir, KnitDoc, KnitMachineCert,
    KnitSafetyContext, KnitoutOp, LoopKind, MachineBackendKind, MachineProfile, StitchNode,
    WearerAgeClass, verify_knitout_program,
};
use serde::{Deserialize, Serialize};

/// Brother AYAB knitting mode corresponding to hardware bed setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AyabMode {
    /// Single main bed (KH-930 / KH-270 without ribber).
    Singlebed,
    /// Main bed + KR-850 ribber classic 2-color jacquard/rib.
    RibberClassic,
    /// Tubular circular knitting on main bed + ribber.
    Circular,
}

/// Synchronized manual operator instruction at a specific course row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AyabOperatorStep {
    /// Next 1-based source image row; height + 1 means after the final row.
    /// Use after_pass_index for the exact manual stop position.
    pub row_number: u32,
    /// Human operator action (e.g. `"manual_edge_decrease"`, `"bed_transfer_to_ribber"`, `"short_row_turn"`).
    pub action: String,
    /// Exact needle positions affected.
    pub detail: String,
    /// Execute after this many completed source passes; zero means before the first.
    pub after_pass_index: u32,
    /// Zero-based source Knitout operation, when copied from the certified program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_op_index: Option<usize>,
}

/// One source pass with controls the operator must set manually.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AyabPass {
    /// One-based execution order; the cast-on operation is explicitly manual.
    pub pass_index: u32,
    /// One-based companion image row, read from bottom to top.
    pub row_number: u32,
    /// Original zero-based source course.
    pub source_course: u32,
    /// Increasing or decreasing absolute needle index.
    pub direction: CourseDir,
    /// Inclusive lower physical needle index, counted from zero at the left.
    pub start_needle: u32,
    /// Inclusive upper physical needle index.
    pub stop_needle: u32,
    /// First needle in actual execution order.
    pub first_needle: u32,
    /// Last needle in actual execution order.
    pub last_needle: u32,
    /// Source carrier identity (`"A+B"` on 2-color Fair Isle rows; single-yarn stockinette rows use feeder A).
    pub carrier_id: String,
    /// Physical feeder used by this pass (`"A"`, `"B"`, or `"A+B"` on 2-color Fair Isle rows).
    pub feeder: String,
    /// Source yarn, retained independently of the carrier token (`"main / contrast"` on Fair Isle rows).
    pub yarn_id: String,
    /// Exact source dial value in tenths, never an inferred loop length.
    pub cam_setting_tenths: i32,
    /// True for a row of initial loops that the operator must cast on manually.
    pub manual_cast_on: bool,
    /// Occupied main-bed needles outside this pass that must remain held.
    pub held_needles: Vec<u32>,
    /// Physical Brother carriage mode (`"KC-I+MC"` during 2-color Fair Isle needle selection,
    /// `"NL"` on plain stockinette border rows in a Fair Isle session; omitted on plain stockinette exports).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carriage_mode: Option<String>,
}

/// Synchronized `ayab_session_checklist.json` emitted alongside the 1-bit AYAB PNG.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AyabSessionChecklist {
    /// Schema tag (`"ftx-ayab-checklist/2"`); adds source-bound manual pass controls.
    pub schema: String,
    /// Machine profile ID (`brother-kh930-ayab` or `brother-kh270-ayab`).
    pub machine_id: String,
    /// AYAB operating mode.
    pub mode: AyabMode,
    /// Always `false` on manual-carriage Brother machines.
    pub automated_carriage_control: bool,
    /// Pattern width in needles (`<= 200` KH-930 / `<= 114` KH-270).
    pub width_needles: u32,
    /// Pattern height in courses.
    pub height_courses: u32,
    /// SHA-256 of the companion 1-bit indexed PNG.
    pub png_sha256: String,
    /// Exact source document, including its metadata.
    pub source_pattern_sha256: String,
    /// Certified Knitout program whose passes and pauses were checked.
    pub program_sha256: String,
    /// Inclusive lower compiler-centered image index, zero-based from the left.
    pub start_needle: u32,
    /// Inclusive upper compiler-centered image index.
    pub stop_needle: u32,
    /// `false` for manual stockinette (PNG is a carrier-color reference only);
    /// `true` for single-bed 2-color Fair Isle (AYAB drives KH-930/KH-270 needle selection from the PNG).
    pub automated_needle_selection: bool,
    /// Physical carriage passes in execution order.
    pub passes: Vec<AyabPass>,
    /// Ordered manual stops; preserve order when several follow the same pass.
    pub operator_steps: Vec<AyabOperatorStep>,
}

/// Complete Brother AYAB export bundle.
#[derive(Clone, Debug)]
pub struct AyabExportBundle {
    /// Un-antialiased 1-bit indexed PNG bytes (2-color black/white palette).
    pub png_bytes: Vec<u8>,
    /// SHA-256 of `png_bytes`.
    pub png_sha256: String,
    /// Synchronized manual-carriage checklist.
    pub checklist: AyabSessionChecklist,
    /// Pretty deterministic JSON of `checklist`.
    pub checklist_json: String,
    /// Printable manual controls and every ordered source pause.
    pub instructions_text: String,
    /// Stable CSV table of pass controls and ordered operator stops.
    pub schedule_csv: String,
    /// Sealed `ftx-machine-cert/1` (`automated_carriage_control: false`).
    pub cert: KnitMachineCert,
}

/// Exports single-bed stockinette (`automated_needle_selection: false`) or single-bed 2-color
/// Fair Isle (`KC-I` + `MC`, `automated_needle_selection: true`) with a verified 1-bit indexed
/// PNG (white/0 = Feeder A, black/1 = Feeder B), exact manual pass controls, synchronized carrier
/// and carriage stops, printable instructions and a CSV schedule.
/// Every loop formation and source pause is checked against the certified program and re-verified
/// through the V-bed VM (including child/infant interior float caps).
/// Held-needle passes, tuck/slip selection modes, mixed stitch dials and two-bed schedules refuse.
///
/// # Errors
/// [`RefusalCode::MachineStateInfeasible`] if width exceeds the machine needle count or profile is
/// not `MachineBackendKind::BrotherAyab`.
pub fn export_brother_ayab(
    doc: &KnitDoc,
    profile: &MachineProfile,
    bundle: &CompiledKnitBundle,
) -> Result<AyabExportBundle, Refusal> {
    let cert = &bundle.cert;
    doc.validate()?;
    profile.validate()?;
    cert.verify_integrity()?;
    if profile.backend_kind != MachineBackendKind::BrotherAyab {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "Brother AYAB exporter requires BrotherAyab profile (got {:?})",
                profile.backend_kind
            ),
        ));
    }
    let machine_sha256 = profile.canonical_sha256()?;
    if cert.machine_sha256 != machine_sha256 {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "Brother AYAB certificate machine_sha256 does not match target MachineProfile",
        ));
    }
    if cert.automated_carriage_control {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "Brother AYAB certificate must report automated_carriage_control = false",
        ));
    }
    if cert.wearer_age_class != doc.wearer_age_class {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "Brother AYAB certificate wearer_age_class does not match KnitDoc",
        ));
    }
    if doc.wearer_age_class.is_child() && doc.has_hood_or_neck_drawstring {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "EN 14682 child-safety refusal: Brother AYAB export refuses hood or neck drawstrings on child/infant knitwear",
        )
        .repair("remove hood/neck drawstrings and replace with ribbed shaping or concealed snaps"));
    }
    if doc.wearer_age_class.is_infant() && doc.short_row_turns.iter().any(|turn| !turn.anchored) {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "infant-safety refusal: Brother AYAB export refuses unanchored short-row eyelet holes on infant (<3 yr) knitwear",
        )
        .repair("anchor every short-row turn with a wrap-and-turn or German short-row double stitch"));
    }

    let primary_carrier = profile.carrier_ids.first().ok_or_else(|| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            "Brother AYAB machine profile must declare at least one yarn carrier",
        )
    })?;
    let secondary_carrier = profile.carrier_ids.get(1);

    let declared_carriers: BTreeSet<&str> = profile
        .carrier_ids
        .iter()
        .map(ftx_pattern::knit::CarrierId::as_str)
        .collect();
    let mut used_carriers: BTreeSet<&str> = BTreeSet::new();
    let mut course_carriers: BTreeMap<u32, BTreeSet<&str>> = BTreeMap::new();
    let mut min_w = i32::MAX;
    let mut max_w = i32::MIN;
    let mut max_c = 0u32;
    let mut has_back = false;
    let mut grid_entries: BTreeMap<(u32, i32), (&str, &str)> = BTreeMap::new();
    let mut primary_origin: Option<(u32, i32, &str)> = None;

    for st in &doc.stitches {
        if st.bed.is_slider() {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "stitch {} uses slider bed {:?}, which Brother AYAB machines do not support",
                    st.id, st.bed
                ),
            ));
        }
        if st.carrier_ids.len() > 1 {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "stitch {} uses {} plated carriers; Brother AYAB 1-bit PNG can encode at most one yarn carrier per stitch",
                    st.id,
                    st.carrier_ids.len()
                ),
            )
            .repair("use single-carrier stitches or export via Knitout v2 for plated multi-feeder knitting"));
        }
        let mut stitch_carrier = primary_carrier.as_str();
        if let Some(cid) = st.carrier_ids.first() {
            if !declared_carriers.contains(cid.as_str()) {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!(
                        "stitch {} uses carrier '{}' which is not declared on Brother AYAB profile '{}'",
                        st.id,
                        cid.as_str(),
                        profile.id
                    ),
                )
                .repair("map stitches to the machine profile's declared A/B yarn feeders"));
            }
            stitch_carrier = cid.as_str();
            used_carriers.insert(cid.as_str());
            course_carriers
                .entry(st.course)
                .or_default()
                .insert(cid.as_str());
            if used_carriers.len() > 2 {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!(
                        "Brother AYAB 1-bit indexed PNG supports at most 2 yarn colors/carriers (pattern uses {})",
                        used_carriers.len()
                    ),
                )
                .repair("reduce the pattern to 2 carriers or export bed-separated Knitout v2 / hand-knit charts"));
            }
            if cid.as_str() == primary_carrier.as_str()
                && primary_origin.is_none_or(|(c, w, _)| (st.course, st.wale) < (c, w))
            {
                primary_origin = Some((st.course, st.wale, st.yarn_id.as_str()));
            }
        }
        min_w = min_w.min(st.wale);
        max_w = max_w.max(st.wale);
        max_c = max_c.max(st.course);
        if st.bed == Bed::Back {
            has_back = true;
        }
        if grid_entries
            .insert((st.course, st.wale), (stitch_carrier, st.yarn_id.as_str()))
            .is_some()
        {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AYAB cannot encode multiple bed operations at course {}, wale {} in one image pixel",
                    st.course, st.wale
                ),
            )
            .repair("use the bed-separated charts and reviewed Knitout program; a separate AYAB carriage-pass schedule is required for this pattern"));
        }
    }

    if doc.metadata.contains_key("hem_join_course")
        || doc.metadata.contains_key("hem_left_carrier")
        || doc.metadata.contains_key("hem_right_carrier")
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "Brother AYAB manual carriage workflow does not support divided-hem outlines (hem_join_course) with two simultaneous lower hem carriers",
        )
        .repair(
            "export the verified Knitout v2 program and bed-separated hand-knit charts, or draft a continuous hem outline",
        ));
    }

    let shoulder_start = match doc.metadata.get("shoulder_start_course") {
        Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
            unsupported_manual(
                "AYAB split-shoulder schedule requires a valid shoulder_start_course",
            )
        })?),
        None => None,
    };
    let is_fair_isle = course_carriers.iter().any(|(&course, carriers)| {
        carriers.len() > 1 && shoulder_start.is_none_or(|sh| course < sh)
    });
    let primary_yarn_id = primary_origin.map(|(_, _, yarn)| yarn);
    // White (bit 0) maps to Feeder A (`primary_carrier`); black (bit 1) maps to Feeder B
    // (`secondary_carrier` in 2-color Fair Isle, or secondary carrier reference in stockinette).
    // Plain main-yarn shoulders above a Fair Isle band (where AYAB selection is disengaged)
    // render white/0 so the 1-bit PNG reflects the motif band cleanly.
    let grid: BTreeMap<(u32, i32), bool> = grid_entries
        .into_iter()
        .map(|((course, wale), (cid, yarn))| {
            let bit = if is_fair_isle && shoulder_start.is_some_and(|sh| course >= sh) {
                primary_yarn_id.is_some_and(|py| yarn != py)
            } else {
                cid != primary_carrier.as_str()
            };
            ((course, wale), bit)
        })
        .collect();
    if is_fair_isle {
        let Some(secondary) = secondary_carrier else {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "Brother AYAB 2-color Fair Isle requires two declared yarn feeders on profile '{}'",
                    profile.id
                ),
            )
            .repair("use a Brother AYAB profile declaring both Feeder A and Feeder B carriers"));
        };
        if used_carriers
            .iter()
            .any(|&cid| cid != primary_carrier.as_str() && cid != secondary.as_str())
        {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "Brother AYAB 2-color Fair Isle requires stitches to use Feeder A ('{}') and Feeder B ('{}') exclusively",
                    primary_carrier.as_str(),
                    secondary.as_str()
                ),
            )
            .repair("map Fair Isle main and contrast yarns to the profile's first two feeders (A and B)"));
        }
    }

    let width_i64 = i64::from(max_w) - i64::from(min_w) + 1;
    let height_u64 = u64::from(max_c) + 1;
    if width_i64 <= 0 || width_i64 > i64::from(profile.needle_count) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "AYAB image width {width_i64} needles exceeds machine '{}' limit {}",
                profile.id, profile.needle_count
            ),
        ));
    }
    if height_u64 > 10_000 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("AYAB image height {height_u64} courses exceeds 10000-row export budget"),
        ));
    }
    let width = width_i64 as u32;
    let height = height_u64 as u32;
    if has_back {
        return Err(unsupported_manual(
            "AYAB ribber and circular knitting require a separate synchronized two-bed schedule",
        ));
    }
    // Compare the sealed byte identity and target before reading any manual controls.
    if cert.program_sha256 != bundle.program.canonical_text_sha256()?
        || bundle.program.header.machine != profile.id
        || bundle.program.header.width != profile.needle_count
        || bundle.program.header.gauge != format!("{:.1}", profile.gauge_e)
        || bundle.program.header.position != "Center"
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "AYAB compiled program, certificate, or centered machine target does not match",
        ));
    }
    let source_sha256 = doc.compilation_source_sha256()?;
    if bundle
        .program
        .header
        .extra
        .get(ftx_pattern::knit::ir::KNIT_SOURCE_SHA256_HEADER)
        != Some(&source_sha256)
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "AYAB source yarn, gauge, topology or metadata does not match the source bound into the certified program",
        )
        .repair("recompile this source document with its own admitted yarn, gauge and qualification before exporting"));
    }
    let (passes, operator_steps) = manual_schedule(
        doc,
        profile,
        bundle,
        min_w,
        width,
        height,
        is_fair_isle,
        primary_carrier.as_str(),
        secondary_carrier.map(ftx_pattern::knit::CarrierId::as_str),
    )?;
    let calibration = doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly;
    let context = KnitSafetyContext {
        wearer_age_class: doc.wearer_age_class,
        blocked_wale_pitch_mm: doc.gauge.blocked_wale_pitch_mm(),
        source_doc: Some(doc),
        speed_fraction: calibration.then_some(CalibrationSwatchCaps::MAX_SPEED_FRACTION),
        takedown_fraction: calibration.then_some(CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION),
    };
    verify_knitout_program(&bundle.program, profile, &context)?;

    // Encode exact 1-bit indexed PNG (color type 3, bit depth 1, 2-entry PLTE: white=[255,255,255], black=[0,0,0]).
    // Top row of PNG corresponds to final course `max_c` so AYAB knits bottom-up cleanly!
    let stride = (width as usize).div_ceil(8);
    let mut raw = Vec::with_capacity((height as usize) * (stride + 1));
    for y in 0..height {
        let course = max_c - y;
        raw.push(0u8); // filter type 0 (None)
        let mut row = vec![0u8; stride];
        for x in 0..width {
            let wale = min_w + x as i32;
            let bit = *grid.get(&(course, wale)).unwrap_or(&false);
            if bit {
                let byte_idx = (x as usize) / 8;
                let shift = 7 - ((x as usize) % 8);
                row[byte_idx] |= 1u8 << shift;
            }
        }
        raw.extend_from_slice(&row);
    }
    let png_bytes = encode_1bit_indexed_png(width, height, &raw);
    verify_ayab_1bit_png(&png_bytes, width, height)?;
    let png_sha256 = sha256_hex(&png_bytes);

    let checklist = AyabSessionChecklist {
        schema: "ftx-ayab-checklist/2".to_string(),
        machine_id: profile.id.clone(),
        mode: AyabMode::Singlebed,
        automated_carriage_control: false,
        width_needles: width,
        height_courses: height,
        png_sha256: png_sha256.clone(),
        source_pattern_sha256: doc.canonical_sha256()?,
        program_sha256: cert.program_sha256.clone(),
        start_needle: (profile.needle_count - width) / 2,
        stop_needle: (profile.needle_count - width) / 2 + width - 1,
        automated_needle_selection: is_fair_isle,
        passes,
        operator_steps,
    };
    let checklist_json = serde_json::to_string_pretty(&checklist).map_err(|e| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            format!("cannot serialize AYAB checklist: {e}"),
        )
    })?;

    let (instructions_text, schedule_csv) = printable_schedule(&checklist, profile);
    Ok(AyabExportBundle {
        png_bytes,
        png_sha256,
        checklist,
        checklist_json,
        instructions_text,
        schedule_csv,
        cert: cert.clone(),
    })
}

fn unsupported_manual(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::MachineStateInfeasible, message).repair(
        "retain the verified Knitout and bed-separated charts; this AYAB workflow supports one single-yarn stockinette pass per course with manual cast-on and finishing",
    )
}

#[derive(Debug)]
struct ManualSplitShoulders {
    start_course: u32,
    gap_stitch_ids: BTreeSet<u32>,
    gap_min_wale: i32,
    gap_max_wale: i32,
    left_carrier: String,
    right_carrier: String,
}

impl ManualSplitShoulders {
    fn read(doc: &KnitDoc) -> Result<Option<Self>, Refusal> {
        let Some(raw_start) = doc.metadata.get("shoulder_start_course") else {
            return Ok(None);
        };
        if doc.metadata.get("held_gap_finishing").map(String::as_str)
            != Some("manual_before_branches")
            || doc.metadata.contains_key("upper_branch_carriers")
        {
            return Ok(None);
        }
        let start_course = raw_start.parse::<u32>().map_err(|_| {
            unsupported_manual(
                "AYAB split-shoulder schedule requires a valid shoulder_start_course",
            )
        })?;
        if start_course == 0 {
            return Err(unsupported_manual(
                "AYAB split-shoulder schedule requires shoulder_start_course > 0",
            ));
        }
        let left_carrier = doc
            .metadata
            .get("left_shoulder_carrier")
            .cloned()
            .ok_or_else(|| {
                unsupported_manual("AYAB split-shoulder schedule requires left_shoulder_carrier")
            })?;
        let right_carrier = doc
            .metadata
            .get("right_shoulder_carrier")
            .cloned()
            .ok_or_else(|| {
                unsupported_manual("AYAB split-shoulder schedule requires right_shoulder_carrier")
            })?;
        if left_carrier == right_carrier {
            return Err(unsupported_manual(
                "AYAB split-shoulder schedule requires distinct left and right shoulder carriers",
            ));
        }
        let raw_ids = doc.metadata.get("held_neck_stitch_ids").ok_or_else(|| {
            unsupported_manual("AYAB split-shoulder schedule requires held_neck_stitch_ids")
        })?;
        let mut gap_stitch_ids = BTreeSet::new();
        for token in raw_ids.split(',') {
            let id = token.parse::<u32>().map_err(|_| {
                unsupported_manual("AYAB split-shoulder schedule has invalid held_neck_stitch_ids")
            })?;
            if !gap_stitch_ids.insert(id) {
                return Err(unsupported_manual(
                    "AYAB split-shoulder schedule has duplicate held_neck_stitch_ids",
                ));
            }
        }
        if gap_stitch_ids.is_empty() {
            return Err(unsupported_manual(
                "AYAB split-shoulder schedule requires at least one held neckline gap stitch",
            ));
        }
        let mut gap_wales = BTreeSet::new();
        for st in doc
            .stitches
            .iter()
            .filter(|st| gap_stitch_ids.contains(&st.id))
        {
            if st.course != start_course - 1 || st.bed != Bed::Front {
                return Err(unsupported_manual(
                    "AYAB neckline gap stitches must sit on the front bed immediately before shoulder_start_course",
                ));
            }
            gap_wales.insert(st.wale);
        }
        if gap_wales.len() != gap_stitch_ids.len() {
            return Err(unsupported_manual(
                "AYAB neckline gap stitches must resolve to unique front-bed wales",
            ));
        }
        let gap_min_wale = *gap_wales.first().expect("nonempty gap wales");
        let gap_max_wale = *gap_wales.last().expect("nonempty gap wales");
        if i64::from(gap_max_wale) - i64::from(gap_min_wale) + 1 != gap_wales.len() as i64 {
            return Err(unsupported_manual(
                "AYAB neckline gap stitches must form one contiguous center interval",
            ));
        }
        Ok(Some(Self {
            start_course,
            gap_stitch_ids,
            gap_min_wale,
            gap_max_wale,
            left_carrier,
            right_carrier,
        }))
    }
}

#[derive(Debug)]
struct StockinettePass<'a> {
    direction: CourseDir,
    nodes: Vec<&'a StitchNode>,
    is_split_shoulder: bool,
    edge_cast_on_wales: Vec<i32>,
}

fn validate_outer_edge_cast_ons(
    course: u32,
    nodes: &[&StitchNode],
    prev_span: Option<(i32, i32)>,
) -> Result<Vec<i32>, Refusal> {
    let mut edge_cast_ons = Vec::new();
    let has_non_cast_on = nodes.iter().any(|n| n.kind != LoopKind::CastOn);
    for &node in nodes {
        if node.kind != LoopKind::CastOn {
            continue;
        }
        if course == 0 {
            continue;
        }
        let Some((prev_lo, prev_hi)) = prev_span else {
            return Err(unsupported_manual(format!(
                "course {course} mixes cast-on controls without a preceding working span"
            )));
        };
        if !has_non_cast_on || (node.wale >= prev_lo && node.wale <= prev_hi) {
            return Err(unsupported_manual(format!(
                "course {course} mixes feeder, yarn, cam, or cast-on controls within one carriage pass"
            )));
        }
        edge_cast_ons.push(node.wale);
    }
    edge_cast_ons.sort_unstable();
    Ok(edge_cast_ons)
}

fn source_passes(doc: &KnitDoc) -> Result<Vec<StockinettePass<'_>>, Refusal> {
    let split = ManualSplitShoulders::read(doc)?;
    let mut raw_passes: Vec<(CourseDir, Vec<&StitchNode>, bool)> = Vec::new();
    if doc.passes.is_empty() {
        if doc.metadata.contains_key("shoulder_start_course") && split.is_none() {
            return Err(unsupported_manual(
                "held-shoulder scheduling requires explicit source passes for AYAB",
            ));
        }
        let mut courses: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
        for node in &doc.stitches {
            courses.entry(node.course).or_default().push(node);
        }
        let mut direction = CourseDir::Plus;
        let mut last_pass_dir: Option<CourseDir> = None;
        let mut branch_next_dir: BTreeMap<&str, CourseDir> = BTreeMap::new();
        let mut retired_branches: BTreeSet<&str> = BTreeSet::new();
        for (course, mut nodes) in courses {
            if let Some(ref sp) = split
                && course >= sp.start_course
            {
                let mut sections: Vec<(CourseDir, Vec<&StitchNode>)> = Vec::new();
                for (carrier, initial) in [
                    (sp.left_carrier.as_str(), CourseDir::Plus),
                    (sp.right_carrier.as_str(), CourseDir::Minus),
                ] {
                    let dir = *branch_next_dir.get(carrier).unwrap_or(&initial);
                    let mut section: Vec<&StitchNode> = nodes
                        .iter()
                        .copied()
                        .filter(|n| n.carrier_ids.first().is_some_and(|c| c.as_str() == carrier))
                        .collect();
                    if section.is_empty() {
                        if course == sp.start_course {
                            return Err(unsupported_manual(format!(
                                "course {course} omits a declared split-shoulder branch for carrier '{carrier}'"
                            )));
                        }
                        retired_branches.insert(carrier);
                        continue;
                    }
                    if retired_branches.contains(carrier) {
                        return Err(unsupported_manual(format!(
                            "course {course} resumes retired split-shoulder branch for carrier '{carrier}'"
                        )));
                    }
                    section.sort_by_key(|n| n.wale);
                    if dir == CourseDir::Minus {
                        section.reverse();
                    }
                    branch_next_dir.insert(carrier, dir.reversed());
                    sections.push((dir, section));
                }
                if sections.is_empty() {
                    return Err(unsupported_manual(format!(
                        "course {course} omits every declared split-shoulder branch"
                    )));
                }
                while !sections.is_empty() {
                    let pick = sections
                        .iter()
                        .position(|(dir, _)| last_pass_dir != Some(*dir))
                        .unwrap_or(0);
                    let (dir, section) = sections.remove(pick);
                    raw_passes.push((dir, section, true));
                    last_pass_dir = Some(dir);
                }
                continue;
            }
            nodes.sort_by_key(|node| node.wale);
            if direction == CourseDir::Minus {
                nodes.reverse();
            }
            raw_passes.push((direction, nodes, false));
            last_pass_dir = Some(direction);
            direction = direction.reversed();
        }
    } else {
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        for pass in &doc.passes {
            if pass.stitch_ids.is_empty() {
                return Err(unsupported_manual("AYAB source pass cannot be empty"));
            }
            let ordered: Vec<_> = pass
                .stitch_ids
                .iter()
                .map(|id| {
                    nodes.get(id).copied().ok_or_else(|| {
                        Refusal::new(
                            RefusalCode::InvalidDocument,
                            format!("AYAB source pass references missing stitch {id}"),
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let is_split = split
                .as_ref()
                .is_some_and(|sp| ordered[0].course >= sp.start_course);
            if is_split {
                raw_passes.push((pass.direction, ordered, true));
            } else if let Some((direction, previous, false)) = raw_passes.last_mut()
                && previous[0].course == ordered[0].course
            {
                if *direction != pass.direction {
                    return Err(unsupported_manual(
                        "AYAB requires a separate image schedule for multiple directional passes in one source course",
                    ));
                }
                previous.extend(ordered);
            } else {
                raw_passes.push((pass.direction, ordered, false));
            }
        }
    }

    let mut passes = Vec::with_capacity(raw_passes.len());
    let mut expected_course = 0u32;
    let mut prev_body_span: Option<(i32, i32)> = None;
    let mut prev_branch_span: BTreeMap<String, (i32, i32)> = BTreeMap::new();
    let mut split_course_seen: Option<(u32, BTreeSet<String>)> = None;
    let mut prev_split_carriers: BTreeSet<String> = BTreeSet::new();
    let mut retired_split_carriers: BTreeSet<String> = BTreeSet::new();
    for (direction, nodes, is_split_shoulder) in raw_passes {
        let first = nodes[0];
        let first_cid = first
            .carrier_ids
            .first()
            .map(ftx_pattern::knit::CarrierId::as_str)
            .ok_or_else(|| {
                unsupported_manual(format!("stitch {} has no yarn carrier", first.id))
            })?;
        if is_split_shoulder {
            let split_start = split
                .as_ref()
                .map(|sp| sp.start_course)
                .unwrap_or(first.course);
            match split_course_seen {
                Some((c, ref mut carriers)) if c == first.course => {
                    if !carriers.insert(first_cid.to_string()) || carriers.len() > 2 {
                        return Err(unsupported_manual(format!(
                            "course {} has duplicate or excess split-shoulder passes",
                            first.course
                        )));
                    }
                    if retired_split_carriers.contains(first_cid) {
                        return Err(unsupported_manual(format!(
                            "course {} resumes retired split-shoulder carrier '{first_cid}'",
                            first.course
                        )));
                    }
                }
                Some((prev_c, carriers)) => {
                    if prev_c == split_start && carriers.len() != 2 {
                        return Err(unsupported_manual(
                            "AYAB split-shoulder start course requires both left and right shoulder passes",
                        ));
                    }
                    for old in &prev_split_carriers {
                        if !carriers.contains(old) {
                            retired_split_carriers.insert(old.clone());
                        }
                    }
                    prev_split_carriers = carriers;
                    expected_course += 1;
                    if first.course != expected_course {
                        return Err(unsupported_manual(
                            "AYAB source courses must start at zero and be consecutive; missing rows cannot be filled with invented knitting",
                        ));
                    }
                    if retired_split_carriers.contains(first_cid) {
                        return Err(unsupported_manual(format!(
                            "course {} resumes retired split-shoulder carrier '{first_cid}'",
                            first.course
                        )));
                    }
                    let mut next_carriers = BTreeSet::new();
                    next_carriers.insert(first_cid.to_string());
                    split_course_seen = Some((first.course, next_carriers));
                }
                None => {
                    if first.course != expected_course {
                        return Err(unsupported_manual(
                            "AYAB source courses must start at zero and be consecutive; missing rows cannot be filled with invented knitting",
                        ));
                    }
                    let mut next_carriers = BTreeSet::new();
                    next_carriers.insert(first_cid.to_string());
                    split_course_seen = Some((first.course, next_carriers));
                }
            }
        } else {
            if split_course_seen.is_some() || first.course != expected_course {
                return Err(unsupported_manual(
                    "AYAB source courses must start at zero and be consecutive; missing rows cannot be filled with invented knitting",
                ));
            }
            expected_course += 1;
        }
        let all_cast_on = first.course == 0;
        for &node in &nodes {
            if node.course != first.course {
                return Err(unsupported_manual(format!(
                    "AYAB source pass mixes courses {} and {}",
                    first.course, node.course
                )));
            }
            if node.bed != Bed::Front
                || !matches!(
                    node.kind,
                    LoopKind::CastOn | LoopKind::Knit | LoopKind::Decrease | LoopKind::BindOff
                )
            {
                return Err(unsupported_manual(format!(
                    "stitch {} needs a bed or needle-selection mode outside the single-bed stockinette workflow",
                    node.id
                )));
            }
            if node.carrier_ids != first.carrier_ids
                || node.yarn_id != first.yarn_id
                || node.cam_stitch_setting != first.cam_stitch_setting
                || (all_cast_on && node.kind != LoopKind::CastOn)
            {
                return Err(unsupported_manual(format!(
                    "course {} mixes feeder, yarn, cam, or cast-on controls within one carriage pass",
                    first.course
                )));
            }
        }
        for pair in nodes.windows(2) {
            let delta = i64::from(pair[1].wale) - i64::from(pair[0].wale);
            let expected = if direction == CourseDir::Plus { 1 } else { -1 };
            if delta != expected {
                return Err(unsupported_manual(format!(
                    "course {} requires an unrepresented interior hold or carrier movement",
                    first.course
                )));
            }
        }
        let lo = nodes[0].wale.min(nodes[nodes.len() - 1].wale);
        let hi = nodes[0].wale.max(nodes[nodes.len() - 1].wale);
        let prev_span = if is_split_shoulder {
            let cid = first.carrier_ids[0].as_str();
            if let Some(ref sp) = split {
                let on_left = cid == sp.left_carrier && hi < sp.gap_min_wale;
                let on_right = cid == sp.right_carrier && lo > sp.gap_max_wale;
                if !on_left && !on_right {
                    return Err(unsupported_manual(format!(
                        "course {} split-shoulder pass for carrier '{cid}' violates the declared neckline gap",
                        first.course
                    )));
                }
            }
            let prev = prev_branch_span.get(cid).copied().or(prev_body_span);
            prev_branch_span.insert(cid.to_string(), (lo, hi));
            prev
        } else {
            let prev = prev_body_span;
            prev_body_span = Some((lo, hi));
            prev
        };
        let edge_cast_on_wales = validate_outer_edge_cast_ons(first.course, &nodes, prev_span)?;
        passes.push(StockinettePass {
            direction,
            nodes,
            is_split_shoulder,
            edge_cast_on_wales,
        });
    }
    if let Some((last_split_c, carriers)) = split_course_seen
        && split
            .as_ref()
            .is_some_and(|sp| last_split_c == sp.start_course)
        && carriers.len() != 2
    {
        return Err(unsupported_manual(
            "AYAB split-shoulder start course requires both left and right shoulder passes",
        ));
    }
    Ok(passes)
}

fn brother_needle(index: u32, count: u32) -> String {
    let center = count / 2;
    if index < center {
        format!("L{}", center - index)
    } else {
        format!("R{}", index - center + 1)
    }
}

fn add_stop(
    stops: &mut Vec<AyabOperatorStep>,
    completed: u32,
    row_number: u32,
    source_op_index: Option<usize>,
    action: &str,
    detail: String,
) {
    stops.push(AyabOperatorStep {
        row_number,
        action: action.to_string(),
        detail,
        after_pass_index: completed,
        source_op_index,
    });
}

#[derive(Debug)]
struct SourceSubPass<'a> {
    direction: CourseDir,
    nodes: Vec<&'a StitchNode>,
}

#[derive(Debug)]
struct SourceCourse<'a> {
    course: u32,
    physical_direction: CourseDir,
    sub_passes: Vec<SourceSubPass<'a>>,
    start_wale: i32,
    stop_wale: i32,
    uses_secondary: bool,
    primary_yarn: Option<String>,
    secondary_yarn: Option<String>,
    single_carrier: Option<String>,
    single_yarn: Option<String>,
    cam_setting_tenths: i32,
    manual_cast_on: bool,
    is_split_shoulder: bool,
    edge_cast_on_wales: Vec<i32>,
}

fn check_cam_tenths(node: &StitchNode, profile: &MachineProfile) -> Result<i32, Refusal> {
    let dial = node.cam_stitch_setting.setting * 10.0;
    if !dial.is_finite()
        || dial < f64::from(i32::MIN)
        || dial > f64::from(i32::MAX)
        || node.cam_stitch_setting.setting != dial.round() / 10.0
        || node.cam_stitch_setting.machine_family != profile.id
    {
        return Err(unsupported_manual(
            "AYAB pass cam setting must use the target machine family and exact tenths",
        ));
    }
    Ok(dial.round() as i32)
}

fn source_fair_isle_courses<'a>(
    doc: &'a KnitDoc,
    profile: &MachineProfile,
    primary_carrier: &str,
    secondary_carrier: &str,
) -> Result<Vec<SourceCourse<'a>>, Refusal> {
    if doc.passes.is_empty() {
        return Err(unsupported_manual(
            "AYAB 2-color Fair Isle requires explicit source carrier passes (doc.passes) to synchronize Feeder A and Feeder B",
        ));
    }
    if !doc.short_row_turns.is_empty() {
        return Err(unsupported_manual(
            "AYAB 2-color Fair Isle does not support short-row turns without a verified holding-cam schedule",
        ));
    }
    let split = ManualSplitShoulders::read(doc)?;
    let nodes_by_id: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
    let mut grouped: Vec<(u32, Vec<SourceSubPass<'a>>)> = Vec::new();
    for pass in &doc.passes {
        if pass.stitch_ids.is_empty() {
            return Err(unsupported_manual(
                "AYAB Fair Isle source pass cannot be empty",
            ));
        }
        let ordered: Vec<&'a StitchNode> = pass
            .stitch_ids
            .iter()
            .map(|id| {
                nodes_by_id.get(id).copied().ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::InvalidDocument,
                        format!("AYAB source pass references missing stitch {id}"),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let first = ordered[0];
        let first_carrier = first
            .carrier_ids
            .first()
            .map(ftx_pattern::knit::CarrierId::as_str)
            .ok_or_else(|| {
                unsupported_manual(format!("stitch {} has no yarn carrier", first.id))
            })?;
        let course_zero_cast_on = first.course == 0;
        for &node in &ordered {
            if node.course != first.course {
                return Err(unsupported_manual(format!(
                    "AYAB source pass mixes courses {} and {}",
                    first.course, node.course
                )));
            }
            if node.bed != Bed::Front
                || !matches!(
                    node.kind,
                    LoopKind::CastOn | LoopKind::Knit | LoopKind::Decrease | LoopKind::BindOff
                )
            {
                return Err(unsupported_manual(format!(
                    "stitch {} needs a bed or needle-selection mode outside single-bed 2-color Fair Isle",
                    node.id
                )));
            }
            if node.carrier_ids != first.carrier_ids
                || node.yarn_id != first.yarn_id
                || node.cam_stitch_setting != first.cam_stitch_setting
                || (course_zero_cast_on && node.kind != LoopKind::CastOn)
            {
                return Err(unsupported_manual(format!(
                    "course {} mixes feeder, yarn, cam, or cast-on controls within one carrier sub-pass",
                    first.course
                )));
            }
        }
        if let Some((course, sub_passes)) = grouped.last_mut()
            && *course == first.course
        {
            if let Some(last_sub) = sub_passes.last_mut()
                && last_sub.nodes[0].carrier_ids[0].as_str() == first_carrier
            {
                if last_sub.direction != pass.direction {
                    return Err(unsupported_manual(
                        "AYAB requires a separate image schedule for multiple directional passes of the same carrier in one source course",
                    ));
                }
                last_sub.nodes.extend(ordered);
            } else {
                sub_passes.push(SourceSubPass {
                    direction: pass.direction,
                    nodes: ordered,
                });
            }
        } else {
            grouped.push((
                first.course,
                vec![SourceSubPass {
                    direction: pass.direction,
                    nodes: ordered,
                }],
            ));
        }
    }

    let mut result = Vec::with_capacity(grouped.len());
    let mut next_physical_dir = CourseDir::Plus;
    let mut prev_body_span: Option<(i32, i32)> = None;
    let mut prev_branch_span: BTreeMap<String, (i32, i32)> = BTreeMap::new();
    let mut prev_split_carriers: BTreeSet<String> = BTreeSet::new();
    let mut retired_split_carriers: BTreeSet<String> = BTreeSet::new();
    for (index, (course, sub_passes)) in grouped.into_iter().enumerate() {
        if u64::from(course) != index as u64 {
            return Err(unsupported_manual(
                "AYAB source courses must start at zero and be consecutive; missing rows cannot be filled with invented knitting",
            ));
        }
        if let Some(ref sp) = split
            && course >= sp.start_course
        {
            if (course == sp.start_course && sub_passes.len() != 2)
                || sub_passes.is_empty()
                || sub_passes.len() > 2
            {
                return Err(unsupported_manual(format!(
                    "course {course} split-shoulder section requires {} shoulder pass(es) (got {})",
                    if course == sp.start_course {
                        "two separate"
                    } else {
                        "one or two separate"
                    },
                    sub_passes.len()
                )));
            }
            let mut seen_carriers = BTreeSet::new();
            for sub in sub_passes {
                let head = sub.nodes[0];
                let cam_tenths = check_cam_tenths(head, profile)?;
                let cid = head.carrier_ids[0].as_str();
                if !seen_carriers.insert(cid.to_string()) {
                    return Err(unsupported_manual(format!(
                        "course {course} splits carrier '{cid}' across duplicate shoulder passes"
                    )));
                }
                if retired_split_carriers.contains(cid) {
                    return Err(unsupported_manual(format!(
                        "course {course} resumes retired split-shoulder carrier '{cid}'"
                    )));
                }
                if cid != primary_carrier && cid != secondary_carrier {
                    return Err(unsupported_manual(format!(
                        "course {course} uses carrier '{cid}' outside Feeder A ('{primary_carrier}') and Feeder B ('{secondary_carrier}')"
                    )));
                }
                for pair in sub.nodes.windows(2) {
                    let delta = i64::from(pair[1].wale) - i64::from(pair[0].wale);
                    let expected = if sub.direction == CourseDir::Plus {
                        1
                    } else {
                        -1
                    };
                    if delta != expected {
                        return Err(unsupported_manual(format!(
                            "course {course} split-shoulder pass for carrier '{cid}' must cover one contiguous needle stretch"
                        )));
                    }
                }
                let start_wale = sub.nodes[0].wale.min(sub.nodes[sub.nodes.len() - 1].wale);
                let stop_wale = sub.nodes[0].wale.max(sub.nodes[sub.nodes.len() - 1].wale);
                let on_left = cid == sp.left_carrier && stop_wale < sp.gap_min_wale;
                let on_right = cid == sp.right_carrier && start_wale > sp.gap_max_wale;
                if !on_left && !on_right {
                    return Err(unsupported_manual(format!(
                        "course {course} split-shoulder pass for carrier '{cid}' violates the declared neckline gap"
                    )));
                }
                let prev = prev_branch_span.get(cid).copied().or(prev_body_span);
                let edge_cast_on_wales = validate_outer_edge_cast_ons(course, &sub.nodes, prev)?;
                prev_branch_span.insert(cid.to_string(), (start_wale, stop_wale));
                let physical_direction = sub.direction;
                let yarn = head.yarn_id.clone();
                result.push(SourceCourse {
                    course,
                    physical_direction,
                    sub_passes: vec![sub],
                    start_wale,
                    stop_wale,
                    uses_secondary: false,
                    primary_yarn: (cid == primary_carrier).then(|| yarn.clone()),
                    secondary_yarn: (cid == secondary_carrier).then(|| yarn.clone()),
                    single_carrier: Some(cid.to_string()),
                    single_yarn: Some(yarn),
                    cam_setting_tenths: cam_tenths,
                    manual_cast_on: false,
                    is_split_shoulder: true,
                    edge_cast_on_wales,
                });
            }
            for old in &prev_split_carriers {
                if !seen_carriers.contains(old) {
                    retired_split_carriers.insert(old.clone());
                }
            }
            prev_split_carriers = seen_carriers;
            continue;
        }
        if sub_passes.len() > 2 {
            return Err(unsupported_manual(format!(
                "course {course} has {} carrier sub-passes; single-bed 2-color Fair Isle supports at most 2 carriers per course",
                sub_passes.len()
            )));
        }
        let first_node = sub_passes[0].nodes[0];
        let cam_tenths = check_cam_tenths(first_node, profile)?;
        let manual_cast_on = course == 0;
        if manual_cast_on && first_node.kind != LoopKind::CastOn {
            return Err(unsupported_manual(
                "course 0 must establish loops with manual cast-on stitches",
            ));
        }
        if sub_passes.len() == 2 && manual_cast_on {
            return Err(unsupported_manual(
                "AYAB manual cast-on must use a single primary carrier in Feeder A before starting 2-color Fair Isle",
            ));
        }
        let mut seen_carriers = BTreeSet::new();
        let mut primary_yarn = None;
        let mut secondary_yarn = None;
        let mut single_carrier = None;
        let mut single_yarn = None;
        let mut wales = BTreeSet::new();
        let mut stitch_count = 0usize;
        let mut edge_cast_on_wales = Vec::new();
        for sub in &sub_passes {
            let head = sub.nodes[0];
            if head.cam_stitch_setting != first_node.cam_stitch_setting {
                return Err(unsupported_manual(format!(
                    "course {course} mixes stitch-dial settings or cast-on states across Fair Isle carriers"
                )));
            }
            let cid = head.carrier_ids[0].as_str();
            if !seen_carriers.insert(cid) {
                return Err(unsupported_manual(format!(
                    "course {course} splits carrier '{cid}' across non-adjacent passes"
                )));
            }
            if cid == primary_carrier {
                primary_yarn = Some(head.yarn_id.clone());
            } else if cid == secondary_carrier {
                secondary_yarn = Some(head.yarn_id.clone());
            } else {
                return Err(unsupported_manual(format!(
                    "course {course} uses carrier '{cid}' outside Fair Isle Feeder A ('{primary_carrier}') and Feeder B ('{secondary_carrier}')"
                )));
            }
            if cid != primary_carrier && sub.nodes.iter().any(|n| n.kind == LoopKind::CastOn) {
                return Err(unsupported_manual(
                    "AYAB manual cast-on must establish loops with Feeder A before engaging Fair Isle Feeder B",
                ));
            }
            if sub_passes.len() == 1 {
                single_carrier = Some(cid.to_string());
                single_yarn = Some(head.yarn_id.clone());
                for pair in sub.nodes.windows(2) {
                    let delta = i64::from(pair[1].wale) - i64::from(pair[0].wale);
                    let expected = if sub.direction == CourseDir::Plus {
                        1
                    } else {
                        -1
                    };
                    if delta != expected {
                        return Err(unsupported_manual(format!(
                            "course {course} requires an unrepresented interior hold or carrier movement"
                        )));
                    }
                }
            } else {
                for pair in sub.nodes.windows(2) {
                    let delta = i64::from(pair[1].wale) - i64::from(pair[0].wale);
                    let ok = if sub.direction == CourseDir::Plus {
                        delta > 0
                    } else {
                        delta < 0
                    };
                    if !ok {
                        return Err(unsupported_manual(format!(
                            "course {course} Fair Isle sub-pass for carrier '{cid}' is not strictly ordered in {} direction",
                            sub.direction.knitout_symbol()
                        )));
                    }
                }
            }
            for &node in &sub.nodes {
                stitch_count += 1;
                if !wales.insert(node.wale) {
                    return Err(unsupported_manual(format!(
                        "course {course} knits wale {} with multiple carriers in one Fair Isle row",
                        node.wale
                    )));
                }
                if !manual_cast_on && node.kind == LoopKind::CastOn {
                    let Some((prev_lo, prev_hi)) = prev_body_span else {
                        return Err(unsupported_manual(format!(
                            "course {course} mixes cast-on controls without a preceding working span"
                        )));
                    };
                    if node.wale >= prev_lo && node.wale <= prev_hi {
                        return Err(unsupported_manual(format!(
                            "course {course} mixes feeder, yarn, cam, or cast-on controls within one carrier sub-pass"
                        )));
                    }
                    edge_cast_on_wales.push(node.wale);
                }
            }
        }
        edge_cast_on_wales.sort_unstable();
        let (&start_wale, &stop_wale) = (
            wales.first().expect("non-empty course"),
            wales.last().expect("non-empty course"),
        );
        if i64::from(stop_wale) - i64::from(start_wale) + 1 != stitch_count as i64 {
            return Err(unsupported_manual(format!(
                "course {course} leaves an unknitted interior needle gap across Fair Isle carriers"
            )));
        }
        if manual_cast_on && secondary_yarn.is_some() {
            return Err(unsupported_manual(
                "AYAB manual cast-on must establish loops with Feeder A before engaging Fair Isle Feeder B",
            ));
        }
        if !manual_cast_on && edge_cast_on_wales.len() == stitch_count {
            return Err(unsupported_manual(format!(
                "course {course} cannot cast on every stitch after course 0"
            )));
        }
        prev_body_span = Some((start_wale, stop_wale));
        let physical_direction = if index == 0 {
            sub_passes[0].direction
        } else {
            next_physical_dir
        };
        next_physical_dir = physical_direction.reversed();
        result.push(SourceCourse {
            course,
            physical_direction,
            sub_passes,
            start_wale,
            stop_wale,
            uses_secondary: secondary_yarn.is_some(),
            primary_yarn,
            secondary_yarn,
            single_carrier,
            single_yarn,
            cam_setting_tenths: cam_tenths,
            manual_cast_on,
            is_split_shoulder: false,
            edge_cast_on_wales,
        });
    }
    Ok(result)
}

fn format_carrier_feeders(
    carriers: &[ftx_pattern::knit::CarrierId],
    primary_carrier: &str,
    secondary_carrier: Option<&str>,
    is_fair_isle: bool,
    has_split_shoulders: bool,
    in_split_phase: bool,
    is_out: bool,
) -> Result<String, Refusal> {
    if !is_fair_isle && !has_split_shoulders {
        return Ok(format!(
            "source carrier(s) {}; use the pass table's yarn in physical feeder A.",
            carriers
                .iter()
                .map(|carrier| carrier.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let mut parts = Vec::with_capacity(carriers.len());
    for carrier in carriers {
        let cid = carrier.as_str();
        let (feeder_name, fi_pixel_label) = if cid == primary_carrier {
            ("A", "white/0 PNG pixels")
        } else if secondary_carrier == Some(cid) {
            ("B", "black/1 PNG pixels")
        } else {
            return Err(unsupported_manual(format!(
                "certified operation references carrier '{cid}' outside Feeder A/B"
            )));
        };
        let detail = if is_fair_isle && !in_split_phase {
            format!("source carrier {cid} in physical Feeder {feeder_name} ({fi_pixel_label})")
        } else if in_split_phase && !is_out {
            format!(
                "source carrier {cid} in physical Feeder {feeder_name} (NL+H split-shoulder knitting)"
            )
        } else {
            format!("source carrier {cid} in physical Feeder {feeder_name}")
        };
        parts.push(detail);
    }
    Ok(format!("{}.", parts.join(" and ")))
}

#[allow(clippy::too_many_arguments)]
fn manual_schedule(
    doc: &KnitDoc,
    profile: &MachineProfile,
    bundle: &CompiledKnitBundle,
    min_wale: i32,
    width: u32,
    height: u32,
    is_fair_isle: bool,
    primary_carrier: &str,
    secondary_carrier: Option<&str>,
) -> Result<(Vec<AyabPass>, Vec<AyabOperatorStep>), Refusal> {
    let split = ManualSplitShoulders::read(doc)?;
    let mut turns = BTreeMap::new();
    let courses: Vec<SourceCourse<'_>> = if is_fair_isle {
        let secondary = secondary_carrier.ok_or_else(|| {
            unsupported_manual("Brother AYAB 2-color Fair Isle requires a second carrier feeder")
        })?;
        source_fair_isle_courses(doc, profile, primary_carrier, secondary)?
    } else {
        let source = source_passes(doc)?;
        for turn in &doc.short_row_turns {
            if doc.passes.is_empty() || turns.insert(turn.course, turn).is_some() {
                return Err(unsupported_manual(
                    "AYAB short-row turns require one explicit endpoint per source course",
                ));
            }
            let Some(pass) = source.get(turn.course as usize) else {
                return Err(unsupported_manual(
                    "AYAB short-row turn names a missing source course",
                ));
            };
            let direction = &pass.direction;
            let nodes = &pass.nodes;
            let last = nodes[nodes.len() - 1];
            let next = source
                .iter()
                .skip(turn.course as usize + 1)
                .find(|p| p.nodes[0].carrier_ids == last.carrier_ids);
            let Some(next_pass) = next else {
                return Err(unsupported_manual(
                    "AYAB short-row yarn never returns from its turn",
                ));
            };
            let next_direction = &next_pass.direction;
            let first = next_pass.nodes[0];
            let inside = if *next_direction == CourseDir::Plus {
                first.wale > last.wale
            } else {
                first.wale < last.wale
            };
            if last.wale != turn.turn_wale
                || turn.dir_after != direction.reversed()
                || *next_direction != turn.dir_after
                || !inside
                || turn.anchored
            {
                return Err(unsupported_manual(
                    "AYAB short-row metadata does not match the supported unanchored stockinette return",
                ));
            }
        }
        let mut built = Vec::with_capacity(source.len());
        for sp in source {
            let first = sp.nodes[0];
            let last = sp.nodes[sp.nodes.len() - 1];
            let cam_setting_tenths = check_cam_tenths(first, profile)?;
            let start_wale = first.wale.min(last.wale);
            let stop_wale = first.wale.max(last.wale);
            let cid = first.carrier_ids[0].as_str().to_string();
            let yarn = first.yarn_id.clone();
            built.push(SourceCourse {
                course: first.course,
                physical_direction: sp.direction,
                sub_passes: vec![SourceSubPass {
                    direction: sp.direction,
                    nodes: sp.nodes,
                }],
                start_wale,
                stop_wale,
                uses_secondary: false,
                primary_yarn: (cid == primary_carrier).then(|| yarn.clone()),
                secondary_yarn: (secondary_carrier == Some(cid.as_str())).then(|| yarn.clone()),
                single_carrier: Some(cid),
                single_yarn: Some(yarn),
                cam_setting_tenths,
                manual_cast_on: first.course == 0,
                is_split_shoulder: sp.is_split_shoulder,
                edge_cast_on_wales: sp.edge_cast_on_wales,
            });
        }
        built
    };

    let first_fi_course = is_fair_isle
        .then(|| courses.iter().position(|c| c.uses_secondary))
        .flatten();
    let last_fi_course = is_fair_isle
        .then(|| courses.iter().rposition(|c| c.uses_secondary))
        .flatten();

    let offset = i64::from((profile.needle_count - width) / 2) - i64::from(min_wale);
    let needle = |node: &StitchNode| (i64::from(node.wale) + offset) as u32;
    let needle_from_wale = |wale: i32| (i64::from(wale) + offset) as u32;
    let mut passes = Vec::with_capacity(courses.len());
    // (course_index, sub_pass_direction, last_in_sub_pass, last_in_course, stitch)
    let mut expected: Vec<(usize, CourseDir, bool, bool, &StitchNode)> =
        Vec::with_capacity(doc.stitches.len());

    for (index, course) in courses.iter().enumerate() {
        let start_needle = needle_from_wale(course.start_wale);
        let stop_needle = needle_from_wale(course.stop_wale);
        let (first_needle, last_needle) = if course.physical_direction == CourseDir::Plus {
            (start_needle, stop_needle)
        } else {
            (stop_needle, start_needle)
        };
        let in_fi_window = matches!(
            (first_fi_course, last_fi_course),
            (Some(first_fi), Some(last_fi)) if index >= first_fi && index <= last_fi
        );
        let (carrier_id, feeder, yarn_id, carriage_mode) = if course.is_split_shoulder {
            let cid = course
                .single_carrier
                .clone()
                .unwrap_or_else(|| primary_carrier.to_string());
            let feeder = if cid == primary_carrier { "A" } else { "B" };
            let yarn = course.single_yarn.clone().unwrap_or_default();
            (cid, feeder.to_string(), yarn, Some("NL+H".to_string()))
        } else if !is_fair_isle {
            (
                course
                    .single_carrier
                    .clone()
                    .unwrap_or_else(|| primary_carrier.to_string()),
                "A".to_string(),
                course
                    .single_yarn
                    .clone()
                    .or_else(|| course.primary_yarn.clone())
                    .unwrap_or_default(),
                None,
            )
        } else {
            let mode = if in_fi_window {
                Some("KC-I+MC".to_string())
            } else {
                Some("NL".to_string())
            };
            if course.sub_passes.len() == 2 {
                let secondary = secondary_carrier.expect("validated Fair Isle secondary carrier");
                (
                    format!("{primary_carrier}+{secondary}"),
                    "A+B".to_string(),
                    format!(
                        "{} / {}",
                        course.primary_yarn.as_deref().unwrap_or(""),
                        course.secondary_yarn.as_deref().unwrap_or("")
                    ),
                    mode,
                )
            } else {
                let cid = course
                    .single_carrier
                    .clone()
                    .unwrap_or_else(|| primary_carrier.to_string());
                let (feeder, yarn) = if cid == primary_carrier {
                    ("A", course.primary_yarn.clone().unwrap_or_default())
                } else {
                    ("B", course.secondary_yarn.clone().unwrap_or_default())
                };
                (cid, feeder.to_string(), yarn, mode)
            }
        };
        passes.push(AyabPass {
            pass_index: index as u32 + 1,
            row_number: course.course + 1,
            source_course: course.course,
            direction: course.physical_direction,
            start_needle,
            stop_needle,
            first_needle,
            last_needle,
            carrier_id,
            feeder,
            yarn_id,
            cam_setting_tenths: course.cam_setting_tenths,
            manual_cast_on: course.manual_cast_on,
            held_needles: Vec::new(),
            carriage_mode,
        });
        let total_sub_passes = course.sub_passes.len();
        for (sub_idx, sub) in course.sub_passes.iter().enumerate() {
            let sub_len = sub.nodes.len();
            for (pos, &node) in sub.nodes.iter().enumerate() {
                let last_in_sub = pos + 1 == sub_len;
                let last_in_course = sub_idx + 1 == total_sub_passes && last_in_sub;
                expected.push((index, sub.direction, last_in_sub, last_in_course, node));
            }
        }
    }

    let pass_rows: Vec<u32> = passes.iter().map(|p| p.row_number).collect();
    let row_for = |completed: u32| -> u32 {
        pass_rows
            .get(completed as usize)
            .copied()
            .unwrap_or(height + 1)
    };

    let mut stops = Vec::new();
    let start = (profile.needle_count - width) / 2;
    let stop = start + width - 1;
    let setup_detail = if is_fair_isle {
        let secondary = secondary_carrier.expect("validated Fair Isle secondary carrier");
        format!(
            "Use the main bed only, with the ribber disengaged. Image span is f{start}..f{stop} ({}..{}); f0 is the leftmost physical needle. Single-bed 2-color Fair Isle with AYAB automated needle selection (automated_needle_selection=true): white/0 PNG pixels knit Feeder A (carrier {primary_carrier}, unselected B-position needles) and black/1 PNG pixels knit Feeder B (carrier {secondary}, AYAB-selected D-position needles). Start on NL (MC released) for manual cast-on and plain border rows; set KC-I one pass ahead of the first Fair Isle row and press MC to knit both feeders in one physical carriage pass. Cast-on and finishing remain manual.",
            brother_needle(start, profile.needle_count),
            brother_needle(stop, profile.needle_count)
        )
    } else if split.is_some() {
        format!(
            "Use the main bed only, with the ribber disengaged. Image span is f{start}..f{stop} ({}..{}); f0 is the leftmost physical needle. Follow the pass table for working and held needles. Use normal stockinette controls (NL, pattern buttons released) for the body and NL+H (holding levers engaged) for the split shoulders, manually setting Feeder A / Feeder B and the stitch dial per the pass table. Cast-on and finishing remain manual.",
            brother_needle(start, profile.needle_count),
            brother_needle(stop, profile.needle_count)
        )
    } else {
        format!(
            "Use the main bed only, with the ribber disengaged. Image span is f{start}..f{stop} ({}..{}); f0 is the leftmost physical needle. Follow the pass table for working and held needles. Use normal stockinette controls (NL, pattern buttons released), manually setting feeder A and the stitch dial. Cast-on is a manual preparation, not an automatic AYAB command.",
            brother_needle(start, profile.needle_count),
            brother_needle(stop, profile.needle_count)
        )
    };
    add_stop(&mut stops, 0, row_for(0), None, "setup", setup_detail);

    let mut cursor = 0usize;
    let mut completed = 0u32;
    let mut cam = None;
    let mut live: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut back_transfer_buf: BTreeMap<u32, (u32, Vec<u32>)> = BTreeMap::new();
    let mut current_rack = 0i32;
    let mut transfer_paused = false;
    let mut shoulder_hold_announced = false;
    let mut final_instruction = false;
    let bind_off_ids: BTreeSet<_> = doc
        .stitches
        .iter()
        .filter(|node| node.kind == LoopKind::BindOff)
        .map(|node| node.id)
        .collect();
    let manual_gap_ids: BTreeSet<u32> = split
        .as_ref()
        .map(|sp| sp.gap_stitch_ids.clone())
        .unwrap_or_default();
    let mut early_branch_final_ids: BTreeSet<u32> = BTreeSet::new();
    if let Some(ref sp) = split {
        let max_doc_course = doc.stitches.iter().map(|s| s.course).max().unwrap_or(0);
        for cid in [sp.left_carrier.as_str(), sp.right_carrier.as_str()] {
            if let Some(last_branch_course) = doc
                .stitches
                .iter()
                .filter(|s| {
                    s.course >= sp.start_course
                        && s.carrier_ids.first().is_some_and(|c| c.as_str() == cid)
                })
                .map(|s| s.course)
                .max()
                && last_branch_course < max_doc_course
            {
                for st in doc.stitches.iter().filter(|s| {
                    s.course == last_branch_course
                        && s.carrier_ids.first().is_some_and(|c| c.as_str() == cid)
                }) {
                    early_branch_final_ids.insert(st.id);
                }
            }
        }
    }
    let gap_needle_bounds = split.as_ref().map(|sp| {
        (
            needle_from_wale(sp.gap_min_wale),
            needle_from_wale(sp.gap_max_wale),
        )
    });
    let mut pause_before_drop = false;
    let mut course_fair_isle_insert_idx: Option<usize> = None;
    for (op_index, op) in bundle.program.ops.iter().enumerate() {
        let course_boundary = cursor == 0 || expected[cursor - 1].3;
        let sub_pass_boundary = cursor == 0 || expected[cursor - 1].2;
        match op {
            KnitoutOp::Comment { .. } => {}
            KnitoutOp::Knit {
                dir,
                needle: at,
                carriers,
            }
            | KnitoutOp::Tuck {
                dir,
                needle: at,
                carriers,
            } => {
                if !back_transfer_buf.is_empty() || current_rack != 0 {
                    return Err(unsupported_manual(
                        "AYAB manual transfer did not return every loop to the main bed at rack 0 before knitting",
                    ));
                }
                transfer_paused = false;
                let Some(&(pass_index, sub_dir, _last_in_sub, last_in_course, node)) =
                    expected.get(cursor)
                else {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB certified program forms more loops than the selected document",
                    ));
                };
                let pass = &mut passes[pass_index];
                let tuck = matches!(op, KnitoutOp::Tuck { .. });
                if at.bed != Bed::Front
                    || at.index != needle(node) as i32
                    || *dir != sub_dir
                    || carriers != &node.carrier_ids
                    || cam != Some(pass.cam_setting_tenths)
                    || tuck != (node.kind == LoopKind::CastOn)
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "AYAB source stitch {} differs from certified operation {op_index}",
                            node.id
                        ),
                    ));
                }
                let mut parents = node.parents.clone();
                parents.sort_by_key(|parent| parent.stack_pos);
                let parent_ids: Vec<_> = parents.iter().map(|parent| parent.stitch_id).collect();
                let current = live.get(&needle(node)).cloned().unwrap_or_default();
                if current != parent_ids
                    || parents
                        .iter()
                        .enumerate()
                        .any(|(index, parent)| usize::from(parent.stack_pos) != index)
                    || (node.kind == LoopKind::CastOn && !current.is_empty())
                    || (node.kind != LoopKind::CastOn && current.is_empty())
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "AYAB source stitch {} changes the certified live-parent topology",
                            node.id
                        ),
                    ));
                }
                if course_boundary {
                    pass.held_needles = live
                        .keys()
                        .copied()
                        .filter(|at| *at < pass.start_needle || *at > pass.stop_needle)
                        .collect();
                    if !pass.held_needles.is_empty() {
                        if !courses[pass_index].is_split_shoulder {
                            return Err(unsupported_manual(
                                "AYAB held-needle passes require a verified model-specific holding-cam schedule; normal stockinette controls cannot stand in for it",
                            ));
                        }
                        let Some((gap_lo, gap_hi)) = gap_needle_bounds else {
                            return Err(unsupported_manual(
                                "AYAB split-shoulder held needles require a declared neckline gap",
                            ));
                        };
                        let active_left = pass.stop_needle < gap_lo;
                        let active_right = pass.start_needle > gap_hi;
                        let held_ok = (active_left
                            && pass.held_needles.iter().all(|&n| n > gap_hi))
                            || (active_right && pass.held_needles.iter().all(|&n| n < gap_lo));
                        if !held_ok {
                            return Err(unsupported_manual(
                                "AYAB split-shoulder held needles must sit exclusively on the opposite shoulder across the cleared neckline gap",
                            ));
                        }
                        if !shoulder_hold_announced {
                            add_stop(
                                &mut stops,
                                completed,
                                row_for(completed),
                                None,
                                "engage_shoulder_hold",
                                "Set the main-carriage holding levers to H (hold) and push the inactive shoulder needles into E-position (holding position) for each separate NL+H shoulder pass, or place one shoulder on waste yarn while knitting the other to its top in plain NL stockinette.".to_string(),
                            );
                            shoulder_hold_announced = true;
                        }
                    }
                    course_fair_isle_insert_idx = None;
                    if let Some(first_fi) = first_fi_course {
                        let secondary =
                            secondary_carrier.expect("validated Fair Isle secondary carrier");
                        if first_fi >= 2 && pass_index + 1 == first_fi {
                            add_stop(
                                &mut stops,
                                completed,
                                row_for(completed),
                                None,
                                "preselect_kc_i",
                                format!(
                                    "Set the main-carriage cam dial to KC-I (keep MC released) before knitting plain pass {} so AYAB pre-selects needles one pass ahead for Fair Isle image row {}.",
                                    pass.pass_index,
                                    first_fi + 1
                                ),
                            );
                        }
                        if pass_index == first_fi {
                            if first_fi <= 1 {
                                add_stop(
                                    &mut stops,
                                    completed,
                                    row_for(completed),
                                    None,
                                    "preselect_kc_i",
                                    format!(
                                        "Set the main-carriage cam dial to KC-I (keep MC released) and run the AYAB needle pre-selection pass past the turn mark before Fair Isle image row {} so AYAB selects D-position needles for Feeder B.",
                                        first_fi + 1
                                    ),
                                );
                            }
                            course_fair_isle_insert_idx = Some(stops.len());
                            add_stop(
                                &mut stops,
                                completed,
                                row_for(completed),
                                None,
                                "engage_fair_isle_kc_mc",
                                format!(
                                    "Keep the main-carriage cam dial on KC-I, verify Feeder A (carrier {primary_carrier}, white/0 pixels) and Feeder B (carrier {secondary}, black/1 pixels) are threaded, and press the MC (Fair Isle) button before knitting Fair Isle image row {}.",
                                    first_fi + 1
                                ),
                            );
                        }
                    }
                    if !courses[pass_index].edge_cast_on_wales.is_empty() {
                        let edge_needles: Vec<String> = courses[pass_index]
                            .edge_cast_on_wales
                            .iter()
                            .map(|&w| {
                                let n = needle_from_wale(w);
                                format!("f{n} ({})", brother_needle(n, profile.needle_count))
                            })
                            .collect();
                        let (cast_on_carrier, cast_on_feeder) = if pass.feeder == "A+B" {
                            (primary_carrier, "A")
                        } else {
                            (pass.carrier_id.as_str(), pass.feeder.as_str())
                        };
                        add_stop(
                            &mut stops,
                            completed,
                            row_for(completed),
                            None,
                            "manual_edge_cast_on",
                            format!(
                                "Bring empty widening edge needle(s) {} into B-position and manually e-wrap with source carrier {cast_on_carrier} (Feeder {cast_on_feeder}) before knitting pass {}.",
                                edge_needles.join(", "),
                                pass.pass_index
                            ),
                        );
                    }
                    let action = if pass.manual_cast_on {
                        "manual_cast_on"
                    } else {
                        "prepare_pass"
                    };
                    let detail = if is_fair_isle && pass.carriage_mode.as_deref() == Some("KC-I+MC")
                    {
                        format!(
                            "Knit Fair Isle pass on f{}..f{} in {} direction with carriage on KC-I + MC using carrier {} / feeder {} / yarn {}, dial {:.1} (white/0 pixels = Feeder A, black/1 pixels = Feeder B). Hold occupied needles {:?}.",
                            pass.start_needle,
                            pass.stop_needle,
                            pass.direction.knitout_symbol(),
                            pass.carrier_id,
                            pass.feeder,
                            pass.yarn_id,
                            f64::from(pass.cam_setting_tenths) / 10.0,
                            pass.held_needles
                        )
                    } else if pass.carriage_mode.as_deref() == Some("NL+H") {
                        format!(
                            "Knit split-shoulder pass on f{}..f{} in {} direction with carriage on NL + H using source carrier {} / feeder {} / yarn {}, dial {:.1}. Hold opposite shoulder needles {:?} in E-position (or on waste yarn).",
                            pass.start_needle,
                            pass.stop_needle,
                            pass.direction.knitout_symbol(),
                            pass.carrier_id,
                            pass.feeder,
                            pass.yarn_id,
                            f64::from(pass.cam_setting_tenths) / 10.0,
                            pass.held_needles
                        )
                    } else {
                        format!(
                            "{} on f{}..f{} in {} direction using source carrier {} / yarn {} in feeder {}, dial {:.1}. Hold occupied needles {:?}; return the listed working range from hold before knitting, and keep other unused needles out of work.",
                            if pass.manual_cast_on {
                                "Manually establish the initial loops"
                            } else {
                                "Knit this pass"
                            },
                            pass.start_needle,
                            pass.stop_needle,
                            pass.direction.knitout_symbol(),
                            pass.carrier_id,
                            pass.yarn_id,
                            pass.feeder,
                            f64::from(pass.cam_setting_tenths) / 10.0,
                            pass.held_needles
                        )
                    };
                    if course_fair_isle_insert_idx.is_none() && is_fair_isle {
                        course_fair_isle_insert_idx = Some(stops.len());
                    }
                    add_stop(
                        &mut stops,
                        completed,
                        row_for(completed),
                        None,
                        action,
                        detail,
                    );
                }
                live.insert(needle(node), vec![node.id]);
                cursor += 1;
                if last_in_course {
                    completed += 1;
                    course_fair_isle_insert_idx = None;
                    if is_fair_isle && last_fi_course == Some(pass_index) {
                        add_stop(
                            &mut stops,
                            completed,
                            row_for(completed),
                            None,
                            "disengage_fair_isle_kc_mc",
                            "Release the MC (Fair Isle) button and return the main-carriage cam dial from KC-I to NL before continuing.".to_string(),
                        );
                    }
                    if let Some(turn) = turns.get(&node.course) {
                        add_stop(
                            &mut stops,
                            completed,
                            row_for(completed),
                            None,
                            "short_row_turn",
                            format!(
                                "Finish at f{} and return in {} direction on the next pass; retain the listed held loops. This source turn is unanchored.",
                                needle(node),
                                turn.dir_after.knitout_symbol()
                            ),
                        );
                    }
                }
                pause_before_drop = false;
            }
            KnitoutOp::Stitch { leading, trailing } => {
                if !course_boundary
                    || leading != trailing
                    || !back_transfer_buf.is_empty()
                    || current_rack != 0
                {
                    return Err(unsupported_manual(
                        "AYAB cannot apply different leading/trailing or mid-pass stitch-dial settings",
                    ));
                }
                cam = Some(*leading);
                add_stop(
                    &mut stops,
                    completed,
                    row_for(completed),
                    Some(op_index),
                    "set_stitch_dial",
                    format!(
                        "Set the main-carriage stitch dial to {:.1} before continuing.",
                        f64::from(*leading) / 10.0
                    ),
                );
                pause_before_drop = false;
                transfer_paused = false;
            }
            KnitoutOp::Pause { note } => {
                if !course_boundary || !back_transfer_buf.is_empty() || current_rack != 0 {
                    return Err(unsupported_manual(
                        "AYAB cannot synchronize a source pause inside one carriage pass",
                    ));
                }
                add_stop(
                    &mut stops,
                    completed,
                    row_for(completed),
                    Some(op_index),
                    "operator_pause",
                    note.clone().unwrap_or_else(|| {
                        "Stop and review the source program before continuing.".to_string()
                    }),
                );
                pause_before_drop = true;
                transfer_paused = true;
            }
            KnitoutOp::In { carriers } | KnitoutOp::Out { carriers } => {
                if !back_transfer_buf.is_empty() || current_rack != 0 {
                    return Err(unsupported_manual(
                        "AYAB cannot change feeder lifecycle while a manual transfer is incomplete",
                    ));
                }
                let mid_course_fair_isle_in = is_fair_isle
                    && matches!(op, KnitoutOp::In { .. })
                    && !course_boundary
                    && sub_pass_boundary
                    && expected
                        .get(cursor)
                        .is_some_and(|next| &next.4.carrier_ids == carriers);
                if !course_boundary && !mid_course_fair_isle_in {
                    return Err(unsupported_manual(
                        "AYAB cannot change feeder lifecycle inside one carriage pass",
                    ));
                }
                if matches!(op, KnitoutOp::Out { .. })
                    && cursor == expected.len()
                    && !live.is_empty()
                    && !final_instruction
                {
                    add_stop(
                        &mut stops,
                        completed,
                        row_for(completed),
                        None,
                        "secure_and_bind_off",
                        format!(
                            "Manually secure and bind off all remaining main-bed hooks {:?} before removing the fabric; the program did not compile an automatic bind-off.",
                            live.keys().copied().collect::<Vec<_>>()
                        ),
                    );
                    final_instruction = true;
                }
                let in_split_phase = split.is_some()
                    && courses
                        .get(completed as usize)
                        .is_none_or(|c| c.is_split_shoulder);
                let is_out = matches!(op, KnitoutOp::Out { .. });
                let feeder_desc = format_carrier_feeders(
                    carriers,
                    primary_carrier,
                    secondary_carrier,
                    is_fair_isle,
                    split.is_some(),
                    in_split_phase,
                    is_out,
                )?;
                let stop_record = AyabOperatorStep {
                    row_number: row_for(completed),
                    action: if matches!(op, KnitoutOp::In { .. }) {
                        "introduce_yarn".to_string()
                    } else {
                        "park_yarn".to_string()
                    },
                    detail: format!(
                        "{} {feeder_desc}",
                        if matches!(op, KnitoutOp::In { .. }) {
                            "Prepare and anchor"
                        } else {
                            "Manually park and unthread"
                        }
                    ),
                    after_pass_index: completed,
                    source_op_index: Some(op_index),
                };
                if mid_course_fair_isle_in {
                    let insert_at = course_fair_isle_insert_idx.unwrap_or(stops.len());
                    stops.insert(insert_at, stop_record);
                    course_fair_isle_insert_idx = Some(insert_at + 1);
                } else {
                    stops.push(stop_record);
                }
                pause_before_drop = false;
                transfer_paused = false;
            }
            KnitoutOp::Drop { needle: at } => {
                if !course_boundary
                    || !pause_before_drop
                    || at.bed != Bed::Front
                    || !back_transfer_buf.is_empty()
                    || current_rack != 0
                {
                    return Err(unsupported_manual(
                        "AYAB loop removal requires an explicit completed-pass operator pause",
                    ));
                }
                let current = live.remove(&(at.index as u32)).ok_or_else(|| {
                    unsupported_manual("AYAB cannot remove an untracked source loop")
                })?;
                if current.len() != 1 {
                    return Err(unsupported_manual(
                        "AYAB must not drop ordinary live loops as an automatic bind-off",
                    ));
                }
                let is_bind_off = bind_off_ids.contains(&current[0]);
                let is_manual_gap = manual_gap_ids.contains(&current[0]);
                let is_early_shoulder = early_branch_final_ids.contains(&current[0]);
                if !is_bind_off && !is_manual_gap && !is_early_shoulder {
                    return Err(unsupported_manual(
                        "AYAB must not drop ordinary live loops as an automatic bind-off",
                    ));
                }
                let (action, detail) = if is_bind_off {
                    (
                        "remove_secured_loop",
                        format!(
                            "Only after the preceding secure-loop instruction, manually remove the finished loop on {}.",
                            at.knitout_token()
                        ),
                    )
                } else if is_manual_gap {
                    (
                        "remove_secured_gap_loop",
                        format!(
                            "Only after securing/binding off the neckline gap loops onto scrap yarn, release {} ({}) to A-position (out of work).",
                            at.knitout_token(),
                            brother_needle(at.index as u32, profile.needle_count)
                        ),
                    )
                } else {
                    (
                        "remove_secured_shoulder_loop",
                        format!(
                            "Only after securing/binding off the early-finished shoulder loops, release {} ({}) to A-position (out of work).",
                            at.knitout_token(),
                            brother_needle(at.index as u32, profile.needle_count)
                        ),
                    )
                };
                add_stop(
                    &mut stops,
                    completed,
                    row_for(completed),
                    Some(op_index),
                    action,
                    detail,
                );
                // Keep pause_before_drop true across consecutive drops from the same manual gap or
                // early-finished shoulder pause; single bind-off tail drops reset immediately.
                if is_bind_off {
                    pause_before_drop = false;
                }
            }
            KnitoutOp::Xfer { from, to } => {
                if !course_boundary || !transfer_paused || current_rack % 4 != 0 {
                    return Err(unsupported_manual(format!(
                        "certified operation {op_index} needs a paused single-bed hand-transfer sequence outside an active carriage pass",
                    )));
                }
                let rack_pitch = i64::from(current_rack) / 4;
                match (from.bed, to.bed) {
                    (Bed::Front, Bed::Back) => {
                        if i64::from(from.index) - i64::from(to.index) != rack_pitch {
                            return Err(unsupported_manual(format!(
                                "certified transfer {op_index} alignment disagrees with rack {current_rack}"
                            )));
                        }
                        let src = u32::try_from(from.index).map_err(|_| {
                            unsupported_manual(
                                "AYAB manual transfer source needle must be nonnegative",
                            )
                        })?;
                        let mid = u32::try_from(to.index).map_err(|_| {
                            unsupported_manual(
                                "AYAB manual transfer bridge needle must be nonnegative",
                            )
                        })?;
                        if back_transfer_buf.contains_key(&mid) {
                            return Err(unsupported_manual(
                                "AYAB manual transfer requires an empty bridge hook",
                            ));
                        }
                        let mut stack = live.remove(&src).ok_or_else(|| {
                            unsupported_manual("AYAB manual transfer source hook has no live loops")
                        })?;
                        stack.reverse();
                        back_transfer_buf.insert(mid, (src, stack));
                    }
                    (Bed::Back, Bed::Front) => {
                        if i64::from(to.index) - i64::from(from.index) != rack_pitch {
                            return Err(unsupported_manual(format!(
                                "certified transfer {op_index} alignment disagrees with rack {current_rack}"
                            )));
                        }
                        let mid = u32::try_from(from.index).map_err(|_| {
                            unsupported_manual(
                                "AYAB manual transfer bridge needle must be nonnegative",
                            )
                        })?;
                        let dst = u32::try_from(to.index).map_err(|_| {
                            unsupported_manual(
                                "AYAB manual transfer destination needle must be nonnegative",
                            )
                        })?;
                        let (orig_src, mut stack) = back_transfer_buf.remove(&mid).ok_or_else(|| {
                            unsupported_manual(
                                "AYAB manual transfer must return a loop lifted from the main bed",
                            )
                        })?;
                        if orig_src == dst {
                            return Err(unsupported_manual(
                                "AYAB manual transfer cannot return a loop onto its own source needle",
                            ));
                        }
                        stack.reverse();
                        let merges_into_live = live.contains_key(&dst);
                        let entry = live.entry(dst).or_default();
                        entry.extend(stack);
                        if entry.len() > usize::from(profile.max_loops_per_hook) {
                            return Err(unsupported_manual(
                                "AYAB manual edge decrease exceeds the machine hook-stack limit",
                            ));
                        }
                        let (action, dst_desc) = if merges_into_live {
                            (
                                "manual_edge_decrease",
                                format!("f{dst} ({})", brother_needle(dst, profile.needle_count)),
                            )
                        } else {
                            (
                                "manual_loop_transfer",
                                format!(
                                    "empty needle f{dst} ({})",
                                    brother_needle(dst, profile.needle_count)
                                ),
                            )
                        };
                        add_stop(
                            &mut stops,
                            completed,
                            row_for(completed),
                            Some(op_index),
                            action,
                            format!(
                                "Hand-transfer loop(s) from f{orig_src} ({}) onto {dst_desc} with a transfer tool and return emptied needle f{orig_src} to A-position (out of work); keep ribber disengaged.",
                                brother_needle(orig_src, profile.needle_count),
                            ),
                        );
                    }
                    _ => {
                        return Err(unsupported_manual(format!(
                            "certified operation {op_index} needs a bed transfer outside the AYAB single-bed schedule",
                        )));
                    }
                }
                pause_before_drop = false;
            }
            KnitoutOp::Rack { quarter_pitches } => {
                if *quarter_pitches == 0 {
                    current_rack = 0;
                    pause_before_drop = false;
                } else if course_boundary && transfer_paused && quarter_pitches % 4 == 0 {
                    current_rack = *quarter_pitches;
                    pause_before_drop = false;
                } else {
                    return Err(unsupported_manual(format!(
                        "certified operation {op_index} needs motorized racking outside the AYAB single-bed schedule",
                    )));
                }
            }
            _ => {
                return Err(unsupported_manual(format!(
                    "certified operation {op_index} needs a transfer, patterned selection, or motor control outside the AYAB single-bed schedule",
                )));
            }
        }
    }
    if !back_transfer_buf.is_empty() || current_rack != 0 {
        return Err(unsupported_manual(
            "AYAB manual transfer left loops off the main bed or rack non-zero at program end",
        ));
    }
    if cursor != expected.len() {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "AYAB certified program does not form every selected source stitch",
        ));
    }
    if !live.is_empty() && !final_instruction {
        add_stop(
            &mut stops,
            completed,
            row_for(completed),
            None,
            "secure_and_bind_off",
            format!(
                "Manually secure and bind off all remaining main-bed hooks {:?} before removing the fabric.",
                live.keys().copied().collect::<Vec<_>>()
            ),
        );
    }
    Ok((passes, stops))
}

fn printable_schedule(
    checklist: &AyabSessionChecklist,
    profile: &MachineProfile,
) -> (String, String) {
    let mut text = if checklist.automated_needle_selection {
        let primary = profile
            .carrier_ids
            .first()
            .map_or("A", ftx_pattern::knit::CarrierId::as_str);
        let secondary = profile
            .carrier_ids
            .get(1)
            .map_or("B", ftx_pattern::knit::CarrierId::as_str);
        format!(
            "BROTHER AYAB 2-COLOR FAIR ISLE SCHEDULE (KC-I / MC)\nMachine: {}\nCertified Knitout: {}\n\nNeedles use zero-based physical indices from the left: f{}..f{} = {}..{}.\nAYAB automated needle selection is active (automated_needle_selection=true; automated_carriage_control=false).\n1-bit PNG pixel mapping (read bottom-to-top): white/0 = Feeder A (carrier {primary}, unselected B-position needles), black/1 = Feeder B (carrier {secondary}, AYAB-selected D-position needles).\nEach Fair Isle image row knits both Feeder A and Feeder B in one physical carriage pass on KC-I + MC; physical passes alternate direction from the cast-on side while the companion Knitout v2 program serializes each carrier sub-pass explicitly.\nAYAB patterned selection runs one carriage pass ahead of knitted fabric: switch to KC-I on the pass preceding the first Fair Isle row (or run the pre-selection pass after manual cast-on), thread Feeder B, and press MC before the first Fair Isle row. Release MC and return to NL when leaving the Fair Isle band.\nManual cast-on must establish the listed loops before the first knitting row; review cast-on, holding, weights and bind-off against the machine's own manual. Software checks do not qualify hardware execution or physical fit.\n\n",
            profile.id,
            checklist.program_sha256,
            checklist.start_needle,
            checklist.stop_needle,
            brother_needle(checklist.start_needle, profile.needle_count),
            brother_needle(checklist.stop_needle, profile.needle_count),
        )
    } else {
        let feeder_note = if checklist
            .passes
            .iter()
            .any(|p| p.carriage_mode.as_deref() == Some("NL+H"))
        {
            "the physical feeder A/B and NL+H shoulder holding controls specified below"
        } else {
            "the physical feeder A specified below"
        };
        format!(
            "BROTHER AYAB MANUAL STOCKINETTE SCHEDULE\nMachine: {}\nCertified Knitout: {}\n\nNeedles use zero-based physical indices from the left: f{}..f{} = {}..{}.\nThe image retains source-course rows; its black/white carrier colors are a reference, not commands that set the feeder or stitch dial. Use normal stockinette controls and {feeder_note}. Do not run this as a Fair Isle, tuck, ribber, or circular pattern.\nAYAB patterned selection runs one carriage pass ahead of knitted fabric; this manual stockinette schedule does not add or count a selection pass. Do not substitute the AYAB display's row counter for completed passes below.\nManual cast-on must establish the listed loops before the first knitting row; review cast-on, holding, weights and bind-off against the machine's own manual. Software checks do not qualify hardware execution or physical fit.\n\n",
            profile.id,
            checklist.program_sha256,
            checklist.start_needle,
            checklist.stop_needle,
            brother_needle(checklist.start_needle, profile.needle_count),
            brother_needle(checklist.stop_needle, profile.needle_count),
        )
    };
    let mut csv = String::from(
        "record,pass_index,source_course,image_row,direction,start_needle,stop_needle,first_needle,last_needle,carrier,feeder,yarn,cam_setting,manual_cast_on,held_needles,after_pass_index,source_op_index,action,detail\n",
    );
    let cell = |value: &str| format!("\"{}\"", value.replace('"', "\"\""));
    let mut stops = checklist.operator_steps.iter().peekable();
    for completed in 0..=checklist.passes.len() as u32 {
        while stops
            .peek()
            .is_some_and(|step| step.after_pass_index == completed)
        {
            let step = stops.next().expect("peeked operator stop");
            let _ = writeln!(
                text,
                "After pass {} - {}: {}",
                completed, step.action, step.detail
            );
            let mut columns = vec![String::new(); 19];
            columns[0] = "stop".to_string();
            columns[3] = step.row_number.to_string();
            columns[15] = completed.to_string();
            columns[16] = step
                .source_op_index
                .map(|index| index.to_string())
                .unwrap_or_default();
            columns[17] = step.action.clone();
            columns[18] = step.detail.clone();
            let _ = writeln!(
                csv,
                "{}",
                columns
                    .iter()
                    .map(|value| cell(value))
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        if let Some(pass) = checklist.passes.get(completed as usize) {
            let mode_tag = pass
                .carriage_mode
                .as_deref()
                .map_or_else(String::new, |mode| format!(" | mode {mode}"));
            let _ = writeln!(
                text,
                "PASS {} | source course {} | image row {} | {}{} | {} f{} -> f{} | carrier {} / feeder {} / yarn {} | dial {:.1} | held {:?}\n",
                pass.pass_index,
                pass.source_course,
                pass.row_number,
                if pass.manual_cast_on {
                    "MANUAL CAST-ON"
                } else if pass.carriage_mode.as_deref() == Some("KC-I+MC") {
                    "FAIR ISLE"
                } else if pass.carriage_mode.as_deref() == Some("NL+H") {
                    "SHOULDER (HOLD)"
                } else {
                    "KNIT"
                },
                mode_tag,
                pass.direction.knitout_symbol(),
                pass.first_needle,
                pass.last_needle,
                pass.carrier_id,
                pass.feeder,
                pass.yarn_id,
                f64::from(pass.cam_setting_tenths) / 10.0,
                pass.held_needles,
            );
            let columns = [
                "pass".to_string(),
                pass.pass_index.to_string(),
                pass.source_course.to_string(),
                pass.row_number.to_string(),
                pass.direction.knitout_symbol().to_string(),
                pass.start_needle.to_string(),
                pass.stop_needle.to_string(),
                pass.first_needle.to_string(),
                pass.last_needle.to_string(),
                pass.carrier_id.clone(),
                pass.feeder.clone(),
                pass.yarn_id.clone(),
                format!("{:.1}", f64::from(pass.cam_setting_tenths) / 10.0),
                pass.manual_cast_on.to_string(),
                pass.held_needles
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ];
            let _ = writeln!(
                csv,
                "{}",
                columns
                    .iter()
                    .map(|value| cell(value))
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
    }
    (text, csv)
}

/// Independently parses and verifies a Brother AYAB 1-bit indexed PNG byte stream (`FTX-K07`).
///
/// Checks PNG signature, chunk CRC32 checksums, `IHDR` (`bit_depth == 1`, `color_type == 3`,
/// exact expected dimensions), exact 2-color white/black `PLTE`, zlib decompression of `IDAT`
/// to exact unfiltered scanline size, and terminating `IEND`.
///
/// # Errors
/// [`RefusalCode::VerificationMismatch`] if any PNG invariant or checksum fails.
pub fn verify_ayab_1bit_png(
    png_bytes: &[u8],
    expected_width: u32,
    expected_height: u32,
) -> Result<(), Refusal> {
    if expected_width == 0 || expected_height == 0 {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "AYAB read-back failed: expected PNG dimensions must be strictly positive",
        ));
    }
    if png_bytes.len() < 8 || &png_bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "AYAB read-back failed: invalid PNG signature",
        ));
    }
    let mut pos = 8usize;
    let mut chunk_index = 0usize;
    let mut seen_ihdr = false;
    let mut seen_plte = false;
    let mut seen_iend = false;
    let mut idat = Vec::new();
    while pos < png_bytes.len() {
        if pos + 12 > png_bytes.len() {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "AYAB read-back failed: truncated PNG chunk header",
            ));
        }
        let len = u32::from_be_bytes([
            png_bytes[pos],
            png_bytes[pos + 1],
            png_bytes[pos + 2],
            png_bytes[pos + 3],
        ]) as usize;
        let kind = &png_bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .and_then(|end| end.checked_add(4))
            .ok_or_else(|| {
                Refusal::new(
                    RefusalCode::VerificationMismatch,
                    "AYAB read-back failed: chunk length overflow",
                )
            })?;
        if data_end > png_bytes.len() {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "AYAB read-back failed: truncated PNG chunk payload",
            ));
        }
        let data = &png_bytes[data_start..data_start + len];
        let crc_stored = u32::from_be_bytes([
            png_bytes[data_start + len],
            png_bytes[data_start + len + 1],
            png_bytes[data_start + len + 2],
            png_bytes[data_start + len + 3],
        ]);
        if crc32(&[kind, data]) != crc_stored {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "AYAB read-back failed: PNG chunk CRC32 mismatch",
            ));
        }
        if chunk_index == 0 && kind != b"IHDR" {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "AYAB read-back failed: first PNG chunk must be IHDR",
            ));
        }
        match kind {
            b"IHDR" => {
                if seen_ihdr || data.len() != 13 {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB read-back failed: malformed IHDR chunk",
                    ));
                }
                let w = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                let h = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                if w != expected_width
                    || h != expected_height
                    || data[8] != 1
                    || data[9] != 3
                    || data[10] != 0
                    || data[11] != 0
                    || data[12] != 0
                {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        format!(
                            "AYAB read-back failed: expected {expected_width}x{expected_height} 1-bit indexed PNG (got {w}x{h} depth={} color={})",
                            data[8], data[9]
                        ),
                    ));
                }
                seen_ihdr = true;
            }
            b"PLTE" => {
                if seen_plte || !idat.is_empty() {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB read-back failed: PLTE must appear once before IDAT",
                    ));
                }
                if data != [255, 255, 255, 0, 0, 0] {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB read-back failed: PLTE must be exact 2-color white/black palette",
                    ));
                }
                seen_plte = true;
            }
            b"IDAT" => {
                if !seen_plte {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB read-back failed: IDAT appeared before PLTE",
                    ));
                }
                idat.extend_from_slice(data);
            }
            b"IEND" => {
                if !data.is_empty() || data_end != png_bytes.len() {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB read-back failed: malformed or non-final IEND chunk",
                    ));
                }
                seen_iend = true;
            }
            _ => {}
        }
        chunk_index += 1;
        pos = data_end;
    }
    if !seen_ihdr || !seen_plte || !seen_iend || idat.is_empty() {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "AYAB read-back failed: missing required IHDR/PLTE/IDAT/IEND chunk",
        ));
    }
    let stride = (expected_width as usize).div_ceil(8);
    let expected_raw_len = (expected_height as usize)
        .checked_mul(stride + 1)
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                "AYAB read-back failed: scanline size overflow",
            )
        })?;
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, expected_raw_len)
        .map_err(|e| {
            Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("AYAB read-back failed: zlib decode error ({e:?})"),
            )
        })?;
    if raw.len() != expected_raw_len {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "AYAB read-back failed: decoded {} bytes != expected {expected_raw_len}",
                raw.len()
            ),
        ));
    }
    for row in 0..expected_height as usize {
        if raw[row * (stride + 1)] != 0 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("AYAB read-back failed: row {row} uses non-zero PNG filter byte"),
            ));
        }
    }
    Ok(())
}

fn encode_1bit_indexed_png(width: u32, height: u32, raw_scanlines: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut push_chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
    };
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[1, 3, 0, 0, 0]); // bit_depth=1, color_type=3 (indexed)
    push_chunk(b"IHDR", &ihdr);
    // Exact 2-entry palette: index 0 = white background (255,255,255), index 1 = black needle select (0,0,0)
    push_chunk(b"PLTE", &[255, 255, 255, 0, 0, 0]);
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(raw_scanlines, 6);
    push_chunk(b"IDAT", &compressed);
    push_chunk(b"IEND", &[]);
    out
}

fn crc32(parts: &[&[u8]]) -> u32 {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut c = 0xffff_ffff_u32;
    for part in parts {
        for &b in *part {
            c = table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
        }
    }
    c ^ 0xffff_ffff
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_pattern::knit::{
        CourseDir, ShortRowTurn, WearerAgeClass, compile_knit_doc, draft_calibration_swatch,
    };

    fn reseal(bundle: &mut CompiledKnitBundle) {
        let cert = bundle.cert.clone();
        bundle.cert = KnitMachineCert::seal(
            bundle.program.canonical_text_sha256().unwrap(),
            cert.machine_sha256,
            cert.qualification_sha256,
            cert.drape_receipt_sha256,
            cert.wearer_age_class,
            cert.automated_carriage_control,
            cert.checks_passed,
            cert.limitations,
            cert.four_claims,
        )
        .unwrap();
    }

    #[test]
    fn stepped_swatch_controls_cover_actual_dials_needles_and_manual_completion() {
        for profile in [
            MachineProfile::brother_kh930_ayab(),
            MachineProfile::brother_kh270_ayab(),
        ] {
            let doc =
                draft_calibration_swatch(&profile, "synthetic-yarn", 8, 3, &[5.0, 7.0]).unwrap();
            let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            let bundle = export_brother_ayab(&doc, &profile, &compiled).unwrap();
            let start = (profile.needle_count - 8) / 2;
            assert_eq!(bundle.checklist.schema, "ftx-ayab-checklist/2");
            assert_eq!(bundle.checklist.passes.len(), 8);
            assert_eq!(bundle.checklist.start_needle, start);
            assert_eq!(bundle.checklist.stop_needle, start + 7);
            assert_eq!(
                bundle.checklist.source_pattern_sha256,
                doc.canonical_sha256().unwrap()
            );
            assert_eq!(
                bundle.checklist.program_sha256,
                compiled.cert.program_sha256
            );
            for (index, pass) in bundle.checklist.passes.iter().enumerate() {
                let plus = index % 2 == 0;
                assert_eq!(pass.pass_index, index as u32 + 1);
                assert_eq!(pass.source_course, index as u32);
                assert_eq!(
                    pass.direction,
                    if plus {
                        CourseDir::Plus
                    } else {
                        CourseDir::Minus
                    }
                );
                assert_eq!((pass.start_needle, pass.stop_needle), (start, start + 7));
                assert_eq!(
                    (pass.first_needle, pass.last_needle),
                    if plus {
                        (start, start + 7)
                    } else {
                        (start + 7, start)
                    }
                );
                assert_eq!(pass.cam_setting_tenths, if index < 4 { 50 } else { 70 });
                assert_eq!(pass.manual_cast_on, index == 0);
                assert_eq!(pass.carrier_id, "A");
                assert_eq!(pass.feeder, "A");
                assert!(pass.held_needles.is_empty());
            }
            let dial_stops: Vec<_> = bundle
                .checklist
                .operator_steps
                .iter()
                .filter(|step| step.action == "set_stitch_dial")
                .map(|step| (step.after_pass_index, step.detail.as_str()))
                .collect();
            assert_eq!(dial_stops.len(), 2);
            assert_eq!(dial_stops[0].0, 0);
            assert!(dial_stops[0].1.contains("5.0"));
            assert_eq!(dial_stops[1].0, 4);
            assert!(dial_stops[1].1.contains("7.0"));
            let steps = &bundle.checklist.operator_steps;
            let final_stop = steps
                .iter()
                .position(|step| step.action == "secure_and_bind_off")
                .unwrap();
            let unthread = steps
                .iter()
                .rposition(|step| step.action == "park_yarn")
                .unwrap();
            assert!(final_stop < unthread);
            assert_eq!(steps[final_stop].after_pass_index, 8);
            assert!(bundle.instructions_text.contains("L4..R4"));
            assert!(bundle.instructions_text.contains("MANUAL CAST-ON"));
            assert!(bundle.instructions_text.contains("dial 7.0"));
            assert!(bundle.instructions_text.contains("one carriage pass ahead"));
            assert!(
                bundle
                    .schedule_csv
                    .starts_with("record,pass_index,source_course,image_row,")
            );
            assert!(bundle.schedule_csv.contains("\"secure_and_bind_off\""));
            let parsed: AyabSessionChecklist =
                serde_json::from_str(&bundle.checklist_json).unwrap();
            assert_eq!(parsed, bundle.checklist);
            assert!(!bundle.cert.hardware_execution_authorized);
            assert!(!bundle.cert.physical_knitting_validated);
        }
    }

    #[test]
    fn signed_wales_explicit_direction_and_carrier_identity_survive_manual_export() {
        use ftx_pattern::knit::{CarrierId, KnitPass};
        let profile = MachineProfile::brother_kh930_ayab();
        let mut doc =
            draft_calibration_swatch(&profile, "synthetic-yarn", 8, 3, &[5.0, 7.0]).unwrap();
        for node in &mut doc.stitches {
            node.wale -= 13;
            node.carrier_ids = vec![CarrierId("B".to_string())];
        }
        for run in &mut doc.yarn_runs {
            run.carrier_id = CarrierId("B".to_string());
        }
        for course in 0..8 {
            let direction = if course % 2 == 0 {
                CourseDir::Minus
            } else {
                CourseDir::Plus
            };
            let mut row: Vec<_> = doc
                .stitches
                .iter()
                .filter(|node| node.course == course)
                .collect();
            row.sort_by_key(|node| node.wale);
            if direction == CourseDir::Minus {
                row.reverse();
            }
            doc.passes.push(KnitPass {
                direction,
                stitch_ids: row.iter().map(|node| node.id).collect(),
            });
        }
        let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let bundle = export_brother_ayab(&doc, &profile, &compiled).unwrap();
        assert_eq!(bundle.checklist.passes[0].direction, CourseDir::Minus);
        assert_eq!(bundle.checklist.passes[0].first_needle, 103);
        assert!(
            bundle
                .checklist
                .passes
                .iter()
                .all(|pass| pass.carrier_id == "B" && pass.feeder == "A")
        );
        assert!(bundle.instructions_text.contains("carrier B / feeder A"));
        doc.stitches.reverse();
        let reordered = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let export = export_brother_ayab(&doc, &profile, &reordered).unwrap();
        assert_eq!(bundle.checklist.passes, export.checklist.passes);
        assert_eq!(
            bundle.checklist.operator_steps,
            export.checklist.operator_steps
        );
        assert_eq!(bundle.png_bytes, export.png_bytes);
        assert_eq!(bundle.instructions_text, export.instructions_text);
        assert_eq!(bundle.schedule_csv, export.schedule_csv);
        // Document byte identity still records the changed source storage order.
        assert_ne!(
            bundle.checklist.source_pattern_sha256,
            export.checklist.source_pattern_sha256
        );
    }

    #[test]
    fn certified_pause_order_and_csv_escaping_survive_dial_transitions() {
        let profile = MachineProfile::brother_kh930_ayab();
        let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 3, &[5.0, 7.0]).unwrap();
        let mut compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let change = compiled
            .program
            .ops
            .iter()
            .position(|op| matches!(op, KnitoutOp::Stitch { leading: 70, .. }))
            .unwrap();
        compiled.program.ops.insert(
            change,
            KnitoutOp::Pause {
                note: Some("First: inspect the swatch".to_string()),
            },
        );
        compiled.program.ops.insert(
            change + 2,
            KnitoutOp::Pause {
                note: Some("Confirm, \"dial\" before continuing".to_string()),
            },
        );
        reseal(&mut compiled);
        let bundle = export_brother_ayab(&doc, &profile, &compiled).unwrap();
        let actual: Vec<_> = bundle
            .checklist
            .operator_steps
            .iter()
            .filter(|step| step.action == "operator_pause")
            .map(|step| (step.source_op_index.unwrap(), step.detail.as_str()))
            .collect();
        let expected: Vec<_> = compiled
            .program
            .ops
            .iter()
            .enumerate()
            .filter_map(|(index, op)| match op {
                KnitoutOp::Pause { note: Some(note) } => Some((index, note.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(actual, expected);
        let transition: Vec<_> = bundle
            .checklist
            .operator_steps
            .iter()
            .filter(|step| step.after_pass_index == 4 && step.source_op_index.is_some())
            .map(|step| step.action.as_str())
            .collect();
        assert_eq!(
            transition,
            ["operator_pause", "set_stitch_dial", "operator_pause"]
        );
        assert!(
            bundle
                .schedule_csv
                .contains("\"Confirm, \"\"dial\"\" before continuing\"")
        );
        let first = bundle.instructions_text.find("First: inspect").unwrap();
        let dial = bundle
            .instructions_text
            .find("Set the main-carriage stitch dial to 7.0")
            .unwrap();
        let second = bundle.instructions_text.find("Confirm, \"dial\"").unwrap();
        assert!(first < dial && dial < second);
    }

    #[test]
    fn partial_width_panel_refuses_missing_model_holding_cam_controls() {
        use ftx_pattern::knit::{KnitPass, ShortRowTurn};
        let mut profile = MachineProfile::brother_kh930_ayab();
        // Synthetic software-only fixture; no swatch or machine qualification is claimed.
        profile.requires_calibration_swatch = false;
        let mut doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[5.0]).unwrap();
        doc.wearer_age_class = WearerAgeClass::Adult;
        doc.stitches.retain(|node| {
            !(node.course == 2 && node.wale >= 4 || node.course == 3 && node.wale >= 3)
        });
        let mut last_loop = BTreeMap::new();
        for node in &mut doc.stitches {
            if node.course > 0 {
                node.parents[0].stitch_id = last_loop[&node.wale];
            }
            last_loop.insert(node.wale, node.id);
        }
        for course in 0..6 {
            let direction = if course % 2 == 0 {
                CourseDir::Plus
            } else {
                CourseDir::Minus
            };
            let mut row: Vec<_> = doc
                .stitches
                .iter()
                .filter(|node| node.course == course)
                .collect();
            row.sort_by_key(|node| node.wale);
            if direction == CourseDir::Minus {
                row.reverse();
            }
            doc.passes.push(KnitPass {
                direction,
                stitch_ids: row.iter().map(|node| node.id).collect(),
            });
        }
        doc.short_row_turns.push(ShortRowTurn {
            course: 2,
            turn_wale: 3,
            dir_after: CourseDir::Minus,
            anchored: false,
        });
        let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let error = export_brother_ayab(&doc, &profile, &compiled).unwrap_err();
        assert_eq!(error.code, RefusalCode::MachineStateInfeasible);
        assert!(error.message.contains("holding-cam"));
    }

    #[test]
    fn changed_program_source_topology_and_unrepresented_controls_refuse() {
        use ftx_pattern::knit::CarrierId;
        let profile = MachineProfile::brother_kh930_ayab();
        let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 3, &[5.0]).unwrap();
        let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let mut program = compiled.clone();
        program.program.ops.push(KnitoutOp::Comment {
            text: "changed bytes".to_string(),
        });
        assert_eq!(
            export_brother_ayab(&doc, &profile, &program)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        let mut changed = doc.clone();
        changed
            .stitches
            .iter_mut()
            .find(|node| node.course == 1 && node.wale == 0)
            .unwrap()
            .parents[0]
            .stitch_id = 1;
        assert_eq!(
            export_brother_ayab(&changed, &profile, &compiled)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        let mut stack = doc.clone();
        stack
            .stitches
            .iter_mut()
            .find(|node| node.course == 1 && node.wale == 0)
            .unwrap()
            .parents[0]
            .stack_pos = 1;
        assert_eq!(
            export_brother_ayab(&stack, &profile, &compiled)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        let mut dial = doc.clone();
        for node in dial.stitches.iter_mut().filter(|node| node.course == 1) {
            node.cam_stitch_setting.setting = 6.0;
        }
        assert_eq!(
            export_brother_ayab(&dial, &profile, &compiled)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        for variant in 0..3 {
            let mut mixed = doc.clone();
            let node = mixed
                .stitches
                .iter_mut()
                .find(|node| node.course == 1 && node.wale == 0)
                .unwrap();
            match variant {
                0 => node.cam_stitch_setting.setting = 6.0,
                1 => node.carrier_ids = vec![CarrierId("B".to_string())],
                _ => node.kind = LoopKind::Tuck,
            }
            assert_eq!(
                source_passes(&mixed).unwrap_err().code,
                RefusalCode::MachineStateInfeasible
            );
            assert_eq!(
                export_brother_ayab(&mixed, &profile, &compiled)
                    .unwrap_err()
                    .code,
                RefusalCode::VerificationMismatch
            );
        }
        let mut mid_pass = compiled.clone();
        let first = mid_pass
            .program
            .ops
            .iter()
            .position(|op| matches!(op, KnitoutOp::Tuck { .. }))
            .unwrap();
        mid_pass.program.ops.insert(
            first + 1,
            KnitoutOp::Pause {
                note: Some("mid-pass stop".to_string()),
            },
        );
        reseal(&mut mid_pass);
        assert_eq!(
            export_brother_ayab(&doc, &profile, &mid_pass)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    #[test]
    fn ayab_source_binding_refuses_yarn_gauge_and_metadata_swaps() {
        let profile = MachineProfile::brother_kh930_ayab();
        let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 3, &[5.0]).unwrap();
        let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let key = ftx_pattern::knit::ir::KNIT_SOURCE_SHA256_HEADER;
        assert_eq!(
            compiled.program.header.extra.get(key),
            Some(&doc.compilation_source_sha256().unwrap()),
        );
        for variant in 0..3 {
            let mut changed = doc.clone();
            match variant {
                0 => {
                    for node in &mut changed.stitches {
                        node.yarn_id = "different-source-yarn".into();
                    }
                    for run in &mut changed.yarn_runs {
                        run.yarn_id = "different-source-yarn".into();
                    }
                }
                1 => changed.gauge.wales_per_100mm *= 1.1,
                _ => {
                    changed
                        .metadata
                        .insert("material_sha256".into(), "different-material".into());
                }
            }
            changed.validate().unwrap();
            assert_eq!(
                export_brother_ayab(&changed, &profile, &compiled)
                    .unwrap_err()
                    .code,
                RefusalCode::VerificationMismatch,
            );
        }
        let mut no_binding = compiled.clone();
        no_binding.program.header.extra.remove(key);
        reseal(&mut no_binding);
        assert_eq!(
            export_brother_ayab(&doc, &profile, &no_binding)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch,
        );
        let mut reordered = doc.clone();
        reordered.stitches.reverse();
        assert_ne!(
            doc.canonical_sha256().unwrap(),
            reordered.canonical_sha256().unwrap()
        );
        assert_eq!(
            doc.compilation_source_sha256().unwrap(),
            reordered.compilation_source_sha256().unwrap()
        );
        export_brother_ayab(&reordered, &profile, &compiled).unwrap();
    }

    #[test]
    fn ayab_readback_refuses_corruption_and_unsupported_short_rows() {
        let kh930 = MachineProfile::brother_kh930_ayab();
        let doc = draft_calibration_swatch(&kh930, "wool-150tex", 16, 6, &[5.0]).unwrap();
        let compiled = compile_knit_doc(&doc, &kh930, None, None, None).unwrap();
        let bundle = export_brother_ayab(&doc, &kh930, &compiled).unwrap();

        let mut short_rows = doc;
        short_rows.short_row_turns.push(ShortRowTurn {
            course: 3,
            turn_wale: 8,
            dir_after: CourseDir::Minus,
            anchored: true,
        });
        assert_eq!(
            compile_knit_doc(&short_rows, &kh930, None, None, None)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        verify_ayab_1bit_png(
            &bundle.png_bytes,
            bundle.checklist.width_needles,
            bundle.checklist.height_courses,
        )
        .unwrap();

        // Corrupting a PNG byte triggers CRC32 verification failure.
        let mut corrupt = bundle.png_bytes.clone();
        corrupt[20] ^= 0xff;
        assert_eq!(
            verify_ayab_1bit_png(
                &corrupt,
                bundle.checklist.width_needles,
                bundle.checklist.height_courses
            )
            .unwrap_err()
            .code,
            RefusalCode::VerificationMismatch
        );

        // Infant garment with unanchored short-row turn refuses fail-closed.
        let mut infant_doc = short_rows;
        infant_doc.wearer_age_class = WearerAgeClass::InfantUnder3;
        infant_doc.short_row_turns[0].anchored = false;
        let mut infant_cert = compiled.cert.clone();
        infant_cert = KnitMachineCert::seal(
            infant_cert.program_sha256,
            infant_cert.machine_sha256,
            None,
            None,
            WearerAgeClass::InfantUnder3,
            false,
            infant_cert.checks_passed,
            infant_cert.limitations,
            infant_cert.four_claims,
        )
        .unwrap();
        assert_eq!(
            export_brother_ayab(
                &infant_doc,
                &kh930,
                &CompiledKnitBundle {
                    cert: infant_cert,
                    ..compiled.clone()
                }
            )
            .unwrap_err()
            .code,
            RefusalCode::MaterialProcessHazard
        );
    }

    #[test]
    fn ayab_refuses_lossy_overlapping_bed_pixels_instead_of_overwriting_them() {
        let profile = MachineProfile::brother_kh930_ayab();
        let mut doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[5.0]).unwrap();
        let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let mut back = doc.stitches[0].clone();
        back.id = doc.stitches.iter().map(|st| st.id).max().unwrap() + 1;
        back.bed = Bed::Back;
        doc.stitches.push(back);
        for _ in 0..2 {
            let error = export_brother_ayab(&doc, &profile, &compiled).unwrap_err();
            assert_eq!(error.code, RefusalCode::MachineStateInfeasible);
            assert!(error.message.contains("one image pixel"));
            // Preserve parent-before-child order while reversing which bed wins the old map insert.
            let back = doc.stitches.pop().unwrap();
            doc.stitches.insert(0, back);
        }
    }

    #[test]
    fn ayab_refuses_plated_undeclared_or_three_carriers_and_malformed_png_chunk_order() {
        use ftx_pattern::knit::CarrierId;

        let profile = MachineProfile::brother_kh930_ayab();
        let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[5.0]).unwrap();
        let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();

        // 1. Plated carriers (2 carriers on one stitch) refuse fail-closed.
        let mut plated = doc.clone();
        plated.stitches[0].carrier_ids = vec![CarrierId("A".into()), CarrierId("B".into())];
        let err = export_brother_ayab(&plated, &profile, &compiled).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(!err.repairs.is_empty());

        // 2. Undeclared carrier refuses fail-closed.
        let mut undeclared = doc.clone();
        undeclared.stitches[0].carrier_ids = vec![CarrierId("Z".into())];
        let err = export_brother_ayab(&undeclared, &profile, &compiled).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);

        // 3. 3 distinct carriers on an extended profile refuse rather than collapsing into 1-bit PNG.
        let mut three_carrier_profile = profile.clone();
        three_carrier_profile
            .carrier_ids
            .push(CarrierId("C".into()));
        let mut three_color_doc = doc.clone();
        three_color_doc.stitches[0].carrier_ids = vec![CarrierId("A".into())];
        three_color_doc.stitches[1].carrier_ids = vec![CarrierId("B".into())];
        three_color_doc.stitches[2].carrier_ids = vec![CarrierId("C".into())];
        let three_cert = KnitMachineCert::seal(
            compiled.cert.program_sha256.clone(),
            three_carrier_profile.canonical_sha256().unwrap(),
            None,
            None,
            three_color_doc.wearer_age_class,
            false,
            compiled.cert.checks_passed.clone(),
            compiled.cert.limitations.clone(),
            compiled.cert.four_claims.clone(),
        )
        .unwrap();
        let err = export_brother_ayab(
            &three_color_doc,
            &three_carrier_profile,
            &CompiledKnitBundle {
                cert: three_cert,
                ..compiled.clone()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("at most 2 yarn colors/carriers"));

        // 4. verify_ayab_1bit_png refuses 0x0 and out-of-order IDAT before PLTE.
        let bundle = export_brother_ayab(&doc, &profile, &compiled).unwrap();
        assert_eq!(
            verify_ayab_1bit_png(&bundle.png_bytes, 0, 0)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        // Build a syntactically valid CRC PNG with IDAT before PLTE -> must fail!
        let mut bad_order = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut push_chunk = |kind: &[u8; 4], data: &[u8]| {
            bad_order.extend_from_slice(&(data.len() as u32).to_be_bytes());
            bad_order.extend_from_slice(kind);
            bad_order.extend_from_slice(data);
            bad_order.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[1, 3, 0, 0, 0]);
        push_chunk(b"IHDR", &ihdr);
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&[0, 0], 6);
        push_chunk(b"IDAT", &compressed);
        push_chunk(b"PLTE", &[255, 255, 255, 0, 0, 0]);
        push_chunk(b"IEND", &[]);
        assert_eq!(
            verify_ayab_1bit_png(&bad_order, 1, 1).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
    }

    fn decode_ayab_1bit_pixels(png_bytes: &[u8], width: u32, height: u32) -> Vec<Vec<bool>> {
        let mut pos = 8usize;
        let mut idat = Vec::new();
        while pos < png_bytes.len() {
            let len = u32::from_be_bytes([
                png_bytes[pos],
                png_bytes[pos + 1],
                png_bytes[pos + 2],
                png_bytes[pos + 3],
            ]) as usize;
            let kind = &png_bytes[pos + 4..pos + 8];
            let data = &png_bytes[pos + 8..pos + 8 + len];
            if kind == b"IDAT" {
                idat.extend_from_slice(data);
            }
            pos += 12 + len;
        }
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).unwrap();
        let stride = (width as usize).div_ceil(8);
        let mut rows = Vec::with_capacity(height as usize);
        for y in 0..height as usize {
            let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
            let mut row = Vec::with_capacity(width as usize);
            for x in 0..width as usize {
                let bit = (line[x / 8] >> (7 - (x % 8))) & 1 == 1;
                row.push(bit);
            }
            rows.push(row);
        }
        rows
    }

    fn fair_isle_panel(
        profile: &MachineProfile,
        age: WearerAgeClass,
        wales: u32,
        courses: u32,
        motif: &[&str],
        zone: ftx_pattern::knit::TextureZone,
        trap_long_floats: bool,
    ) -> KnitDoc {
        use ftx_pattern::knit::{CarrierId, StitchTexture, apply_stitch_texture};

        let mut base =
            draft_calibration_swatch(profile, "main-wool", wales, courses, &[5.0]).unwrap();
        base.wearer_age_class = age;
        base.gauge.wales_per_100mm = 100.0 / profile.needle_pitch_mm;
        base.gauge.courses_per_100mm = 100.0 / (profile.needle_pitch_mm * 0.8);
        base.gauge.relaxed_after_wash = true;
        apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("B".to_string()),
                secondary_yarn_id: "contrast-wool".to_string(),
                motif_rows: motif.iter().map(|s| (*s).to_string()).collect(),
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats,
            },
            &zone,
            profile,
        )
        .unwrap()
        .doc
    }

    #[test]
    fn fair_isle_exports_needle_selection_png_feeders_kc_mc_and_carrier_stops() {
        use crate::knit::export_knit_document;
        use ftx_pattern::knit::TextureZone;

        for (profile, start_course, end_course) in [
            (MachineProfile::brother_kh930_ayab(), Some(2), Some(5)),
            (MachineProfile::brother_kh270_ayab(), Some(2), Some(5)),
            (MachineProfile::brother_kh930_ayab(), Some(1), Some(4)),
        ] {
            let mut prof = profile.clone();
            // Synthetic software-only test fixture; hardware qualification stays false.
            prof.requires_calibration_swatch = false;
            let zone = TextureZone {
                start_course,
                end_course,
                start_wale: None,
                end_wale: None,
                preserve_selvedge_wales: 1,
            };
            let mut doc = fair_isle_panel(
                &prof,
                WearerAgeClass::Adult,
                12,
                7,
                &[".#.#", "#.#."],
                zone,
                false,
            );
            let compiled = compile_knit_doc(&doc, &prof, None, None, None).unwrap();
            let bundle = export_brother_ayab(&doc, &prof, &compiled).unwrap();

            assert_eq!(bundle.checklist.schema, "ftx-ayab-checklist/2");
            assert_eq!(bundle.checklist.mode, AyabMode::Singlebed);
            assert!(bundle.checklist.automated_needle_selection);
            assert!(!bundle.checklist.automated_carriage_control);
            assert!(!bundle.cert.hardware_execution_authorized);
            assert!(!bundle.cert.physical_knitting_validated);

            // Exact 1-bit PNG pixel verification: bottom-up rows, white/0 = Feeder A, black/1 = Feeder B.
            let pixels = decode_ayab_1bit_pixels(
                &bundle.png_bytes,
                bundle.checklist.width_needles,
                bundle.checklist.height_courses,
            );
            let max_c = bundle.checklist.height_courses - 1;
            for st in &doc.stitches {
                let y = (max_c - st.course) as usize;
                let x = st.wale as usize;
                assert_eq!(
                    pixels[y][x],
                    st.carrier_ids[0].as_str() == "B",
                    "PNG pixel mismatch at course={} wale={}",
                    st.course,
                    st.wale
                );
            }

            // Physical carriage passes strictly alternate direction and tag KC-I+MC vs NL.
            assert_eq!(
                bundle.checklist.passes.len(),
                bundle.checklist.height_courses as usize
            );
            let first_fi = start_course.unwrap() as usize;
            let last_fi = end_course.unwrap() as usize;
            for (idx, pass) in bundle.checklist.passes.iter().enumerate() {
                let expected_dir = if idx % 2 == 0 {
                    CourseDir::Plus
                } else {
                    CourseDir::Minus
                };
                assert_eq!(pass.pass_index, idx as u32 + 1);
                assert_eq!(pass.source_course, idx as u32);
                assert_eq!(pass.direction, expected_dir);
                if (first_fi..=last_fi).contains(&idx) {
                    assert_eq!(pass.carriage_mode.as_deref(), Some("KC-I+MC"));
                    assert_eq!(pass.carrier_id, "A+B");
                    assert_eq!(pass.feeder, "A+B");
                    assert_eq!(pass.yarn_id, "main-wool / contrast-wool");
                } else {
                    assert_eq!(pass.carriage_mode.as_deref(), Some("NL"));
                    assert_eq!(pass.carrier_id, "A");
                    assert_eq!(pass.feeder, "A");
                    assert_eq!(pass.yarn_id, "main-wool");
                }
            }

            // Operator stops must stay strictly monotonic in after_pass_index and obey hardware order.
            let steps = &bundle.checklist.operator_steps;
            assert!(
                steps
                    .windows(2)
                    .all(|w| w[0].after_pass_index <= w[1].after_pass_index),
                "operator stops must be monotonically ordered by after_pass_index"
            );
            let preselect_idx = steps
                .iter()
                .position(|s| s.action == "preselect_kc_i")
                .expect("Fair Isle schedule must instruct KC-I pre-selection");
            let expected_preselect_after = if first_fi >= 2 {
                (first_fi - 1) as u32
            } else {
                first_fi as u32
            };
            assert_eq!(
                steps[preselect_idx].after_pass_index,
                expected_preselect_after
            );

            let intro_b_idx = steps
                .iter()
                .position(|s| s.action == "introduce_yarn" && s.detail.contains("Feeder B"))
                .expect("Fair Isle schedule must introduce Feeder B");
            let engage_idx = steps
                .iter()
                .position(|s| s.action == "engage_fair_isle_kc_mc")
                .expect("Fair Isle schedule must engage KC-I + MC");
            let first_fi_prepare_idx = steps
                .iter()
                .position(|s| s.action == "prepare_pass" && s.after_pass_index == first_fi as u32)
                .expect("first Fair Isle pass must have prepare_pass");
            assert!(
                intro_b_idx < engage_idx && engage_idx < first_fi_prepare_idx,
                "Feeder B must be threaded before engaging MC and before knitting first Fair Isle pass"
            );
            assert_eq!(steps[intro_b_idx].after_pass_index, first_fi as u32);
            assert_eq!(steps[engage_idx].after_pass_index, first_fi as u32);

            let disengage_idx = steps
                .iter()
                .position(|s| s.action == "disengage_fair_isle_kc_mc")
                .expect("Fair Isle schedule must disengage KC-I + MC");
            let park_b_idx = steps
                .iter()
                .position(|s| s.action == "park_yarn" && s.detail.contains("Feeder B"))
                .expect("Fair Isle schedule must park Feeder B");
            assert_eq!(steps[disengage_idx].after_pass_index, (last_fi + 1) as u32);
            assert!(disengage_idx < park_b_idx);

            let bind_off_idx = steps
                .iter()
                .position(|s| s.action == "secure_and_bind_off")
                .unwrap();
            let final_park_idx = steps.iter().rposition(|s| s.action == "park_yarn").unwrap();
            assert!(bind_off_idx < final_park_idx);

            assert!(bundle.instructions_text.contains("2-COLOR FAIR ISLE"));
            assert!(bundle.instructions_text.contains("KC-I + MC"));
            assert!(bundle.instructions_text.contains("Feeder A"));
            assert!(bundle.instructions_text.contains("Feeder B"));
            assert!(bundle.schedule_csv.contains("\"preselect_kc_i\""));
            assert!(bundle.schedule_csv.contains("\"engage_fair_isle_kc_mc\""));
            assert!(
                bundle
                    .schedule_csv
                    .contains("\"disengage_fair_isle_kc_mc\"")
            );
            let parsed: AyabSessionChecklist =
                serde_json::from_str(&bundle.checklist_json).unwrap();
            assert_eq!(parsed, bundle.checklist);

            // End-to-end saved-document export routes Fair Isle cleanly into AYAB artifacts.
            let saved =
                export_knit_document(&doc, &prof, None, None, None, "2026-11-30T12:00").unwrap();
            let saved_checklist: AyabSessionChecklist =
                serde_json::from_slice(&saved.files["ayab_session_checklist.json"]).unwrap();
            assert!(saved_checklist.automated_needle_selection);
            assert_eq!(saved.files["pattern_ayab.png"], bundle.png_bytes);

            // Source storage-order invariance holds for 2-color Fair Isle too.
            doc.stitches.reverse();
            let recompiled = compile_knit_doc(&doc, &prof, None, None, None).unwrap();
            let reexported = export_brother_ayab(&doc, &prof, &recompiled).unwrap();
            assert_eq!(bundle.png_bytes, reexported.png_bytes);
            assert_eq!(bundle.checklist.passes, reexported.checklist.passes);
            assert_eq!(
                bundle.checklist.operator_steps,
                reexported.checklist.operator_steps
            );
            assert_eq!(bundle.instructions_text, reexported.instructions_text);
            assert_eq!(bundle.schedule_csv, reexported.schedule_csv);
        }
    }

    #[test]
    fn fair_isle_infant_and_child_enforce_strict_vm_float_cap_and_accept_trapped_motifs() {
        use ftx_pattern::knit::TextureZone;

        let mut kh930 = MachineProfile::brother_kh930_ayab();
        kh930.requires_calibration_swatch = false;
        let zone = TextureZone {
            start_course: Some(2),
            end_course: Some(5),
            start_wale: None,
            end_wale: None,
            preserve_selvedge_wales: 1,
        };
        let wide_motif = ["#......#", ".#......"];

        // 1. Untrapped 6-stitch float (27 mm > 12 mm cap) refuses in compile AND in AYAB export VM check.
        let untrapped_infant = fair_isle_panel(
            &kh930,
            WearerAgeClass::InfantUnder3,
            16,
            7,
            &wide_motif,
            zone.clone(),
            false,
        );
        let compile_err = compile_knit_doc(&untrapped_infant, &kh930, None, None, None)
            .expect_err("infant Fair Isle with 27 mm float must refuse");
        assert_eq!(compile_err.code, RefusalCode::MaterialProcessHazard);

        // Even if compiled under Adult and re-bound to InfantUnder3, export_brother_ayab's VM gate refuses.
        let mut adult_same = untrapped_infant.clone();
        adult_same.wearer_age_class = WearerAgeClass::Adult;
        let mut bypassed = compile_knit_doc(&adult_same, &kh930, None, None, None).unwrap();
        bypassed.program.header.extra.insert(
            ftx_pattern::knit::ir::KNIT_SOURCE_SHA256_HEADER.to_string(),
            untrapped_infant.compilation_source_sha256().unwrap(),
        );
        bypassed.cert.wearer_age_class = WearerAgeClass::InfantUnder3;
        reseal(&mut bypassed);
        let export_err = export_brother_ayab(&untrapped_infant, &kh930, &bypassed)
            .expect_err("AYAB exporter VM gate must refuse infant float exceeding 12 mm");
        assert_eq!(export_err.code, RefusalCode::MaterialProcessHazard);

        // 2. Same wide motif with automatic float trapping passes VM <= 12 mm and exports Fair Isle cleanly.
        let trapped_infant = fair_isle_panel(
            &kh930,
            WearerAgeClass::InfantUnder3,
            16,
            7,
            &wide_motif,
            zone.clone(),
            true,
        );
        let compiled = compile_knit_doc(&trapped_infant, &kh930, None, None, None).unwrap();
        assert!(compiled.vm_report.max_float_mm <= kh930.child_float_cap_mm);
        let bundle = export_brother_ayab(&trapped_infant, &kh930, &compiled).unwrap();
        assert!(bundle.checklist.automated_needle_selection);
        assert!(!bundle.checklist.automated_carriage_control);
        verify_ayab_1bit_png(
            &bundle.png_bytes,
            bundle.checklist.width_needles,
            bundle.checklist.height_courses,
        )
        .unwrap();

        // 3. Bulky KH-270 (9 mm pitch): 2-stitch skip = 18 mm > 12 mm child cap refuses fail-closed.
        let mut kh270 = MachineProfile::brother_kh270_ayab();
        kh270.requires_calibration_swatch = false;
        let kh270_child = fair_isle_panel(
            &kh270,
            WearerAgeClass::Child3To14,
            12,
            7,
            &["#..#", ".#.."],
            zone,
            false,
        );
        assert_eq!(
            compile_knit_doc(&kh270_child, &kh270, None, None, None)
                .unwrap_err()
                .code,
            RefusalCode::MaterialProcessHazard
        );
    }

    #[test]
    fn fair_isle_refuses_missing_passes_mixed_dials_cast_on_fair_isle_and_tampered_ops() {
        use ftx_pattern::knit::{CarrierId, TextureZone};

        let mut prof = MachineProfile::brother_kh930_ayab();
        prof.requires_calibration_swatch = false;
        let zone = TextureZone {
            start_course: Some(2),
            end_course: Some(5),
            start_wale: None,
            end_wale: None,
            preserve_selvedge_wales: 1,
        };
        let doc = fair_isle_panel(
            &prof,
            WearerAgeClass::Adult,
            10,
            6,
            &[".#", "#."],
            zone,
            false,
        );
        let compiled = compile_knit_doc(&doc, &prof, None, None, None).unwrap();

        // 1. Missing explicit passes refuses cleanly.
        let mut no_passes = doc.clone();
        no_passes.passes.clear();
        assert_eq!(
            source_fair_isle_courses(&no_passes, &prof, "A", "B")
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // 2. Mixed stitch dial between Feeder A and Feeder B on one Fair Isle course refuses.
        let mut mixed_dial = doc.clone();
        for st in mixed_dial
            .stitches
            .iter_mut()
            .filter(|s| s.course == 2 && s.carrier_ids[0].as_str() == "B")
        {
            st.cam_stitch_setting.setting = 6.0;
        }
        assert_eq!(
            source_fair_isle_courses(&mixed_dial, &prof, "A", "B")
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // 3. Fair Isle on manual CastOn course refuses.
        let mut cast_on_fi = doc.clone();
        cast_on_fi
            .stitches
            .iter_mut()
            .find(|s| s.course == 0 && s.wale == 3)
            .unwrap()
            .carrier_ids = vec![CarrierId("B".to_string())];
        assert_eq!(
            source_fair_isle_courses(&cast_on_fi, &prof, "A", "B")
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // 4. Mid-sub-pass Pause injected into compiled Fair Isle program refuses.
        let mut mid_sub_pause = compiled.clone();
        let first_b_knit = mid_sub_pause
            .program
            .ops
            .iter()
            .position(|op| {
                matches!(
                    op,
                    KnitoutOp::Knit { carriers, .. }
                        if carriers.first().is_some_and(|c| c.as_str() == "B")
                )
            })
            .unwrap();
        mid_sub_pause.program.ops.insert(
            first_b_knit + 1,
            KnitoutOp::Pause {
                note: Some("illegal mid-pass pause".to_string()),
            },
        );
        reseal(&mut mid_sub_pause);
        assert_eq!(
            export_brother_ayab(&doc, &prof, &mid_sub_pause)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // 5. Swapping a valid motif document against an older compiled program refuses VerificationMismatch.
        let swapped = fair_isle_panel(
            &prof,
            WearerAgeClass::Adult,
            10,
            6,
            &["#.", ".#"],
            TextureZone {
                start_course: Some(2),
                end_course: Some(5),
                start_wale: None,
                end_wale: None,
                preserve_selvedge_wales: 1,
            },
            false,
        );
        swapped.validate().unwrap();
        assert_eq!(
            export_brother_ayab(&swapped, &prof, &compiled)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // 5b. Interior unknitted needle gap across Fair Isle carriers refuses fail-closed.
        let mut gapped = doc.clone();
        let drop_id = gapped
            .stitches
            .iter()
            .find(|s| s.course == 2 && s.wale == 4)
            .unwrap()
            .id;
        gapped.stitches.retain(|s| s.id != drop_id);
        for pass in &mut gapped.passes {
            pass.stitch_ids.retain(|&id| id != drop_id);
        }
        assert_eq!(
            source_fair_isle_courses(&gapped, &prof, "A", "B")
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // 6. Single-carrier AYAB profile refuses 2-color Fair Isle.
        let mut one_feeder = prof.clone();
        one_feeder.carrier_ids.truncate(1);
        let one_cert = KnitMachineCert::seal(
            compiled.cert.program_sha256.clone(),
            one_feeder.canonical_sha256().unwrap(),
            None,
            None,
            doc.wearer_age_class,
            false,
            compiled.cert.checks_passed.clone(),
            compiled.cert.limitations.clone(),
            compiled.cert.four_claims.clone(),
        )
        .unwrap();
        assert_eq!(
            export_brother_ayab(
                &doc,
                &one_feeder,
                &CompiledKnitBundle {
                    cert: one_cert,
                    ..compiled
                },
            )
            .unwrap_err()
            .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    fn sweater_front_preset_outline_mm() -> Vec<[f64; 2]> {
        // Exact Geometry of the showcase Shape Studio "Sweater front" (`scoop`) preset:
        // hem [150, 0], arm [160, 210], tip [125, 307], neck [55, 335], low [0, 280].
        let hem = [150.0_f64, 0.0];
        let rib_rise = [150.0_f64, 30.0];
        let arm = [160.0_f64, 210.0];
        let tip = [125.0_f64, 307.0];
        let neck = [55.0_f64, 335.0];
        let low = [0.0_f64, 280.0];
        let ctrl = [tip[0] + 4.0, arm[1] + (tip[1] - arm[1]) * 0.35];
        let mut right = vec![hem, rib_rise, arm];
        for i in 1..=14 {
            let t = f64::from(i) / 14.0;
            let u = 1.0 - t;
            right.push([
                u * u * arm[0] + 2.0 * u * t * ctrl[0] + t * t * tip[0],
                u * u * arm[1] + 2.0 * u * t * ctrl[1] + t * t * tip[1],
            ]);
        }
        right.push(neck);
        let depth = neck[1] - low[1];
        let mut middle = Vec::with_capacity(17);
        for i in 1..18 {
            let t = (f64::from(i) / 18.0) * std::f64::consts::PI;
            middle.push([neck[0] * t.cos(), neck[1] - depth * t.sin()]);
        }
        let left: Vec<[f64; 2]> = right.iter().rev().map(|&[x, y]| [-x, y]).collect();
        right.into_iter().chain(middle).chain(left).collect()
    }

    #[test]
    fn sweater_front_preset_fair_isle_exports_for_brother_ayab_and_refuses_untrapped_floats() {
        use crate::knit::export_knit_document;
        use ftx_pattern::knit::{
            CarrierId, GaugeSpec, KnitSwatchQualification, OutlinePanelSpec, StitchTexture,
            draft_outline_panel_with_texture,
        };
        use ftx_pattern::materials::{Evidence, Source};

        let kh930 = MachineProfile::brother_kh930_ayab();
        let mat_sha = "b".repeat(64);
        let qual = KnitSwatchQualification {
            id: "test-kh930-sweater-front".to_string(),
            material_sha256: mat_sha.clone(),
            machine_sha256: kh930.canonical_sha256().unwrap(),
            yarn_lot_id: "studio-yarn".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 7.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: Some(0.0),
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "test:synthetic-sweater-front-ayab".to_string(),
                accessed_on: "2026-12-02".to_string(),
                note: "Synthetic software test fixture; no physical swatch or fit claim."
                    .to_string(),
            },
            method: "synthetic software test fixture".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: true,
        };
        let gauge = GaugeSpec {
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: kh930.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let spec = OutlinePanelSpec {
            name: "shape_scoop".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: sweater_front_preset_outline_mm(),
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "studio-yarn".to_string(),
            carrier_id: CarrierId("A".to_string()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };

        // 1. Untrapped wide-float motif surfaces float_warnings and refuses Brother AYAB export.
        let untrapped_tex = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("B".to_string()),
            secondary_yarn_id: "studio-contrast-yarn".to_string(),
            motif_rows: vec!["#.......".to_string(), "#.......".to_string()],
            tile_wales: true,
            tile_courses: true,
            max_float_stitches: None,
            trap_long_floats: false,
        };
        let untrapped =
            draft_outline_panel_with_texture(&spec, &gauge, &kh930, Some(&untrapped_tex), None)
                .unwrap();
        let untrapped_report = untrapped.texture_report.as_ref().unwrap();
        assert!(
            untrapped_report
                .float_warnings
                .iter()
                .any(|w| w.exceeds_child_cap),
            "untrapped wide motif must report child-cap float warnings"
        );
        let float_err = export_knit_document(
            &untrapped.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-02T12:00",
        )
        .expect_err("Brother AYAB export must refuse child sweater front with untrapped floats");
        assert_eq!(float_err.code, RefusalCode::MaterialProcessHazard);
        assert!(float_err.message.contains("interior float"), "{float_err}");

        // 2. Trapped Fair Isle motif on the exact sweater-front preset exports for Brother AYAB.
        let trapped_tex = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("B".to_string()),
            secondary_yarn_id: "studio-contrast-yarn".to_string(),
            motif_rows: vec![
                ".#...#..".to_string(),
                "#.#.#.#.".to_string(),
                ".#...#..".to_string(),
                "...#...#".to_string(),
                "..#.#.#.".to_string(),
                "...#...#".to_string(),
                ".#...#..".to_string(),
                "#.#.#.#.".to_string(),
            ],
            tile_wales: true,
            tile_courses: true,
            max_float_stitches: None,
            trap_long_floats: true,
        };
        let mut trapped =
            draft_outline_panel_with_texture(&spec, &gauge, &kh930, Some(&trapped_tex), None)
                .unwrap();
        let report = trapped.texture_report.as_ref().unwrap();
        assert!(
            report.float_warnings.is_empty(),
            "{:?}",
            report.float_warnings
        );
        assert!(report.modified_stitches > 0);
        assert!(
            report
                .notes
                .iter()
                .any(|note| note.contains("Manual 2-feeder yarn change"))
        );

        let exported = export_knit_document(
            &trapped.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-02T12:00",
        )
        .unwrap();
        assert!(exported.backend_export_refusal.is_none());
        let png = &exported.files["pattern_ayab.png"];
        let checklist: AyabSessionChecklist =
            serde_json::from_slice(&exported.files["ayab_session_checklist.json"]).unwrap();
        assert_eq!(checklist.machine_id, "brother-kh930-ayab");
        assert!(checklist.automated_needle_selection);
        assert!(!checklist.automated_carriage_control);
        assert!(checklist.width_needles <= kh930.needle_count);
        verify_ayab_1bit_png(png, checklist.width_needles, checklist.height_courses).unwrap();

        let actions: BTreeSet<&str> = checklist
            .operator_steps
            .iter()
            .map(|s| s.action.as_str())
            .collect();
        for required in [
            "setup",
            "preselect_kc_i",
            "engage_fair_isle_kc_mc",
            "manual_edge_cast_on",
            "manual_edge_decrease",
            "disengage_fair_isle_kc_mc",
            "remove_secured_gap_loop",
            "engage_shoulder_hold",
            "park_yarn",
            "introduce_yarn",
            "secure_and_bind_off",
        ] {
            assert!(
                actions.contains(required),
                "missing expected AYAB operator step '{required}' in {actions:?}"
            );
        }
        assert!(
            checklist
                .passes
                .iter()
                .any(|p| p.carriage_mode.as_deref() == Some("KC-I+MC"))
        );
        assert!(
            checklist
                .passes
                .iter()
                .any(|p| p.carriage_mode.as_deref() == Some("NL+H") && !p.held_needles.is_empty())
        );

        // 3. Stitch storage-order invariance holds for the shaped Fair Isle sweater front.
        trapped.doc.stitches.reverse();
        let reexported = export_knit_document(
            &trapped.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-02T12:00",
        )
        .unwrap();
        assert_eq!(
            reexported.files["pattern_ayab.png"],
            exported.files["pattern_ayab.png"]
        );
        let re_checklist: AyabSessionChecklist =
            serde_json::from_slice(&reexported.files["ayab_session_checklist.json"]).unwrap();
        assert_eq!(re_checklist.passes, checklist.passes);
        assert_eq!(re_checklist.operator_steps, checklist.operator_steps);
        assert_eq!(re_checklist.png_sha256, checklist.png_sha256);
        assert_eq!(re_checklist.program_sha256, checklist.program_sha256);
        assert_eq!(
            reexported.files["ayab_instructions.txt"],
            exported.files["ayab_instructions.txt"]
        );
        assert_eq!(
            reexported.files["ayab_schedule.csv"],
            exported.files["ayab_schedule.csv"]
        );

        // 4. Plain stockinette sweater front also exports cleanly with automated_needle_selection = false.
        let plain = draft_outline_panel_with_texture(&spec, &gauge, &kh930, None, None).unwrap();
        let plain_export = export_knit_document(
            &plain.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-02T12:00",
        )
        .unwrap();
        let plain_checklist: AyabSessionChecklist =
            serde_json::from_slice(&plain_export.files["ayab_session_checklist.json"]).unwrap();
        assert!(!plain_checklist.automated_needle_selection);
        assert!(!plain_checklist.automated_carriage_control);
    }

    #[test]
    fn split_shoulder_widening_on_feeder_b_names_feeder_b_in_manual_edge_cast_on() {
        use crate::knit::export_knit_document;
        use ftx_pattern::knit::{
            CarrierId, GaugeSpec, KnitSwatchQualification, OutlinePanelSpec,
            draft_outline_panel_with_texture,
        };
        use ftx_pattern::materials::{Evidence, Source};

        let kh930 = MachineProfile::brother_kh930_ayab();
        let mat_sha = "c".repeat(64);
        let qual = KnitSwatchQualification {
            id: "test-kh930-feeder-b-widen".to_string(),
            material_sha256: mat_sha.clone(),
            machine_sha256: kh930.canonical_sha256().unwrap(),
            yarn_lot_id: "studio-yarn".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 6.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: Some(0.0),
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "test:synthetic-feeder-b-widen".to_string(),
                accessed_on: "2026-12-03".to_string(),
                note: "Synthetic software test fixture; no physical swatch or fit claim."
                    .to_string(),
            },
            method: "synthetic software test fixture".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: true,
        };
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: kh930.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        // Y-shaped split top: both left and right upper branches widen outward above y = 32 mm.
        let y_outline = vec![
            [-50.0, 0.0],
            [50.0, 0.0],
            [50.0, 32.0],
            [70.0, 80.0],
            [20.0, 80.0],
            [20.0, 32.0],
            [-20.0, 32.0],
            [-20.0, 80.0],
            [-70.0, 80.0],
            [-50.0, 32.0],
        ];
        let spec = OutlinePanelSpec {
            name: "y_split_widen".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            outline_mm: y_outline,
            rib_hem_courses: 0,
            cam_setting: 6.0,
            yarn_id: "studio-yarn".to_string(),
            carrier_id: CarrierId("A".to_string()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        let drafted = draft_outline_panel_with_texture(&spec, &gauge, &kh930, None, None).unwrap();
        let exported = export_knit_document(
            &drafted.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-03T01:00",
        )
        .unwrap();
        let checklist: AyabSessionChecklist =
            serde_json::from_slice(&exported.files["ayab_session_checklist.json"]).unwrap();
        let cast_on_steps: Vec<&str> = checklist
            .operator_steps
            .iter()
            .filter(|s| s.action == "manual_edge_cast_on")
            .map(|s| s.detail.as_str())
            .collect();
        assert!(
            cast_on_steps
                .iter()
                .any(|d| d.contains("source carrier B (Feeder B)")),
            "Feeder B split-shoulder widening must instruct e-wrapping with Feeder B: {cast_on_steps:?}"
        );
        assert!(
            cast_on_steps
                .iter()
                .any(|d| d.contains("source carrier A (Feeder A)")),
            "Feeder A split-shoulder widening must instruct e-wrapping with Feeder A: {cast_on_steps:?}"
        );
    }

    #[test]
    fn asymmetric_split_shoulders_export_cleanly_with_accurate_feeder_stops_and_early_bind_off() {
        use crate::knit::export_knit_document;
        use ftx_pattern::knit::{
            CarrierId, GaugeSpec, KnitPass, KnitSwatchQualification, OutlinePanelSpec,
            StitchTexture, draft_outline_panel_with_texture,
        };
        use ftx_pattern::materials::{Evidence, Source};

        let kh930 = MachineProfile::brother_kh930_ayab();
        let mat_sha = "d".repeat(64);
        let qual = KnitSwatchQualification {
            id: "test-kh930-asym-shoulder".to_string(),
            material_sha256: mat_sha.clone(),
            machine_sha256: kh930.canonical_sha256().unwrap(),
            yarn_lot_id: "studio-yarn".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 6.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: Some(0.0),
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "test:kh930-asymmetric-shoulders".to_string(),
                accessed_on: "2026-12-03".to_string(),
                note: "Synthetic software test fixture; no physical swatch or fit claim."
                    .to_string(),
            },
            method: "synthetic software test fixture".to_string(),
            conditioning: std::collections::BTreeMap::new(),
            allow_estimates: true,
        };
        let gauge = GaugeSpec {
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: kh930.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        // Asymmetric split top: right branch ends at y = 60 mm while left branch continues to y = 90 mm.
        let asym_outline = vec![
            [-55.0, 0.0],
            [55.0, 0.0],
            [55.0, 60.0],
            [18.0, 60.0],
            [18.0, 32.0],
            [-18.0, 32.0],
            [-18.0, 90.0],
            [-55.0, 90.0],
        ];
        let spec = OutlinePanelSpec {
            name: "asym_split_top".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            outline_mm: asym_outline,
            rib_hem_courses: 0,
            cam_setting: 6.0,
            yarn_id: "studio-yarn".to_string(),
            carrier_id: CarrierId("A".to_string()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };

        // 1. Plain stockinette asymmetric split shoulders: Feeder B intro/park must NEVER say feeder A,
        //    and the shorter branch emits explicit remove_secured_shoulder_loop stops.
        let plain = draft_outline_panel_with_texture(&spec, &gauge, &kh930, None, None).unwrap();
        let plain_export = export_knit_document(
            &plain.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-03T14:50",
        )
        .unwrap();
        let plain_checklist: AyabSessionChecklist =
            serde_json::from_slice(&plain_export.files["ayab_session_checklist.json"]).unwrap();
        assert!(!plain_checklist.automated_needle_selection);
        assert!(
            plain_checklist
                .operator_steps
                .iter()
                .any(|s| s.action == "remove_secured_shoulder_loop"),
            "asymmetric shorter shoulder must emit remove_secured_shoulder_loop stops"
        );
        for step in &plain_checklist.operator_steps {
            if step.action == "introduce_yarn" || step.action == "park_yarn" {
                assert!(
                    !step.detail.contains("source carrier B")
                        || step.detail.contains("physical Feeder B"),
                    "carrier B stop must name physical Feeder B, not Feeder A: {}",
                    step.detail
                );
            }
        }

        // 2. Two-color Fair Isle asymmetric split shoulders: Feeder B re-introduction on NL+H split
        //    shoulders must NOT falsely say "(black/1 PNG pixels)", and early shoulder bind-off works.
        let fair_isle = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("B".to_string()),
            secondary_yarn_id: "studio-contrast-yarn".to_string(),
            motif_rows: vec!["#.#.".to_string(), ".#.#".to_string()],
            tile_wales: true,
            tile_courses: true,
            max_float_stitches: None,
            trap_long_floats: true,
        };
        let fi = draft_outline_panel_with_texture(&spec, &gauge, &kh930, Some(&fair_isle), None)
            .unwrap();
        let fi_export = export_knit_document(
            &fi.doc,
            &kh930,
            Some(&qual),
            Some(&mat_sha),
            None,
            "2026-12-03T14:50",
        )
        .unwrap();
        let fi_checklist: AyabSessionChecklist =
            serde_json::from_slice(&fi_export.files["ayab_session_checklist.json"]).unwrap();
        assert!(fi_checklist.automated_needle_selection);
        assert!(
            fi_checklist
                .operator_steps
                .iter()
                .any(|s| s.action == "remove_secured_shoulder_loop"),
            "Fair Isle asymmetric shorter shoulder must emit remove_secured_shoulder_loop stops"
        );
        let split_reintro: Vec<&str> = fi_checklist
            .operator_steps
            .iter()
            .filter(|s| {
                s.action == "introduce_yarn" && s.detail.contains("NL+H split-shoulder knitting")
            })
            .map(|s| s.detail.as_str())
            .collect();
        assert!(
            !split_reintro.is_empty(),
            "expected NL+H split-shoulder re-introduction stop for carrier B"
        );
        for detail in &split_reintro {
            assert!(
                !detail.contains("black/1 PNG pixels"),
                "NL+H split-shoulder re-introduction must not cite black/1 PNG pixels: {detail}"
            );
        }

        // 3. Empty pass.stitch_ids in plain stockinette doc.passes returns clean Refusal (never panics).
        let mut bad_passes = plain.doc.clone();
        bad_passes.passes = vec![KnitPass {
            direction: CourseDir::Plus,
            stitch_ids: Vec::new(),
        }];
        let err = source_passes(&bad_passes).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("cannot be empty"), "{}", err.message);
    }

    #[test]
    fn manual_ayab_refuses_self_transfer_onto_same_needle() {
        use ftx_pattern::knit::Needle;

        let kh930 = MachineProfile::brother_kh930_ayab();
        let doc = draft_calibration_swatch(&kh930, "synthetic-yarn", 8, 3, &[6.0]).unwrap();
        let mut bundle = compile_knit_doc(&doc, &kh930, None, None, None).unwrap();
        // Inject a paused no-op self-transfer f_first -> b_first -> f_first at rack 0 before the second course.
        let first_knit_idx = bundle
            .program
            .ops
            .iter()
            .position(|op| matches!(op, KnitoutOp::Knit { .. }))
            .expect("first knit op");
        let n = match bundle.program.ops[first_knit_idx] {
            KnitoutOp::Knit { needle, .. } => needle.index,
            _ => unreachable!(),
        };
        bundle.program.ops.splice(
            first_knit_idx..first_knit_idx,
            [
                KnitoutOp::Pause {
                    note: Some("hand-transfer self no-op".to_string()),
                },
                KnitoutOp::Xfer {
                    from: Needle::new(Bed::Front, n),
                    to: Needle::new(Bed::Back, n),
                },
                KnitoutOp::Xfer {
                    from: Needle::new(Bed::Back, n),
                    to: Needle::new(Bed::Front, n),
                },
            ],
        );
        let min_w = doc.stitches.iter().map(|s| s.wale).min().unwrap();
        let max_w = doc.stitches.iter().map(|s| s.wale).max().unwrap();
        let max_c = doc.stitches.iter().map(|s| s.course).max().unwrap();
        let err = manual_schedule(
            &doc,
            &kh930,
            &bundle,
            min_w,
            (max_w - min_w + 1) as u32,
            max_c + 1,
            false,
            "A",
            Some("B"),
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("own source needle"), "{}", err.message);
    }

    #[test]
    fn divided_hem_outline_refuses_explicitly_rather_than_as_fair_isle() {
        use ftx_pattern::knit::{GaugeSpec, OutlinePanelSpec, draft_outline_panel};

        let mut kh930 = MachineProfile::brother_kh930_ayab();
        kh930.requires_calibration_swatch = false;
        let gauge = GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: kh930.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: None,
            relaxed_after_wash: true,
        };
        let spec = OutlinePanelSpec {
            name: "divided_hem_ayab".to_string(),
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
            carrier_id: kh930.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        let draft = draft_outline_panel(&spec, &gauge, &kh930).unwrap();
        assert!(draft.doc.metadata.contains_key("hem_join_course"));
        let bundle = compile_knit_doc(&draft.doc, &kh930, None, None, None).unwrap();
        let err = export_brother_ayab(&draft.doc, &kh930, &bundle).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            err.message.contains("divided-hem") && err.message.contains("hem_join_course"),
            "expected explicit divided-hem refusal, got: {}",
            err.message
        );
        assert!(
            !err.message.contains("Fair Isle"),
            "plain divided-hem outline must not be misclassified as 2-color Fair Isle: {}",
            err.message
        );
    }

    #[test]
    fn malformed_shoulder_start_course_refuses_explicitly_before_fair_isle_classification() {
        let mut kh930 = MachineProfile::brother_kh930_ayab();
        kh930.requires_calibration_swatch = false;
        let doc =
            ftx_pattern::knit::draft_calibration_swatch(&kh930, "synthetic-main", 6, 4, &[6.0])
                .unwrap();
        let bundle = compile_knit_doc(&doc, &kh930, None, None, None).unwrap();
        let mut mutated = doc;
        mutated.metadata.insert(
            "shoulder_start_course".to_string(),
            "not-a-course".to_string(),
        );
        let err = export_brother_ayab(&mutated, &kh930, &bundle).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            err.message.contains("valid shoulder_start_course"),
            "expected explicit shoulder_start_course refusal, got: {}",
            err.message
        );
    }
}
