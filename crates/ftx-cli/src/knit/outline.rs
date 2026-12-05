//! Draft a flat knit panel and draw its course-by-course fidelity at the supplied gauge.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use ftx_core::Refusal;
use ftx_pattern::knit::{
    GaugeSpec, KnitDoc, OutlineFidelity, OutlinePanelSpec, SVG_OUTLINE_FLATNESS_MM, StitchTexture,
    TextureZone, draft_outline_panel_with_texture, parse_svg_outline_path,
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
    let mut raw: Value = serde_json::from_slice(&input).map_err(decode)?;
    let json_svg_path = match raw.as_object_mut().and_then(|obj| obj.remove("svg_path")) {
        None | Some(Value::Null) => None,
        Some(Value::String(data)) => Some(data),
        Some(_) => return Err(bad_input("svg_path must be a string")),
    };
    let (svg_data, source_name) = match (json_svg_path, args.options.get("svg-path")) {
        (Some(_), Some(_)) => {
            return Err(bad_input(
                "supply geometry once: either svg_path or --svg-path",
            ));
        }
        (Some(data), None) => (Some(data), "svg_path"),
        (None, Some(path)) => {
            let bytes = crate::read_regular_bounded(Path::new(path), 1 << 20, "SVG path data")?;
            let data = std::str::from_utf8(&bytes)
                .map_err(|e| bad_input(format!("SVG path: {e}")))?
                .to_owned();
            (Some(data), "--svg-path")
        }
        (None, None) => (None, ""),
    };
    let used_svg_path = if let Some(data) = svg_data {
        let panel = raw
            .get_mut("panel")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| bad_input("outline request requires a panel object"))?;
        if panel.contains_key("outline_mm") {
            return Err(bad_input(format!(
                "supply geometry once: either panel.outline_mm or {source_name}"
            )));
        }
        panel.insert("outline_mm".into(), json!(parse_svg_outline_path(&data)?));
        true
    } else {
        false
    };
    let request: Request = serde_json::from_value(raw).map_err(decode)?;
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
    let overlay = overlay_svg(&request.panel.outline_mm, report, &draft.doc);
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
        "svg_flattening_max_error_mm": used_svg_path.then_some(SVG_OUTLINE_FLATNESS_MM),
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

fn overlay_svg(points: &[[f64; 2]], f: &OutlineFidelity, doc: &KnitDoc) -> String {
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
    let row_top_by_course: BTreeMap<u32, f64> = f
        .rows
        .iter()
        .map(|row| (row.course, -(f.hem_y_mm + row.y_mm + h / 2.0)))
        .collect();
    let primary_yarn = doc
        .stitches
        .iter()
        .find(|s| !s.yarn_id.is_empty())
        .map(|s| s.yarn_id.as_str());
    let mut contrast_cells: BTreeSet<(u32, i32)> = BTreeSet::new();
    for st in &doc.stitches {
        if st.course == 0 || !row_top_by_course.contains_key(&st.course) {
            continue;
        }
        let is_contrast =
            primary_yarn.is_some_and(|primary| st.yarn_id != primary) || st.carrier_ids.len() > 1;
        if is_contrast {
            contrast_cells.insert((st.course, st.wale));
        }
    }
    let desc_cells = if contrast_cells.is_empty() {
        "Each blue cell is one knitted stitch."
    } else {
        "Each blue cell is one knitted stitch; teal cells mark contrast or plated yarn."
    };
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x_lo} {} {width} {height}">
<title>Outline fidelity at blocked gauge</title>
<desc>{desc_cells} The dashed line is the target outline. Orange marks course {}, the worst edge error ({:.3} mm).</desc>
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
            if row.course == f.worst_course && contrast_cells.is_empty() {
                writeln!(svg, r##"<path data-worst-course="{}" d="M{l} {} H{r}" stroke="#b74210" stroke-width="{}"/>"##, row.course, y + h / 2.0, 3.0 * line).unwrap();
            }
        }
    }
    if !contrast_cells.is_empty() {
        for (course, wale) in &contrast_cells {
            let y = row_top_by_course[course];
            let x = f.origin_x_mm + f64::from(*wale) * pitch;
            writeln!(
                svg,
                r##"<rect x="{x}" y="{y}" width="{pitch}" height="{h}" fill="#235c73" fill-opacity="0.72"/>"##
            )
            .unwrap();
        }
        for row in &f.rows {
            if row.course != f.worst_course {
                continue;
            }
            let y_mid = -(f.hem_y_mm + row.y_mm);
            for &[l, r] in &row.knitted_mm {
                writeln!(svg, r##"<path data-worst-course="{}" d="M{l} {y_mid} H{r}" stroke="#b74210" stroke-width="{}"/>"##, row.course, 3.0 * line).unwrap();
            }
        }
    }
    svg.push_str(r#"<polygon id="target" points=""#);
    for &[x, y] in points {
        let sx = if x == 0.0 { 0.0 } else { x };
        let sy = if y == 0.0 { 0.0 } else { -y };
        write!(svg, "{sx},{sy} ").unwrap();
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
        let svg = overlay_svg(&request.panel.outline_mm, f, &draft.doc);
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
    fn cli_svg_path_uses_canonical_pattern_flattener() {
        let pts = parse_svg_outline_path("M-40 0 L40 0 Q45 -50 40 -100 L-40 -100 Z").unwrap();
        assert!(pts.len() > 4);
        assert_eq!(pts[0], [-40.0, 0.0]);
        assert!(pts.iter().any(|p| p[1] > 99.0));
    }
}
