//! Outline-driven flat knitting: any simple closed outline, in millimetres with y up from the hem, knitted course
//! by course into an `ftx-knit/1` stitch graph, and the knitted shape compared with the outline it was asked for.
//!
//! Each formed course knits the wales whose stitch centres fall inside the outline at that course's height: one
//! stretch of fabric, or two once a neckline splits it (the second shoulder on a second carrier, as
//! [`super::draft::draft_shaped_panel`] does). Between courses each edge is followed the way a flat knitter
//! follows a pattern piece: an edge that moves in by no more than the hook can stack is a fully-fashioned decrease
//! into the edge stitch; an edge that moves in further leaves its outer loops live on their needles (held, as a
//! short-row shoulder or a held neckline leaves them) for finishing by hand; an edge that moves out casts on new
//! loops, or knits again a loop held there earlier. The last course binds off what is live there.
//!
//! The comparison is made course by course at the blocked gauge: each knitted edge against the outline's edge at
//! the course's mid-height, the panel's height against the outline's, and the area they share. Drafting is refused
//! when any knitted edge lands further from the outline than the tolerance, never clamped. Machine validity is the
//! compiler's and the VM's to establish (`compile_knit_doc`); nothing here claims fit, drape or a knitted result.

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::ir::{
    Bed, CamStitchSetting, CarrierId, GaugeSpec, KNIT_SCHEMA, KnitDoc, LoopKind, ParentRef,
    StitchNode, YarnRun,
};
use super::profile::{MachineBackendKind, MachineProfile, WearerAgeClass};

/// Largest number of outline vertices accepted (the self-intersection check is quadratic in it).
const MAX_OUTLINE_POINTS: usize = 2_000;
/// Same course cap as the measured drafters.
const MAX_OUTLINE_COURSES: u32 = 5_000;

/// A flat panel drafted from its outline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlinePanelSpec {
    /// Panel name (e.g. `"bolero_back"`).
    pub name: String,
    /// Required wearer age class (non-defaulting).
    pub wearer_age_class: WearerAgeClass,
    /// The finished outline as a simple closed polygon in millimetres, x to the right and y up; the first point need
    /// not be repeated. Curves are given as many points. The hem is the outline's lowest point.
    pub outline_mm: Vec<[f64; 2]>,
    /// Number of 1x1 rib courses at the hem (`0` for plain stockinette); the outline must keep one width over them.
    pub rib_hem_courses: u32,
    /// Dimensionless stitch cam setting for the body.
    pub cam_setting: f64,
    /// Catalog yarn identifier.
    pub yarn_id: String,
    /// Primary yarn carrier; a split top (two shoulders) knits its second side with another available carrier.
    pub carrier_id: CarrierId,
    /// True if the design includes a hood or neck drawstring (refused for children at export).
    #[serde(default)]
    pub has_hood_or_neck_drawstring: bool,
    /// Largest accepted distance in mm between a knitted edge and the outline; default one stitch's width.
    #[serde(default)]
    pub tolerance_mm: Option<f64>,
}

/// One formed course: the outline's stretches at the course's mid-height and the stretches knitted there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutlineRow {
    /// Course index in the knit document (course 0 is the cast-on and has no row).
    pub course: u32,
    /// Height of the course's middle above the hem, in mm.
    pub y_mm: f64,
    /// The outline's left/right x at that height, one pair per stretch, in the outline's own coordinates (mm).
    pub target_mm: Vec<[f64; 2]>,
    /// The knitted stitches' left/right x at the blocked gauge, one pair per stretch (mm).
    pub knitted_mm: Vec<[f64; 2]>,
    /// Larger of the knitted edges' distances from the outline's in this course (mm).
    pub edge_error_mm: f64,
}

/// How closely the knitted panel follows the outline it was drafted from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutlineFidelity {
    /// Outline x where wale 0 begins: wale w covers x in `[origin_x_mm + w·pitch, origin_x_mm + (w + 1)·pitch)`.
    pub origin_x_mm: f64,
    /// Outline y of the hem (its lowest point); row heights are measured from here.
    pub hem_y_mm: f64,
    /// Blocked stitch width and course height used for every comparison (mm).
    pub wale_pitch_mm: f64,
    /// Blocked course height (mm).
    pub course_height_mm: f64,
    /// Formed courses above the cast-on.
    pub formed_courses: u32,
    /// Widest course, in stitches.
    pub max_wales: u32,
    /// Largest distance from any knitted edge to the outline's edge at the same course (mm).
    pub max_edge_error_mm: f64,
    /// Mean of those distances over every edge of every course (mm).
    pub mean_edge_error_mm: f64,
    /// Course where the largest distance occurs.
    pub worst_course: u32,
    /// Knitted height minus the outline's height (mm).
    pub height_residual_mm: f64,
    /// Area shared by the knitted panel and the outline over the area of either (intersection over union).
    pub area_overlap: f64,
    /// Tolerance the panel was checked against (mm).
    pub tolerance_mm: f64,
    /// Fully-fashioned decreases (an edge stitch that takes in one or two neighbouring loops).
    pub decreases: u32,
    /// Loops cast on at a widening edge.
    pub cast_on_increases: u32,
    /// Held loops knitted again when an edge moved back out over them.
    pub picked_up_loops: u32,
    /// Loops left live on their needles for finishing by hand (steep edges, a neckline, a shoulder that ends early).
    pub held_loops: u32,
    /// Every formed course.
    pub rows: Vec<OutlineRow>,
}

/// The drafted document and its comparison with the outline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutlineDraft {
    /// The stitch graph.
    pub doc: KnitDoc,
    /// How closely it follows the outline.
    pub fidelity: OutlineFidelity,
}

fn bad(msg: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::OutOfRange, msg)
}

/// The outline without repeated points, checked finite, simple and of positive area.
fn clean_outline(raw: &[[f64; 2]]) -> Result<Vec<[f64; 2]>, Refusal> {
    if raw.len() > MAX_OUTLINE_POINTS {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("outline has {} points; the limit is {MAX_OUTLINE_POINTS}", raw.len()),
        ));
    }
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(raw.len());
    for (i, p) in raw.iter().enumerate() {
        Refusal::finite(&format!("outline_mm[{i}].x"), p[0])?;
        Refusal::finite(&format!("outline_mm[{i}].y"), p[1])?;
        if pts.last().is_none_or(|q| (q[0] - p[0]).abs() > 1e-9 || (q[1] - p[1]).abs() > 1e-9) {
            pts.push(*p);
        }
    }
    while pts.len() > 1 {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        if (a[0] - b[0]).abs() > 1e-9 || (a[1] - b[1]).abs() > 1e-9 {
            break;
        }
        pts.pop();
    }
    if pts.len() < 3 {
        return Err(bad("an outline needs at least three distinct points"));
    }
    let n = pts.len();
    let area2: f64 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area2.abs() < 2.0 {
        return Err(bad("the outline encloses less than 1 mm²"));
    }
    // Simple: no two non-adjacent edges meet.
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        for j in (i + 1)..n {
            if j == i || (j + 1) % n == i || (i + 1) % n == j {
                continue;
            }
            let (c, d) = (pts[j], pts[(j + 1) % n]);
            let (d1, d2) = (cross(a, b, c), cross(a, b, d));
            let (d3, d4) = (cross(c, d, a), cross(c, d, b));
            if ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0)) && d1 != 0.0 && d2 != 0.0 && d3 != 0.0 && d4 != 0.0 {
                return Err(bad(format!(
                    "the outline crosses itself (edge {i} meets edge {j}); draw it without crossings"
                )));
            }
        }
    }
    Ok(pts)
}

/// The outline's stretches at height `y`: sorted crossing x-pairs (half-open in y, so a vertex is counted once).
fn stretches_at(pts: &[[f64; 2]], y: f64) -> Vec<[f64; 2]> {
    let n = pts.len();
    let mut xs: Vec<f64> = Vec::new();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        if (a[1] <= y) != (b[1] <= y) {
            xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
        }
    }
    xs.sort_by(f64::total_cmp);
    xs.chunks_exact(2).map(|p| [p[0], p[1]]).collect()
}

/// A live loop on a needle: its stitch and the stretch (0 = the only or left one, 1 = the right) that made it.
#[derive(Clone, Copy)]
struct Live {
    id: u32,
    track: usize,
}

/// Drafts a flat panel from its outline; see the module documentation.
///
/// # Errors
/// [`RefusalCode::OutOfRange`] for an outline that crosses itself, splits into more than two stretches, joins two
/// stretches back into one, is narrower than two stitches somewhere, changes width over the rib, or cannot be
/// knitted within the tolerance; [`RefusalCode::MachineStateInfeasible`] for a missing carrier or bed, too many
/// needles; [`RefusalCode::BudgetExceeded`] for too many points or courses; [`RefusalCode::NonFinite`].
#[allow(clippy::too_many_lines)]
pub fn draft_outline_panel(
    spec: &OutlinePanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
) -> Result<OutlineDraft, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    if spec.name.trim().is_empty() || spec.yarn_id.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "outline panel requires non-empty name and yarn_id",
        ));
    }
    CarrierId::new(spec.carrier_id.as_str())?;
    if !profile.carrier_ids.contains(&spec.carrier_id) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!("panel carrier '{}' is not available on machine '{}'", spec.carrier_id.as_str(), profile.id),
        ));
    }
    Refusal::finite("cam_setting", spec.cam_setting)?;
    if spec.cam_setting < profile.cam_setting_range[0] || spec.cam_setting > profile.cam_setting_range[1] {
        return Err(bad(format!(
            "panel cam setting {} outside machine profile range {:?}",
            spec.cam_setting, profile.cam_setting_range
        )));
    }
    if spec.rib_hem_courses > 0 && !profile.has_back_bed {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "a ribbed hem requires independently controlled front and back beds",
        )
        .repair("use a double-bed machine or request zero rib_hem_courses"));
    }
    let pts = clean_outline(&spec.outline_mm)?;
    let pitch = gauge.blocked_wale_pitch_mm();
    let course_h = gauge.blocked_course_height_mm();
    let tolerance = spec.tolerance_mm.unwrap_or(pitch);
    Refusal::finite("tolerance_mm", tolerance)?;
    if tolerance <= 0.0 {
        return Err(bad("tolerance_mm must be positive"));
    }
    let (mut x_lo, mut x_hi, mut y_lo, mut y_hi) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for p in &pts {
        x_lo = x_lo.min(p[0]);
        x_hi = x_hi.max(p[0]);
        y_lo = y_lo.min(p[1]);
        y_hi = y_hi.max(p[1]);
    }
    let height = y_hi - y_lo;
    let formed_f = (height / course_h).round();
    if !formed_f.is_finite() || formed_f > f64::from(MAX_OUTLINE_COURSES) {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("outline height {height:.1} mm ({formed_f:.0} courses) exceeds the course cap {MAX_OUTLINE_COURSES}"),
        ));
    }
    let outline_courses = formed_f as u32;
    if outline_courses < 3 {
        return Err(bad(format!("the outline is {height:.1} mm tall, under three courses")));
    }
    // Wale 0 starts at the outline's horizontal middle; wale w covers x in [x0 + w·pitch, x0 + (w + 1)·pitch).
    let x0 = (x_lo + x_hi) / 2.0;
    let needles = ((x_hi - x_lo) / pitch).ceil() + 2.0;
    if needles > f64::from(profile.needle_count) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "the outline is {:.1} mm wide (~{needles:.0} needles); machine '{}' has {}",
                x_hi - x_lo,
                profile.id,
                profile.needle_count
            ),
        ));
    }

    // 1. The outline's stretches at each formed course, and the wales knitted for them.
    let mut targets: Vec<Vec<[f64; 2]>> = Vec::with_capacity(outline_courses as usize);
    let mut spans: Vec<Vec<(i32, i32)>> = Vec::with_capacity(outline_courses as usize);
    for c in 1..=outline_courses {
        let y = y_lo + (f64::from(c) - 0.5) * course_h;
        let t = stretches_at(&pts, y);
        if t.is_empty() {
            return Err(bad(format!("the outline has no width at {:.1} mm above the hem", y - y_lo)));
        }
        if t.len() > 2 {
            return Err(bad(format!(
                "the outline has {} separate stretches at {:.1} mm above the hem; a flat panel knits at most two (two shoulders)",
                t.len(),
                y - y_lo
            )));
        }
        // A stretch narrower than one stitch (a pointed shoulder's tip) is not knitted; the comparison below counts
        // what that leaves out, and the height check refuses a feature that would vanish.
        let mut s = Vec::with_capacity(t.len());
        for seg in &t {
            let l = ((seg[0] - x0) / pitch).round() as i32;
            let r = ((seg[1] - x0) / pitch).round() as i32 - 1;
            if r >= l {
                s.push((l, r));
            }
        }
        if s.len() == 2 && s[0].1 + 1 >= s[1].0 {
            // The gap is narrower than a stitch: knit it as one stretch.
            s = vec![(s[0].0, s[1].1)];
        }
        targets.push(t);
        spans.push(s);
    }
    // Courses above the last one with fabric (a pointed top) are not knitted; the hem and the middle must have fabric.
    while spans.last().is_some_and(Vec::is_empty) {
        spans.pop();
        targets.pop();
    }
    let formed = spans.len() as u32;
    if spans.first().is_none_or(Vec::is_empty) {
        return Err(bad(format!("the outline's hem is narrower than one stitch ({pitch:.1} mm)")));
    }
    if let Some(c) = spans.iter().position(Vec::is_empty) {
        return Err(bad(format!(
            "the outline is narrower than one stitch at {:.1} mm above the hem, between wider parts",
            (c as f64 + 0.5) * course_h
        )));
    }
    if formed < 3 || spec.rib_hem_courses + 2 > formed {
        return Err(bad(format!(
            "the knittable outline is {formed} courses tall, too few for a cast-on, {} rib courses and a bind-off",
            spec.rib_hem_courses
        )));
    }
    // Course 0 casts on the first formed course's stretch.
    if spans[0].len() != 1 {
        return Err(bad("the outline's hem must be one stretch of fabric"));
    }
    // Rib courses 1..=rib knit spans[0..rib); all must equal the cast-on's.
    for c in 1..spec.rib_hem_courses as usize {
        if spans[c] != spans[0] {
            return Err(bad(format!(
                "the outline changes width within the rib ({} courses, {:.1} mm); a rib hem is knitted straight",
                spec.rib_hem_courses,
                f64::from(spec.rib_hem_courses) * course_h
            ))
            .repair("draw the bottom straight for the rib's height, or ask for no rib"));
        }
    }
    // Topology: one stretch, then (at most once) two; two never join back into one.
    let mut split_course: Option<u32> = None;
    for c in 1..spans.len() {
        let (before, now) = (spans[c - 1].len(), spans[c].len());
        let course = c as u32 + 1;
        if before == 1 && now == 2 {
            if split_course.is_some() {
                return Err(bad("the outline splits into two stretches more than once; a flat panel splits once (at the neckline)"));
            }
            if course <= spec.rib_hem_courses + 1 {
                return Err(bad("the outline splits within the rib"));
            }
            split_course = Some(course);
        } else if before == 2 && now == 1 {
            let joins = spans[c][0].0 <= spans[c - 1][0].1 + 1 && spans[c][0].1 >= spans[c - 1][1].0 - 1;
            if joins {
                return Err(bad("two stretches of the outline join back into one (a closed hole); knit the opening as a separate finish"));
            }
        }
    }
    let second_carrier = match split_course {
        Some(_) => Some(
            profile
                .carrier_ids
                .iter()
                .find(|carrier| **carrier != spec.carrier_id)
                .cloned()
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        "two shoulders need a second yarn carrier to avoid a float across the neckline",
                    )
                    .repair("use a profile with two carriers or draw a closed top")
                })?,
        ),
        None => None,
    };
    // As the measured panel: the primary carrier ends the last whole course on the left when that course ran
    // leftwards (odd courses run right to left), and takes the shoulder on its side.
    let primary_on_left = split_course.is_some_and(|c| c.is_multiple_of(2));
    let carrier_for = |track: usize, two: bool| -> CarrierId {
        match (two, &second_carrier) {
            (true, Some(second)) if (track == 0) != primary_on_left => second.clone(),
            _ => spec.carrier_id.clone(),
        }
    };

    // 2. The stitch graph, course by course.
    let manual_brother_ayab =
        profile.backend_kind == MachineBackendKind::BrotherAyab && !profile.automated_carriage_control;
    let max_stack = usize::from(profile.max_loops_per_hook).max(1);
    let est_loop_mm = 2.6 * pitch;
    let mut stitches: Vec<StitchNode> = Vec::new();
    let mut live: BTreeMap<i32, Live> = BTreeMap::new();
    let mut held: BTreeMap<i32, u32> = BTreeMap::new();
    let (mut decreases, mut cast_ons, mut picked_up) = (0u32, 0u32, 0u32);
    let mut next_id = 0u32;
    let node = |id: u32, course: u32, wale: i32, bed: Bed, kind: LoopKind, parents: Vec<ParentRef>, carrier: &CarrierId| StitchNode {
        id,
        course,
        wale,
        bed,
        kind,
        parents,
        split_to: None,
        carrier_ids: vec![carrier.clone()],
        yarn_id: spec.yarn_id.clone(),
        cam_stitch_setting: CamStitchSetting { setting: spec.cam_setting, machine_family: profile.id.clone() },
        yarn_length_mm: Some(est_loop_mm),
    };
    // Course 0: cast on the hem.
    let (l0, r0) = spans[0][0];
    for w in l0..=r0 {
        stitches.push(node(next_id, 0, w, Bed::Front, LoopKind::CastOn, Vec::new(), &spec.carrier_id));
        live.insert(w, Live { id: next_id, track: 0 });
        next_id += 1;
    }
    for c in 1..=formed {
        let course_spans = &spans[c as usize - 1];
        let two = course_spans.len() == 2 || (split_course.is_some_and(|s| c >= s));
        // Which track each stretch continues: after the split, a lone stretch is whichever side it overlaps.
        let tracks: Vec<usize> = if course_spans.len() == 2 {
            vec![0, 1]
        } else if two {
            let (l, r) = course_spans[0];
            let left_overlap = live.iter().filter(|(w, lv)| lv.track == 0 && **w >= l - 1 && **w <= r + 1).count();
            vec![if left_overlap > 0 { 0 } else { 1 }]
        } else {
            vec![0]
        };
        let is_rib = c <= spec.rib_hem_courses;
        let is_last = c == formed;
        let mut next_live: BTreeMap<i32, Live> = BTreeMap::new();
        let mut order: Vec<(i32, usize)> = Vec::new();
        for (k, &(l, r)) in course_spans.iter().enumerate() {
            let mut wales: Vec<i32> = (l..=r).collect();
            // One stretch alternates by course; two begin at their outer edges and then alternate, as the
            // measured panel's shoulders do.
            let reverse = if two {
                let since = c - split_course.unwrap_or(c);
                if tracks[k] == 1 { since.is_multiple_of(2) } else { !since.is_multiple_of(2) }
            } else {
                !c.is_multiple_of(2)
            };
            if reverse {
                wales.reverse();
            }
            order.extend(wales.into_iter().map(|w| (w, tracks[k])));
        }
        // Loops of the previous course that this course does not continue: absorbed into an edge decrease when
        // the edge moved in by no more than the hook can stack, otherwise held.
        // On the bind-off course the chain takes one more place on the hook.
        let cap = if is_last { max_stack.saturating_sub(2) } else { max_stack - 1 };
        let reach = cap as i32;
        let mut absorb: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (k, &(l, r)) in course_spans.iter().enumerate() {
            let track = tracks[k];
            // This stretch's loops beyond its new edges, nearest first; another stretch's loops are never taken.
            let outer_left: Vec<i32> = live.range(..l).rev().filter(|(_, lv)| lv.track == track).map(|(w, _)| *w).collect();
            let outer_right: Vec<i32> = live.range(r + 1..).filter(|(_, lv)| lv.track == track).map(|(w, _)| *w).collect();
            // A split's inner edges hold the neckline's base; elsewhere an edge that moved in by at most `cap`
            // adjacent loops decreases them into its edge stitch, and one that moved in further holds them.
            let left_is_neck = course_spans.len() == 2 && k == 1 && split_course == Some(c);
            let right_is_neck = course_spans.len() == 2 && k == 0 && split_course == Some(c);
            let adjacent_left = outer_left.iter().all(|w| *w >= l - reach);
            let adjacent_right = outer_right.iter().all(|w| *w <= r + reach);
            if !left_is_neck && !outer_left.is_empty() && outer_left.len() <= cap && adjacent_left && live.contains_key(&l) {
                absorb.entry(l).or_default().extend(outer_left.iter().map(|w| live[w].id));
            }
            if !right_is_neck && !outer_right.is_empty() && outer_right.len() <= cap && adjacent_right && live.contains_key(&r) {
                absorb.entry(r).or_default().extend(outer_right.iter().map(|w| live[w].id));
            }
        }
        let absorbed: std::collections::BTreeSet<u32> = absorb.values().flatten().copied().collect();
        let mut bind_chains: BTreeMap<String, u32> = BTreeMap::new();
        for &(w, track) in &order {
            let carrier = carrier_for(track, two);
            let bed = if is_rib && w.rem_euclid(2) == 1 { Bed::Back } else { Bed::Front };
            let mut parents: Vec<ParentRef> = Vec::new();
            let push = |parents: &mut Vec<ParentRef>, id: u32| -> Result<(), Refusal> {
                if parents.len() >= max_stack {
                    return Err(Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        format!("course {c} would stack more loops on one hook than machine '{}' holds", profile.id),
                    ));
                }
                parents.push(ParentRef { stitch_id: id, stack_pos: parents.len() as u8 });
                Ok(())
            };
            let mut from_held = false;
            if let Some(lv) = live.get(&w) {
                push(&mut parents, lv.id)?;
            } else if let Some(id) = held.remove(&w) {
                push(&mut parents, id)?;
                from_held = true;
            }
            if let Some(extra) = absorb.get(&w) {
                for id in extra {
                    push(&mut parents, *id)?;
                }
            }
            let kind = if is_last && !manual_brother_ayab {
                if let Some(&prev) = bind_chains.get(carrier.as_str()) {
                    push(&mut parents, prev)?;
                }
                bind_chains.insert(carrier.as_str().to_string(), next_id);
                LoopKind::BindOff
            } else if parents.is_empty() {
                cast_ons += 1;
                LoopKind::CastOn
            } else if parents.len() >= 2 {
                decreases += 1;
                LoopKind::Decrease
            } else if bed == Bed::Back {
                LoopKind::Purl
            } else {
                LoopKind::Knit
            };
            if from_held {
                picked_up += 1;
            }
            stitches.push(node(next_id, c, w, bed, kind, parents, &carrier));
            next_live.insert(w, Live { id: next_id, track });
            next_id += 1;
        }
        // Everything still live and neither continued nor absorbed is held on its needle.
        for (w, lv) in &live {
            if !next_live.contains_key(w) && !absorbed.contains(&lv.id) {
                if let Some(other) = held.insert(*w, lv.id) {
                    return Err(Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        format!("course {c}: needle {w} already holds loop {other}; the outline folds back over held loops"),
                    ));
                }
            }
        }
        live = next_live;
    }
    let held_ids: Vec<u32> = held.values().copied().collect();

    // 3. The comparison with the outline.
    let mut rows = Vec::with_capacity(formed as usize);
    let (mut worst, mut worst_course, mut sum, mut edges) = (0.0f64, 1u32, 0.0f64, 0u32);
    let (mut inter, mut union) = (0.0f64, 0.0f64);
    for c in 1..=formed {
        let t = &targets[c as usize - 1];
        let s = &spans[c as usize - 1];
        let knitted: Vec<[f64; 2]> =
            s.iter().map(|&(l, r)| [x0 + f64::from(l) * pitch, x0 + f64::from(r + 1) * pitch]).collect();
        // Pair each knitted stretch with the target stretches it covers (a sub-stitch gap merged into one).
        let mut err = 0.0f64;
        // A stretch of the outline with no stitches (narrower than one stitch) is off by its whole width.
        for g in t {
            if !knitted.iter().any(|k| g[1] > k[0] && g[0] < k[1]) {
                err = err.max(g[1] - g[0]);
                sum += g[1] - g[0];
                edges += 1;
            }
        }
        for k in &knitted {
            let covered: Vec<&[f64; 2]> = t.iter().filter(|g| g[1] > k[0] && g[0] < k[1]).collect();
            let (gl, gr) = match (covered.first(), covered.last()) {
                (Some(a), Some(b)) => (a[0], b[1]),
                _ => (k[0], k[1]),
            };
            for e in [(k[0] - gl).abs(), (k[1] - gr).abs()] {
                err = err.max(e);
                sum += e;
                edges += 1;
            }
        }
        let t_len: f64 = t.iter().map(|g| g[1] - g[0]).sum();
        let k_len: f64 = knitted.iter().map(|g| g[1] - g[0]).sum();
        let both: f64 = t
            .iter()
            .flat_map(|g| knitted.iter().map(move |k| (g[1].min(k[1]) - g[0].max(k[0])).max(0.0)))
            .sum();
        inter += both;
        union += t_len + k_len - both;
        if err > worst {
            worst = err;
            worst_course = c;
        }
        rows.push(OutlineRow {
            course: c,
            y_mm: (f64::from(c) - 0.5) * course_h,
            target_mm: t.clone(),
            knitted_mm: knitted,
            edge_error_mm: err,
        });
    }
    if worst > tolerance {
        let row = &rows[worst_course as usize - 1];
        return Err(bad(format!(
            "the knitted edge lands {worst:.1} mm from the outline at {:.1} mm above the hem (course {worst_course}); the tolerance is {tolerance:.1} mm",
            row.y_mm
        ))
        .repair("draw features at least two stitches wide, or knit at a finer gauge"));
    }
    let height_residual = f64::from(formed) * course_h - height;
    if height_residual < -(tolerance + course_h) {
        return Err(bad(format!(
            "the outline's top {:.1} mm is narrower than one stitch and would not be knitted; the tolerance is {tolerance:.1} mm",
            -height_residual
        ))
        .repair("draw features at least one stitch wide, or knit at a finer gauge"));
    }
    let max_wales = spans.iter().flatten().map(|&(l, r)| (r - l + 1) as u32).max().unwrap_or(0);
    let fidelity = OutlineFidelity {
        origin_x_mm: x0,
        hem_y_mm: y_lo,
        wale_pitch_mm: pitch,
        course_height_mm: course_h,
        formed_courses: formed,
        max_wales,
        max_edge_error_mm: worst,
        mean_edge_error_mm: if edges > 0 { sum / f64::from(edges) } else { 0.0 },
        worst_course,
        height_residual_mm: height_residual,
        area_overlap: if union > 0.0 { inter / union } else { 0.0 },
        tolerance_mm: tolerance,
        decreases,
        cast_on_increases: cast_ons,
        picked_up_loops: picked_up,
        held_loops: held_ids.len() as u32,
        rows,
    };

    // 4. Yarn runs, metadata and the document.
    let primary_count = stitches.iter().filter(|s| s.carrier_ids[0] == spec.carrier_id).count();
    let mut yarn_runs = vec![YarnRun {
        run_id: 0,
        carrier_id: spec.carrier_id.clone(),
        yarn_id: spec.yarn_id.clone(),
        start_course: 0,
        end_course: stitches.iter().filter(|s| s.carrier_ids[0] == spec.carrier_id).map(|s| s.course).max().unwrap_or(0),
        total_yarn_length_m: primary_count as f64 * est_loop_mm / 1000.0,
        cut_tail_mm: Some(15.0),
    }];
    let mut metadata = BTreeMap::new();
    metadata.insert("pathway".to_string(), "outline_fully_fashioned_panel".to_string());
    if manual_brother_ayab {
        metadata.insert("bind_off_mode".to_string(), "manual_flatbed_bind_off".to_string());
    }
    for (key, value) in [
        ("formed_course_count", formed.to_string()),
        ("source_stitch_count", stitches.len().to_string()),
        ("max_stitch_count", max_wales.to_string()),
        ("outline_max_edge_error_mm", format!("{worst:.2}")),
        ("outline_mean_edge_error_mm", format!("{:.2}", fidelity.mean_edge_error_mm)),
        ("outline_area_overlap", format!("{:.4}", fidelity.area_overlap)),
        ("outline_tolerance_mm", format!("{tolerance:.2}")),
        ("length_residual_mm", format!("{:+.2}", fidelity.height_residual_mm)),
        ("decrease_count", decreases.to_string()),
        ("cast_on_increase_count", cast_ons.to_string()),
        ("picked_up_loop_count", picked_up.to_string()),
        ("held_loop_count", held_ids.len().to_string()),
    ] {
        metadata.insert(key.to_string(), value);
    }
    if let (Some(split), Some(second)) = (split_course, &second_carrier) {
        let (left, right) = if primary_on_left { (&spec.carrier_id, second) } else { (second, &spec.carrier_id) };
        metadata.insert("shoulder_start_course".to_string(), split.to_string());
        metadata.insert("left_shoulder_carrier".to_string(), left.as_str().to_string());
        metadata.insert("right_shoulder_carrier".to_string(), right.as_str().to_string());
        metadata.insert(format!("shoulder_initial_direction_{}", left.as_str()), "plus".to_string());
        metadata.insert(format!("shoulder_initial_direction_{}", right.as_str()), "minus".to_string());
        let count = stitches.len() - primary_count;
        yarn_runs.push(YarnRun {
            run_id: 1,
            carrier_id: second.clone(),
            yarn_id: spec.yarn_id.clone(),
            start_course: split,
            end_course: stitches.iter().filter(|s| s.carrier_ids[0] == *second).map(|s| s.course).max().unwrap_or(split),
            total_yarn_length_m: count as f64 * est_loop_mm / 1000.0,
            cut_tail_mm: Some(15.0),
        });
    }
    if !held_ids.is_empty() {
        let ids = held_ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        metadata.insert("held_stitch_ids".to_string(), ids.clone());
        metadata.insert("completion".to_string(), "manual_finishing".to_string());
        metadata.insert(
            "manual_finishing".to_string(),
            format!(
                "{} loops stay live on their needles where the outline turns faster than a decrease can follow (a neckline, a shoulder slope, an underarm): stitch IDs [{ids}]. Secure or bind them off by hand.",
                held_ids.len()
            ),
        );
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
    Ok(OutlineDraft { doc, fidelity })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gauge(profile: &MachineProfile) -> GaugeSpec {
        GaugeSpec {
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: None,
            relaxed_after_wash: false,
        }
    }

    fn spec(outline: Vec<[f64; 2]>, rib: u32) -> OutlinePanelSpec {
        OutlinePanelSpec {
            name: "outline_test".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: outline,
            rib_hem_courses: rib,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        }
    }

    /// A front bodice: straight hem, sides flaring out to the chest, curved armholes, sloped shoulders and a curved
    /// neckline, as a pattern piece would draw it (mm, y up).
    fn bodice() -> Vec<[f64; 2]> {
        let mut pts = vec![[-130.0, 0.0], [130.0, 0.0], [150.0, 180.0]];
        // Right armhole: a quarter-ellipse curve from the underarm in to the shoulder.
        for i in 0..=12 {
            let t = f64::from(i) / 12.0 * std::f64::consts::FRAC_PI_2;
            pts.push([150.0 - 35.0 * t.sin(), 180.0 + 110.0 * (1.0 - t.cos())]);
        }
        // Right shoulder slope up to the neck point, then the neckline curve down and up again.
        pts.push([60.0, 310.0]);
        for i in 0..=16 {
            let t = f64::from(i) / 16.0 * std::f64::consts::PI;
            pts.push([60.0 * t.cos(), 310.0 - 55.0 * t.sin()]);
        }
        pts.push([-115.0, 290.0]);
        for i in (0..=12).rev() {
            let t = f64::from(i) / 12.0 * std::f64::consts::FRAC_PI_2;
            pts.push([-(150.0 - 35.0 * t.sin()), 180.0 + 110.0 * (1.0 - t.cos())]);
        }
        pts
    }

    fn consumed_at_most_once(doc: &KnitDoc) {
        let mut seen = std::collections::BTreeSet::new();
        for s in &doc.stitches {
            for p in &s.parents {
                assert!(seen.insert(p.stitch_id), "loop {} consumed twice", p.stitch_id);
            }
        }
    }

    #[test]
    fn a_rectangle_knits_to_within_half_a_stitch() {
        let prof = MachineProfile::kniterate_7e();
        let d = draft_outline_panel(&spec(vec![[0.0, 0.0], [200.0, 0.0], [200.0, 300.0], [0.0, 300.0]], 6), &gauge(&prof), &prof).unwrap();
        assert!(d.fidelity.max_edge_error_mm <= d.fidelity.wale_pitch_mm / 2.0 + 1e-9, "{}", d.fidelity.max_edge_error_mm);
        assert!(d.fidelity.area_overlap > 0.97, "{}", d.fidelity.area_overlap);
        assert_eq!(d.fidelity.decreases + d.fidelity.cast_on_increases + d.fidelity.held_loops, 0);
        consumed_at_most_once(&d.doc);
    }

    #[test]
    fn widening_and_narrowing_follow_the_edges() {
        let prof = MachineProfile::kniterate_7e();
        // Narrow hem widening to the chest (the shape the measured panel refused), and the reverse.
        for outline in [
            vec![[-80.0, 0.0], [80.0, 0.0], [220.0, 300.0], [-220.0, 300.0]],
            vec![[-210.0, 0.0], [210.0, 0.0], [100.0, 400.0], [-100.0, 400.0]],
        ] {
            let d = draft_outline_panel(&spec(outline, 0), &gauge(&prof), &prof).unwrap();
            assert!(d.fidelity.max_edge_error_mm <= d.fidelity.wale_pitch_mm / 2.0 + 1e-9, "{}", d.fidelity.max_edge_error_mm);
            assert!(d.fidelity.decreases + d.fidelity.cast_on_increases > 20);
            consumed_at_most_once(&d.doc);
        }
    }

    #[test]
    fn a_bodice_with_curves_neckline_and_shoulder_slope_follows_its_outline() {
        let prof = MachineProfile::kniterate_7e();
        let d = draft_outline_panel(&spec(bodice(), 6), &gauge(&prof), &prof).unwrap();
        let f = &d.fidelity;
        assert!(f.max_edge_error_mm <= f.wale_pitch_mm / 2.0 + 1e-9, "max edge error {}", f.max_edge_error_mm);
        assert!(f.area_overlap > 0.95, "overlap {}", f.area_overlap);
        assert!(f.held_loops > 0, "the neckline's base and the shoulder steps are held");
        assert!(f.decreases > 0);
        assert_eq!(d.doc.yarn_runs.len(), 2, "two shoulders, two carriers");
        // The neckline shows: the top courses are two stretches with a gap where the neck is.
        let top = f.rows.last().unwrap();
        assert_eq!(top.knitted_mm.len(), 2);
        assert!(top.knitted_mm[1][0] - top.knitted_mm[0][1] > 100.0, "neck gap {:?}", top.knitted_mm);
        consumed_at_most_once(&d.doc);
        // The machine compiles it (the hand-knit profile needs no swatch qualification).
        let hand = MachineProfile::hand_knit(4.0);
        let dh = draft_outline_panel(&spec(bodice(), 0), &gauge(&hand), &hand).unwrap();
        crate::knit::compile_knit_doc(&dh.doc, &hand, None, None, None).map(|_| ()).unwrap_or_else(|r| panic!("{r}"));
    }

    #[test]
    fn refuses_rather_than_clamps() {
        let prof = MachineProfile::kniterate_7e();
        let g = gauge(&prof);
        // Crossing outline.
        let bow = vec![[0.0, 0.0], [100.0, 100.0], [100.0, 0.0], [0.0, 100.0]];
        assert!(draft_outline_panel(&spec(bow, 0), &g, &prof).is_err());
        // A spike narrower than two stitches.
        let spike = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [52.0, 100.0], [51.0, 160.0], [50.0, 100.0], [0.0, 100.0]];
        assert!(draft_outline_panel(&spec(spike, 0), &g, &prof).is_err());
        // Width change within the rib.
        let flare = vec![[-80.0, 0.0], [80.0, 0.0], [220.0, 300.0], [-220.0, 300.0]];
        assert!(draft_outline_panel(&spec(flare, 8), &g, &prof).is_err());
        // Three prongs.
        let crown = vec![[0.0, 0.0], [300.0, 0.0], [300.0, 200.0], [260.0, 200.0], [240.0, 120.0], [170.0, 120.0], [160.0, 200.0], [130.0, 200.0], [120.0, 120.0], [60.0, 120.0], [40.0, 200.0], [0.0, 200.0]];
        assert!(draft_outline_panel(&spec(crown, 0), &g, &prof).is_err());
    }
}
