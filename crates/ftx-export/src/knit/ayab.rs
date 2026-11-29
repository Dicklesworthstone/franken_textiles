//! Brother KH-930 / KH-270 open AYAB backend (`FTX-K07`):
//! emits a 1-bit source-reference PNG (`<= 200` px KH-930 / `<= 114` px KH-270) and
//! certified manual stockinette controls, ordered stops, printable instructions and CSV.
//! Patterned needle selection, held-needle passes and two-bed carriage schedules remain unsupported.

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
    /// Source carrier identity; single-yarn rows use the main carriage's feeder A.
    pub carrier_id: String,
    /// Physical feeder used by this bounded stockinette workflow.
    pub feeder: String,
    /// Source yarn, retained independently of the carrier token.
    pub yarn_id: String,
    /// Exact source dial value in tenths, never an inferred loop length.
    pub cam_setting_tenths: i32,
    /// True for a row of initial loops that the operator must cast on manually.
    pub manual_cast_on: bool,
    /// Occupied main-bed needles outside this pass that must remain held.
    pub held_needles: Vec<u32>,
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
    /// Always false here: the PNG is a carrier-color reference for manual stockinette.
    pub automated_needle_selection: bool,
    /// Source passes in execution order. These plain-knit rows need no AYAB needle selection.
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

/// Exports single-bed stockinette source rows with a source-reference 1-bit PNG,
/// exact manual pass controls, printable instructions and a CSV schedule.
/// Every loop formation and source pause is checked against the certified program.
/// Patterned needle selection, held-needle passes, mixed controls and two-bed schedules refuse.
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

    let declared_carriers: BTreeSet<&str> = profile
        .carrier_ids
        .iter()
        .map(ftx_pattern::knit::CarrierId::as_str)
        .collect();
    let mut used_carriers: BTreeSet<&str> = BTreeSet::new();
    let mut min_w = i32::MAX;
    let mut max_w = i32::MIN;
    let mut max_c = 0u32;
    let mut has_back = false;
    let mut grid: BTreeMap<(u32, i32), bool> = BTreeMap::new();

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
            used_carriers.insert(cid.as_str());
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
        }
        min_w = min_w.min(st.wale);
        max_w = max_w.max(st.wale);
        max_c = max_c.max(st.course);
        if st.bed == Bed::Back {
            has_back = true;
        }
        // Carrier colors remain a source reference. The manual stockinette schedule
        // controls the real feeder; this image does not encode tuck or bed actions.
        let bit = st
            .carrier_ids
            .first()
            .is_some_and(|c| c.as_str() != primary_carrier.as_str());
        if grid.insert((st.course, st.wale), bit).is_some() {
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
    let (passes, operator_steps) = manual_schedule(doc, profile, bundle, min_w, width)?;
    let calibration = doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly;
    let context = KnitSafetyContext {
        wearer_age_class: doc.wearer_age_class,
        blocked_wale_pitch_mm: doc.gauge.blocked_wale_pitch_mm(),
        source_doc: Some(doc),
        speed_fraction: calibration.then_some(CalibrationSwatchCaps::MAX_SPEED_FRACTION),
        takedown_fraction: calibration.then_some(CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION),
    };
    verify_knitout_program(&bundle.program, profile, &context)?;

    // Encode exact 1-bit indexed PNG (color type 3, bit depth 1, 2-entry PLTE: black=[0,0,0], white=[255,255,255]).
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
        automated_needle_selection: false,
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

fn source_passes(doc: &KnitDoc) -> Result<Vec<(CourseDir, Vec<&StitchNode>)>, Refusal> {
    let mut passes: Vec<(CourseDir, Vec<&StitchNode>)> = Vec::new();
    if doc.passes.is_empty() {
        if doc.metadata.contains_key("shoulder_start_course") {
            return Err(unsupported_manual(
                "held-shoulder scheduling requires explicit source passes for AYAB",
            ));
        }
        let mut courses: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
        for node in &doc.stitches {
            courses.entry(node.course).or_default().push(node);
        }
        let mut direction = CourseDir::Plus;
        for (_, mut nodes) in courses {
            nodes.sort_by_key(|node| node.wale);
            if direction == CourseDir::Minus {
                nodes.reverse();
            }
            passes.push((direction, nodes));
            direction = direction.reversed();
        }
    } else {
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        for pass in &doc.passes {
            let ordered: Vec<_> = pass.stitch_ids.iter().map(|id| nodes[id]).collect();
            if let Some((direction, previous)) = passes.last_mut()
                && previous[0].course == ordered[0].course
            {
                if *direction != pass.direction {
                    return Err(unsupported_manual(
                        "AYAB requires a separate image schedule for multiple directional passes in one source course",
                    ));
                }
                previous.extend(ordered);
            } else {
                passes.push((pass.direction, ordered));
            }
        }
    }
    for (index, (direction, nodes)) in passes.iter().enumerate() {
        let first = nodes[0];
        if u64::from(first.course) != index as u64 {
            return Err(unsupported_manual(
                "AYAB source courses must start at zero and be consecutive; missing rows cannot be filled with invented knitting",
            ));
        }
        let cast_on = first.kind == LoopKind::CastOn;
        for node in nodes {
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
                || (node.kind == LoopKind::CastOn) != cast_on
            {
                return Err(unsupported_manual(format!(
                    "course {} mixes feeder, yarn, cam, or cast-on controls within one carriage pass",
                    first.course
                )));
            }
        }
        for pair in nodes.windows(2) {
            let delta = i64::from(pair[1].wale) - i64::from(pair[0].wale);
            let expected = if *direction == CourseDir::Plus { 1 } else { -1 };
            if delta != expected {
                return Err(unsupported_manual(format!(
                    "course {} requires an unrepresented interior hold or carrier movement",
                    first.course
                )));
            }
        }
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
    source_op_index: Option<usize>,
    action: &str,
    detail: String,
) {
    stops.push(AyabOperatorStep {
        row_number: completed + 1,
        action: action.to_string(),
        detail,
        after_pass_index: completed,
        source_op_index,
    });
}

fn manual_schedule(
    doc: &KnitDoc,
    profile: &MachineProfile,
    bundle: &CompiledKnitBundle,
    min_wale: i32,
    width: u32,
) -> Result<(Vec<AyabPass>, Vec<AyabOperatorStep>), Refusal> {
    let source = source_passes(doc)?;
    let mut turns = BTreeMap::new();
    for turn in &doc.short_row_turns {
        if doc.passes.is_empty() || turns.insert(turn.course, turn).is_some() {
            return Err(unsupported_manual(
                "AYAB short-row turns require one explicit endpoint per source course",
            ));
        }
        let Some((direction, nodes)) = source.get(turn.course as usize) else {
            return Err(unsupported_manual(
                "AYAB short-row turn names a missing source course",
            ));
        };
        let last = nodes[nodes.len() - 1];
        let next = source
            .iter()
            .skip(turn.course as usize + 1)
            .find(|(_, nodes)| nodes[0].carrier_ids == last.carrier_ids);
        let Some((next_direction, next_nodes)) = next else {
            return Err(unsupported_manual(
                "AYAB short-row yarn never returns from its turn",
            ));
        };
        let first = next_nodes[0];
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
    let offset = i64::from((profile.needle_count - width) / 2) - i64::from(min_wale);
    let needle = |node: &StitchNode| (i64::from(node.wale) + offset) as u32;
    let mut passes = Vec::with_capacity(source.len());
    let mut expected = Vec::with_capacity(doc.stitches.len());
    for (index, (direction, nodes)) in source.iter().enumerate() {
        let first = nodes[0];
        let last = nodes[nodes.len() - 1];
        let dial = first.cam_stitch_setting.setting * 10.0;
        if !dial.is_finite()
            || dial < f64::from(i32::MIN)
            || dial > f64::from(i32::MAX)
            || first.cam_stitch_setting.setting != dial.round() / 10.0
            || first.cam_stitch_setting.machine_family != profile.id
        {
            return Err(unsupported_manual(
                "AYAB pass cam setting must use the target machine family and exact tenths",
            ));
        }
        passes.push(AyabPass {
            pass_index: index as u32 + 1,
            row_number: first.course + 1,
            source_course: first.course,
            direction: *direction,
            start_needle: needle(first).min(needle(last)),
            stop_needle: needle(first).max(needle(last)),
            first_needle: needle(first),
            last_needle: needle(last),
            carrier_id: first.carrier_ids[0].as_str().to_string(),
            feeder: "A".to_string(),
            yarn_id: first.yarn_id.clone(),
            cam_setting_tenths: dial.round() as i32,
            manual_cast_on: first.kind == LoopKind::CastOn,
            held_needles: Vec::new(),
        });
        for (position, node) in nodes.iter().enumerate() {
            expected.push((index, position + 1 == nodes.len(), *node));
        }
    }

    let mut stops = Vec::new();
    let start = (profile.needle_count - width) / 2;
    let stop = start + width - 1;
    add_stop(
        &mut stops,
        0,
        None,
        "setup",
        format!(
            "Use the main bed only, with the ribber disengaged. Image span is f{start}..f{stop} ({}..{}); f0 is the leftmost physical needle. Follow the pass table for working and held needles. Use normal stockinette controls (NL, pattern buttons released), manually setting feeder A and the stitch dial. Cast-on is a manual preparation, not an automatic AYAB command.",
            brother_needle(start, profile.needle_count),
            brother_needle(stop, profile.needle_count)
        ),
    );

    let mut cursor = 0usize;
    let mut completed = 0u32;
    let mut cam = None;
    let mut live: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut final_instruction = false;
    let bind_off_ids: BTreeSet<_> = doc
        .stitches
        .iter()
        .filter(|node| node.kind == LoopKind::BindOff)
        .map(|node| node.id)
        .collect();
    let mut pause_before_drop = false;
    for (op_index, op) in bundle.program.ops.iter().enumerate() {
        let boundary = cursor == 0 || expected[cursor - 1].1;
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
                let Some(&(pass_index, last, node)) = expected.get(cursor) else {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "AYAB certified program forms more loops than the selected document",
                    ));
                };
                let pass = &mut passes[pass_index];
                let tuck = matches!(op, KnitoutOp::Tuck { .. });
                if at.bed != Bed::Front
                    || at.index != needle(node) as i32
                    || *dir != pass.direction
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
                if boundary {
                    pass.held_needles = live
                        .keys()
                        .copied()
                        .filter(|at| *at < pass.start_needle || *at > pass.stop_needle)
                        .collect();
                    if !pass.held_needles.is_empty() {
                        return Err(unsupported_manual(
                            "AYAB held-needle passes require a verified model-specific holding-cam schedule; normal stockinette controls cannot stand in for it",
                        ));
                    }
                    let action = if pass.manual_cast_on {
                        "manual_cast_on"
                    } else {
                        "prepare_pass"
                    };
                    add_stop(
                        &mut stops,
                        completed,
                        None,
                        action,
                        format!(
                            "{} on f{}..f{} in {} direction using source carrier {} / yarn {} in feeder A, dial {:.1}. Hold occupied needles {:?}; return the listed working range from hold before knitting, and keep other unused needles out of work.",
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
                            f64::from(pass.cam_setting_tenths) / 10.0,
                            pass.held_needles
                        ),
                    );
                }
                live.insert(needle(node), vec![node.id]);
                cursor += 1;
                if last {
                    completed += 1;
                    if let Some(turn) = turns.get(&node.course) {
                        add_stop(
                            &mut stops,
                            completed,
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
                if !boundary || leading != trailing {
                    return Err(unsupported_manual(
                        "AYAB cannot apply different leading/trailing or mid-pass stitch-dial settings",
                    ));
                }
                cam = Some(*leading);
                add_stop(
                    &mut stops,
                    completed,
                    Some(op_index),
                    "set_stitch_dial",
                    format!(
                        "Set the main-carriage stitch dial to {:.1} before continuing.",
                        f64::from(*leading) / 10.0
                    ),
                );
                pause_before_drop = false;
            }
            KnitoutOp::Pause { note } => {
                if !boundary {
                    return Err(unsupported_manual(
                        "AYAB cannot synchronize a source pause inside one carriage pass",
                    ));
                }
                add_stop(
                    &mut stops,
                    completed,
                    Some(op_index),
                    "operator_pause",
                    note.clone().unwrap_or_else(|| {
                        "Stop and review the source program before continuing.".to_string()
                    }),
                );
                pause_before_drop = true;
            }
            KnitoutOp::In { carriers } | KnitoutOp::Out { carriers } => {
                if !boundary {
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
                        None,
                        "secure_and_bind_off",
                        format!(
                            "Manually secure and bind off all remaining main-bed hooks {:?} before removing the fabric; the program did not compile an automatic bind-off.",
                            live.keys().copied().collect::<Vec<_>>()
                        ),
                    );
                    final_instruction = true;
                }
                add_stop(
                    &mut stops,
                    completed,
                    Some(op_index),
                    if matches!(op, KnitoutOp::In { .. }) {
                        "introduce_yarn"
                    } else {
                        "park_yarn"
                    },
                    format!(
                        "{} source carrier(s) {}; use the pass table's yarn in physical feeder A.",
                        if matches!(op, KnitoutOp::In { .. }) {
                            "Prepare and anchor"
                        } else {
                            "Manually park and unthread"
                        },
                        carriers
                            .iter()
                            .map(|carrier| carrier.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                pause_before_drop = false;
            }
            KnitoutOp::Drop { needle: at } => {
                if !boundary || !pause_before_drop || at.bed != Bed::Front {
                    return Err(unsupported_manual(
                        "AYAB loop removal requires an explicit completed-pass operator pause",
                    ));
                }
                let current = live.remove(&(at.index as u32)).ok_or_else(|| {
                    unsupported_manual("AYAB cannot remove an untracked source loop")
                })?;
                if current.len() != 1 || !bind_off_ids.contains(&current[0]) {
                    return Err(unsupported_manual(
                        "AYAB must not drop ordinary live loops as an automatic bind-off",
                    ));
                }
                add_stop(
                    &mut stops,
                    completed,
                    Some(op_index),
                    "remove_secured_loop",
                    format!(
                        "Only after the preceding secure-loop instruction, manually remove the finished loop on {}.",
                        at.knitout_token()
                    ),
                );
                pause_before_drop = false;
            }
            KnitoutOp::Rack { quarter_pitches: 0 } => {
                pause_before_drop = false;
            }
            _ => {
                return Err(unsupported_manual(format!(
                    "certified operation {op_index} needs a transfer, patterned selection, or motor control outside the AYAB manual stockinette schedule",
                )));
            }
        }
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
    let mut text = format!(
        "BROTHER AYAB MANUAL STOCKINETTE SCHEDULE\nMachine: {}\nCertified Knitout: {}\n\nNeedles use zero-based physical indices from the left: f{}..f{} = {}..{}.\nThe image retains source-course rows; its black/white carrier colors are a reference, not commands that set the feeder or stitch dial. Use normal stockinette controls and the physical feeder A specified below. Do not run this as a Fair Isle, tuck, ribber, or circular pattern.\nAYAB patterned selection runs one carriage pass ahead of knitted fabric; this manual stockinette schedule does not add or count a selection pass. Do not substitute the AYAB display's row counter for completed passes below.\nManual cast-on must establish the listed loops before the first knitting row; review cast-on, holding, weights and bind-off against the machine's own manual. Software checks do not qualify hardware execution or physical fit.\n\n",
        profile.id,
        checklist.program_sha256,
        checklist.start_needle,
        checklist.stop_needle,
        brother_needle(checklist.start_needle, profile.needle_count),
        brother_needle(checklist.stop_needle, profile.needle_count),
    );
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
            let _ = writeln!(
                text,
                "PASS {} | source course {} | image row {} | {} | {} f{} -> f{} | carrier {} / feeder {} / yarn {} | dial {:.1} | held {:?}\n",
                pass.pass_index,
                pass.source_course,
                pass.row_number,
                if pass.manual_cast_on {
                    "MANUAL CAST-ON"
                } else {
                    "KNIT"
                },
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
}
