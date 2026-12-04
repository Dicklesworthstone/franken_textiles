//! Outline-driven flat knitting: any simple closed outline, in millimetres with y up from the hem, knitted course
//! by course into an `ftx-knit/1` stitch graph, and the knitted shape compared with the outline it was asked for.
//!
//! Each formed course knits the wales whose stitch centres fall inside the outline at that course's height: one
//! stretch of fabric, two independently cast-on lower stretches that join once, or independently carried branches
//! above one split. Two shoulders retain the held-neck
//! schedule the compiler admits for [`super::draft::draft_shaped_panel`]; three or more branches require the
//! operator to secure and bind off their intervening gap loops at an explicit pause before the branches begin.
//! Between courses an edge moves as a machine can
//! move it: in by at most `max_loops_per_hook - 1` stitches, every loop it leaves taken into the edge stitch as a
//! fully-fashioned decrease; out by cast-on stitches: up to [`MAX_CAST_ON_AT_COURSE_END`] at the edge where the
//! course ends (the yarn is already there: no float), and at the edge where it starts only as many as keep the yarn's
//! float to the outermost new needle within the child float cap; not at all on the bind-off course, whose stitches
//! each take only their own loop and the chain's. A neckline holds the
//! loops at its base and then only widens, by decreases at its inner edges. Each branch binds off on its own last
//! course, so a thumb may finish below the main panel. A divided hem joins by casting on across its empty gap while
//! consuming both stretches' live loops, then retires its second carrier. No other loop is left on a needle.
//!
//! An edge that turns faster than that lags the outline. The comparison says where and by how much: course by
//! course at the blocked gauge, each knitted edge against the outline's edge at the course's mid-height, the
//! panel's height against the outline's, and the area they share. Drafting is refused, never clamped, when an edge
//! lands further from the outline than the tolerance. This is stitch-grid fidelity at the stated gauge, not a
//! measured knitted shape; machine validity is the compiler's and the VM's (`compile_knit_doc`); no fit is claimed.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::intersection::{EXACT_PREDICATE_MAX_COORD, segments_meet};
use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::ir::{
    Bed, CamStitchSetting, CarrierId, GaugeSpec, KNIT_SCHEMA, KnitDoc, LoopKind, ParentRef,
    StitchNode, YarnRun,
};
use super::profile::{MachineBackendKind, MachineProfile, WearerAgeClass};
use super::texture::{StitchTexture, TextureOverlayReport, TextureZone, apply_stitch_texture};

/// Largest number of outline vertices accepted (the self-intersection check is quadratic in it).
const MAX_OUTLINE_POINTS: usize = 2_000;
/// Maximum chord-capsule error (mm) when flattening cubic/quadratic SVG Bezier curves into polygon vertices.
pub const SVG_OUTLINE_FLATNESS_MM: f64 = 0.1;
/// Hard cap on recursive de Casteljau curve subdivision depth for SVG paths.
const MAX_SVG_SUBDIVISION_DEPTH: u32 = 32;
/// Same course cap as the measured drafters.
const MAX_OUTLINE_COURSES: u32 = 5_000;
/// Stitches cast on at the edge where a course ENDS: the yarn arrives there from the course's last stitch and runs
/// on outwards, so the cast-on adds no float. A drafting bound (about 55 mm a course at 22 stitches per 100 mm), not
/// a machine limit.
pub const MAX_CAST_ON_AT_COURSE_END: i32 = 12;

/// Stitches cast on at the edge where a course STARTS. The yarn waits there from the course below; the course's first
/// stitch is the outermost new one, so the yarn floats past the other `k - 1` new needles to reach it, a float the
/// machine model measures over `max(needle pitch, stitch width)` (vm.rs). At most as many as keep that float within
/// the profile's child float cap (applied to every wearer, as the stricter case), and at least one.
fn cast_on_at_course_start(profile: &MachineProfile, wale_pitch_mm: f64) -> i32 {
    let float_pitch = profile.needle_pitch_mm.max(wale_pitch_mm);
    1 + ((profile.child_float_cap_mm / float_pitch).floor() as i32).max(0)
}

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
    /// Primary yarn carrier; a divided hem or each additional upper branch needs another available carrier.
    pub carrier_id: CarrierId,
    /// True if the design includes a hood or neck drawstring (refused for children at export).
    #[serde(default)]
    pub has_hood_or_neck_drawstring: bool,
    /// Largest accepted distance in mm between a knitted edge and the outline; default two stitches' width.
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
    /// Blocked stitch width used for every comparison (mm).
    pub wale_pitch_mm: f64,
    /// Blocked course height (mm).
    pub course_height_mm: f64,
    /// Formed courses above the cast-on.
    pub formed_courses: u32,
    /// Widest course, in stitches.
    pub max_wales: u32,
    /// Stitches an edge may move in per course (a decrease) and out per course (cast-ons).
    pub max_narrow_per_course: u32,
    /// Cast-ons an edge may add in a course when the course ends at that edge (no float).
    pub max_widen_per_course: u32,
    /// Cast-ons an edge may add in a course when the course starts at that edge (the yarn floats to the outermost).
    pub max_widen_at_course_start: u32,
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
    /// Stitches that take in neighbouring loops (fully-fashioned decreases).
    pub decreases: u32,
    /// Loops cast on at a widening edge.
    pub cast_on_increases: u32,
    /// Gap loops for finishing by hand: held through two shoulders, secured before three or more branches.
    pub held_loops: u32,
    /// Courses the gap loops stay held (0 without a split, or when finished before the branches begin).
    pub held_courses: u32,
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
    /// Optional canonical texture modifications and float diagnostics. Fidelity remains a
    /// comparison at the supplied gauge, not a measured textured-swatch dimension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_report: Option<TextureOverlayReport>,
}

/// Drafts an outline and optionally applies its source-preserving texture overlay.
///
/// Omitted zone bounds preserve the rib hem and, for colourwork, end before independently
/// knitted upper branches. The shared overlay also preserves divided hems and their joining
/// course. Explicit bounds are checked by the overlay without silently changing them.
/// Machine execution and child float admission remain the compiler and VM's responsibility.
///
/// # Errors
/// Outline or texture refusals, or a texture zone supplied without a texture.
pub fn draft_outline_panel_with_texture(
    spec: &OutlinePanelSpec,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
    texture: Option<&StitchTexture>,
    texture_zone: Option<&TextureZone>,
) -> Result<OutlineDraft, Refusal> {
    let mut draft = draft_outline_panel(spec, gauge, profile)?;
    let Some(texture) = texture else {
        if texture_zone.is_some() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "texture_zone requires a texture",
            ));
        }
        return Ok(draft);
    };
    let mut zone = texture_zone.cloned().unwrap_or_default();
    if zone.start_course.is_none() && spec.rib_hem_courses > 0 {
        zone.start_course = Some(spec.rib_hem_courses.saturating_add(1));
    }
    let hem_join = draft
        .doc
        .metadata
        .get("hem_join_course")
        .and_then(|s| s.parse::<u32>().ok());
    // Independent upper branches keep their original yarns; a default colourwork zone
    // cannot replace them with one float across the neck or a manually finished gap.
    let mut scope_note = None;
    if zone.end_course.is_none()
        && let Some(split) = draft
            .doc
            .metadata
            .get("shoulder_start_course")
            .and_then(|s| s.parse::<u32>().ok())
    {
        let first = zone
            .start_course
            .unwrap_or_else(|| hem_join.map_or(1, |j| j.saturating_add(1)));
        if let Some(last) = super::texture::default_colorwork_end_before_split(
            &draft.doc,
            texture,
            &zone,
            first,
            split,
            "deepen the unsplit body between the hem/join and split shoulders, lower rib_hem_courses, or supply an explicit texture_zone",
        )? {
            zone.end_course = Some(last);
            scope_note = Some(format!(
                "Outline colourwork covers courses {first}..={last}; split shoulders beginning at course {split} retain their separate original yarns."
            ));
        }
    }
    let mut overlaid = apply_stitch_texture(&draft.doc, texture, &zone, profile)?;
    if let Some(note) = scope_note {
        overlaid.report.notes.push(note);
    }
    draft.doc = overlaid.doc;
    draft.texture_report = Some(overlaid.report);
    Ok(draft)
}

fn bad(msg: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::OutOfRange, msg)
}

/// The outline without repeated points, checked finite, simple and of positive area.
fn clean_outline(raw: &[[f64; 2]]) -> Result<Vec<[f64; 2]>, Refusal> {
    if raw.len() > MAX_OUTLINE_POINTS {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "outline has {} points; the limit is {MAX_OUTLINE_POINTS}",
                raw.len()
            ),
        ));
    }
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(raw.len());
    for (i, p) in raw.iter().enumerate() {
        Refusal::finite(&format!("outline_mm[{i}].x"), p[0])?;
        Refusal::finite(&format!("outline_mm[{i}].y"), p[1])?;
        if p.iter().any(|v| v.abs() > EXACT_PREDICATE_MAX_COORD) {
            return Err(bad(format!(
                "outline_mm[{i}] exceeds the geometry coordinate range"
            )));
        }
        if pts
            .last()
            .is_none_or(|q| (q[0] - p[0]).abs() > 1e-9 || (q[1] - p[1]).abs() > 1e-9)
        {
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
    if polygon_area(&pts) < 1.0 {
        return Err(bad("the outline encloses less than 1 mm²"));
    }
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        for j in (i + 1)..n {
            if (j + 1) % n == i || (i + 1) % n == j {
                continue;
            }
            let (c, d) = (pts[j], pts[(j + 1) % n]);
            if segments_meet(a, b, c, d) {
                return Err(bad(format!(
                    "the outline crosses itself (edge {i} meets edge {j}); draw it without crossings"
                )));
            }
        }
    }
    Ok(pts)
}

// Use a local origin: a translated garment has the same area even when its
// coordinates are far from the origin of the drawing.
fn polygon_area(points: &[[f64; 2]]) -> f64 {
    let Some(&[x, y]) = points.first() else {
        return 0.0;
    };
    let twice_area: f64 = points
        .windows(2)
        .map(|edge| {
            let [a, b] = [edge[0], edge[1]];
            (a[0] - x) * (b[1] - y) - (a[1] - y) * (b[0] - x)
        })
        .sum();
    twice_area.abs() * 0.5
}

/// Clip a polygon to one axis-aligned half-plane (Sutherland–Hodgman).
/// A clip may leave disconnected parts joined by oppositely traced boundary
/// segments. Those segments cancel in the signed area sum.
fn clip_at(
    input: &[[f64; 2]],
    output: &mut Vec<[f64; 2]>,
    axis: usize,
    bound: f64,
    keep_above: bool,
) {
    output.clear();
    let Some(mut previous) = input.last().copied() else {
        return;
    };
    let inside = |p: [f64; 2]| {
        if keep_above {
            p[axis] >= bound
        } else {
            p[axis] <= bound
        }
    };
    for &point in input {
        if inside(previous) != inside(point) {
            let t = (bound - previous[axis]) / (point[axis] - previous[axis]);
            let mut hit = point;
            hit[axis] = bound;
            hit[1 - axis] = previous[1 - axis] + t * (point[1 - axis] - previous[1 - axis]);
            output.push(hit);
        }
        if inside(point) {
            output.push(point);
        }
        previous = point;
    }
}

/// Shortest distance from `p` to the outline's line (any of its segments), in mm.
fn distance_to_outline(pts: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| segment_distance_squared(p, pts[i], pts[(i + 1) % n]).sqrt())
        .fold(f64::INFINITY, f64::min)
}

fn svg_bad(msg: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, msg)
}

/// Parses one closed SVG path (`M/L/H/V/C/S/Q/T/Z`) in millimetres into pattern-space vertices
/// (`x` right, `y` up), flattening cubic and quadratic Beziers to within [`SVG_OUTLINE_FLATNESS_MM`].
///
/// Smooth controls (`S/T`) and relative coordinates follow SVG 2 §9.3. SVG's y-down axis is
/// flipped to pattern y-up only when appending flattened vertices.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] for malformed syntax, non-finite or out-of-range coordinates,
/// open or multi-subpath inputs, or unsupported commands (such as elliptical arcs `A/a`);
/// [`RefusalCode::BudgetExceeded`] if flattening exceeds [`MAX_OUTLINE_POINTS`] vertices or the
/// subdivision depth cap.
pub fn parse_svg_outline_path(mut input: &str) -> Result<Vec<[f64; 2]>, Refusal> {
    let mut points = Vec::new();
    let mut cursor = [0.0, 0.0];
    let mut command = b' ';
    let mut cubic_control = None;
    let mut quadratic_control = None;
    loop {
        input = input.trim_start();
        let byte = *input
            .as_bytes()
            .first()
            .ok_or_else(|| svg_bad("SVG path must end with Z"))?;
        let explicit = byte.is_ascii_alphabetic();
        if explicit {
            command = byte;
            input = &input[1..];
        }
        let op = command.to_ascii_uppercase();
        if points.is_empty() && op != b'M' {
            return Err(svg_bad("SVG path must start with M or m"));
        }
        if op == b'Z' {
            if input.trim().is_empty() {
                return Ok(points);
            }
            return Err(svg_bad("SVG path must have one closed subpath"));
        }
        if op == b'M' && !points.is_empty() {
            return Err(svg_bad("SVG path must contain a single move"));
        }
        let count = match op {
            b'M' | b'L' | b'T' => 2,
            b'H' | b'V' => 1,
            b'Q' | b'S' => 4,
            b'C' => 6,
            _ => {
                return Err(svg_bad(
                    "SVG path accepts M, L, H, V, C, S, Q, T and Z; convert elliptical arcs to curves or millimetre vertices first",
                ));
            }
        };
        let mut values = [0.0; 6];
        for (i, value) in values[..count].iter_mut().enumerate() {
            *value = svg_path_number(&mut input, i != 0 || !explicit)?;
        }
        // Every relative control and endpoint is relative to the segment's
        // starting cursor, not to the preceding control point.
        let coordinate = |axis: usize, value: f64| {
            if command.is_ascii_lowercase() {
                cursor[axis] + value
            } else {
                value
            }
        };
        let point = |index: usize| {
            check_svg_path_point([
                coordinate(0, values[index]),
                coordinate(1, values[index + 1]),
            ])
        };
        let previous_cubic = cubic_control.take();
        let previous_quadratic = quadratic_control.take();
        cursor = match op {
            b'M' | b'L' | b'H' | b'V' => {
                let end = match op {
                    b'H' => check_svg_path_point([coordinate(0, values[0]), cursor[1]])?,
                    b'V' => check_svg_path_point([cursor[0], coordinate(1, values[0])])?,
                    _ => point(0)?,
                };
                append_svg_path_point(&mut points, end)?;
                end
            }
            b'C' | b'S' => {
                let (first, second, end) = if op == b'C' {
                    (point(0)?, point(2)?, point(4)?)
                } else {
                    (
                        reflect_svg_control(cursor, previous_cubic)?,
                        point(0)?,
                        point(2)?,
                    )
                };
                flatten_svg_curve(&mut points, [cursor, first, second, end], 0)?;
                cubic_control = Some(second);
                end
            }
            _ => {
                let (control, end) = if op == b'Q' {
                    (point(0)?, point(2)?)
                } else {
                    (reflect_svg_control(cursor, previous_quadratic)?, point(0)?)
                };
                flatten_svg_curve(&mut points, [cursor, control, end], 0)?;
                quadratic_control = Some(control);
                end
            }
        };
        if op == b'M' {
            command = if command == b'M' { b'L' } else { b'l' };
        }
    }
}

fn check_svg_path_point(point: [f64; 2]) -> Result<[f64; 2], Refusal> {
    if point.iter().any(|n| !n.is_finite()) {
        return Err(svg_bad("SVG path coordinate must be finite"));
    }
    if point.iter().any(|n| n.abs() > EXACT_PREDICATE_MAX_COORD) {
        return Err(svg_bad(
            "SVG path coordinate exceeds the geometry coordinate range",
        ));
    }
    Ok(point)
}

fn reflect_svg_control(cursor: [f64; 2], previous: Option<[f64; 2]>) -> Result<[f64; 2], Refusal> {
    let prior = previous.unwrap_or(cursor);
    check_svg_path_point([2.0 * cursor[0] - prior[0], 2.0 * cursor[1] - prior[1]])
}

fn append_svg_path_point(points: &mut Vec<[f64; 2]>, point: [f64; 2]) -> Result<(), Refusal> {
    if points.len() >= MAX_OUTLINE_POINTS {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("SVG outline exceeds {MAX_OUTLINE_POINTS} vertices after curve subdivision"),
        ));
    }
    let x = if point[0] == 0.0 { 0.0 } else { point[0] };
    let y = if point[1] == 0.0 { 0.0 } else { -point[1] };
    points.push([x, y]);
    Ok(())
}

fn segment_distance_squared(point: [f64; 2], start: [f64; 2], end: [f64; 2]) -> f64 {
    let delta = [end[0] - start[0], end[1] - start[1]];
    let from_start = [point[0] - start[0], point[1] - start[1]];
    let length_squared = delta[0] * delta[0] + delta[1] * delta[1];
    let t = if length_squared > 0.0 {
        ((from_start[0] * delta[0] + from_start[1] * delta[1]) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let distance = [from_start[0] - t * delta[0], from_start[1] - t * delta[1]];
    distance[0] * distance[0] + distance[1] * distance[1]
}

// The Bezier lies in its control hull. If every control lies within a 0.1 mm
// capsule of the finite chord, so does the whole curve. Distance to the finite
// segment also catches collinear overshoots, which a supporting-line test misses.
fn flatten_svg_curve<const N: usize>(
    points: &mut Vec<[f64; 2]>,
    controls: [[f64; 2]; N],
    depth: u32,
) -> Result<(), Refusal> {
    if controls[1..N - 1].iter().all(|&p| {
        segment_distance_squared(p, controls[0], controls[N - 1])
            <= SVG_OUTLINE_FLATNESS_MM * SVG_OUTLINE_FLATNESS_MM
    }) {
        return append_svg_path_point(points, controls[N - 1]);
    }
    if depth == MAX_SVG_SUBDIVISION_DEPTH {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "SVG curve cannot meet 0.1 mm flatness within the subdivision budget",
        ));
    }
    let mut work = controls;
    let (mut left, mut right) = (controls, controls);
    for level in 1..N {
        for i in 0..N - level {
            work[i] = [
                0.5 * (work[i][0] + work[i + 1][0]),
                0.5 * (work[i][1] + work[i + 1][1]),
            ];
        }
        left[level] = work[0];
        right[N - level - 1] = work[N - level - 1];
    }
    flatten_svg_curve(points, left, depth + 1)?;
    flatten_svg_curve(points, right, depth + 1)
}

fn svg_path_number(input: &mut &str, comma_allowed: bool) -> Result<f64, Refusal> {
    let mut s = input.trim_start();
    if comma_allowed && let Some(tail) = s.strip_prefix(',') {
        s = tail.trim_start();
    }
    let bytes = s.as_bytes();
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        i += usize::from(matches!(bytes.get(i), Some(b'+' | b'-')));
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    let n = s[..i]
        .parse()
        .map_err(|_| svg_bad("expected a coordinate in SVG path"))?;
    *input = &s[i..];
    Ok(n)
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
    xs.as_chunks::<2>().0.to_vec()
}

/// Drafts a flat panel from its outline; see the module documentation.
///
/// # Errors
/// [`RefusalCode::OutOfRange`] for an outline that crosses itself, has more than two lower stretches, splits after
/// a lower join, joins upper branches back together, divides more than once, restarts an ended branch, narrows a gap upwards, changes width
/// within the rib, is narrower than one stitch at its hem or between wider parts, or is knitted further from the
/// outline than the tolerance; [`RefusalCode::MachineStateInfeasible`] for more branches than available carriers,
/// a missing carrier or bed or too many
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
            format!(
                "panel carrier '{}' is not available on machine '{}'",
                spec.carrier_id.as_str(),
                profile.id
            ),
        ));
    }
    Refusal::finite("cam_setting", spec.cam_setting)?;
    if spec.cam_setting < profile.cam_setting_range[0]
        || spec.cam_setting > profile.cam_setting_range[1]
    {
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
    let tolerance = spec.tolerance_mm.unwrap_or(2.0 * pitch);
    Refusal::finite("tolerance_mm", tolerance)?;
    if tolerance <= 0.0 {
        return Err(bad("tolerance_mm must be positive"));
    }
    let (mut x_lo, mut x_hi, mut y_lo, mut y_hi) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for p in &pts {
        x_lo = x_lo.min(p[0]);
        x_hi = x_hi.max(p[0]);
        y_lo = y_lo.min(p[1]);
        y_hi = y_hi.max(p[1]);
    }
    let height = y_hi - y_lo;
    let outline_f = (height / course_h).round();
    if !outline_f.is_finite() || outline_f > f64::from(MAX_OUTLINE_COURSES) {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "outline height {height:.1} mm ({outline_f:.0} courses) exceeds the course cap {MAX_OUTLINE_COURSES}"
            ),
        ));
    }
    let outline_courses = outline_f as u32;
    if outline_courses < 3 {
        return Err(bad(format!(
            "the outline is {height:.1} mm tall, under three courses"
        )));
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
    let max_stack = i32::from(profile.max_loops_per_hook).max(2);

    // 1. The outline's stretches at each course's mid-height, and the wales whose centres fall inside them.
    let mut targets: Vec<Vec<[f64; 2]>> = Vec::with_capacity(outline_courses as usize);
    let mut wanted: Vec<Vec<(i32, i32)>> = Vec::with_capacity(outline_courses as usize);
    for c in 1..=outline_courses {
        let y = y_lo + (f64::from(c) - 0.5) * course_h;
        let t = stretches_at(&pts, y);
        let raw: Vec<(i32, i32)> = t
            .iter()
            .map(|g| {
                (
                    ((g[0] - x0) / pitch).round() as i32,
                    ((g[1] - x0) / pitch).round() as i32 - 1,
                )
            })
            .filter(|(l, r)| r >= l)
            .collect();
        let mut s: Vec<(i32, i32)> = Vec::with_capacity(raw.len());
        for (left, right) in raw {
            if let Some((_, end)) = s.last_mut()
                && *end + 1 >= left
            {
                *end = right;
            } else {
                s.push((left, right));
            }
        }
        targets.push(t);
        wanted.push(s);
    }
    // Courses above the last with a stitch's width of outline (a pointed top) are not knitted, nor those below the first
    // (a pointed hem, such as a heart's): the knitting starts where the outline is one stitch wide, `skip` courses up.
    // The comparison below counts what that leaves out, and the height check refuses more than the tolerance.
    while wanted.last().is_some_and(Vec::is_empty) {
        wanted.pop();
        targets.pop();
    }
    // Keep both lower stretches of a divided hem. Only an entirely sub-stitch pointed tip may be skipped.
    let skip = wanted.iter().take_while(|s| s.is_empty()).count();
    wanted.drain(..skip);
    targets.drain(..skip);
    let hem_y = y_lo + skip as f64 * course_h;
    if hem_y - y_lo > tolerance + course_h {
        return Err(bad(format!(
            "the outline's lowest {:.1} mm is narrower than one stitch and would not be knitted; the tolerance is {tolerance:.1} mm",
            hem_y - y_lo
        ))
        .repair("draw the bottom at least one stitch wide, or use a finer gauge"));
    }
    let formed = wanted.len() as u32;
    if wanted.first().is_none_or(Vec::is_empty) {
        return Err(bad(format!(
            "the outline's hem must contain a stretch at least one stitch ({pitch:.1} mm) wide"
        )));
    }
    if let Some(c) = wanted.iter().position(Vec::is_empty) {
        return Err(bad(format!(
            "the outline is narrower than one stitch at {:.1} mm above the hem, between wider parts",
            (c as f64 + 0.5) * course_h
        )));
    }
    if formed < 3 || spec.rib_hem_courses > formed - 2 {
        return Err(bad(format!(
            "the knittable outline is {formed} courses tall, too few for a cast-on, {} rib courses and a bind-off",
            spec.rib_hem_courses
        )));
    }

    // Two lower stretches can join once into a single body. They must both start at the hem and remain separate
    // until that join; neither a third lower stretch nor a later upper split is part of this construction.
    let hem_join_course = if wanted[0].len() == 2 {
        if spec.rib_hem_courses > 0 {
            return Err(bad(
                "a divided hem currently requires front-bed stockinette before its join",
            )
            .repair("request zero rib_hem_courses"));
        }
        if profile.carrier_ids.len() < 2 {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "a divided hem requires two independent yarn carriers",
            ));
        }
        let join = wanted
            .iter()
            .position(|row| row.len() != 2)
            .ok_or_else(|| {
                bad("the two lower stretches must join into one body before the final course")
            })?;
        if wanted[join..].iter().any(|row| row.len() != 1) {
            return Err(bad(
                "a divided hem supports two lower stretches joining once; later splits or additional lower branches need another construction",
            ));
        }
        if join + 1 == wanted.len() {
            return Err(bad("a divided hem must join before the bind-off course"));
        }
        Some(join as u32 + 1)
    } else if wanted[0].len() > 2 {
        return Err(bad(
            "a divided hem supports exactly two lower stretches joining once",
        ));
    } else {
        None
    };
    let primary_hem_branch = usize::from(hem_join_course.is_some_and(|c| !c.is_multiple_of(2)));

    // A single upper split establishes ordered branch regions. Each later stretch must remain in its own region;
    // a branch may end but may not reappear, split again, or join another branch across an already finished gap.
    let mut branches = vec![if hem_join_course.is_some() {
        vec![0usize, 1]
    } else {
        vec![0usize]
    }];
    let mut split_course = None;
    let mut gaps = Vec::new();
    let mut branch_count = if hem_join_course.is_some() { 2 } else { 1 };
    for i in 1..wanted.len() {
        let course = i as u32 + 1;
        let ids = if let Some(join) = hem_join_course {
            if course < join {
                vec![0, 1]
            } else {
                vec![primary_hem_branch]
            }
        } else if split_course.is_none() && wanted[i].len() > 1 {
            if course <= spec.rib_hem_courses + 1 {
                return Err(bad(
                    "the outline divides into separate branches within the rib",
                ));
            }
            branch_count = wanted[i].len();
            if branch_count > profile.carrier_ids.len() {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!("the outline has {branch_count} upper branches, requiring separate carriers; machine '{}' has {}", profile.id, profile.carrier_ids.len()),
                ).repair("use a profile with enough independent carriers or draw fewer branches"));
            }
            split_course = Some(course);
            gaps = wanted[i]
                .windows(2)
                .map(|pair| (pair[0].1 + 1, pair[1].0 - 1))
                .collect();
            (0..branch_count).collect()
        } else if split_course.is_some() {
            let mut ids = Vec::with_capacity(wanted[i].len());
            for &(left, right) in &wanted[i] {
                let id = gaps
                    .iter()
                    .position(|&(first, _)| right < first)
                    .unwrap_or(branch_count - 1);
                if id > 0 && left <= gaps[id - 1].1 {
                    return Err(bad(
                        "the outline joins separate branches across gap loops; a closed opening needs a separate join",
                    ));
                }
                if ids.contains(&id) || !branches[i - 1].contains(&id) {
                    return Err(bad(
                        "the outline splits again or restarts an ended branch; all upper branches must begin at one dividing course",
                    ));
                }
                ids.push(id);
            }
            ids
        } else {
            vec![0]
        };
        branches.push(ids);
    }
    let mut branch_last_row = vec![0usize; branch_count];
    for (i, ids) in branches.iter().enumerate() {
        for &id in ids {
            branch_last_row[id] = i;
        }
    }
    // Lower stretches merge without binding off; only the joined body's last row is terminal.
    let terminal_row = |i: usize, branch: usize| -> bool {
        if hem_join_course.is_some() {
            i + 1 == wanted.len()
        } else {
            i == branch_last_row[branch]
        }
    };
    let manual_brother_ayab = profile.backend_kind == MachineBackendKind::BrotherAyab
        && !profile.automated_carriage_control;
    if manual_brother_ayab
        && split_course.is_some()
        && branch_count > 2
        && branch_last_row.iter().any(|&i| i + 1 < wanted.len())
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "a branch ending below the top needs an independently scheduled bind-off; the AYAB manual carriage path supports at most two asymmetric upper branches",
        ).repair("use the hand-knitting profile or a machine with automatic bind-off support"));
    }

    // 2. The stretches knitted. Where the outline narrows faster than an edge can follow, the knitting narrows
    // early (a backward pass from the top, whose bind-off course cannot move), so it stays inside the line; where it
    // widens faster, the knitting widens late (the forward pass below). Either way the edge stays inside the line.
    let narrow_into = |i: usize, branch: usize| -> i32 {
        if terminal_row(i, branch) {
            0
        } else {
            max_stack - 1
        }
    };
    let mut desired = wanted.clone();
    for i in (0..desired.len().saturating_sub(1)).rev() {
        let next = desired[i + 1].clone();
        let cur = &mut desired[i];
        if hem_join_course == Some(i as u32 + 2) {
            // The join inherits both outside edges. Its interior cast-ons do not discard either lower branch.
            let step = narrow_into(i + 1, primary_hem_branch);
            cur[0].0 = cur[0].0.max(next[0].0 - step);
            cur[1].1 = cur[1].1.min(next[0].1 + step);
        } else if split_course == Some(i as u32 + 2) {
            cur[0].0 = cur[0].0.max(next[0].0 - narrow_into(i + 1, 0));
            cur[0].1 = cur[0]
                .1
                .min(next[branch_count - 1].1 + narrow_into(i + 1, branch_count - 1));
        } else {
            for (k, s) in cur.iter_mut().enumerate() {
                let id = branches[i][k];
                if let Some(n) = branches[i + 1].iter().position(|&b| b == id) {
                    let step = narrow_into(i + 1, id);
                    s.0 = s.0.max(next[n].0 - step);
                    s.1 = s.1.min(next[n].1 + step);
                }
            }
        }
        for s in cur.iter_mut() {
            if s.0 > s.1 {
                let m = (s.0 + s.1) / 2;
                *s = (m, m);
            }
        }
    }
    let mut spans: Vec<Vec<(i32, i32)>> = Vec::with_capacity(wanted.len());
    let start_limit = cast_on_at_course_start(profile, pitch);
    spans.push(desired[0].clone());
    for i in 1..wanted.len() {
        let course = i as u32 + 1;
        // Cast-ons at the edge a stretch's course starts from float; at the edge it ends at, they do not.
        let widen = |branch: usize, starts_here: bool| -> i32 {
            if terminal_row(i, branch) {
                0
            } else if starts_here {
                start_limit
            } else {
                MAX_CAST_ON_AT_COURSE_END
            }
        };
        let follow = |target: i32, prev: i32, inward_is_up: bool, widen: i32, narrow: i32| -> i32 {
            if inward_is_up {
                target.clamp(prev - widen, prev + narrow)
            } else {
                target.clamp(prev - narrow, prev + widen)
            }
        };
        // Whether stretch `k` of this course starts at its left edge, as the stitch order below runs it (and the
        // compiler's alternating flat direction, course 0 left to right): one stretch runs left to right on even
        // courses. Outer branches begin at their outer edges; interior branches alternate their first direction.
        let starts_left = |branch: usize| -> bool {
            if hem_join_course.is_some_and(|join| course < join) {
                course.is_multiple_of(2) == (branch == primary_hem_branch)
            } else if let Some(split) = split_course.filter(|&s| course >= s) {
                let since = course - split;
                if branch != branch_count - 1 && branch.is_multiple_of(2) {
                    since.is_multiple_of(2)
                } else {
                    !since.is_multiple_of(2)
                }
            } else {
                course.is_multiple_of(2)
            }
        };
        let prev = spans[i - 1].clone();
        let want = &desired[i];
        let row: Vec<(i32, i32)> = if hem_join_course == Some(course) {
            let id = primary_hem_branch;
            let left_start = starts_left(id);
            vec![(
                follow(
                    want[0].0,
                    prev[0].0,
                    true,
                    widen(id, left_start),
                    narrow_into(i, id),
                ),
                follow(
                    want[0].1,
                    prev[1].1,
                    false,
                    widen(id, !left_start),
                    narrow_into(i, id),
                ),
            )]
        } else if split_course == Some(course) {
            let (pl, pr) = prev[0];
            want.iter()
                .enumerate()
                .map(|(id, &(left, right))| {
                    (
                        if id == 0 {
                            follow(left, pl, true, widen(id, true), narrow_into(i, id))
                        } else {
                            left
                        },
                        if id + 1 == branch_count {
                            follow(right, pr, false, widen(id, true), narrow_into(i, id))
                        } else {
                            right
                        },
                    )
                })
                .collect()
        } else {
            want.iter()
                .enumerate()
                .map(|(k, &(tl, tr))| {
                    let id = branches[i][k];
                    let p = branches[i - 1]
                        .iter()
                        .position(|&b| b == id)
                        .expect("continued branch");
                    let (pl, pr) = prev[p];
                    let narrow = narrow_into(i, id);
                    let left_start = starts_left(id);
                    let (mut l, mut r) = (
                        follow(tl, pl, true, widen(id, left_start), narrow),
                        follow(tr, pr, false, widen(id, !left_start), narrow),
                    );
                    if split_course.is_some_and(|s| course > s) {
                        // Interior edges only retreat: no new loop may appear over a finished or held gap.
                        if id + 1 < branch_count {
                            r = r.min(pr);
                        }
                        if id > 0 {
                            l = l.max(pl);
                        }
                    }
                    if l > r {
                        let m = (l + r) / 2;
                        (l, r) = (m, m);
                    }
                    // A single stitch takes in the loops beyond both its edges: keep the stretch two stitches wide
                    // until both edges' loops fit on one hook with its own.
                    while l == r && (l - pl).max(0) + (pr - r).max(0) > narrow && (l > pl || r < pr)
                    {
                        if l > pl {
                            l -= 1;
                        } else {
                            r += 1;
                        }
                    }
                    (l, r)
                })
                .collect()
        };
        if row.windows(2).any(|pair| pair[0].1 + 1 >= pair[1].0) {
            return Err(bad(
                "a gap between independently carried branches closes to less than one stitch before their declared join",
            ));
        }
        if row.iter().any(|&(l, r)| r < l) {
            return Err(bad(format!("course {course} cannot keep each branch at least one stitch wide within its shaping limits"))
                .repair("draw a wider branch or use a finer gauge"));
        }
        spans.push(row);
    }
    // Rib courses 1..=rib knit spans[0..rib); a rib is knitted straight.
    if (1..spec.rib_hem_courses as usize).any(|c| spans[c] != spans[0] || wanted[c] != wanted[0]) {
        return Err(bad(format!(
            "the outline changes width within the rib ({} courses, {:.1} mm); a rib hem is knitted straight",
            spec.rib_hem_courses,
            f64::from(spec.rib_hem_courses) * course_h
        ))
        .repair("draw the bottom straight for the rib's height, or ask for no rib"));
    }
    // As the measured panel: the primary carrier ends the last whole course on the left when that course ran
    // leftwards (odd courses run right to left), and knits the shoulder on its side.
    let primary_on_left = split_course.is_some_and(|c| c.is_multiple_of(2));
    let primary_branch = if hem_join_course.is_some() {
        primary_hem_branch
    } else if primary_on_left {
        0
    } else {
        branch_count - 1
    };
    let mut unused_carriers = profile
        .carrier_ids
        .iter()
        .filter(|c| **c != spec.carrier_id);
    let branch_carriers: Vec<_> = (0..branch_count)
        .map(|id| {
            if id == primary_branch {
                spec.carrier_id.clone()
            } else {
                unused_carriers
                    .next()
                    .expect("validated carrier count")
                    .clone()
            }
        })
        .collect();
    let manual_gaps = branch_count > 2 || (manual_brother_ayab && split_course.is_some());

    // 3. The stitch graph, course by course.
    let est_loop_mm = 2.6 * pitch;
    let mut stitches: Vec<StitchNode> = Vec::new();
    let mut live: BTreeMap<i32, u32> = BTreeMap::new();
    let mut held: Vec<u32> = Vec::new();
    let (mut decreases, mut cast_ons) = (0u32, 0u32);
    let mut next_id = 0u32;
    let node = |id: u32,
                course: u32,
                wale: i32,
                bed: Bed,
                kind: LoopKind,
                parents: Vec<ParentRef>,
                carrier: &CarrierId| StitchNode {
        id,
        course,
        wale,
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
    };
    for (k, &(l0, r0)) in spans[0].iter().enumerate() {
        let carrier = if hem_join_course.is_some() {
            &branch_carriers[k]
        } else {
            &spec.carrier_id
        };
        for w in l0..=r0 {
            stitches.push(node(
                next_id,
                0,
                w,
                Bed::Front,
                LoopKind::CastOn,
                Vec::new(),
                carrier,
            ));
            live.insert(w, next_id);
            next_id += 1;
        }
    }
    // Course c knits spans[c - 1]; course 0 cast on spans[0].
    for c in 1..=formed {
        let i = (c - 1) as usize;
        let course_spans = &spans[i];
        let prev_spans = &spans[i.saturating_sub(1)];
        let is_rib = c <= spec.rib_hem_courses;
        let branched = split_course.is_some_and(|s| c >= s);
        let separate_hem = hem_join_course.is_some_and(|join| c < join);
        // The loops each knitted stitch takes in: its own, then (at a narrowing edge) the loops beyond it.
        let mut takes: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        if split_course == Some(c) {
            for pair in course_spans.windows(2) {
                held.extend(live.range(pair[0].1 + 1..pair[1].0).map(|(_, id)| *id));
            }
        }
        for (k, &(l, r)) in course_spans.iter().enumerate() {
            let id = branches[i][k];
            // At the split only the outer branches inherit outer edges; interior edges delimit gap loops.
            let (pl, pr) = if separate_hem {
                prev_spans[k]
            } else if hem_join_course == Some(c) {
                (prev_spans[0].0, prev_spans[1].1)
            } else if branched && split_course != Some(c) {
                let p = branches[i.saturating_sub(1)]
                    .iter()
                    .position(|&b| b == id)
                    .expect("continued branch");
                prev_spans[p]
            } else if branched {
                (
                    if k == 0 { prev_spans[0].0 } else { l },
                    if k + 1 == branch_count {
                        prev_spans[0].1
                    } else {
                        r
                    },
                )
            } else {
                prev_spans[0]
            };
            if l > pl {
                takes
                    .entry(l)
                    .or_default()
                    .extend(live.range(pl..l).rev().map(|(_, id)| *id));
            }
            if r < pr {
                takes
                    .entry(r)
                    .or_default()
                    .extend(live.range(r + 1..=pr).map(|(_, id)| *id));
            }
        }
        let mut order: Vec<(i32, usize)> = Vec::new();
        for (k, &(l, r)) in course_spans.iter().enumerate() {
            let mut wales: Vec<i32> = (l..=r).collect();
            // Match the compiler's declared initial directions, then alternate each carrier independently.
            let reverse = if separate_hem {
                c.is_multiple_of(2) != (branches[i][k] == primary_hem_branch)
            } else if branched {
                let since = c - split_course.unwrap_or(c);
                let id = branches[i][k];
                if id != branch_count - 1 && id.is_multiple_of(2) {
                    !since.is_multiple_of(2)
                } else {
                    since.is_multiple_of(2)
                }
            } else {
                !c.is_multiple_of(2)
            };
            if reverse {
                wales.reverse();
            }
            order.extend(wales.into_iter().map(|w| (w, k)));
        }
        let mut next_live: BTreeMap<i32, u32> = BTreeMap::new();
        let mut bind_chains: BTreeMap<String, u32> = BTreeMap::new();
        for &(w, k) in &order {
            let id = branches[i][k];
            let is_last = terminal_row(i, id);
            let carrier = if branched || separate_hem {
                &branch_carriers[id]
            } else {
                &spec.carrier_id
            };
            let bed = if is_rib && w.rem_euclid(2) == 1 {
                Bed::Back
            } else {
                Bed::Front
            };
            let mut ids: Vec<u32> = live.get(&w).copied().into_iter().collect();
            if let Some(extra) = takes.get(&w) {
                ids.extend(extra.iter().copied());
            }
            let kind = if is_last && !manual_brother_ayab {
                if let Some(&prev) = bind_chains.get(carrier.as_str()) {
                    ids.push(prev);
                }
                bind_chains.insert(carrier.as_str().to_string(), next_id);
                LoopKind::BindOff
            } else if ids.is_empty() {
                cast_ons += 1;
                LoopKind::CastOn
            } else if ids.len() >= 2 {
                decreases += 1;
                LoopKind::Decrease
            } else if bed == Bed::Back {
                LoopKind::Purl
            } else {
                LoopKind::Knit
            };
            if ids.len() > usize::from(profile.max_loops_per_hook) {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!(
                        "course {c} stacks {} loops on one hook; machine '{}' holds {}",
                        ids.len(),
                        profile.id,
                        profile.max_loops_per_hook
                    ),
                ));
            }
            let parents = ids
                .iter()
                .enumerate()
                .map(|(p, id)| ParentRef {
                    stitch_id: *id,
                    stack_pos: p as u8,
                })
                .collect();
            stitches.push(node(next_id, c, w, bed, kind, parents, carrier));
            // The compiler secures and drops the chain's terminal loop before a later source course. It must not
            // reappear as an ordinary live parent of the branch that keeps knitting.
            if !is_last {
                next_live.insert(w, next_id);
            }
            next_id += 1;
        }
        // Every loop of the previous course is continued, taken into a decrease, or held at the neckline's base.
        let consumed: BTreeSet<u32> = stitches
            .iter()
            .filter(|s| s.course == c)
            .flat_map(|s| s.parents.iter().map(|p| p.stitch_id))
            .collect();
        if let Some((w, _)) = live
            .iter()
            .find(|(_, id)| !consumed.contains(id) && !held.contains(id))
        {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!("course {c} would strand the loop on needle {w}"),
            ));
        }
        live = next_live;
    }

    // 4. The comparison with the outline.
    let mut rows = Vec::with_capacity(formed as usize);
    let (mut worst, mut worst_course, mut sum, mut edges) = (0.0f64, 1u32, 0.0f64, 0u32);
    let (mut inter, mut knitted_area) = (0.0f64, 0.0f64);
    let mut clipped = Vec::with_capacity(pts.len());
    let mut band = Vec::new();
    let mut cell = Vec::new();
    for (i, t) in targets.iter().enumerate() {
        let c = i as u32 + 1;
        let knitted: Vec<[f64; 2]> = spans[i]
            .iter()
            .map(|&(l, r)| [x0 + f64::from(l) * pitch, x0 + f64::from(r + 1) * pitch])
            .collect();
        let mut err = 0.0f64;
        // A stretch of the outline with no stitches (narrower than one stitch) is off by half its width.
        for g in t {
            if !knitted.iter().any(|k| g[1] > k[0] && g[0] < k[1]) {
                err = err.max((g[1] - g[0]) / 2.0);
                sum += (g[1] - g[0]) / 2.0;
                edges += 1;
            }
        }
        // Each knitted edge's distance to the drawn line: straight-line, so a knitted shoulder half a course too
        // high reads as the few millimetres it is, not as a long horizontal miss along the sloping line.
        let y = hem_y + (f64::from(c) - 0.5) * course_h;
        let mut ends: Vec<[f64; 2]> = knitted
            .iter()
            .flat_map(|k| [[k[0], y], [k[1], y]])
            .collect();
        for (k, span) in knitted.iter().enumerate() {
            if c == 1 || terminal_row(i, branches[i][k]) {
                // Check each branch's top, including a thumb that binds off before the main panel.
                let yy = if c == 1 {
                    hem_y
                } else {
                    hem_y + f64::from(c) * course_h
                };
                ends.extend([[span[0], yy], [span[1], yy]]);
            }
        }
        for p in ends {
            let e = distance_to_outline(&pts, p);
            err = err.max(e);
            sum += e;
            edges += 1;
        }
        // Integrate the whole course footprint. A midpoint slice misses sloped
        // edges and cannot account for the portion of a course beyond the top.
        let bottom = hem_y + f64::from(c - 1) * course_h;
        let top = hem_y + f64::from(c) * course_h;
        clip_at(&pts, &mut clipped, 1, bottom, true);
        clip_at(&clipped, &mut band, 1, top, false);
        for &[left, right] in &knitted {
            clip_at(&band, &mut clipped, 0, left, true);
            clip_at(&clipped, &mut cell, 0, right, false);
            inter += polygon_area(&cell);
            knitted_area += (right - left) * course_h;
        }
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
            "the knitted edge lands {worst:.1} mm from the outline at {:.1} mm above the hem (course {worst_course}); the tolerance is {tolerance:.1} mm. An edge moves at most {} stitches in per course, and out by {start_limit} where a course starts or {MAX_CAST_ON_AT_COURSE_END} where it ends ({:.1} mm a course).",
            row.y_mm,
            max_stack - 1,
            course_h
        ))
        .repair("draw that edge less steep, or knit at a finer gauge"));
    }
    let height_residual = f64::from(formed) * course_h - height;
    if height_residual < -(tolerance + course_h) {
        return Err(bad(format!(
            "the outline's top {:.1} mm is narrower than one stitch and would not be knitted; the tolerance is {tolerance:.1} mm",
            -height_residual
        ))
        .repair("draw features at least one stitch wide, or knit at a finer gauge"));
    }
    let max_wales = spans
        .iter()
        .flatten()
        .map(|&(l, r)| (r - l + 1) as u32)
        .max()
        .unwrap_or(0);
    let held_courses = if manual_gaps {
        0
    } else {
        split_course.map_or(0, |s| formed + 1 - s)
    };
    let union = polygon_area(&pts) + knitted_area - inter;
    let fidelity = OutlineFidelity {
        origin_x_mm: x0,
        hem_y_mm: hem_y,
        wale_pitch_mm: pitch,
        course_height_mm: course_h,
        formed_courses: formed,
        max_wales,
        max_narrow_per_course: (max_stack - 1) as u32,
        max_widen_per_course: MAX_CAST_ON_AT_COURSE_END as u32,
        max_widen_at_course_start: start_limit as u32,
        max_edge_error_mm: worst,
        mean_edge_error_mm: if edges > 0 {
            sum / f64::from(edges)
        } else {
            0.0
        },
        worst_course,
        height_residual_mm: height_residual,
        area_overlap: if union > 0.0 { inter / union } else { 0.0 },
        tolerance_mm: tolerance,
        decreases,
        cast_on_increases: cast_ons,
        held_loops: held.len() as u32,
        held_courses,
        rows,
    };

    // 5. Yarn runs, metadata and the document.
    let count_of = |carrier: &CarrierId| {
        stitches
            .iter()
            .filter(|s| s.carrier_ids[0] == *carrier)
            .count()
    };
    let last_of = |carrier: &CarrierId| {
        stitches
            .iter()
            .filter(|s| s.carrier_ids[0] == *carrier)
            .map(|s| s.course)
            .max()
            .unwrap_or(0)
    };
    let mut yarn_runs = vec![YarnRun {
        run_id: 0,
        carrier_id: spec.carrier_id.clone(),
        yarn_id: spec.yarn_id.clone(),
        start_course: 0,
        end_course: last_of(&spec.carrier_id),
        total_yarn_length_m: count_of(&spec.carrier_id) as f64 * est_loop_mm / 1000.0,
        cut_tail_mm: Some(15.0),
    }];
    let mut metadata = BTreeMap::new();
    metadata.insert(
        "pathway".to_string(),
        "outline_fully_fashioned_panel".to_string(),
    );
    if manual_brother_ayab {
        metadata.insert(
            "bind_off_mode".to_string(),
            "manual_flatbed_bind_off".to_string(),
        );
    }
    for (key, value) in [
        ("formed_course_count", formed.to_string()),
        ("source_stitch_count", stitches.len().to_string()),
        ("max_stitch_count", max_wales.to_string()),
        ("outline_max_edge_error_mm", format!("{worst:.2}")),
        (
            "outline_mean_edge_error_mm",
            format!("{:.2}", fidelity.mean_edge_error_mm),
        ),
        (
            "outline_area_overlap",
            format!("{:.4}", fidelity.area_overlap),
        ),
        ("outline_tolerance_mm", format!("{tolerance:.2}")),
        ("length_residual_mm", format!("{height_residual:+.2}")),
        ("decrease_count", decreases.to_string()),
        ("cast_on_increase_count", cast_ons.to_string()),
    ] {
        metadata.insert(key.to_string(), value);
    }
    if let Some(join) = hem_join_course {
        metadata.insert("hem_join_course".to_string(), join.to_string());
        metadata.insert(
            "hem_left_carrier".to_string(),
            branch_carriers[0].as_str().to_string(),
        );
        metadata.insert(
            "hem_right_carrier".to_string(),
            branch_carriers[1].as_str().to_string(),
        );
        let secondary = &branch_carriers[1 - primary_hem_branch];
        yarn_runs.push(YarnRun {
            run_id: yarn_runs.len() as u32,
            carrier_id: secondary.clone(),
            yarn_id: spec.yarn_id.clone(),
            start_course: 0,
            end_course: join - 1,
            total_yarn_length_m: count_of(secondary) as f64 * est_loop_mm / 1000.0,
            cut_tail_mm: Some(15.0),
        });
    }
    if let Some(split) = split_course {
        // The compiler's held-neck schedule (compile.rs ShoulderSchedule).
        let ids = held
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        metadata.insert("shoulder_start_course".to_string(), split.to_string());
        let left_carrier = &branch_carriers[0];
        let right_carrier = &branch_carriers[branch_count - 1];
        metadata.insert(
            "left_shoulder_carrier".to_string(),
            left_carrier.as_str().to_string(),
        );
        metadata.insert(
            "right_shoulder_carrier".to_string(),
            right_carrier.as_str().to_string(),
        );
        for (id, carrier) in branch_carriers.iter().enumerate() {
            let direction = if id != branch_count - 1 && id.is_multiple_of(2) {
                "plus"
            } else {
                "minus"
            };
            metadata.insert(
                format!("shoulder_initial_direction_{}", carrier.as_str()),
                direction.to_string(),
            );
        }
        metadata.insert("held_neck_stitch_ids".to_string(), ids.clone());
        if manual_gaps {
            if branch_count >= 3 {
                let carriers = branch_carriers
                    .iter()
                    .map(CarrierId::as_str)
                    .collect::<Vec<_>>()
                    .join(",");
                metadata.insert("upper_branch_carriers".to_string(), carriers);
            }
            metadata.insert(
                "held_gap_finishing".to_string(),
                "manual_before_branches".to_string(),
            );
            metadata.insert(
                "neckline_construction".to_string(),
                "manually_finished_gaps_separate_branch_carriers".to_string(),
            );
            metadata.insert(
                "completion".to_string(),
                "manual_gap_bind_off_before_branches".to_string(),
            );
            let branch_finish = if manual_brother_ayab {
                "require manual bind-off at their own tops"
            } else {
                "bind off at their own tops"
            };
            metadata.insert("manual_finishing".to_string(), format!(
                "At the explicit pause before course {split}, manually secure and bind off all {} gap loops (stitch IDs [{ids}]) before their hooks are released. The {branch_count} upper branches then use separate carriers and {branch_finish}; no automatic gap bind-off or physical-fit claim is made.",
                held.len(),
            ));
        } else {
            metadata.insert(
                "neckline_construction".to_string(),
                "center_loops_held_separate_shoulder_carriers".to_string(),
            );
            metadata.insert(
                "completion".to_string(),
                "manual_neckline_finishing".to_string(),
            );
            metadata.insert(
                "manual_finishing".to_string(),
                format!(
                    "The {} loops at the neckline's base (stitch IDs [{ids}]) stay on hold from course {split} for {held_courses} courses; finish the neckline by hand. The shoulders use carriers {}/{}.",
                    held.len(),
                    left_carrier.as_str(),
                    right_carrier.as_str()
                ),
            );
        }
        if branch_last_row.iter().any(|&i| i + 1 < wanted.len()) {
            metadata.insert(
                "left_branch_bind_off_course".to_string(),
                (branch_last_row[0] + 1).to_string(),
            );
            metadata.insert(
                "right_branch_bind_off_course".to_string(),
                (branch_last_row[branch_count - 1] + 1).to_string(),
            );
        }
        for carrier in branch_carriers.iter().filter(|c| **c != spec.carrier_id) {
            yarn_runs.push(YarnRun {
                run_id: yarn_runs.len() as u32,
                carrier_id: carrier.clone(),
                yarn_id: spec.yarn_id.clone(),
                start_course: split,
                end_course: last_of(carrier),
                total_yarn_length_m: count_of(carrier) as f64 * est_loop_mm / 1000.0,
                cut_tail_mm: Some(15.0),
            });
        }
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
    Ok(OutlineDraft {
        doc,
        fidelity,
        texture_report: None,
    })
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

    /// A child's front bodice as a pattern piece draws it (mm, y up): straight hem, sides out to the chest, curved
    /// armholes, sloped shoulders and a scoop neckline `neck_depth` deep.
    fn bodice(neck_depth: f64) -> Vec<[f64; 2]> {
        let mut right: Vec<[f64; 2]> = vec![[130.0, 0.0], [150.0, 180.0]];
        for i in 1..=12 {
            let t = f64::from(i) / 12.0 * std::f64::consts::FRAC_PI_2;
            right.push([
                150.0 - 30.0 * (1.0 - (1.0 - t.sin()).powi(2)),
                180.0 + 110.0 * t.sin().powf(0.7),
            ]);
        }
        right.push([60.0, 305.0]);
        let mut pts: Vec<[f64; 2]> = right.clone();
        for i in 0..=16 {
            let t = f64::from(i) / 16.0 * std::f64::consts::PI;
            pts.push([60.0 * t.cos(), 305.0 - neck_depth * t.sin()]);
        }
        pts.extend(right.iter().rev().map(|p| [-p[0], p[1]]));
        pts
    }

    fn consumed_exactly_once_or_held(d: &OutlineDraft) {
        let mut seen = BTreeSet::new();
        for s in &d.doc.stitches {
            for p in &s.parents {
                assert!(
                    seen.insert(p.stitch_id),
                    "loop {} consumed twice",
                    p.stitch_id
                );
            }
        }
        let last = d.doc.stitches.iter().map(|s| s.course).max().unwrap();
        let mut terminal_bind_offs = BTreeMap::new();
        for stitch in &d.doc.stitches {
            if stitch.kind == LoopKind::BindOff {
                terminal_bind_offs.insert(&stitch.carrier_ids[0], stitch.id);
            }
        }
        let held: BTreeSet<u32> = d
            .doc
            .metadata
            .get("held_neck_stitch_ids")
            .map(|v| v.split(',').map(|x| x.parse().unwrap()).collect())
            .unwrap_or_default();
        for s in &d.doc.stitches {
            assert!(
                s.course == last
                    || seen.contains(&s.id)
                    || held.contains(&s.id)
                    || terminal_bind_offs.get(&s.carrier_ids[0]) == Some(&s.id),
                "stitch {} (course {}) is stranded",
                s.id,
                s.course
            );
        }
    }

    fn upper_branches(heights: &[f64], base: f64) -> Vec<[f64; 2]> {
        let width = heights.len() as f64 * 60.0 - 20.0;
        let mut outline = vec![[0.0, 0.0], [width, 0.0]];
        for (id, &top) in heights.iter().enumerate().rev() {
            let left = id as f64 * 60.0;
            outline.extend([[left + 40.0, top], [left, top]]);
            if id > 0 {
                outline.extend([[left, base], [left - 20.0, base]]);
            }
        }
        outline
    }

    fn divided_hem(join_height: f64) -> Vec<[f64; 2]> {
        vec![
            [-70.0, 0.0],
            [-20.0, 0.0],
            [-20.0, join_height],
            [20.0, join_height],
            [20.0, 0.0],
            [90.0, 0.0],
            [90.0, 200.0],
            [-70.0, 200.0],
        ]
    }

    #[test]
    fn divided_hems_keep_both_lower_sections_and_join_each_loop_once() {
        let profile = MachineProfile::hand_knit(4.0);
        let mut g = gauge(&profile);
        g.wales_per_100mm = 10.0;
        g.courses_per_100mm = 10.0;
        for join_height in [70.0, 80.0] {
            for mirror in [1.0, -1.0] {
                let outline = divided_hem(join_height)
                    .into_iter()
                    .map(|[x, y]| [mirror * x, y])
                    .collect();
                let mut panel = spec(outline, 0);
                panel.wearer_age_class = WearerAgeClass::InfantUnder3;
                let draft = draft_outline_panel(&panel, &g, &profile).unwrap();
                assert_eq!(
                    draft.doc,
                    draft_outline_panel(&panel, &g, &profile).unwrap().doc
                );
                consumed_exactly_once_or_held(&draft);
                let join = join_height as u32 / 10 + 1;
                assert_eq!(draft.doc.metadata["hem_join_course"], join.to_string());
                assert_eq!(
                    draft.fidelity.hem_y_mm, 0.0,
                    "neither lower section may be skipped"
                );
                assert!(
                    draft.fidelity.rows[..join as usize - 1]
                        .iter()
                        .all(|row| row.knitted_mm.len() == 2)
                );
                assert!(
                    draft.fidelity.rows[join as usize - 1..]
                        .iter()
                        .all(|row| row.knitted_mm.len() == 1)
                );
                assert!(draft.fidelity.max_edge_error_mm < 1e-12);
                assert!((draft.fidelity.area_overlap - 1.0).abs() < 1e-12);
                assert_eq!(draft.fidelity.held_loops, 0);
                assert_eq!(draft.fidelity.held_courses, 0);
                let joining: Vec<_> = draft
                    .doc
                    .stitches
                    .iter()
                    .filter(|s| s.course == join)
                    .collect();
                assert_eq!(
                    joining
                        .iter()
                        .filter(|s| s.kind == LoopKind::CastOn)
                        .count(),
                    4
                );
                assert!(
                    joining
                        .iter()
                        .filter(|s| s.kind == LoopKind::CastOn)
                        .all(|s| s.parents.is_empty())
                );
                assert!(
                    draft
                        .doc
                        .stitches
                        .iter()
                        .filter(|s| s.course >= join)
                        .all(|s| s.carrier_ids == [panel.carrier_id.clone()])
                );
                let secondary = draft
                    .doc
                    .yarn_runs
                    .iter()
                    .find(|run| run.carrier_id != panel.carrier_id)
                    .unwrap();
                assert_eq!(
                    (secondary.start_course, secondary.end_course),
                    (0, join - 1)
                );
                let bundle = crate::knit::compile_knit_doc(&draft.doc, &profile, None, None, None)
                    .unwrap_or_else(|r| panic!("join {join}, mirror {mirror}: {r}"));
                assert_eq!(bundle.vm_report.max_float_mm, 0.0);
                bundle.cert.verify_integrity().unwrap();
            }
        }
    }

    #[test]
    fn divided_hems_refuse_rib_missing_carriers_and_a_later_split() {
        let mut profile = MachineProfile::hand_knit(4.0);
        let g = gauge(&profile);
        let refusal = draft_outline_panel(&spec(divided_hem(70.0), 2), &g, &profile).unwrap_err();
        assert!(
            refusal.message.contains("front-bed stockinette"),
            "{refusal}"
        );
        let mut split_again = divided_hem(70.0);
        split_again.splice(
            7..7,
            [[20.0, 200.0], [20.0, 140.0], [-20.0, 140.0], [-20.0, 200.0]],
        );
        let refusal = draft_outline_panel(&spec(split_again, 0), &g, &profile).unwrap_err();
        assert!(refusal.message.contains("later splits"), "{refusal}");
        profile.carrier_ids.truncate(1);
        let refusal = draft_outline_panel(&spec(divided_hem(70.0), 0), &g, &profile).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MachineStateInfeasible);
        assert!(
            refusal.message.contains("two independent yarn carriers"),
            "{refusal}"
        );
    }

    #[test]
    fn three_and_five_branches_finish_gaps_before_independent_bind_offs() {
        use crate::knit::KnitSwatchQualification;
        use crate::knit::ir::KnitoutOp;
        use crate::materials::{Evidence, Source};

        for profile in [
            MachineProfile::hand_knit(4.0),
            MachineProfile::kniterate_7e(),
        ] {
            let mut g = gauge(&profile);
            g.wales_per_100mm = 10.0;
            g.courses_per_100mm = 10.0;
            g.relaxed_after_wash = true;
            // Synthetic admission data exercises the actual Kniterate branch path; this is not a physical swatch.
            let qualification = KnitSwatchQualification {
                id: "synthetic-outline-branches".to_string(),
                material_sha256: "synthetic-outline-material".to_string(),
                machine_sha256: profile.canonical_sha256().unwrap(),
                yarn_lot_id: "synthetic-outline-lot".to_string(),
                was_washed_and_blocked: true,
                wales_per_100mm: g.wales_per_100mm,
                courses_per_100mm: g.courses_per_100mm,
                thickness_mm: 1.0,
                cam_stitch_setting: 7.0,
                wick_dispersion_mm: None,
                shrinkage_axial_pct: None,
                yarn_intake_drift_eps: Some(0.0),
                yarn_intake_drift_sigma_eta: Some(0.01),
                evidence: Evidence::Measured,
                source: Source {
                    reference: "test:synthetic-outline-branches".to_string(),
                    accessed_on: "2026-12-02".to_string(),
                    note: "Synthetic admission fixture only; no physical machine experiment."
                        .to_string(),
                },
                method: "synthetic test values".to_string(),
                conditioning: BTreeMap::new(),
                allow_estimates: false,
            };
            for heights in [
                &[150.0, 250.0, 200.0][..],
                &[180.0, 200.0, 250.0, 220.0, 160.0][..],
            ] {
                for base in [70.0, 80.0] {
                    for mirror in [1.0, -1.0] {
                        let outline = upper_branches(heights, base)
                            .into_iter()
                            .map(|[x, y]| [mirror * x, y])
                            .collect();
                        let panel = spec(outline, 0);
                        let d = draft_outline_panel(&panel, &g, &profile).unwrap();
                        assert_eq!(
                            d.doc,
                            draft_outline_panel(&panel, &g, &profile).unwrap().doc,
                            "deterministic branch identities"
                        );
                        consumed_exactly_once_or_held(&d);
                        assert!(d.fidelity.max_edge_error_mm < 1e-12);
                        assert!((d.fidelity.area_overlap - 1.0).abs() < 1e-12);
                        assert_eq!(d.fidelity.held_loops, 2 * (heights.len() - 1) as u32);
                        assert_eq!(d.fidelity.held_courses, 0);
                        assert_eq!(
                            d.doc.metadata["held_gap_finishing"],
                            "manual_before_branches"
                        );
                        let carriers: Vec<_> =
                            d.doc.metadata["upper_branch_carriers"].split(',').collect();
                        assert_eq!(carriers.len(), heights.len());
                        assert_eq!(d.doc.yarn_runs.len(), heights.len());
                        for (id, carrier) in carriers.iter().enumerate() {
                            let top = heights[if mirror > 0.0 {
                                id
                            } else {
                                heights.len() - 1 - id
                            }] as u32
                                / 10;
                            let run = d
                                .doc
                                .yarn_runs
                                .iter()
                                .find(|run| run.carrier_id.as_str() == *carrier)
                                .unwrap();
                            assert_eq!(run.end_course, top);
                            assert!(
                                d.doc
                                    .stitches
                                    .iter()
                                    .filter(|stitch| stitch.course == top
                                        && stitch.carrier_ids[0].as_str() == *carrier)
                                    .all(|stitch| stitch.kind == LoopKind::BindOff)
                            );
                        }
                        let compiled = crate::knit::compile_knit_doc(
                            &d.doc,
                            &profile,
                            Some(&qualification),
                            Some("synthetic-outline-material"),
                            None,
                        )
                        .unwrap_or_else(|r| {
                            panic!(
                                "{} / {} branches / base {base} / mirror {mirror}: {r}",
                                profile.id,
                                heights.len()
                            )
                        });
                        assert_eq!(compiled.vm_report.max_float_mm, 0.0);
                        compiled.cert.verify_integrity().unwrap();
                        let pause = compiled.program.ops.iter().position(|op| matches!(op,
                            KnitoutOp::Pause { note: Some(note) } if note.contains("gap loops") && note.contains("stitch IDs")
                        )).expect("manual finishing is an executable operator pause");
                        let dropped = compiled.program.ops[pause + 1..]
                            .iter()
                            .take_while(|op| {
                                matches!(
                                    op,
                                    KnitoutOp::Drop { .. } | KnitoutOp::AddRollerAdvance { .. }
                                )
                            })
                            .filter(|op| matches!(op, KnitoutOp::Drop { .. }))
                            .count();
                        assert_eq!(
                            dropped, d.fidelity.held_loops as usize,
                            "every declared gap hook is released only after the pause"
                        );
                        assert!(
                            compiled
                                .cert
                                .limitations
                                .iter()
                                .any(|note| note.contains("manual securing")
                                    && note.contains("not an automatic gap bind-off"))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn painted_body_preserves_manual_gaps_and_independent_upper_branches() {
        use crate::knit::{StitchTexture, TextureZone, apply_stitch_texture};

        let profile = MachineProfile::hand_knit(4.0);
        let mut g = gauge(&profile);
        g.wales_per_100mm = 10.0;
        g.courses_per_100mm = 10.0;
        let draft = draft_outline_panel(
            &spec(upper_branches(&[150.0, 250.0, 200.0], 80.0), 0),
            &g,
            &profile,
        )
        .unwrap();
        let texture = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("6".to_string()),
            secondary_yarn_id: "synthetic-outline-contrast".to_string(),
            motif_rows: vec![".#".to_string(), "#.".to_string()],
            tile_wales: true,
            tile_courses: true,
            trap_long_floats: true,
            max_float_stitches: None,
        };
        let zone = TextureZone {
            end_course: Some(8),
            ..TextureZone::default()
        };
        let textured = apply_stitch_texture(&draft.doc, &texture, &zone, &profile).unwrap();
        assert!(
            !textured.doc.passes.is_empty(),
            "exercise the explicit pass compiler path"
        );
        assert_eq!(
            textured.doc.metadata["held_gap_finishing"],
            "manual_before_branches"
        );
        assert_eq!(
            textured.doc.metadata["held_neck_stitch_ids"],
            draft.doc.metadata["held_neck_stitch_ids"]
        );
        assert_eq!(
            textured
                .doc
                .stitches
                .iter()
                .filter(|stitch| stitch.course >= 9)
                .collect::<Vec<_>>(),
            draft
                .doc
                .stitches
                .iter()
                .filter(|stitch| stitch.course >= 9)
                .collect::<Vec<_>>()
        );
        let bundle =
            crate::knit::compile_knit_doc(&textured.doc, &profile, None, None, None).unwrap();
        assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
        bundle.cert.verify_integrity().unwrap();
        let mut wrong_direction = textured.doc.clone();
        let key = format!(
            "shoulder_initial_direction_{}",
            wrong_direction.metadata["upper_branch_carriers"]
                .split(',')
                .next()
                .unwrap()
        );
        wrong_direction.metadata.insert(key, "minus".to_string());
        assert!(
            wrong_direction.validate().is_err(),
            "branch direction metadata must agree with the actual passes"
        );
        let mut missing_schedule = textured.doc.clone();
        missing_schedule.metadata.remove("upper_branch_carriers");
        let refusal = missing_schedule.validate().unwrap_err();
        assert!(
            refusal.message.contains("a new pass must reverse"),
            "generic carrier changes retain the original pass gate: {refusal}"
        );
        let mut wrong_carrier = textured.doc;
        let branch = wrong_carrier
            .stitches
            .iter_mut()
            .find(|stitch| stitch.course == 9)
            .unwrap();
        branch.carrier_ids[0] = CarrierId("6".to_string());
        assert!(
            wrong_carrier.validate().is_err(),
            "colourwork carrier cannot acquire a branch through explicit passes"
        );
    }

    #[test]
    fn multiple_branches_refuse_missing_carriers_new_splits_and_forged_gap_schedules() {
        let mut profile = MachineProfile::hand_knit(4.0);
        let mut g = gauge(&profile);
        g.wales_per_100mm = 10.0;
        g.courses_per_100mm = 10.0;
        let panel = spec(upper_branches(&[150.0, 250.0, 200.0], 80.0), 0);
        let d = draft_outline_panel(&panel, &g, &profile).unwrap();
        for field in ["held_gap_finishing", "held_neck_stitch_ids"] {
            let mut malformed = d.doc.clone();
            malformed.metadata.remove(field);
            assert!(
                crate::knit::compile_knit_doc(&malformed, &profile, None, None, None).is_err(),
                "missing {field}"
            );
        }
        let mut forged = d.doc.clone();
        forged
            .metadata
            .insert("upper_branch_carriers".to_string(), "1,1,2".to_string());
        assert!(crate::knit::compile_knit_doc(&forged, &profile, None, None, None).is_err());
        let mut forged = d.doc.clone();
        let mut held: Vec<_> = forged.metadata["held_neck_stitch_ids"]
            .split(',')
            .map(str::to_string)
            .collect();
        held.remove(0);
        forged
            .metadata
            .insert("held_neck_stitch_ids".to_string(), held.join(","));
        assert!(
            crate::knit::compile_knit_doc(&forged, &profile, None, None, None).is_err(),
            "metadata must not hide an unconsumed loop"
        );
        profile.carrier_ids.truncate(2);
        let refusal = draft_outline_panel(&panel, &g, &profile).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MachineStateInfeasible);
        assert!(refusal.message.contains("3 upper branches"));

        let mut divided = panel.clone();
        for point in &mut divided.outline_mm {
            point[1] = 250.0 - point[1];
        }
        assert!(
            draft_outline_panel(&divided, &g, &MachineProfile::hand_knit(4.0)).is_err(),
            "divided hems require separate cast-ons and joins"
        );
        let mut resplit = panel;
        for point in &mut resplit.outline_mm {
            if point[1] == 80.0 && point[0] < 80.0 {
                point[1] = 120.0;
            }
        }
        let refusal =
            draft_outline_panel(&resplit, &g, &MachineProfile::hand_knit(4.0)).unwrap_err();
        assert!(refusal.message.contains("splits again"), "{refusal}");
    }

    #[test]
    fn showcase_crowns_draft_upright_and_compile_with_manual_gaps() {
        let profile = MachineProfile::kniterate_7e();
        let hand = MachineProfile::hand_knit(4.0);
        for right in [
            vec![
                [150.0, 0.0],
                [150.0, 120.0],
                [140.0, 220.0],
                [77.0, 130.0],
                [16.0, 240.0],
            ],
            vec![
                [125.0, 0.0],
                [125.0, 145.0],
                [109.0, 200.0],
                [70.0, 110.0],
                [16.0, 203.0],
                [0.0, 220.0],
            ],
        ] {
            let mut outline = right.clone();
            outline.extend(
                right
                    .iter()
                    .rev()
                    .filter(|point| point[0] != 0.0)
                    .map(|point| [-point[0], point[1]]),
            );
            let draft = draft_outline_panel(&spec(outline, 0), &gauge(&profile), &profile).unwrap();
            assert!(draft.fidelity.max_edge_error_mm <= draft.fidelity.tolerance_mm);
            assert!(
                draft.fidelity.area_overlap >= 0.95,
                "{}",
                draft.fidelity.area_overlap
            );
            assert_eq!(
                draft.doc.metadata["upper_branch_carriers"]
                    .split(',')
                    .count(),
                3
            );
            consumed_exactly_once_or_held(&draft);
            let bundle =
                crate::knit::compile_knit_doc(&draft.doc, &hand, None, None, None).unwrap();
            assert!(bundle.vm_report.max_float_mm <= hand.child_float_cap_mm);
        }
    }

    #[test]
    fn unequal_branches_bind_off_independently_on_both_sides_and_course_parities() {
        let profile = MachineProfile::hand_knit(4.0);
        let mut g = gauge(&profile);
        g.wales_per_100mm = 10.0;
        g.courses_per_100mm = 10.0;
        for gap_y in [70.0, 80.0, 140.0] {
            for mirror in [1.0, -1.0] {
                let outline = vec![
                    [-60.0, 0.0],
                    [60.0, 0.0],
                    [60.0, 150.0],
                    [20.0, 150.0],
                    [20.0, gap_y],
                    [-20.0, gap_y],
                    [-20.0, 250.0],
                    [-60.0, 250.0],
                ]
                .into_iter()
                .map(|[x, y]| [mirror * x, y])
                .collect();
                let d = draft_outline_panel(&spec(outline, 0), &g, &profile).unwrap();
                consumed_exactly_once_or_held(&d);
                assert!(d.fidelity.max_edge_error_mm < 1e-12);
                assert!((d.fidelity.area_overlap - 1.0).abs() < 1e-12);
                assert_eq!(d.fidelity.rows[14].knitted_mm.len(), 2);
                assert_eq!(d.fidelity.rows[15].knitted_mm.len(), 1);
                let short_side = if mirror > 0.0 { "right" } else { "left" };
                let carrier = &d.doc.metadata[&format!("{short_side}_shoulder_carrier")];
                let branch: Vec<_> = d
                    .doc
                    .stitches
                    .iter()
                    .filter(|s| s.carrier_ids[0].as_str() == carrier)
                    .collect();
                assert_eq!(branch.iter().map(|s| s.course).max(), Some(15));
                assert!(
                    branch
                        .iter()
                        .filter(|s| s.course == 15)
                        .all(|s| s.kind == LoopKind::BindOff)
                );
                let run = d
                    .doc
                    .yarn_runs
                    .iter()
                    .find(|r| r.carrier_id.as_str() == carrier)
                    .unwrap();
                assert_eq!(run.end_course, 15);
                let compiled =
                    crate::knit::compile_knit_doc(&d.doc, &profile, None, None, None).unwrap();
                assert_eq!(compiled.vm_report.max_float_mm, 0.0);
                compiled.cert.verify_integrity().unwrap();
            }
        }
    }

    #[test]
    fn early_branch_finishing_supports_two_manual_ayab_shoulders_and_refuses_three() {
        use crate::knit::ir::KnitoutOp;

        let profile = MachineProfile::brother_kh930_ayab();
        let outline = vec![
            [-60.0, 0.0],
            [60.0, 0.0],
            [60.0, 150.0],
            [20.0, 150.0],
            [20.0, 70.0],
            [-20.0, 70.0],
            [-20.0, 250.0],
            [-60.0, 250.0],
        ];
        let mut panel = spec(outline, 0);
        panel.carrier_id = profile.carrier_ids[0].clone();
        let drafted = draft_outline_panel(&panel, &gauge(&profile), &profile).unwrap();
        let mut compile_profile = profile.clone();
        compile_profile.requires_calibration_swatch = false;
        let compiled =
            crate::knit::compile_knit_doc(&drafted.doc, &compile_profile, None, None, None)
                .unwrap();
        assert!(
            compiled.program.ops.iter().any(|op| matches!(
                op,
                KnitoutOp::Pause { note: Some(note) } if note.contains("early-finished shoulder")
            )),
            "2-branch asymmetric manual AYAB must emit explicit early-finished shoulder bind-off pause"
        );
        compiled.cert.verify_integrity().unwrap();

        let mut three_carrier_ayab = profile.clone();
        three_carrier_ayab
            .carrier_ids
            .push(CarrierId("C".to_string()));
        let mut g3 = gauge(&three_carrier_ayab);
        g3.wales_per_100mm = 10.0;
        g3.courses_per_100mm = 10.0;
        let mut p3 = spec(upper_branches(&[160.0, 240.0, 200.0], 80.0), 0);
        p3.carrier_id = three_carrier_ayab.carrier_ids[0].clone();
        let refusal = draft_outline_panel(&p3, &g3, &three_carrier_ayab).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MachineStateInfeasible);
        assert!(
            refusal
                .to_string()
                .contains("independently scheduled bind-off"),
            "{refusal}"
        );
    }

    #[test]
    fn a_rectangle_knits_to_within_half_a_stitch() {
        let prof = MachineProfile::kniterate_7e();
        let d = draft_outline_panel(
            &spec(
                vec![[0.0, 0.0], [200.0, 0.0], [200.0, 300.0], [0.0, 300.0]],
                6,
            ),
            &gauge(&prof),
            &prof,
        )
        .unwrap();
        assert!(
            d.fidelity.max_edge_error_mm <= d.fidelity.wale_pitch_mm / 2.0 + 1e-9,
            "{}",
            d.fidelity.max_edge_error_mm
        );
        assert!(
            d.fidelity.area_overlap > 0.97,
            "{}",
            d.fidelity.area_overlap
        );
        assert_eq!(
            d.fidelity.decreases + d.fidelity.cast_on_increases + d.fidelity.held_loops,
            0
        );
        consumed_exactly_once_or_held(&d);
    }

    #[test]
    fn widening_and_narrowing_follow_the_edges() {
        let prof = MachineProfile::kniterate_7e();
        // A narrow hem widening to the chest (the measured panel refused it), and the reverse.
        for outline in [
            vec![[-80.0, 0.0], [80.0, 0.0], [220.0, 300.0], [-220.0, 300.0]],
            vec![[-210.0, 0.0], [210.0, 0.0], [100.0, 400.0], [-100.0, 400.0]],
        ] {
            let d = draft_outline_panel(&spec(outline, 0), &gauge(&prof), &prof).unwrap();
            assert!(
                d.fidelity.max_edge_error_mm <= d.fidelity.wale_pitch_mm / 2.0 + 1e-9,
                "{}",
                d.fidelity.max_edge_error_mm
            );
            assert!(d.fidelity.decreases + d.fidelity.cast_on_increases > 20);
            consumed_exactly_once_or_held(&d);
            crate::knit::compile_knit_doc(
                &d.doc,
                &MachineProfile::hand_knit(4.0),
                None,
                None,
                None,
            )
            .map(|_| ())
            .unwrap_or_else(|r| panic!("{r}"));
        }
    }

    #[test]
    fn a_bodice_with_armholes_neckline_and_shoulder_slope_follows_its_outline_and_compiles() {
        let hand = MachineProfile::hand_knit(4.0);
        let d = draft_outline_panel(&spec(bodice(55.0), 0), &gauge(&hand), &hand)
            .unwrap_or_else(|r| panic!("{r}"));
        let f = &d.fidelity;
        assert!(
            f.max_edge_error_mm <= f.tolerance_mm,
            "max edge error {}",
            f.max_edge_error_mm
        );
        assert!(f.area_overlap > 0.95, "overlap {}", f.area_overlap);
        assert!(f.held_loops > 0 && f.decreases > 0);
        assert_eq!(d.doc.yarn_runs.len(), 2, "two shoulders, two carriers");
        let top = f.rows.last().unwrap();
        assert_eq!(top.knitted_mm.len(), 2);
        assert!(
            top.knitted_mm[1][0] - top.knitted_mm[0][1] > 100.0,
            "neck gap {:?}",
            top.knitted_mm
        );
        consumed_exactly_once_or_held(&d);
        crate::knit::compile_knit_doc(&d.doc, &hand, None, None, None)
            .map(|_| ())
            .unwrap_or_else(|r| panic!("{r}"));
        // On the Kniterate (three loops a hook, so two stitches in per course) the steep shoulder may lag past the
        // tolerance: then it is refused, saying how far; drafted, its neckline holds longer than the take-down roller
        // allows, which the Kniterate compiler refuses.
        let kn = MachineProfile::kniterate_7e();
        match draft_outline_panel(&spec(bodice(55.0), 6), &gauge(&kn), &kn) {
            Ok(dk) => assert!(dk.fidelity.held_courses > kn.max_roller_imbalance_courses),
            Err(r) => assert!(r.to_string().contains("from the outline"), "{r}"),
        }
    }

    /// A closed curve sampled at `n` points, radius `r(θ)` about the origin (mm).
    fn polar(n: usize, r: impl Fn(f64) -> f64) -> Vec<[f64; 2]> {
        (0..n)
            .map(|i| {
                let t = i as f64 / n as f64 * std::f64::consts::TAU;
                [r(t) * t.cos(), r(t) * t.sin()]
            })
            .collect()
    }

    fn rotate(pts: &[[f64; 2]], quarter_turns: u32) -> Vec<[f64; 2]> {
        pts.iter()
            .map(|&[x, y]| match quarter_turns % 4 {
                0 => [x, y],
                1 => [-y, x],
                2 => [-x, -y],
                _ => [y, -x],
            })
            .collect()
    }

    /// Shapes a visitor might draw by hand, each tried at four orientations: which knit, how close, and why the others
    /// are refused. Also a regression: the round shapes, the heart, the house and the cat head must knit upright.
    #[test]
    fn hand_drawn_corpus_outcomes() {
        let prof = MachineProfile::kniterate_7e();
        let g = gauge(&prof);
        let pi = std::f64::consts::PI;
        let heart: Vec<[f64; 2]> = (0..96)
            .map(|i| {
                let t = i as f64 / 96.0 * std::f64::consts::TAU;
                [
                    6.0 * 16.0 * t.sin().powi(3),
                    6.0 * (13.0 * t.cos()
                        - 5.0 * (2.0 * t).cos()
                        - 2.0 * (3.0 * t).cos()
                        - (4.0 * t).cos()),
                ]
            })
            .collect();
        let star = polar(10, |t| {
            if ((t / (pi / 5.0)).round() as i64) % 2 == 0 {
                110.0
            } else {
                45.0
            }
        });
        let star = rotate(&star, 1);
        let corpus: Vec<(&str, Vec<[f64; 2]>)> = vec![
            ("circle", polar(64, |_| 100.0)),
            (
                "ellipse",
                polar(64, |t| {
                    1.0 / ((t.cos() / 120.0).powi(2) + (t.sin() / 70.0).powi(2)).sqrt()
                }),
            ),
            (
                "wobbly circle",
                polar(90, |t| {
                    100.0 + 2.5 * (7.0 * t).sin() + 1.5 * (13.0 * t).cos()
                }),
            ),
            (
                "blob",
                polar(72, |t| {
                    100.0 + 18.0 * (3.0 * t).sin() + 10.0 * (5.0 * t).cos()
                }),
            ),
            ("heart", heart),
            (
                "house",
                vec![
                    [-90.0, 0.0],
                    [90.0, 0.0],
                    [90.0, 120.0],
                    [0.0, 200.0],
                    [-90.0, 120.0],
                ],
            ),
            ("cat head", {
                // Two pointed ears over the lower arc of a circle (radius 90 mm), from the left ear's foot round the
                // chin to the right ear's foot.
                let mut cat = vec![
                    [86.0, 30.0],
                    [80.0, 120.0],
                    [30.0, 75.0],
                    [-30.0, 75.0],
                    [-80.0, 120.0],
                    [-86.0, 30.0],
                ];
                let (a0, a1) = (pi - 0.34, 2.0 * pi + 0.34);
                cat.extend((1..40).map(|i| {
                    let a = a0 + (a1 - a0) * f64::from(i) / 40.0;
                    [90.0 * a.cos(), 90.0 * a.sin()]
                }));
                cat
            }),
            (
                "mitten",
                vec![
                    [-50.0, 0.0],
                    [50.0, 0.0],
                    [50.0, 80.0],
                    [90.0, 110.0],
                    [100.0, 150.0],
                    [80.0, 160.0],
                    [55.0, 130.0],
                    [55.0, 200.0],
                    [0.0, 230.0],
                    [-55.0, 200.0],
                ],
            ),
            (
                "crown",
                vec![
                    [0.0, 0.0],
                    [300.0, 0.0],
                    [300.0, 200.0],
                    [260.0, 200.0],
                    [240.0, 120.0],
                    [170.0, 120.0],
                    [160.0, 200.0],
                    [130.0, 200.0],
                    [120.0, 120.0],
                    [60.0, 120.0],
                    [40.0, 200.0],
                    [0.0, 200.0],
                ],
            ),
            ("five-point star", star),
            (
                "fish",
                vec![
                    [120.0, 0.0],
                    [80.0, 40.0],
                    [0.0, 60.0],
                    [-80.0, 30.0],
                    [-120.0, 10.0],
                    [-150.0, 40.0],
                    [-150.0, -40.0],
                    [-120.0, -10.0],
                    [-80.0, -30.0],
                    [0.0, -60.0],
                    [80.0, -40.0],
                ],
            ),
            (
                "fir tree",
                vec![
                    [-20.0, 0.0],
                    [20.0, 0.0],
                    [20.0, 30.0],
                    [100.0, 30.0],
                    [40.0, 90.0],
                    [80.0, 90.0],
                    [25.0, 150.0],
                    [55.0, 150.0],
                    [0.0, 220.0],
                    [-55.0, 150.0],
                    [-25.0, 150.0],
                    [-80.0, 90.0],
                    [-40.0, 90.0],
                    [-100.0, 30.0],
                    [-20.0, 30.0],
                ],
            ),
        ];
        let (mut knitted_upright, mut knitted_some_way) = (Vec::new(), Vec::new());
        // Every knitted shape must also compile and pass the hand-knitting machine model (as the page runs it), its
        // floats within the child cap: the drafter's cast-on rules are judged by the compiler and the model.
        let hand = MachineProfile::hand_knit(4.0);
        for (name, pts) in &corpus {
            let mut line = format!("{name:>16}:");
            for q in 0..4 {
                let outcome = match draft_outline_panel(&spec(rotate(pts, q), 0), &g, &prof) {
                    Ok(d) => {
                        consumed_exactly_once_or_held(&d);
                        let bundle = crate::knit::compile_knit_doc(&d.doc, &hand, None, None, None)
                            .unwrap_or_else(|r| panic!("{name} at {}°: compiles: {r}", q * 90));
                        assert!(
                            bundle.vm_report.max_float_mm <= hand.child_float_cap_mm,
                            "{name} at {}°: float {}",
                            q * 90,
                            bundle.vm_report.max_float_mm
                        );
                        if *name == "heart" && q == 2 {
                            assert!(
                                d.doc.metadata.contains_key("hem_join_course"),
                                "{name} needs both lower sections"
                            );
                            assert!(
                                d.fidelity.area_overlap >= 0.95,
                                "{name}: overlap {}",
                                d.fidelity.area_overlap
                            );
                            assert!(d.fidelity.max_edge_error_mm <= d.fidelity.tolerance_mm);
                        }
                        if q == 0 {
                            knitted_upright.push(*name);
                        }
                        knitted_some_way.push(*name);
                        format!(
                            " [{}° knit, {:.1} mm, {:.1}%, float {:.1}]",
                            q * 90,
                            d.fidelity.max_edge_error_mm,
                            d.fidelity.area_overlap * 100.0,
                            bundle.vm_report.max_float_mm
                        )
                    }
                    Err(r) => {
                        assert!(
                            !(*name == "heart" && q == 2),
                            "the upside-down heart must knit in its supplied orientation: {r}"
                        );
                        let m = r.to_string();
                        let why = if m.contains("crosses itself") {
                            "crossing"
                        } else if m.contains("separate stretches") {
                            "3+ stretches"
                        } else if m.contains("two stretches to one") {
                            "a side ends early"
                        } else if m.contains("from the outline") {
                            "lags past tolerance"
                        } else if m.contains("hem") {
                            "hem"
                        } else {
                            "other"
                        };
                        format!(" [{}° refused: {why}]", q * 90)
                    }
                };
                line.push_str(&outcome);
            }
            println!("{line}");
        }
        // Measured 2026-12-01 (before pointed hems were trimmed the heart knitted only on its side). With cast-ons of up
        // to 12 stitches where a course ends (no float) the fir tree's tiers knit upright, and the blob and the star at
        // some turn. Independent branch bind-offs also knit the mitten's shorter thumb; divided hems knit the heart
        // upside down without skipping its lower sections. Sharper star arms still face the same shaping limits.
        for must in [
            "circle", "ellipse", "house", "cat head", "heart", "fir tree", "mitten", "crown",
        ] {
            assert!(
                knitted_upright.contains(&must),
                "{must} should knit upright; knitted: {knitted_upright:?}"
            );
        }
        for must in ["wobbly circle", "blob", "five-point star", "fish"] {
            assert!(
                knitted_some_way.contains(&must),
                "{must} should knit at some quarter-turn"
            );
        }
    }

    #[test]
    fn area_overlap_counts_unmatched_height_in_either_direction() {
        let profile = MachineProfile::kniterate_7e();
        let mut g = gauge(&profile);
        g.wales_per_100mm = 10.0;
        g.courses_per_100mm = 10.0;
        // Both heights round to four courses. The true areas differ even
        // though every sampled mid-course slice is identical.
        for height in [38.0_f64, 42.0] {
            let panel = spec(
                vec![[0.0, 0.0], [40.0, 0.0], [40.0, height], [0.0, height]],
                0,
            );
            let draft = draft_outline_panel(&panel, &g, &profile).unwrap();
            let expected = height.min(40.0) / height.max(40.0);
            assert!((draft.fidelity.area_overlap - expected).abs() < 1e-12);
        }
    }

    #[test]
    fn clipping_a_neckline_band_counts_both_shoulders_in_either_winding() {
        let mut neckline = vec![
            [0.0, 0.0],
            [50.0, 0.0],
            [50.0, 50.0],
            [40.0, 50.0],
            [40.0, 10.0],
            [20.0, 10.0],
            [20.0, 50.0],
            [0.0, 50.0],
        ];
        for _ in 0..2 {
            let mut bottom = Vec::new();
            let mut band = Vec::new();
            clip_at(&neckline, &mut bottom, 1, 25.0, true);
            clip_at(&bottom, &mut band, 1, 35.0, false);
            assert_eq!(polygon_area(&band), 300.0);
            neckline.reverse();
        }
    }

    #[test]
    fn refuses_touching_and_retraced_outlines_and_oversized_rib() {
        let rectangle = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
        for tip in [[20.0, 0.0], [0.0, 0.0]] {
            let outline = [rectangle[0], rectangle[1], rectangle[2], tip, rectangle[3]];
            assert!(clean_outline(&outline).is_err());
        }
        let profile = MachineProfile::kniterate_7e();
        assert!(
            draft_outline_panel(
                &spec(rectangle.to_vec(), u32::MAX),
                &gauge(&profile),
                &profile
            )
            .is_err()
        );
    }

    #[test]
    fn refuses_rather_than_clamps() {
        let prof = MachineProfile::kniterate_7e();
        let g = gauge(&prof);
        let bow = vec![[0.0, 0.0], [100.0, 100.0], [100.0, 0.0], [0.0, 100.0]];
        assert!(
            draft_outline_panel(&spec(bow, 0), &g, &prof).is_err(),
            "crossing"
        );
        let spike = vec![
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 100.0],
            [52.0, 100.0],
            [51.0, 160.0],
            [50.0, 100.0],
            [0.0, 100.0],
        ];
        assert!(
            draft_outline_panel(&spec(spike, 0), &g, &prof).is_err(),
            "spike"
        );
        let flare = vec![[-80.0, 0.0], [80.0, 0.0], [220.0, 300.0], [-220.0, 300.0]];
        assert!(
            draft_outline_panel(&spec(flare, 8), &g, &prof).is_err(),
            "rib width change"
        );
        // A T whose sleeves widen 120 mm at the underarm knits as a kimono front does: the sleeves cast on over a few
        // courses, most at the edge each course ends at (no float), and the result compiles with its floats in cap.
        let tee = |reach: f64| {
            vec![
                [-60.0, 0.0],
                [60.0, 0.0],
                [60.0, 150.0],
                [reach, 150.0],
                [reach, 250.0],
                [-reach, 250.0],
                [-reach, 150.0],
                [-60.0, 150.0],
            ]
        };
        let d =
            draft_outline_panel(&spec(tee(180.0), 0), &g, &prof).unwrap_or_else(|r| panic!("{r}"));
        assert!(
            d.fidelity.cast_on_increases >= 2 * 24,
            "cast-ons {}",
            d.fidelity.cast_on_increases
        );
        let hand = MachineProfile::hand_knit(4.0);
        let bundle = crate::knit::compile_knit_doc(&d.doc, &hand, None, None, None)
            .unwrap_or_else(|r| panic!("{r}"));
        assert!(
            bundle.vm_report.max_float_mm <= hand.child_float_cap_mm,
            "float {}",
            bundle.vm_report.max_float_mm
        );
        // Sleeves reaching 260 mm past the body take more courses to cast on than the tolerance allows: refused, not
        // drawn narrower.
        let err = draft_outline_panel(&spec(tee(320.0), 0), &g, &prof).unwrap_err();
        assert!(err.to_string().contains("from the outline"), "{err}");
    }

    #[test]
    fn cast_ons_float_only_where_a_course_starts() {
        // The yarn waits at the edge a course starts from; casting on k stitches there floats it past k - 1 needles.
        // At the preview gauge (4.5 mm a stitch) the 12 mm child cap admits a 2-needle float: 3 cast-ons.
        let prof = MachineProfile::kniterate_7e();
        assert_eq!(
            cast_on_at_course_start(&prof, gauge(&prof).blocked_wale_pitch_mm()),
            3
        );
        let coarse = MachineProfile {
            child_float_cap_mm: 4.0,
            ..prof.clone()
        };
        assert_eq!(
            cast_on_at_course_start(&coarse, 4.5),
            1,
            "a float cap under one stitch still allows one cast-on: no float"
        );
    }

    #[test]
    fn split_shoulder_colourwork_trims_to_even_courses_and_refuses_zero_unsplit_room() {
        let prof = MachineProfile::kniterate_7e();
        let g = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        // Split starts at y=20 mm -> course 6 (5 unsplit courses 1..=5).
        let shallow_neck = vec![
            [-50.0, 0.0],
            [50.0, 0.0],
            [50.0, 80.0],
            [15.0, 80.0],
            [15.0, 20.0],
            [-15.0, 20.0],
            [-15.0, 80.0],
            [-50.0, 80.0],
        ];
        let fi = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("6".to_string()),
            secondary_yarn_id: "merino-contrast".to_string(),
            motif_rows: vec!["#.".to_string(), ".#".to_string()],
            tile_wales: true,
            tile_courses: true,
            max_float_stitches: None,
            trap_long_floats: true,
        };
        // 1 unsplit course (course 5) cannot complete a 2-course Fair Isle return pass.
        let err = draft_outline_panel_with_texture(
            &spec(shallow_neck.clone(), 4),
            &g,
            &prof,
            Some(&fi),
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("no unsplit body courses"), "{err}");

        // Explicit start_course at the neckline split (course 6) with omitted end_course refuses cleanly.
        let stripes = StitchTexture::HorizontalStripes {
            secondary_carrier: CarrierId("6".to_string()),
            secondary_yarn_id: "merino-contrast".to_string(),
            primary_courses: 2,
            secondary_courses: 2,
        };
        let split_start_zone = TextureZone {
            start_course: Some(6),
            ..TextureZone::default()
        };
        let err_stripes = draft_outline_panel_with_texture(
            &spec(shallow_neck.clone(), 4),
            &g,
            &prof,
            Some(&stripes),
            Some(&split_start_zone),
        )
        .unwrap_err();
        assert_eq!(err_stripes.code, RefusalCode::MachineStateInfeasible);
        assert!(
            err_stripes.message.contains("no unsplit body courses"),
            "{err_stripes}"
        );

        // 3 unsplit courses (3..=5) trims Fair Isle to even courses 3..=4 and reports it truthfully.
        let ok =
            draft_outline_panel_with_texture(&spec(shallow_neck, 2), &g, &prof, Some(&fi), None)
                .unwrap();
        let report = ok.texture_report.as_ref().unwrap();
        assert!(
            report
                .notes
                .iter()
                .any(|note| note.contains("courses 3..=4")),
            "expected trimmed Fair Isle scope note courses 3..=4, got {:?}",
            report.notes
        );
        let last_contrast = ok
            .doc
            .stitches
            .iter()
            .filter(|st| st.yarn_id == "merino-contrast")
            .map(|st| st.course)
            .max()
            .unwrap();
        assert_eq!(last_contrast, 4);
    }

    #[test]
    fn default_fair_isle_before_split_counts_actual_two_color_courses_with_plain_rows_and_pointed_hem()
     {
        // 1) A 4-row Nordic border (1 leading plain row + 2 Fair Isle rows + 1 trailing plain row,
        //    giving 2-course plain spacing between every 2-course Fair Isle band) tests both failure
        //    modes of naive raw-span parity checking:
        //    - split = 8 (raw span 1..=7 = 7 odd, actual two-color [2,3,6,7] = 4 even):
        //      must keep 7 instead of chopping course 7 and creating an odd 3-course run.
        //    - split = 11 (raw span 1..=10 = 10 even, actual two-color [2,3,6,7,10] = 5 odd):
        //      must trim to 7 ([2,3,6,7] = 4 even) instead of leaving course 10 stranded.
        let nordic_rows = vec![
            "........".to_string(),
            ".#.#.#.#".to_string(),
            "#.#.#.#.".to_string(),
            "........".to_string(),
        ];
        for (y_split, expected_split, expected_two_color) in [
            (28.0, 8u32, BTreeSet::from([2u32, 3, 6, 7])),
            (40.0, 11u32, BTreeSet::from([2u32, 3, 6, 7])),
        ] {
            let y_top = y_split + 12.0;
            let split_rect = vec![
                [-50.0, 0.0],
                [50.0, 0.0],
                [50.0, y_top],
                [15.0, y_top],
                [15.0, y_split],
                [-15.0, y_split],
                [-15.0, y_top],
                [-50.0, y_top],
            ];
            for (profile, secondary) in [
                (MachineProfile::kniterate_7e(), "6"),
                (MachineProfile::brother_kh930_ayab(), "B"),
            ] {
                let g = GaugeSpec {
                    wales_per_100mm: 20.0,
                    courses_per_100mm: 25.0,
                    needle_pitch_mm: profile.needle_pitch_mm,
                    yarn_tex: Some(200.0),
                    thickness_mm: Some(2.0),
                    relaxed_after_wash: true,
                };
                let mut panel = spec(split_rect.clone(), 0);
                panel.carrier_id = profile.carrier_ids[0].clone();
                let fi = StitchTexture::StrandedFairIsle {
                    secondary_carrier: CarrierId(secondary.to_string()),
                    secondary_yarn_id: "merino-contrast".to_string(),
                    motif_rows: nordic_rows.clone(),
                    tile_wales: true,
                    tile_courses: true,
                    max_float_stitches: None,
                    trap_long_floats: true,
                };
                let drafted =
                    draft_outline_panel_with_texture(&panel, &g, &profile, Some(&fi), None)
                        .unwrap_or_else(|e| {
                            panic!("profile {} y_split={y_split} failed: {e}", profile.id)
                        });
                let split: u32 = drafted.doc.metadata["shoulder_start_course"]
                    .parse()
                    .unwrap();
                assert_eq!(split, expected_split);
                let two_color_courses: BTreeSet<u32> = drafted
                    .doc
                    .stitches
                    .iter()
                    .filter(|st| st.course < split && st.yarn_id == "merino-contrast")
                    .map(|st| st.course)
                    .collect();
                assert_eq!(
                    two_color_courses, expected_two_color,
                    "profile {} split={split} must select actual even two-color courses",
                    profile.id
                );
                let mut compile_profile = profile.clone();
                compile_profile.requires_calibration_swatch = false;
                crate::knit::compile_knit_doc(&drafted.doc, &compile_profile, None, None, None)
                    .unwrap_or_else(|e| {
                        panic!(
                            "profile {} split={split} failed to compile: {e}",
                            profile.id
                        )
                    });
            }
        }

        // 2) Pointed-bottom heart outline whose narrowest bottom course(s) have no secondary
        //    column hit: raw course span parity disagrees with actual two-color count, yet
        //    counting real two-color courses compiles cleanly on both V-bed and AYAB.
        for (profile, secondary, cleft_y) in [
            (MachineProfile::kniterate_7e(), "6", 165.0),
            (MachineProfile::brother_kh930_ayab(), "B", 145.0),
        ] {
            let heart = vec![
                [0.0, 0.0],
                [75.0, 95.0],
                [75.0, 145.0],
                [45.0, 175.0],
                [18.0, 175.0],
                [0.0, cleft_y],
                [-18.0, 175.0],
                [-45.0, 175.0],
                [-75.0, 145.0],
                [-75.0, 95.0],
            ];
            let g = gauge(&profile);
            let mut panel = spec(heart, 0);
            panel.carrier_id = profile.carrier_ids[0].clone();
            let fi = StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId(secondary.to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#.......".to_string(), "#.......".to_string()],
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats: true,
            };
            let drafted =
                draft_outline_panel_with_texture(&panel, &g, &profile, Some(&fi), None).unwrap();
            let split: u32 = drafted.doc.metadata["shoulder_start_course"]
                .parse()
                .unwrap();
            let two_color_count = drafted
                .doc
                .stitches
                .iter()
                .filter(|st| st.course < split && st.yarn_id == "merino-contrast")
                .map(|st| st.course)
                .collect::<BTreeSet<_>>()
                .len();
            assert!(two_color_count >= 2 && two_color_count.is_multiple_of(2));
            let mut compile_profile = profile.clone();
            compile_profile.requires_calibration_swatch = false;
            crate::knit::compile_knit_doc(&drafted.doc, &compile_profile, None, None, None)
                .unwrap_or_else(|e| panic!("heart on {} failed to compile: {e}", profile.id));
        }
    }

    #[test]
    fn svg_cubic_and_quadratic_commands_follow_relative_and_smooth_semantics() {
        let cubic = parse_svg_outline_path("M0 0C0 20 20 20 20 0 20 -20 40 -20 40 0Z").unwrap();
        assert_eq!(
            cubic,
            parse_svg_outline_path("M0 0C0 20 20 20 20 0S40 -20 40 0Z").unwrap()
        );
        assert_eq!(
            cubic,
            parse_svg_outline_path("m0 0c0 20 20 20 20 0s20 -20 20 0z").unwrap()
        );
        assert_eq!(
            cubic,
            parse_svg_outline_path("m0 0c0 20 20 20 20 0,0 -20 20 -20 20 0z").unwrap()
        );
        // Zero coordinates must not serialize as signed -0.0 after the y-down -> y-up flip.
        assert!(cubic[0][0].is_sign_positive() && cubic[0][1].is_sign_positive());

        let quadratic = parse_svg_outline_path("M0 0Q10 20 20 0 30 -20 40 0Z").unwrap();
        assert_eq!(
            quadratic,
            parse_svg_outline_path("M0 0Q10 20 20 0T40 0Z").unwrap()
        );
        assert_eq!(
            quadratic,
            parse_svg_outline_path("m0 0q10 20 20 0t20 0z").unwrap()
        );
        assert_eq!(
            quadratic,
            parse_svg_outline_path("m0 0q10 20 20 0,10 -20 20 0z").unwrap()
        );
    }

    #[test]
    fn svg_smooth_controls_reset_after_different_command_kinds() {
        for (smooth, explicit) in [
            (
                "M0 0Q10 20 20 0S30 20 40 0Z",
                "M0 0Q10 20 20 0C20 0 30 20 40 0Z",
            ),
            (
                "M0 0C0 20 20 20 20 0T40 0Z",
                "M0 0C0 20 20 20 20 0Q20 0 40 0Z",
            ),
            ("M0 0Q10 20 20 0H25T40 0Z", "M0 0Q10 20 20 0H25Q25 0 40 0Z"),
            (
                "M0 0C0 20 20 20 20 0V5S30 20 40 0Z",
                "M0 0C0 20 20 20 20 0V5C20 5 30 20 40 0Z",
            ),
        ] {
            assert_eq!(
                parse_svg_outline_path(smooth).unwrap(),
                parse_svg_outline_path(explicit).unwrap()
            );
        }
    }

    #[test]
    fn svg_subdivision_bounds_error_on_analytic_curves_and_keeps_collinear_turns() {
        let quadratic = parse_svg_outline_path("M0 0Q50 100 100 0Z").unwrap();
        let cubic = parse_svg_outline_path("M0 0C0 100 100 100 100 0Z").unwrap();
        assert!(quadratic.len() > 4 && cubic.len() > 4);
        for i in 0..=1_000 {
            let t = f64::from(i) / 1_000.0;
            let q = [100.0 * t, -200.0 * t * (1.0 - t)];
            let c = [100.0 * t * t * (3.0 - 2.0 * t), -300.0 * t * (1.0 - t)];
            for (curve, point) in [(&quadratic, q), (&cubic, c)] {
                let distance = curve
                    .windows(2)
                    .map(|edge| segment_distance_squared(point, edge[0], edge[1]))
                    .fold(f64::INFINITY, f64::min)
                    .sqrt();
                assert!(
                    distance <= SVG_OUTLINE_FLATNESS_MM + 1e-10,
                    "distance={distance}"
                );
            }
        }
        let turn = parse_svg_outline_path("M0 0C100 0 100 0 10 0Z").unwrap();
        assert!(
            turn.iter().any(|p| p[0] > 70.0),
            "collinear overshoot must survive flattening"
        );
    }

    #[test]
    fn svg_malformed_and_unbounded_curves_refuse_instead_of_returning_partial_paths() {
        for data in [
            "M0 0C1 2 3 4Z",
            "M0 0Q1,,2 3 4Z",
            "M0 0T1Z",
            "M0 0S1 2 3Z",
            "M0 0C1e309 0 0 1 1 1Z",
            "M0 0Q1e81 0 1 1Z",
            "M0 0A1 1 0 0 0 2 2Z",
            "M0 0Q1 2 3 4ZM5 6Z",
        ] {
            assert_eq!(
                parse_svg_outline_path(data).unwrap_err().code,
                RefusalCode::InvalidDocument,
                "{data}"
            );
        }
        for data in ["M0 0C0 1e8 1e8 1e8 1e8 0Z", "M0 0C1e80 0 0 1e80 1 1Z"] {
            assert_eq!(
                parse_svg_outline_path(data).unwrap_err().code,
                RefusalCode::BudgetExceeded
            );
        }
    }
}
