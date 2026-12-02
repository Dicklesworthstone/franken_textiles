//! Draft a flat knit panel and draw its course-by-course fidelity at the supplied gauge.

use std::fmt::Write as _;
use std::path::Path;

use ftx_core::intersection::EXACT_PREDICATE_MAX_COORD;
use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::knit::{
    GaugeSpec, OutlineFidelity, OutlinePanelSpec, StitchTexture, TextureZone,
    draft_outline_panel_with_texture,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Args, bad_input, known_options, no_extra_positional, parse_machine, preflight_new_output,
    required, reserve_output, write_file,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    machine: String,
    gauge: GaugeSpec,
    panel: OutlinePanelSpec,
    #[serde(default)]
    texture: Option<StitchTexture>,
    #[serde(default)]
    texture_zone: Option<TextureZone>,
}

const SVG_FLATNESS_MM: f64 = 0.1;
const MAX_SVG_POINTS: usize = 2_000;
const MAX_SVG_SUBDIVISION_DEPTH: u32 = 32;

pub(super) fn cmd_knit_outline(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "knit outline", &["svg-path", "out"])?;
    no_extra_positional(
        args,
        3,
        "ftx knit outline REQUEST.json [--svg-path PATH_DATA.txt] --out NEW_DIR",
    )?;
    let out = Path::new(required(args, "out")?);
    preflight_new_output(out, "knit outline")?;
    let input =
        crate::read_regular_bounded(Path::new(&args.positional[2]), 1 << 20, "outline request")?;
    let decode = |err: serde_json::Error| bad_input(format!("outline request: {err}"));
    let request: Request = if let Some(path) = args.options.get("svg-path") {
        let mut request: Value = serde_json::from_slice(&input).map_err(decode)?;
        let panel = request
            .get_mut("panel")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| bad_input("outline request requires a panel object"))?;
        if panel.contains_key("outline_mm") {
            return Err(bad_input(
                "supply geometry once: either panel.outline_mm or --svg-path",
            ));
        }
        let bytes = crate::read_regular_bounded(Path::new(path), 1 << 20, "SVG path data")?;
        let data = std::str::from_utf8(&bytes).map_err(|e| bad_input(format!("SVG path: {e}")))?;
        panel.insert("outline_mm".into(), json!(path_points(data)?));
        serde_json::from_value(request).map_err(decode)?
    } else {
        serde_json::from_slice(&input).map_err(decode)?
    };
    let profile = parse_machine(&request.machine)?;
    let draft = draft_outline_panel_with_texture(
        &request.panel,
        &request.gauge,
        &profile,
        request.texture.as_ref(),
        request.texture_zone.as_ref(),
    )?;
    let report = &draft.fidelity;
    let pattern = serde_json::to_vec(&draft.doc).map_err(decode)?;
    let fidelity = serde_json::to_vec_pretty(report).map_err(decode)?;
    let texture_report = draft
        .texture_report
        .as_ref()
        .map(serde_json::to_vec_pretty)
        .transpose()
        .map_err(decode)?;
    let overlay = overlay_svg(&request.panel.outline_mm, report);
    let mut files = vec!["pattern.knit.json", "fidelity.json", "overlay.svg"];
    if texture_report.is_some() {
        files.push("texture_report.json");
    }
    let mut result = json!({
        "doc_sha256": draft.doc.canonical_sha256()?,
        "stitch_count": draft.doc.stitches.len(),
        "machine": profile.id,
        "max_edge_error_mm": report.max_edge_error_mm,
        "worst_course": report.worst_course,
        "area_overlap": report.area_overlap,
        "svg_flattening_max_error_mm": args.options.contains_key("svg-path").then_some(SVG_FLATNESS_MM),
        "out_dir": out,
        "files": files,
        "fit_claimed": false,
        "hardware_execution_authorized": false,
    });
    if let Some(report) = &draft.texture_report {
        result["texture_report"] = serde_json::to_value(report).map_err(decode)?;
    }
    reserve_output(out, "knit outline")?;
    write_file(out, "pattern.knit.json", &pattern)?;
    write_file(out, "overlay.svg", overlay.as_bytes())?;
    write_file(out, "fidelity.json", &fidelity)?;
    if let Some(report) = texture_report {
        write_file(out, "texture_report.json", &report)?;
    }
    let summary = format!(
        "Drafted {} courses. Worst edge error {:.3} mm at course {}. Wrote {}",
        report.formed_courses,
        report.max_edge_error_mm,
        report.worst_course,
        out.display()
    );
    Ok((result, 0, summary))
}

// One closed SVG path in millimetres. Smooth controls and relative coordinates
// follow SVG 2 §9.3. Convert y down to pattern y up only when appending a vertex.
fn path_points(mut input: &str) -> Result<Vec<[f64; 2]>, Refusal> {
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
            .ok_or_else(|| bad_input("SVG path must end with Z"))?;
        let explicit = byte.is_ascii_alphabetic();
        if explicit {
            command = byte;
            input = &input[1..];
        }
        let op = command.to_ascii_uppercase();
        if points.is_empty() && op != b'M' {
            return Err(bad_input("SVG path must start with M or m"));
        }
        if op == b'Z' {
            if input.trim().is_empty() {
                return Ok(points);
            }
            return Err(bad_input("SVG path must have one closed subpath"));
        }
        if op == b'M' && !points.is_empty() {
            return Err(bad_input("SVG path must contain a single move"));
        }
        let count = match op {
            b'M' | b'L' | b'T' => 2,
            b'H' | b'V' => 1,
            b'Q' | b'S' => 4,
            b'C' => 6,
            _ => {
                return Err(bad_input(
                    "SVG path accepts M, L, H, V, C, S, Q, T and Z; convert elliptical arcs to curves or millimetre vertices first",
                ));
            }
        };
        let mut values = [0.0; 6];
        for (i, value) in values[..count].iter_mut().enumerate() {
            *value = path_number(&mut input, i != 0 || !explicit)?;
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
            check_path_point([
                coordinate(0, values[index]),
                coordinate(1, values[index + 1]),
            ])
        };
        let previous_cubic = cubic_control.take();
        let previous_quadratic = quadratic_control.take();
        cursor = match op {
            b'M' | b'L' | b'H' | b'V' => {
                let end = match op {
                    b'H' => check_path_point([coordinate(0, values[0]), cursor[1]])?,
                    b'V' => check_path_point([cursor[0], coordinate(1, values[0])])?,
                    _ => point(0)?,
                };
                append_path_point(&mut points, end)?;
                end
            }
            b'C' | b'S' => {
                let (first, second, end) = if op == b'C' {
                    (point(0)?, point(2)?, point(4)?)
                } else {
                    (
                        reflect_control(cursor, previous_cubic)?,
                        point(0)?,
                        point(2)?,
                    )
                };
                flatten_curve(&mut points, [cursor, first, second, end], 0)?;
                cubic_control = Some(second);
                end
            }
            _ => {
                let (control, end) = if op == b'Q' {
                    (point(0)?, point(2)?)
                } else {
                    (reflect_control(cursor, previous_quadratic)?, point(0)?)
                };
                flatten_curve(&mut points, [cursor, control, end], 0)?;
                quadratic_control = Some(control);
                end
            }
        };
        if op == b'M' {
            command = if command == b'M' { b'L' } else { b'l' };
        }
    }
}

fn check_path_point(point: [f64; 2]) -> Result<[f64; 2], Refusal> {
    if point.iter().any(|n| !n.is_finite()) {
        return Err(bad_input("SVG path coordinate must be finite"));
    }
    if point.iter().any(|n| n.abs() > EXACT_PREDICATE_MAX_COORD) {
        return Err(bad_input(
            "SVG path coordinate exceeds the geometry coordinate range",
        ));
    }
    Ok(point)
}

fn reflect_control(cursor: [f64; 2], previous: Option<[f64; 2]>) -> Result<[f64; 2], Refusal> {
    let prior = previous.unwrap_or(cursor);
    check_path_point([2.0 * cursor[0] - prior[0], 2.0 * cursor[1] - prior[1]])
}

fn append_path_point(points: &mut Vec<[f64; 2]>, point: [f64; 2]) -> Result<(), Refusal> {
    if points.len() >= MAX_SVG_POINTS {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "SVG outline exceeds 2000 vertices after curve subdivision",
        ));
    }
    points.push([point[0], -point[1]]);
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

// The Bézier lies in its control hull. If every control lies within a 0.1 mm
// capsule of the finite chord, so does the whole curve. Distance to the finite
// segment also catches collinear overshoots, which a supporting-line test misses.
fn flatten_curve<const N: usize>(
    points: &mut Vec<[f64; 2]>,
    controls: [[f64; 2]; N],
    depth: u32,
) -> Result<(), Refusal> {
    if controls[1..N - 1].iter().all(|&p| {
        segment_distance_squared(p, controls[0], controls[N - 1])
            <= SVG_FLATNESS_MM * SVG_FLATNESS_MM
    }) {
        return append_path_point(points, controls[N - 1]);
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
    flatten_curve(points, left, depth + 1)?;
    flatten_curve(points, right, depth + 1)
}

fn path_number(input: &mut &str, comma_allowed: bool) -> Result<f64, Refusal> {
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
        .map_err(|_| bad_input("expected a coordinate in SVG path"))?;
    *input = &s[i..];
    Ok(n)
}

fn overlay_svg(points: &[[f64; 2]], f: &OutlineFidelity) -> String {
    let (pitch, h) = (f.wale_pitch_mm, f.course_height_mm);
    let pad = pitch.max(h);
    let knitted_x = f
        .rows
        .iter()
        .flat_map(|row| row.knitted_mm.iter().flatten())
        .copied();
    let x_lo = points
        .iter()
        .map(|p| p[0])
        .chain(knitted_x.clone())
        .fold(f64::INFINITY, f64::min)
        - pad;
    let x_hi = points
        .iter()
        .map(|p| p[0])
        .chain(knitted_x)
        .fold(f64::NEG_INFINITY, f64::max)
        + pad;
    let y_bottom = points.iter().map(|p| p[1]).fold(f.hem_y_mm, f64::min) - pad;
    let y_top = points
        .iter()
        .map(|p| p[1])
        .fold(f64::NEG_INFINITY, f64::max)
        .max(f.hem_y_mm + f64::from(f.formed_courses) * h)
        + pad;
    let width = x_hi - x_lo;
    let height = y_top - y_bottom;
    let line = pitch.min(h) * 0.18;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x_lo} {} {width} {height}">
<title>Outline fidelity at blocked gauge</title>
<desc>Each blue cell is one knitted stitch. The dashed line is the target outline. Orange marks course {}, the worst edge error ({:.3} mm).</desc>
<defs><pattern id="wale" patternUnits="userSpaceOnUse" x="{}" y="{}" width="{pitch}" height="{h}"><rect width="{pitch}" height="{h}" fill="#97cddd"/><path d="M0 0 H{pitch} M0 0 V{h}" stroke="#327486" stroke-width="{line}"/></pattern></defs>
"##,
        -y_top, f.worst_course, f.max_edge_error_mm, f.origin_x_mm, -f.hem_y_mm
    );
    for row in &f.rows {
        let y = -(f.hem_y_mm + row.y_mm + h / 2.0);
        for &[l, r] in &row.knitted_mm {
            writeln!(
                svg,
                r#"<rect x="{l}" y="{y}" width="{}" height="{h}" fill="url(#wale)"/>"#,
                r - l
            )
            .unwrap();
            if row.course == f.worst_course {
                writeln!(svg, r##"<path data-worst-course="{}" d="M{l} {} H{r}" stroke="#b74210" stroke-width="{}"/>"##, row.course, y + h / 2.0, 3.0 * line).unwrap();
            }
        }
    }
    svg.push_str(r#"<polygon id="target" points=""#);
    for &[x, y] in points {
        write!(svg, "{x},{} ", -y).unwrap();
    }
    writeln!(
        svg,
        r##"" fill="none" stroke="#20242b" stroke-width="{}" stroke-dasharray="{} {}"/></svg>"##,
        line * 2.0,
        pitch,
        pitch / 2.0
    )
    .unwrap();
    svg
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_pattern::knit::draft_outline_panel;

    #[test]
    fn overlay_includes_the_original_tip_below_a_skipped_hem() {
        let request: Request = serde_json::from_value(json!({
            "machine": "hand-knit",
            "gauge": {
                "wales_per_100mm": 10,
                "courses_per_100mm": 10,
                "needle_pitch_mm": 4,
                "yarn_tex": 200,
                "relaxed_after_wash": false,
            },
            "panel": {
                "name": "synthetic-pointed-hem",
                "wearer_age_class": "adult",
                "yarn_id": "synthetic-yarn",
                "carrier_id": "1",
                "rib_hem_courses": 0,
                "cam_setting": 7,
                "outline_mm": [[0, 0], [20, 100], [20, 140], [-20, 140], [-20, 100]],
            },
        }))
        .unwrap();
        let draft = draft_outline_panel(
            &request.panel,
            &request.gauge,
            &parse_machine(&request.machine).unwrap(),
        )
        .unwrap();
        let f = &draft.fidelity;
        assert!(f.hem_y_mm > f.wale_pitch_mm);
        let svg = overlay_svg(&request.panel.outline_mm, f);
        let view_box: Vec<f64> = svg
            .split("viewBox=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        let contains = |x: f64, y: f64| {
            assert!(x > view_box[0] && x < view_box[0] + view_box[2]);
            assert!(-y > view_box[1] && -y < view_box[1] + view_box[3]);
        };
        for &[x, y] in &request.panel.outline_mm {
            contains(x, y);
        }
        for row in &f.rows {
            let y = f.hem_y_mm + row.y_mm;
            for &[left, right] in &row.knitted_mm {
                contains(left, y - f.course_height_mm / 2.0);
                contains(right, y + f.course_height_mm / 2.0);
            }
        }
    }

    #[test]
    fn cubic_and_quadratic_commands_follow_relative_and_smooth_semantics() {
        let cubic = path_points("M0 0C0 20 20 20 20 0 20 -20 40 -20 40 0Z").unwrap();
        assert_eq!(
            cubic,
            path_points("M0 0C0 20 20 20 20 0S40 -20 40 0Z").unwrap()
        );
        assert_eq!(
            cubic,
            path_points("m0 0c0 20 20 20 20 0s20 -20 20 0z").unwrap()
        );
        assert_eq!(
            cubic,
            path_points("m0 0c0 20 20 20 20 0,0 -20 20 -20 20 0z").unwrap()
        );

        let quadratic = path_points("M0 0Q10 20 20 0 30 -20 40 0Z").unwrap();
        assert_eq!(quadratic, path_points("M0 0Q10 20 20 0T40 0Z").unwrap());
        assert_eq!(quadratic, path_points("m0 0q10 20 20 0t20 0z").unwrap());
        assert_eq!(
            quadratic,
            path_points("m0 0q10 20 20 0,10 -20 20 0z").unwrap()
        );
    }

    #[test]
    fn smooth_controls_reset_after_different_command_kinds() {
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
            assert_eq!(path_points(smooth).unwrap(), path_points(explicit).unwrap());
        }
    }

    #[test]
    fn subdivision_bounds_error_on_analytic_curves_and_keeps_collinear_turns() {
        let quadratic = path_points("M0 0Q50 100 100 0Z").unwrap();
        let cubic = path_points("M0 0C0 100 100 100 100 0Z").unwrap();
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
                assert!(distance <= SVG_FLATNESS_MM + 1e-10, "distance={distance}");
            }
        }
        let turn = path_points("M0 0C100 0 100 0 10 0Z").unwrap();
        assert!(
            turn.iter().any(|p| p[0] > 70.0),
            "collinear overshoot must survive flattening"
        );
    }

    #[test]
    fn malformed_and_unbounded_curves_refuse_instead_of_returning_partial_paths() {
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
            assert!(path_points(data).is_err(), "{data}");
        }
        for data in ["M0 0C0 1e8 1e8 1e8 1e8 0Z", "M0 0C1e80 0 0 1e80 1 1Z"] {
            assert_eq!(
                path_points(data).unwrap_err().code,
                RefusalCode::BudgetExceeded
            );
        }
    }
}
