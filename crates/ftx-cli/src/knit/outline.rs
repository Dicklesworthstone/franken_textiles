//! Draft a flat knit panel and draw its course-by-course fidelity at the supplied gauge.

use std::fmt::Write as _;
use std::path::Path;

use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::knit::{GaugeSpec, OutlineFidelity, OutlinePanelSpec, draft_outline_panel};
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
}

pub(super) fn cmd_knit_outline(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "knit outline", &["svg-path", "out"])?;
    no_extra_positional(
        args,
        3,
        "ftx knit outline REQUEST.json [--svg-path PATH_DATA.txt] --out NEW_DIR",
    )?;
    let out = Path::new(required(args, "out")?);
    preflight_new_output(out, "knit outline")?;
    let input = crate::read_regular_bounded(
        Path::new(&args.positional[2]), 1 << 20, "outline request",
    )?;
    let decode = |err: serde_json::Error| bad_input(format!("outline request: {err}"));
    let request: Request = if let Some(path) = args.options.get("svg-path") {
        let mut request: Value = serde_json::from_slice(&input).map_err(decode)?;
        let panel = request
            .get_mut("panel")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| bad_input("outline request requires a panel object"))?;
        if panel.contains_key("outline_mm") {
            return Err(bad_input("supply geometry once: either panel.outline_mm or --svg-path"));
        }
        let bytes = crate::read_regular_bounded(Path::new(path), 1 << 20, "SVG path data")?;
        let data = std::str::from_utf8(&bytes).map_err(|e| bad_input(format!("SVG path: {e}")))?;
        panel.insert("outline_mm".into(), json!(path_points(data)?));
        serde_json::from_value(request).map_err(decode)?
    } else {
        serde_json::from_slice(&input).map_err(decode)?
    };
    let profile = parse_machine(&request.machine)?;
    let draft = draft_outline_panel(&request.panel, &request.gauge, &profile)?;
    let report = &draft.fidelity;
    let pattern = serde_json::to_vec(&draft.doc).map_err(decode)?;
    let fidelity = serde_json::to_vec_pretty(report).map_err(decode)?;
    let overlay = overlay_svg(&request.panel.outline_mm, report);
    let result = json!({
        "doc_sha256": draft.doc.canonical_sha256()?,
        "stitch_count": draft.doc.stitches.len(),
        "machine": profile.id,
        "max_edge_error_mm": report.max_edge_error_mm,
        "worst_course": report.worst_course,
        "area_overlap": report.area_overlap,
        "out_dir": out,
        "files": ["pattern.knit.json", "fidelity.json", "overlay.svg"],
        "fit_claimed": false,
        "hardware_execution_authorized": false,
    });
    reserve_output(out, "knit outline")?;
    write_file(out, "pattern.knit.json", &pattern)?;
    write_file(out, "overlay.svg", overlay.as_bytes())?;
    write_file(out, "fidelity.json", &fidelity)?;
    let summary = format!(
        "Drafted {} courses. Worst edge error {:.3} mm at course {}. Wrote {}",
        report.formed_courses, report.max_edge_error_mm, report.worst_course, out.display()
    );
    Ok((result, 0, summary))
}

// A single closed polygonal path. SVG y increases down the page. Convert once
// at the input boundary. The path's user units must already be millimetres.
fn path_points(mut input: &str) -> Result<Vec<[f64; 2]>, Refusal> {
    let mut points = Vec::new();
    let mut cursor = [0.0, 0.0];
    let mut command = b' ';
    loop {
        input = input.trim_start();
        let byte = *input.as_bytes().first().ok_or_else(|| bad_input("SVG path must end with Z"))?;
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
        let axes: &[usize] = match op {
            b'M' | b'L' => &[0, 1],
            b'H' => &[0],
            b'V' => &[1],
            _ => return Err(bad_input("SVG path accepts M, L, H, V and Z; flatten curves to millimetre vertices first")),
        };
        for (i, &axis) in axes.iter().enumerate() {
            let n = path_number(&mut input, i != 0 || !explicit)?;
            cursor[axis] = if command.is_ascii_lowercase() { cursor[axis] + n } else { n };
            if !cursor[axis].is_finite() {
                return Err(bad_input("SVG path coordinate must be finite"));
            }
        }
        points.push([cursor[0], -cursor[1]]);
        if points.len() > 2_000 {
            return Err(Refusal::new(RefusalCode::BudgetExceeded, "SVG outline exceeds 2000 vertices"));
        }
        if op == b'M' {
            command = if command == b'M' { b'L' } else { b'l' };
        }
    }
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
    let n = s[..i].parse().map_err(|_| bad_input("expected a coordinate in SVG path"))?;
    *input = &s[i..];
    Ok(n)
}

fn overlay_svg(points: &[[f64; 2]], f: &OutlineFidelity) -> String {
    let (pitch, h) = (f.wale_pitch_mm, f.course_height_mm);
    let pad = pitch.max(h);
    let x_lo = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) - pad;
    let x_hi = points.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max) + pad;
    let y_top = points.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)
        .max(f.hem_y_mm + f64::from(f.formed_courses) * h) + pad;
    let width = x_hi - x_lo;
    let height = y_top - f.hem_y_mm + pad;
    let line = pitch.min(h) * 0.18;
    let mut svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x_lo} {} {width} {height}">
<title>Outline fidelity at blocked gauge</title>
<desc>Each blue cell is one knitted stitch. The dashed line is the target outline. Orange marks course {}, the worst edge error ({:.3} mm).</desc>
<defs><pattern id="wale" patternUnits="userSpaceOnUse" x="{}" y="{}" width="{pitch}" height="{h}"><rect width="{pitch}" height="{h}" fill="#97cddd"/><path d="M0 0 H{pitch} M0 0 V{h}" stroke="#327486" stroke-width="{line}"/></pattern></defs>
"##, -y_top, f.worst_course, f.max_edge_error_mm, f.origin_x_mm, -f.hem_y_mm);
    for row in &f.rows {
        let y = -(f.hem_y_mm + row.y_mm + h / 2.0);
        for &[l, r] in &row.knitted_mm {
            writeln!(svg, r#"<rect x="{l}" y="{y}" width="{}" height="{h}" fill="url(#wale)"/>"#, r - l).unwrap();
            if row.course == f.worst_course {
                writeln!(svg, r##"<path data-worst-course="{}" d="M{l} {} H{r}" stroke="#b74210" stroke-width="{}"/>"##, row.course, y + h / 2.0, 3.0 * line).unwrap();
            }
        }
    }
    svg.push_str(r#"<polygon id="target" points=""#);
    for &[x, y] in points {
        write!(svg, "{x},{} ", -y).unwrap();
    }
    writeln!(svg, r##"" fill="none" stroke="#20242b" stroke-width="{}" stroke-dasharray="{} {}"/></svg>"##, line * 2.0, pitch, pitch / 2.0).unwrap();
    svg
}
