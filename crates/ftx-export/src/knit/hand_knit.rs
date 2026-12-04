//! Human hand-knitting pure-vector CYC chart SVG & PDF exporter (`FTX-K07`) with dedicated
//! acceptance checks (`check_hand_knit_svg`, `check_hand_knit_pdf`).
//!
//! Every Craft Yarn Council (CYC) stitch symbol is drawn as explicit 2D vector geometry (lines,
//! polylines, filled circles) with ZERO Unicode symbol glyphs so output renders crisply in
//! WinAnsi `/Helvetica` PDF viewers and standard SVG renderers without `transform` attributes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ftx_core::receipt::sha256_hex;
use ftx_core::{Refusal, RefusalCode, Vec2};
use ftx_pattern::knit::{Bed, CarrierId, KnitDoc, LoopKind};

use crate::checks::{CheckItem, pdf_objects};
use crate::pdf::{PdfDoc, TextAnchor};
use crate::svg::SVG_NAMESPACE;
use crate::text::{ascii_text, fnum, xml_escape};
use crate::xml::parse;

/// Complete human hand-knitting export bundle.
#[derive(Clone, Debug)]
pub struct HandKnitExportBundle {
    /// Pure-vector mm-unit SVG chart (`svg.no_transform`, 100 mm calibration square, CYC symbols).
    pub svg_text: String,
    /// A4 vector chart tiles (built with deterministic `created` timestamp).
    pub pdf_bytes: Vec<u8>,
    /// Row-by-row written ASCII knitting instructions.
    pub instructions_text: String,
    /// SHA-256 of `svg_text`.
    pub svg_sha256: String,
    /// SHA-256 of `pdf_bytes`.
    pub pdf_sha256: String,
}

/// Exports a validated [`KnitDoc`] as a pure-vector CYC hand-knit SVG, PDF, and written row guide.
///
/// `created` should follow `YYYY-MM-DDTHH:MM` for deterministic PDF digests.
///
/// # Errors
/// If `doc.validate()` fails.
pub fn export_hand_knit_document(
    doc: &KnitDoc,
    created: &str,
) -> Result<HandKnitExportBundle, Refusal> {
    doc.validate()?;
    if doc.wearer_age_class.is_child() && doc.has_hood_or_neck_drawstring {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "EN 14682 child-safety refusal: hand-knit chart export refuses hood or neck drawstrings on child/infant knitwear",
        )
        .repair("remove hood/neck drawstrings and replace with ribbed shaping or concealed snaps"));
    }
    if doc.wearer_age_class.is_infant() && doc.short_row_turns.iter().any(|turn| !turn.anchored) {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            "infant-safety refusal: hand-knit chart export refuses unanchored short-row eyelet holes on infant (<3 yr) knitwear",
        )
        .repair("anchor every short-row turn with a wrap-and-turn or German short-row double stitch"));
    }

    let mut min_w = i32::MAX;
    let mut max_w = i32::MIN;
    let mut max_c = 0u32;
    // A course on a tubular garment contains separate front and back stitches at the same wale.
    // Bed identity is therefore part of the chart address, never a display-only annotation.
    let mut beds = BTreeSet::new();
    let mut grid = BTreeMap::new();
    let mut carrier_yarn: BTreeMap<String, String> = BTreeMap::new();
    let run_yarn_by_carrier: BTreeMap<&str, &str> = doc
        .yarn_runs
        .iter()
        .map(|run| (run.carrier_id.as_str(), run.yarn_id.as_str()))
        .collect();
    let mut single_carrier_seen: BTreeSet<String> = BTreeSet::new();
    let mut plated_stitch_count = 0usize;
    for st in &doc.stitches {
        min_w = min_w.min(st.wale);
        max_w = max_w.max(st.wale);
        max_c = max_c.max(st.course);
        beds.insert(st.bed);
        if st.carrier_ids.len() > 1 {
            plated_stitch_count += 1;
            for cid in &st.carrier_ids {
                let yarn_label = run_yarn_by_carrier
                    .get(cid.as_str())
                    .copied()
                    .unwrap_or(st.yarn_id.as_str());
                carrier_yarn
                    .entry(cid.as_str().to_string())
                    .or_insert_with(|| yarn_label.to_string());
            }
        } else if let Some(cid) = st.carrier_ids.first() {
            let key = cid.as_str().to_string();
            if single_carrier_seen.insert(key.clone()) {
                carrier_yarn.insert(key, st.yarn_id.clone());
            }
        }
        if grid.insert((st.bed, st.course, st.wale), st).is_some() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "hand-knit chart has multiple stitches on {} at course {}, wale {}; no stitch may be overwritten",
                    bed_label(st.bed), st.course, st.wale
                ),
            )
            .repair("give distinct stitch operations distinct courses or needle-bed addresses"));
        }
    }
    let carrier_palette: Vec<(String, String)> = carrier_yarn.into_iter().collect();
    let carrier_index: BTreeMap<&str, usize> = carrier_palette
        .iter()
        .enumerate()
        .map(|(idx, (cid, _))| (cid.as_str(), idx))
        .collect();
    let multi_carrier = carrier_palette.len() > 1;
    let cols_i64 = i64::from(max_w) - i64::from(min_w) + 1;
    let rows_u64 = u64::from(max_c) + 1;
    if cols_i64 <= 0
        || cols_i64 > 2_000
        || rows_u64 > 5_000
        || (cols_i64 as u64)
            .saturating_mul(rows_u64)
            .saturating_mul(beds.len() as u64)
            > 500_000
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "hand-knit chart grid {cols_i64} x {rows_u64} on {} beds exceeds vector export budget (max 2000 cols, 5000 rows, 500000 total cells)",
                beds.len()
            ),
        ));
    }
    let cols = cols_i64 as usize;
    let rows = rows_u64 as usize;

    let mut cable_marks = BTreeMap::new();
    for cable in &doc.cable_groups {
        for (from, to) in cable.transfers() {
            let address = (Bed::Front, cable.course, to);
            if !grid.get(&address).is_some_and(|node| {
                node.kind == LoopKind::Cable
                    && node.parents.len() == 1
                    && node.parents[0].stack_pos == 0
            }) {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "each cable crossing destination needs one single-parent front-bed cable stitch",
                ));
            }
            let moves_right = from < to;
            let mark = match (moves_right, moves_right == cable.left_in_front) {
                (true, true) => "RF",
                (true, false) => "RB",
                (false, true) => "LF",
                (false, false) => "LB",
            };
            cable_marks.insert(address, mark);
        }
    }
    if doc.stitches.iter().any(|node| {
        node.kind == LoopKind::Cable
            && !cable_marks.contains_key(&(node.bed, node.course, node.wale))
    }) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "a hand-knit cable stitch needs a crossing group to specify its direction and layer",
        ));
    }

    // Layout geometry in mm (y down on page)
    let margin = 15.0;
    let header_h = 28.0;
    let cell = (160.0 / (cols.max(1) as f64)).clamp(3.0, 6.0);
    let chart_w = cols as f64 * cell;
    let chart_h = rows as f64 * cell;
    let panel_gap = 14.0;
    let all_charts_h = chart_h * beds.len() as f64 + panel_gap * (beds.len() - 1) as f64;
    let cal_block_w = 112.0; // holds 100 mm calibration square + legend
    let carrier_legend_extra_h = if multi_carrier {
        carrier_palette.len() as f64 * 7.5 + 16.0 + if plated_stitch_count > 0 { 7.5 } else { 0.0 }
    } else {
        0.0
    };
    let page_w = (margin * 2.0 + chart_w.max(cal_block_w) + 18.0).max(210.0);
    let svg_h =
        (margin * 2.0 + header_h + all_charts_h + 125.0 + carrier_legend_extra_h).max(297.0);
    let chart_x = margin + 10.0;
    let chart_y = margin + header_h;
    // Tile only at cell boundaries: a stitch is never clipped, duplicated or scaled to fit.
    // Reserve room for row labels, the 100 mm square, legend and print instructions on every page.
    let pdf_cols = (160.0 / cell).floor() as usize;
    let pdf_rows = (118.0 / cell).floor() as usize;
    let tile_cols = cols.div_ceil(pdf_cols);
    let tile_rows = rows.div_ceil(pdf_rows);
    let pdf_pages = tile_cols * tile_rows * beds.len();
    if pdf_pages > 512 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("hand-knit chart needs {pdf_pages} A4 pages, exceeding the 512-page limit"),
        ));
    }

    // 1. Build pure-vector SVG (NO transform attributes!)
    let mut svg = String::new();
    let _ = writeln!(
        svg,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:fp="{SVG_NAMESPACE}" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">"#,
        w = fnum(page_w, 2),
        h = fnum(svg_h, 2)
    );
    let _ = writeln!(
        svg,
        r#"<rect x="0" y="0" width="{w}" height="{h}" fill="white"/>"#,
        w = fnum(page_w, 2),
        h = fnum(svg_h, 2)
    );
    let title = ascii_text(&format!("FrankenTextiles Hand-Knit Chart: {}", doc.name));
    let gauge_line = ascii_text(&format!(
        "Gauge: {:.1} wales x {:.1} courses per 100mm | Grid per bed: {} x {} | Wearer: {:?}",
        doc.gauge.wales_per_100mm, doc.gauge.courses_per_100mm, cols, rows, doc.wearer_age_class
    ));
    let _ = writeln!(
        svg,
        r#"<g id="hand-knit-header"><text x="{x}" y="{y1}" font-family="Helvetica, sans-serif" font-size="5" font-weight="bold">{t}</text><text x="{x}" y="{y2}" font-family="Helvetica, sans-serif" font-size="3.2">{g}</text></g>"#,
        x = fnum(margin, 2),
        y1 = fnum(margin + 6.0, 2),
        y2 = fnum(margin + 13.0, 2),
        t = xml_escape(&title),
        g = xml_escape(&gauge_line)
    );

    // Chart grid & CYC pure vector symbols
    svg.push_str(r#"<g id="hand-knit-chart">"#);
    for (panel, &bed) in beds.iter().enumerate() {
        let panel_y = chart_y + panel as f64 * (chart_h + panel_gap);
        let _ = write!(
            svg,
            r#"<g id="hand-knit-chart-{bed_id}"><text x="{x}" y="{y}" font-family="Helvetica, sans-serif" font-size="3.5" font-weight="bold">{label} - wales {min_w} to {max_w}</text>"#,
            bed_id = bed.knitout_prefix(),
            x = fnum(chart_x, 2),
            y = fnum(panel_y - 4.0, 2),
            label = bed_label(bed),
        );
        for r in 0..rows {
            let course = (rows - 1 - r) as u32;
            let y0 = panel_y + r as f64 * cell;
            for c in 0..cols {
                let wale = min_w + c as i32;
                let x0 = chart_x + c as f64 * cell;
                if let Some(stitch) = grid.get(&(bed, course, wale)) {
                    let c_idx = stitch
                        .carrier_ids
                        .first()
                        .and_then(|c| carrier_index.get(c.as_str()).copied())
                        .unwrap_or(0);
                    let cell_fill = if multi_carrier {
                        carrier_svg_fill(c_idx)
                    } else {
                        "none"
                    };
                    let carrier_attr = stitch_carrier_label(&stitch.carrier_ids);
                    let _ = write!(
                        svg,
                        r##"<g id="hand-knit-stitch-{id}" data-bed="{bed}" data-course="{course}" data-wale="{wale}" data-carrier="{carrier}"><rect x="{x}" y="{y}" width="{s}" height="{s}" fill="{fill}" stroke="#444444" stroke-width="0.22"/>"##,
                        id = stitch.id,
                        bed = bed.knitout_prefix(),
                        carrier = xml_escape(&ascii_text(&carrier_attr)),
                        fill = cell_fill,
                        x = fnum(x0, 2),
                        y = fnum(y0, 2),
                        s = fnum(cell, 2)
                    );
                    if stitch.carrier_ids.len() > 1 {
                        let sec_idx = stitch
                            .carrier_ids
                            .get(1)
                            .and_then(|c| carrier_index.get(c.as_str()).copied())
                            .unwrap_or(1);
                        let sec_fill = carrier_svg_fill(sec_idx);
                        let _ = write!(
                            svg,
                            r##"<polygon points="{x1},{y0} {x1},{y1} {x0},{y1}" fill="{sec_fill}" stroke="#444444" stroke-width="0.16"/>"##,
                            x0 = fnum(x0, 2),
                            y0 = fnum(y0, 2),
                            x1 = fnum(x0 + cell, 2),
                            y1 = fnum(y0 + cell, 2),
                        );
                    }
                    if let Some(mark) = cable_marks.get(&(bed, course, wale)) {
                        let _ = write!(
                            svg,
                            r#"<text x="{x}" y="{y}" font-family="Helvetica, sans-serif" font-size="{size}" text-anchor="middle">{mark}</text>"#,
                            x = fnum(x0 + 0.5 * cell, 2),
                            y = fnum(y0 + 0.68 * cell, 2),
                            size = fnum(0.48 * cell, 2),
                        );
                    } else {
                        emit_cyc_symbol_svg(&mut svg, stitch.kind, x0, y0, cell);
                    }
                    svg.push_str("</g>");
                } else {
                    // No-stitch placeholder (shaded gray cell per CYC standard)
                    let _ = write!(
                        svg,
                        r##"<rect x="{x}" y="{y}" width="{s}" height="{s}" fill="#d9d9d9" stroke="#888888" stroke-width="0.18"/>"##,
                        x = fnum(x0, 2),
                        y = fnum(y0, 2),
                        s = fnum(cell, 2)
                    );
                }
            }
            // Row index every 5 rows + row 1
            let row_num = course + 1;
            if row_num == 1 || row_num.is_multiple_of(5) {
                let _ = write!(
                    svg,
                    r#"<text x="{x}" y="{y}" font-family="Helvetica, sans-serif" font-size="2.5">{row_num}</text>"#,
                    x = fnum(chart_x + chart_w + 2.0, 2),
                    y = fnum(y0 + cell * 0.72, 2)
                );
            }
        }
        // Bold 5x5 major counting guide lines (lines only, no transforms)
        for c in (5..cols).step_by(5) {
            let gx = chart_x + c as f64 * cell;
            let _ = write!(
                svg,
                r##"<line x1="{gx}" y1="{y1}" x2="{gx}" y2="{y2}" stroke="#1a1a1a" stroke-width="0.46"/>"##,
                gx = fnum(gx, 2),
                y1 = fnum(panel_y, 2),
                y2 = fnum(panel_y + chart_h, 2),
            );
        }
        for course_mark in (5..rows).step_by(5) {
            let gy = panel_y + (rows - course_mark) as f64 * cell;
            let _ = write!(
                svg,
                r##"<line x1="{x1}" y1="{gy}" x2="{x2}" y2="{gy}" stroke="#1a1a1a" stroke-width="0.46"/>"##,
                x1 = fnum(chart_x, 2),
                x2 = fnum(chart_x + chart_w, 2),
                gy = fnum(gy, 2),
            );
        }
        // 5-wale column numbering along the bottom of each chart panel
        let col_label_y = panel_y + chart_h + 3.4;
        for c in 0..cols {
            let col_num = c + 1;
            if col_num == 1 || col_num.is_multiple_of(5) || col_num == cols {
                let _ = write!(
                    svg,
                    r#"<text x="{x}" y="{y}" font-family="Helvetica, sans-serif" font-size="2.3" text-anchor="middle">{col_num}</text>"#,
                    x = fnum(chart_x + (c as f64 + 0.5) * cell, 2),
                    y = fnum(col_label_y, 2),
                );
            }
        }
        svg.push_str("</g>\n");
    }
    svg.push_str("</g>\n");

    // 100 mm x 100 mm physical print calibration square + CYC vector legend
    let cal_x = margin;
    let cal_y = chart_y + all_charts_h + 12.0;
    let _ = writeln!(
        svg,
        r##"<g id="calibration-square-100mm"><rect x="{x}" y="{y}" width="100" height="100" fill="none" stroke="#111111" stroke-width="0.4"/><text x="{tx}" y="{ty}" font-family="Helvetica, sans-serif" font-size="3.5">100 mm x 100 mm Print Scale Verification Square</text></g>"##,
        x = fnum(cal_x, 2),
        y = fnum(cal_y, 2),
        tx = fnum(cal_x + 4.0, 2),
        ty = fnum(cal_y + 8.0, 2)
    );

    let leg_x = cal_x + 108.0;
    svg.push_str(r#"<g id="cyc-legend">"#);
    for (idx, (kind, label)) in [
        (LoopKind::Knit, "Knit (RS) / Purl (WS)"),
        (LoopKind::Purl, "Purl (RS) / Knit (WS)"),
        (LoopKind::Decrease, "K2tog / Decrease"),
        (LoopKind::Increase, "Increase / split: see guide"),
        (LoopKind::Tuck, "Tuck / Yarn Over"),
        (LoopKind::Slip, "Slip stitch"),
        (
            LoopKind::Cable,
            "Cable crossing: L/R = move, F/B = front/back",
        ),
    ]
    .iter()
    .enumerate()
    {
        let ly = cal_y + idx as f64 * 8.0;
        let _ = write!(
            svg,
            r##"<rect x="{x}" y="{y}" width="5" height="5" fill="none" stroke="#333333" stroke-width="0.25"/>"##,
            x = fnum(leg_x, 2),
            y = fnum(ly, 2)
        );
        emit_cyc_symbol_svg(&mut svg, *kind, leg_x, ly, 5.0);
        let _ = write!(
            svg,
            r#"<text x="{tx}" y="{ty}" font-family="Helvetica, sans-serif" font-size="3">{lbl}</text>"#,
            tx = fnum(leg_x + 7.0, 2),
            ty = fnum(ly + 3.8, 2),
            lbl = xml_escape(label)
        );
    }
    svg.push_str("</g>\n");
    if multi_carrier {
        let cl_y = cal_y + 106.0;
        svg.push_str(r#"<g id="carrier-legend">"#);
        let _ = write!(
            svg,
            r#"<text x="{x}" y="{y}" font-family="Helvetica, sans-serif" font-size="3.2" font-weight="bold">Yarn Carriers / Colors</text>"#,
            x = fnum(cal_x, 2),
            y = fnum(cl_y + 3.0, 2),
        );
        for (idx, (cid, yid)) in carrier_palette.iter().enumerate() {
            let cy = cl_y + 6.0 + idx as f64 * 7.0;
            let fill = carrier_svg_fill(idx);
            let label = ascii_text(&format!("Carrier {cid}: {yid}"));
            let _ = write!(
                svg,
                r##"<rect x="{x}" y="{y}" width="5" height="5" fill="{fill}" stroke="#333333" stroke-width="0.25"/><text x="{tx}" y="{ty}" font-family="Helvetica, sans-serif" font-size="3">{lbl}</text>"##,
                x = fnum(cal_x, 2),
                y = fnum(cy, 2),
                fill = fill,
                tx = fnum(cal_x + 7.0, 2),
                ty = fnum(cy + 3.8, 2),
                lbl = xml_escape(&label),
            );
        }
        if plated_stitch_count > 0 {
            let py = cl_y + 6.0 + carrier_palette.len() as f64 * 7.0;
            let _ = write!(
                svg,
                r##"<rect x="{x}" y="{y}" width="5" height="5" fill="{f0}" stroke="#333333" stroke-width="0.25"/><polygon points="{x1},{y} {x1},{y1} {x},{y1}" fill="{f1}" stroke="#333333" stroke-width="0.18"/><text x="{tx}" y="{ty}" font-family="Helvetica, sans-serif" font-size="3">Split diagonal cell: plated stitch (2+ yarns held together; see guide)</text>"##,
                x = fnum(cal_x, 2),
                y = fnum(py, 2),
                x1 = fnum(cal_x + 5.0, 2),
                y1 = fnum(py + 5.0, 2),
                f0 = carrier_svg_fill(0),
                f1 = carrier_svg_fill(1),
                tx = fnum(cal_x + 7.0, 2),
                ty = fnum(py + 3.8, 2),
            );
        }
        svg.push_str("</g>\n");
    }
    svg.push_str("</svg>\n");

    // 2. Build vector PDF using ftx-export's native PdfDoc/Canvas engine
    let mut pdf = PdfDoc::new(
        vec![
            "Hand-Knit Chart".to_string(),
            "Calibration Grid".to_string(),
        ],
        &[],
        title.clone(),
    );
    let mut page = 0;
    for &bed in &beds {
        for (tile_row, first_row) in (0..rows).step_by(pdf_rows).enumerate() {
            let last_row = (first_row + pdf_rows).min(rows);
            let first_course = (rows - last_row) as u32;
            let last_course = (rows - 1 - first_row) as u32;
            for (tile_col, first_col) in (0..cols).step_by(pdf_cols).enumerate() {
                let last_col = (first_col + pdf_cols).min(cols);
                let first_wale = min_w + first_col as i32;
                let last_wale = min_w + last_col as i32 - 1;
                let tile_w = (last_col - first_col) as f64 * cell;
                let tile_h = (last_row - first_row) as f64 * cell;
                page += 1;
                let mut cv = pdf.canvas();
                cv.fill_gray(0.0);
                cv.stroke_gray(0.15);
                cv.text(
                    margin,
                    margin + 5.0,
                    &title,
                    5.0,
                    TextAnchor::Start,
                    true,
                    None,
                );

                cv.text(
                    chart_x,
                    chart_y - 4.0,
                    &format!(
                        "{} - wales {first_wale} to {last_wale} - courses {} to {}",
                        bed_label(bed),
                        first_course + 1,
                        last_course + 1
                    ),
                    3.5,
                    TextAnchor::Start,
                    true,
                    None,
                );
                cv.text(
                    margin,
                    margin + 12.0,
                    &gauge_line,
                    3.0,
                    TextAnchor::Start,
                    false,
                    None,
                );
                let tile_label = format!(
                    "A4 tile row {} / {tile_rows}, column {} / {tile_cols} | page {page} / {pdf_pages}",
                    tile_row + 1,
                    tile_col + 1
                );
                cv.text(
                    margin,
                    margin + 19.0,
                    &tile_label,
                    3.0,
                    TextAnchor::Start,
                    false,
                    None,
                );

                cv.width(0.22);
                for r in first_row..last_row {
                    let course = (rows - 1 - r) as u32;
                    let y0 = chart_y + (r - first_row) as f64 * cell;
                    for c in first_col..last_col {
                        let wale = min_w + c as i32;
                        let x0 = chart_x + (c - first_col) as f64 * cell;
                        let box_pts = [
                            Vec2::new(x0, y0),
                            Vec2::new(x0 + cell, y0),
                            Vec2::new(x0 + cell, y0 + cell),
                            Vec2::new(x0, y0 + cell),
                        ];
                        if let Some(stitch) = grid.get(&(bed, course, wale)) {
                            let c_idx = stitch
                                .carrier_ids
                                .first()
                                .and_then(|c| carrier_index.get(c.as_str()).copied())
                                .unwrap_or(0);
                            cv.stroke_gray(0.25);
                            if multi_carrier && c_idx > 0 {
                                cv.fill_gray(carrier_pdf_gray(c_idx));
                                cv.path(&box_pts, true);
                                cv.raw("B");
                            } else {
                                cv.path(&box_pts, true);
                                cv.raw("S");
                            }
                            if stitch.carrier_ids.len() > 1 {
                                let sec_idx = stitch
                                    .carrier_ids
                                    .get(1)
                                    .and_then(|c| carrier_index.get(c.as_str()).copied())
                                    .unwrap_or(1);
                                let tri_pts = [
                                    Vec2::new(x0 + cell, y0),
                                    Vec2::new(x0 + cell, y0 + cell),
                                    Vec2::new(x0, y0 + cell),
                                ];
                                cv.width(0.16);
                                cv.stroke_gray(0.25);
                                cv.fill_gray(carrier_pdf_gray(sec_idx));
                                cv.path(&tri_pts, true);
                                cv.raw("B");
                                cv.width(0.22);
                            }
                            if let Some(mark) = cable_marks.get(&(bed, course, wale)) {
                                cv.fill_gray(0.0);
                                cv.text(
                                    x0 + 0.5 * cell,
                                    y0 + 0.68 * cell,
                                    mark,
                                    0.48 * cell,
                                    TextAnchor::Middle,
                                    false,
                                    None,
                                );
                            } else {
                                emit_cyc_symbol_pdf(&mut cv, stitch.kind, x0, y0, cell);
                            }
                        } else {
                            cv.fill_gray(0.85);
                            cv.path(&box_pts, true);
                            cv.raw("f");
                        }
                    }
                    let row_num = course + 1;
                    if r == first_row || r + 1 == last_row || row_num.is_multiple_of(5) {
                        cv.fill_gray(0.0);
                        cv.text(
                            chart_x + tile_w + 2.0,
                            y0 + cell * 0.72,
                            &row_num.to_string(),
                            2.4,
                            TextAnchor::Start,
                            false,
                            None,
                        );
                    }
                }
                // Bold 5x5 major counting guide lines (2-point lines only, no extra cell boxes)
                cv.width(0.46);
                cv.stroke_gray(0.1);
                for c in first_col..last_col {
                    if c > first_col && c.is_multiple_of(5) {
                        let gx = chart_x + (c - first_col) as f64 * cell;
                        cv.path(
                            &[Vec2::new(gx, chart_y), Vec2::new(gx, chart_y + tile_h)],
                            false,
                        );
                        cv.raw("S");
                    }
                }
                for r in first_row..last_row {
                    let course_above = rows - r;
                    if r > first_row && course_above.is_multiple_of(5) {
                        let gy = chart_y + (r - first_row) as f64 * cell;
                        cv.path(
                            &[Vec2::new(chart_x, gy), Vec2::new(chart_x + tile_w, gy)],
                            false,
                        );
                        cv.raw("S");
                    }
                }
                // 5-wale column numbering along the bottom edge of this tile
                cv.fill_gray(0.0);
                for c in first_col..last_col {
                    let col_num = c + 1;
                    if c == first_col || c + 1 == last_col || col_num.is_multiple_of(5) {
                        cv.text(
                            chart_x + ((c - first_col) as f64 + 0.5) * cell,
                            chart_y + tile_h + 3.4,
                            &col_num.to_string(),
                            2.2,
                            TextAnchor::Middle,
                            false,
                            None,
                        );
                    }
                }
                // 100 mm calibration square + pure-vector CYC legend in PDF
                let cal_y = chart_y + tile_h + 12.0;
                cv.width(0.4);
                cv.stroke_gray(0.0);
                cv.path(
                    &[
                        Vec2::new(cal_x, cal_y),
                        Vec2::new(cal_x + 100.0, cal_y),
                        Vec2::new(cal_x + 100.0, cal_y + 100.0),
                        Vec2::new(cal_x, cal_y + 100.0),
                    ],
                    true,
                );
                cv.raw("S");
                cv.fill_gray(0.0);
                cv.text(
                    cal_x + 4.0,
                    cal_y + 8.0,
                    "100 mm x 100 mm Print Scale Verification Square",
                    3.2,
                    TextAnchor::Start,
                    true,
                    None,
                );
                for (idx, (kind, label)) in [
                    (LoopKind::Knit, "Knit (RS) / Purl (WS)"),
                    (LoopKind::Purl, "Purl (RS) / Knit (WS)"),
                    (LoopKind::Decrease, "K2tog / Decrease"),
                    (LoopKind::Increase, "Increase / split: see guide"),
                    (LoopKind::Tuck, "Tuck / Yarn Over"),
                    (LoopKind::Slip, "Slip stitch"),
                    (
                        LoopKind::Cable,
                        "Cable crossing: L/R = move, F/B = front/back",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let ly = cal_y + idx as f64 * 8.0;
                    cv.width(0.25);
                    cv.stroke_gray(0.2);
                    cv.path(
                        &[
                            Vec2::new(leg_x, ly),
                            Vec2::new(leg_x + 5.0, ly),
                            Vec2::new(leg_x + 5.0, ly + 5.0),
                            Vec2::new(leg_x, ly + 5.0),
                        ],
                        true,
                    );
                    cv.raw("S");
                    emit_cyc_symbol_pdf(&mut cv, *kind, leg_x, ly, 5.0);
                    cv.fill_gray(0.0);
                    cv.text(
                        leg_x + 7.0,
                        ly + 3.8,
                        label,
                        3.0,
                        TextAnchor::Start,
                        false,
                        None,
                    );
                }
                if multi_carrier {
                    let cl_y = cal_y + 58.0;
                    cv.fill_gray(0.0);
                    cv.text(
                        leg_x,
                        cl_y + 2.8,
                        "Yarn Carriers / Colors",
                        3.0,
                        TextAnchor::Start,
                        true,
                        None,
                    );
                    let max_pdf_carriers = if plated_stitch_count > 0 {
                        4usize
                    } else {
                        5usize
                    };
                    let visible = if carrier_palette.len() > max_pdf_carriers {
                        max_pdf_carriers - 1
                    } else {
                        carrier_palette.len()
                    };
                    for (idx, (cid, yid)) in carrier_palette.iter().take(visible).enumerate() {
                        let cy = cl_y + 5.5 + idx as f64 * 6.5;
                        let box_pts = [
                            Vec2::new(leg_x, cy),
                            Vec2::new(leg_x + 4.5, cy),
                            Vec2::new(leg_x + 4.5, cy + 4.5),
                            Vec2::new(leg_x, cy + 4.5),
                        ];
                        cv.width(0.25);
                        cv.stroke_gray(0.2);
                        if idx > 0 {
                            cv.fill_gray(carrier_pdf_gray(idx));
                            cv.path(&box_pts, true);
                            cv.raw("B");
                        } else {
                            cv.path(&box_pts, true);
                            cv.raw("S");
                        }
                        cv.fill_gray(0.0);
                        let label = ascii_text(&format!("Carrier {cid}: {yid}"));
                        cv.text(
                            leg_x + 6.5,
                            cy + 3.4,
                            &label,
                            2.8,
                            TextAnchor::Start,
                            false,
                            None,
                        );
                    }
                    let mut next_row = visible;
                    if carrier_palette.len() > visible {
                        let rem = carrier_palette.len() - visible;
                        let cy = cl_y + 5.5 + next_row as f64 * 6.5;
                        cv.fill_gray(0.0);
                        cv.text(
                            leg_x,
                            cy + 3.4,
                            &format!("(+{rem} more carrier(s); see written guide)"),
                            2.6,
                            TextAnchor::Start,
                            false,
                            None,
                        );
                        next_row += 1;
                    }
                    if plated_stitch_count > 0 {
                        let cy = cl_y + 5.5 + next_row as f64 * 6.5;
                        let box_pts = [
                            Vec2::new(leg_x, cy),
                            Vec2::new(leg_x + 4.5, cy),
                            Vec2::new(leg_x + 4.5, cy + 4.5),
                            Vec2::new(leg_x, cy + 4.5),
                        ];
                        let tri_pts = [
                            Vec2::new(leg_x + 4.5, cy),
                            Vec2::new(leg_x + 4.5, cy + 4.5),
                            Vec2::new(leg_x, cy + 4.5),
                        ];
                        cv.width(0.25);
                        cv.stroke_gray(0.2);
                        cv.path(&box_pts, true);
                        cv.raw("S");
                        cv.width(0.16);
                        cv.fill_gray(carrier_pdf_gray(1));
                        cv.path(&tri_pts, true);
                        cv.raw("B");
                        cv.fill_gray(0.0);
                        cv.text(
                            leg_x + 6.5,
                            cy + 3.4,
                            "Split diagonal: plated (2+ yarns)",
                            2.8,
                            TextAnchor::Start,
                            false,
                            None,
                        );
                    }
                }
                cv.fill_gray(0.0);
                let print_instruction = "Print A4 at 100% / Actual size. Join chart edges in tile order; no overlapping cells.";
                cv.text(
                    margin,
                    282.0,
                    print_instruction,
                    2.8,
                    TextAnchor::Start,
                    false,
                    None,
                );
                let tile_metadata = format!(
                    "/FTXKnitTile << /Bed /{} /Column {} /Row {} /Wales [{first_wale} {last_wale}] /Courses [{first_course} {last_course}] /CellSizeMm {} >> ",
                    bed.knitout_prefix(),
                    tile_col + 1,
                    tile_row + 1,
                    fnum(cell, 4)
                );
                pdf.add_page(210.0, 297.0, cv, tile_metadata);
            }
        }
    }
    let pdf_bytes = pdf.write(created);

    // 3. Build deterministic ASCII written row instructions
    let mut instr = String::new();
    let _ = writeln!(instr, "# {title}");
    let _ = writeln!(instr, "{gauge_line}\n");
    let _ = writeln!(
        instr,
        "Each bed has a separate SVG chart panel and A4 PDF tile grid. The same course number on different beds belongs to the same source course, not successive rows."
    );
    let _ = writeln!(
        instr,
        "PDF: {pdf_pages} pages, {tile_rows} tile rows x {tile_cols} tile columns per bed. Tile rows run top to bottom (highest courses first); columns run left to right (increasing wales). Join chart edges without overlapping cells. Print A4 at 100% / Actual size and check the 100 mm square on each page. Chart cells are {} mm diagram symbols, not actual fabric dimensions.\n",
        fnum(cell, 2)
    );
    let _ = writeln!(
        instr,
        "The guide below lists source stitch operations in increasing wale order. Bed names do not imply right/wrong sides or a working direction; follow the pattern's flat or circular construction and chart legend. Gaps are no-stitch cells.\n"
    );

    // Pattern summary and honest yarn estimate (no fabricated weights when yarn_tex is absent)
    {
        let wale_pitch = doc.gauge.blocked_wale_pitch_mm();
        let course_height = doc.gauge.blocked_course_height_mm();
        let width_mm = cols as f64 * wale_pitch;
        let height_mm = rows as f64 * course_height;
        let _ = writeln!(instr, "## Pattern summary and yarn estimate\n");
        let _ = writeln!(
            instr,
            "- Total source stitches: {} across {} courses and {} wale columns ({} bed panel(s))",
            doc.stitches.len(),
            rows,
            cols,
            beds.len()
        );
        let _ = writeln!(
            instr,
            "- Nominal flat span at stated gauge: {:.1} mm wide x {:.1} mm tall (software gauge estimate, not a fit claim)",
            width_mm, height_mm
        );
        let mut kind_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        for st in &doc.stitches {
            *kind_counts.entry(cyc_abbrev(st.kind)).or_insert(0) += 1;
        }
        let breakdown: Vec<String> = kind_counts
            .iter()
            .map(|(k, n)| format!("{k}={n}"))
            .collect();
        let _ = writeln!(instr, "- Stitch counts by symbol: {}", breakdown.join(", "));
        if !doc.yarn_runs.is_empty() {
            let mut total_m = 0.0;
            for run in &doc.yarn_runs {
                total_m += run.total_yarn_length_m;
                let wt = doc.gauge.yarn_tex.map_or_else(
                    || "weight unknown (yarn_tex not supplied)".to_string(),
                    |tex| {
                        format!(
                            "est {:.1} g at {:.0} tex",
                            run.total_yarn_length_m * tex / 1000.0,
                            tex
                        )
                    },
                );
                let _ = writeln!(
                    instr,
                    "- Carrier {} ({}): courses {}-{}, est {:.2} m ({wt})",
                    ascii_text(run.carrier_id.as_str()),
                    ascii_text(&run.yarn_id),
                    run.start_course + 1,
                    run.end_course + 1,
                    run.total_yarn_length_m,
                );
            }
            let total_wt = doc.gauge.yarn_tex.map_or_else(
                || "weight unknown".to_string(),
                |tex| format!("est {:.1} g", total_m * tex / 1000.0),
            );
            let _ = writeln!(
                instr,
                "- Total estimated yarn across runs: {:.2} m ({total_wt})\n",
                total_m
            );
        } else {
            let _ = writeln!(
                instr,
                "- Yarn length: not declared in yarn_runs (estimate unavailable)\n"
            );
        }
    }

    if let Some(finishing) = doc.metadata.get("manual_finishing") {
        let _ = writeln!(
            instr,
            "## Construction and finishing\n\n{}\n",
            ascii_text(finishing)
        );
    }
    if plated_stitch_count > 0 {
        let _ = writeln!(
            instr,
            "## Plated multi-carrier stitches\n\n{plated_stitch_count} stitch(es) carry multiple yarns simultaneously (marked [Ca+b] in the row guide and data-carrier=\"a+b\" on the SVG chart); hold the listed yarn strands together when forming those stitches.\n"
        );
    }
    if let Some(join_course) = doc
        .metadata
        .get("hem_join_course")
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|&course| course > 0)
        && let Some(join_chart) = join_course.checked_add(1)
    {
        let left_hem = doc.metadata.get("hem_left_carrier").map(String::as_str);
        let right_hem = doc.metadata.get("hem_right_carrier").map(String::as_str);
        let join_carriers: BTreeSet<&str> = doc
            .stitches
            .iter()
            .filter(|st| st.course == join_course)
            .filter_map(|st| st.carrier_ids.first().map(|c| c.as_str()))
            .collect();
        let continuing = (join_carriers.len() == 1)
            .then(|| *join_carriers.iter().next().expect("single join carrier"));
        let retired = match (continuing, left_hem, right_hem) {
            (Some(cont), Some(l), Some(r)) if cont == l && r != cont => Some(r),
            (Some(cont), Some(l), Some(r)) if cont == r && l != cont => Some(l),
            _ => None,
        };
        let _ = writeln!(instr, "## Divided hem construction\n");
        let _ = writeln!(
            instr,
            "Cast on and work the two lower hem sections separately through chart course {join_course} with separate yarn supplies."
        );
        if let Some(carrier) = left_hem {
            let _ = writeln!(instr, "- Left lower hem: carrier {}.", ascii_text(carrier));
        }
        if let Some(carrier) = right_hem {
            let _ = writeln!(instr, "- Right lower hem: carrier {}.", ascii_text(carrier));
        }
        match (continuing, retired) {
            (Some(cont), Some(ret)) => {
                let _ = writeln!(
                    instr,
                    "At chart course {join_chart}, join both lower sections into one continuous body row using carrier {} (casting on any gap stitches shown on the chart) and retire carrier {}.\n",
                    ascii_text(cont),
                    ascii_text(ret),
                );
            }
            (Some(cont), None) => {
                let _ = writeln!(
                    instr,
                    "At chart course {join_chart}, join both lower sections into one continuous body row using carrier {} (casting on any gap stitches shown on the chart).\n",
                    ascii_text(cont),
                );
            }
            (None, _) => {
                let _ = writeln!(
                    instr,
                    "At chart course {join_chart}, join both lower sections into one continuous body row (casting on any gap stitches shown on the chart).\n"
                );
            }
        }
    }
    if let Some(raw_start) = doc
        .metadata
        .get("shoulder_start_course")
        .and_then(|value| value.parse::<u32>().ok())
        && let Some(start) = raw_start.checked_add(1)
    {
        let manual_gap_bind_off = doc.metadata.get("held_gap_finishing").map(String::as_str)
            == Some("manual_before_branches");
        let upper_carriers: Vec<&str> = doc
            .metadata
            .get("upper_branch_carriers")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if manual_gap_bind_off {
            let section_word = if upper_carriers.len() >= 3 {
                "upper branch"
            } else {
                "shoulder"
            };
            let _ = writeln!(
                instr,
                "Start separate {section_word} sections at chart course {start}. Secure and bind off the gap loops before starting the branches; use a separate yarn supply for each branch."
            );
        } else {
            let _ = writeln!(
                instr,
                "Start separate shoulder sections at chart course {start}. Keep the neckline loops on hold; use a separate yarn supply for each shoulder."
            );
        }
        let branch_direction = |carrier: &str| {
            let direction_key = format!("shoulder_initial_direction_{carrier}");
            match doc.metadata.get(&direction_key).map(String::as_str) {
                Some("plus") => "increasing wale order",
                Some("minus") => "decreasing wale order",
                _ => "the direction given in the source pattern",
            }
        };
        if upper_carriers.len() >= 3 {
            let count = upper_carriers.len();
            for (idx, carrier) in upper_carriers.iter().enumerate() {
                let label = if idx == 0 {
                    "Branch 1 (left)".to_string()
                } else if idx + 1 == count {
                    format!("Branch {count} (right)")
                } else {
                    format!("Branch {}", idx + 1)
                };
                let direction = branch_direction(carrier);
                let _ = writeln!(
                    instr,
                    "{label}: carrier {}, first pass in {direction}; alternate direction on subsequent courses.",
                    ascii_text(carrier)
                );
            }
        } else {
            for (side, key) in [
                ("Left", "left_shoulder_carrier"),
                ("Right", "right_shoulder_carrier"),
            ] {
                if let Some(carrier) = doc.metadata.get(key) {
                    let direction = branch_direction(carrier);
                    let _ = writeln!(
                        instr,
                        "{side} shoulder: carrier {}, first pass in {direction}; alternate direction on subsequent courses.",
                        ascii_text(carrier)
                    );
                }
            }
        }
        if upper_carriers.len() >= 3 {
            let count = upper_carriers.len();
            let branch_ends: Vec<(String, u32)> = upper_carriers
                .iter()
                .enumerate()
                .filter_map(|(idx, carrier)| {
                    let label = if idx == 0 {
                        "Branch 1 (left)".to_string()
                    } else if idx + 1 == count {
                        format!("Branch {count} (right)")
                    } else {
                        format!("Branch {}", idx + 1)
                    };
                    let end = doc
                        .stitches
                        .iter()
                        .filter(|st| {
                            st.course >= raw_start
                                && st.carrier_ids.iter().any(|c| c.as_str() == *carrier)
                        })
                        .map(|st| st.course)
                        .max()
                        .and_then(|c| c.checked_add(1))?;
                    Some((label, end))
                })
                .collect();
            if branch_ends.len() == count
                && branch_ends.iter().any(|(_, end)| *end != branch_ends[0].1)
            {
                let summary: Vec<String> = branch_ends
                    .into_iter()
                    .map(|(label, end)| format!("{label} finishes at chart course {end}"))
                    .collect();
                let _ = writeln!(instr, "Asymmetric branch heights: {}.", summary.join("; "));
            }
        } else {
            let left_end = doc
                .metadata
                .get("left_branch_bind_off_course")
                .and_then(|v| v.parse::<u32>().ok())
                .and_then(|c| c.checked_add(1));
            let right_end = doc
                .metadata
                .get("right_branch_bind_off_course")
                .and_then(|v| v.parse::<u32>().ok())
                .and_then(|c| c.checked_add(1));
            if let (Some(l_end), Some(r_end)) = (left_end, right_end)
                && l_end != r_end
            {
                let _ = writeln!(
                    instr,
                    "Asymmetric branch heights: left branch finishes at chart course {l_end}; right branch finishes at chart course {r_end}."
                );
            }
        }
        if let Some(ids) = doc.metadata.get("held_neck_stitch_ids") {
            let label = if manual_gap_bind_off {
                "Manually bound-off gap source stitch IDs"
            } else {
                "Held neckline source stitch IDs"
            };
            let _ = writeln!(instr, "{label}: {}.\n", ascii_text(ids));
        }
    }
    if !doc.short_row_turns.is_empty() {
        let mut turns = doc.short_row_turns.clone();
        turns.sort_by_key(|t| (t.course, t.turn_wale));
        let _ = writeln!(instr, "## Short-row turns\n");
        for turn in &turns {
            let _ = writeln!(
                instr,
                "- Chart course {}: turn at wale {} (continue {:?}, anchored={})",
                turn.course + 1,
                turn.turn_wale,
                turn.dir_after,
                turn.anchored
            );
        }
        instr.push('\n');
    }
    if !doc.cable_groups.is_empty() {
        instr.push_str("## Cable crossings\n\n");
        instr.push_str("Read each crossing from the front of the chart. L/R indicates the loop's move toward lower/higher wales; F/B indicates whether it crosses in front or behind. Each mark is printed in the destination cell. Keep the loops in each group in their original order.\n\n");
        let mut groups: Vec<_> = doc.cable_groups.iter().collect();
        groups.sort_by_key(|g| (g.course, g.left_wales[0]));
        for group in groups {
            let layer = if group.left_in_front {
                "in front of"
            } else {
                "behind"
            };
            let _ = writeln!(
                instr,
                "- Course {}, Front bed: move the loops on wales {:?} to the right, {layer} the loops on wales {:?}, which move to the left.",
                group.course + 1,
                group.left_wales,
                group.right_wales,
            );
        }
        instr.push('\n');
    }
    let mut splits: Vec<_> = doc
        .stitches
        .iter()
        .filter(|stitch| stitch.split_to.is_some())
        .collect();
    splits.sort_by_key(|stitch| (stitch.course, stitch.bed, stitch.wale, stitch.id));
    if !splits.is_empty() {
        instr.push_str("## Split increases and retained loops\n\n");
        instr.push_str(
            "Charts show newly formed source stitches. An increase/split also retains its original parent loop at the stated destination, without adding a new chart cell there in that course. The inc and split symbols denote this exact topology; choose a hand technique that preserves both loops and their later parent references.\n\n",
        );
        for stitch in splits {
            let target = stitch.split_to.expect("selected split destination");
            let parent = stitch.parents[0].stitch_id;
            let _ = writeln!(
                instr,
                "- Course {}, source stitch {} ({}): form new loop {} at {} wale {} through parent loop {}; retain parent loop {} unchanged at {} wale {}. Later references to loop {} follow that retained loop.",
                stitch.course + 1,
                stitch.id,
                cyc_abbrev(stitch.kind),
                stitch.id,
                bed_label(stitch.bed),
                stitch.wale,
                parent,
                parent,
                bed_label(target.bed),
                target.wale,
                parent
            );
        }
        instr.push('\n');
    }
    // Build per-(course, bed) formatted rows once, then emit BOTH a human-friendly condensed
    // repeat-folded guide and the exact course-by-course reference!
    struct FormattedRow {
        course_1based: u32,
        bed: Bed,
        stitch_count: usize,
        raw_text: String,
        folded_text: String,
    }
    let mut formatted_rows: Vec<FormattedRow> = Vec::new();
    for course in 0..=max_c {
        for &bed in &beds {
            let present_wales: Vec<i32> = (min_w..=max_w)
                .filter(|&w| grid.contains_key(&(bed, course, w)))
                .collect();
            let (Some(&first_w), Some(&last_w)) = (present_wales.first(), present_wales.last())
            else {
                continue;
            };
            let stitch_count = present_wales.len();
            // Raw run-length encoding (kind only) for exact legacy reference lines
            let mut raw_runs: Vec<(Option<LoopKind>, usize)> = Vec::new();
            // Carrier-aware run-length encoding for condensed human-readable instructions
            let mut rich_runs: Vec<(Option<(LoopKind, String)>, usize)> = Vec::new();
            for wale in first_w..=last_w {
                let st_opt = grid.get(&(bed, course, wale));
                let kind_entry = st_opt.map(|s| s.kind);
                if let Some(last) = raw_runs.last_mut()
                    && last.0 == kind_entry
                {
                    last.1 += 1;
                } else {
                    raw_runs.push((kind_entry, 1));
                }
                let rich_entry = st_opt.map(|s| (s.kind, stitch_carrier_label(&s.carrier_ids)));
                if let Some(last) = rich_runs.last_mut()
                    && last.0 == rich_entry
                {
                    last.1 += 1;
                } else {
                    rich_runs.push((rich_entry, 1));
                }
            }
            let raw_tokens: Vec<String> = raw_runs
                .into_iter()
                .map(|(k, n)| match k {
                    Some(kind) => format!("{}{n}", cyc_abbrev(kind)),
                    None => format!("gap {n}"),
                })
                .collect();
            let rich_tokens: Vec<String> = rich_runs
                .into_iter()
                .map(|(entry, n)| match entry {
                    Some((kind, cid))
                        if (multi_carrier || cid.contains('+')) && !cid.is_empty() =>
                    {
                        format!("[C{}] {}{n}", ascii_text(&cid), cyc_abbrev(kind))
                    }
                    Some((kind, _)) => format!("{}{n}", cyc_abbrev(kind)),
                    None => format!("gap {n}"),
                })
                .collect();
            let folded_tokens = fold_stitch_repeats(&rich_tokens);
            formatted_rows.push(FormattedRow {
                course_1based: course + 1,
                bed,
                stitch_count,
                raw_text: raw_tokens.join(", "),
                folded_text: folded_tokens.join(", "),
            });
        }
    }

    // Condensed repeat-folded guide with identical-course consolidation and stitch-count deltas
    let _ = writeln!(instr, "## Condensed row-by-row guide\n");
    let mut prev_bed_count: BTreeMap<Bed, usize> = BTreeMap::new();
    let mut idx = 0usize;
    while idx < formatted_rows.len() {
        let start = &formatted_rows[idx];
        let mut end_idx = idx;
        if beds.len() == 1 {
            while end_idx + 1 < formatted_rows.len()
                && formatted_rows[end_idx + 1].bed == start.bed
                && formatted_rows[end_idx + 1].folded_text == start.folded_text
                && formatted_rows[end_idx + 1].stitch_count == start.stitch_count
                && formatted_rows[end_idx + 1].course_1based
                    == formatted_rows[end_idx].course_1based + 1
            {
                end_idx += 1;
            }
        }
        let end = &formatted_rows[end_idx];
        let delta_str = prev_bed_count
            .get(&start.bed)
            .map_or_else(String::new, |&prev| {
                let delta = start.stitch_count as isize - prev as isize;
                if delta != 0 {
                    format!(", {delta:+}")
                } else {
                    String::new()
                }
            });
        prev_bed_count.insert(start.bed, end.stitch_count);
        if start.course_1based == end.course_1based {
            let _ = writeln!(
                instr,
                "Course {} - {}: {} [{} sts{delta_str}]",
                start.course_1based,
                bed_label(start.bed),
                start.folded_text,
                start.stitch_count
            );
        } else {
            let span = end.course_1based - start.course_1based + 1;
            let _ = writeln!(
                instr,
                "Courses {}-{} ({span} courses) - {}: {} [{} sts{delta_str}]",
                start.course_1based,
                end.course_1based,
                bed_label(start.bed),
                start.folded_text,
                start.stitch_count
            );
        }
        idx = end_idx + 1;
    }

    let _ = writeln!(instr, "\n## Full course-by-course reference\n");
    for row in &formatted_rows {
        let _ = writeln!(
            instr,
            "Course {} - {}: {} [{} sts]",
            row.course_1based,
            bed_label(row.bed),
            row.raw_text,
            row.stitch_count
        );
    }

    let svg_sha256 = sha256_hex(svg.as_bytes());
    let pdf_sha256 = sha256_hex(&pdf_bytes);
    Ok(HandKnitExportBundle {
        svg_text: svg,
        pdf_bytes,
        instructions_text: instr,
        svg_sha256,
        pdf_sha256,
    })
}

const fn bed_label(bed: Bed) -> &'static str {
    match bed {
        Bed::Front => "Front bed",
        Bed::Back => "Back bed",
        Bed::FrontSlider => "Front slider",
        Bed::BackSlider => "Back slider",
    }
}

/// High-contrast, pastel cell tints for multi-carrier SVG charts (keeps black CYC symbols crisp).
/// Carrier 0 stays white; every secondary carrier (`index >= 1`) cycles through non-white tints
/// so higher-numbered carriers never visually collide with carrier 0.
const fn carrier_svg_fill(index: usize) -> &'static str {
    match index {
        0 => "#ffffff",
        n => match (n - 1) % 5 {
            0 => "#dbeafe",
            1 => "#fef3c7",
            2 => "#dcfce7",
            3 => "#fce7f3",
            _ => "#e0e7ff",
        },
    }
}

/// Soft grayscale fills for multi-carrier PDF tiles (carrier 0 stays white;
/// every secondary carrier (`index >= 1`) cycles through non-white grays so
/// carrier 6 on 6-carrier machines never collapses onto carrier 1's white fill).
const fn carrier_pdf_gray(index: usize) -> f64 {
    match index {
        0 => 1.0,
        n => match (n - 1) % 5 {
            0 => 0.90,
            1 => 0.80,
            2 => 0.72,
            3 => 0.64,
            _ => 0.56,
        },
    }
}

fn stitch_carrier_label(carriers: &[CarrierId]) -> String {
    match carriers {
        [] => String::new(),
        [only] => only.as_str().to_string(),
        many => many
            .iter()
            .map(CarrierId::as_str)
            .collect::<Vec<_>>()
            .join("+"),
    }
}

/// Fold consecutive repeating stitch blocks (period 2..=8) into standard knitting repeat prose
/// such as `*k2, p2* x6` so human hand-knitters do not have to parse ungrouped 100-token rows.
fn fold_stitch_repeats(tokens: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let n = tokens.len();
    let mut i = 0usize;
    while i < n {
        let mut best: Option<(usize, usize)> = None; // (period, reps)
        let max_p = 8usize.min((n - i) / 2);
        for p in 2..=max_p {
            let block = &tokens[i..i + p];
            let mut reps = 1usize;
            while i + (reps + 1) * p <= n && &tokens[i + reps * p..i + (reps + 1) * p] == block {
                reps += 1;
            }
            if reps >= 2 && p * reps >= 4 {
                let better = match best {
                    None => true,
                    Some((bp, br)) => p * reps > bp * br || (p * reps == bp * br && p < bp),
                };
                if better {
                    best = Some((p, reps));
                }
            }
        }
        if let Some((p, reps)) = best {
            out.push(format!("*{}* x{reps}", tokens[i..i + p].join(", ")));
            i += p * reps;
        } else {
            out.push(tokens[i].clone());
            i += 1;
        }
    }
    out
}

/// Dedicated acceptance check for human hand-knit CYC vector SVG outputs (`FTX-K07`).
#[must_use]
pub fn check_hand_knit_svg(text: &str, file: &str) -> Vec<CheckItem> {
    let parsed = parse(text);
    let root = parsed.as_ref();
    let attr = |k: &str| root.and_then(|r| r.get(k)).unwrap_or("").to_string();
    let (w, h, vb) = (attr("width"), attr("height"), attr("viewBox"));
    let mut mm_ok = root.is_some() && w.ends_with("mm") && h.ends_with("mm");
    if mm_ok {
        let v: Option<Vec<f64>> = vb.split_whitespace().map(|q| q.parse().ok()).collect();
        let num = |s: &str| s[..s.len() - 2].trim().parse::<f64>().ok();
        mm_ok = match (v, num(&w), num(&h)) {
            (Some(v), Some(wv), Some(hv)) => {
                v.len() == 4
                    && wv.is_finite()
                    && hv.is_finite()
                    && wv > 0.0
                    && hv > 0.0
                    && v[0] == 0.0
                    && v[1] == 0.0
                    && (v[2] - wv).abs() < 1e-6
                    && (v[3] - hv).abs() < 1e-6
            }
            _ => false,
        };
    }
    let no_transform_ok = root.is_some_and(|r| {
        !r.descendants()
            .into_iter()
            .any(|el| el.get("transform").is_some())
    });
    let has_element_id = |target: &str| {
        root.is_some_and(|r| {
            r.descendants()
                .into_iter()
                .any(|el| el.get("id") == Some(target))
        })
    };
    let svg_ns = attr("xmlns");
    let svg_ns_ok = root.is_some_and(|r| r.name == "svg" && svg_ns == "http://www.w3.org/2000/svg");
    vec![
        CheckItem {
            check: "hand_knit_svg.svg_namespace".to_string(),
            file: file.to_string(),
            ok: svg_ns_ok,
            detail: format!("xmlns={svg_ns}"),
        },
        CheckItem {
            check: "hand_knit_svg.no_transform".to_string(),
            file: file.to_string(),
            ok: no_transform_ok,
            detail: String::new(),
        },
        CheckItem {
            check: "hand_knit_svg.mm_units_viewbox".to_string(),
            file: file.to_string(),
            ok: mm_ok,
            detail: format!("width={w} height={h} viewBox={vb}"),
        },
        CheckItem {
            check: "hand_knit_svg.chart_and_calibration".to_string(),
            file: file.to_string(),
            ok: has_element_id("hand-knit-chart")
                && has_element_id("calibration-square-100mm")
                && has_element_id("cyc-legend"),
            detail: String::new(),
        },
        CheckItem {
            check: "hand_knit_svg.ascii_safe".to_string(),
            file: file.to_string(),
            ok: text.is_ascii(),
            detail: String::new(),
        },
    ]
}

/// Dedicated acceptance check for human hand-knit vector PDF outputs (`FTX-K07`).
#[must_use]
pub fn check_hand_knit_pdf(bytes: &[u8], file: &str) -> Vec<CheckItem> {
    let header_ok = bytes.starts_with(b"%PDF-1.");
    let eof_ok = bytes.ends_with(b"%%EOF\n") || bytes.ends_with(b"%%EOF\r\n");
    let objs = pdf_objects(bytes);
    let has_page = objs.values().any(|(dict, _)| {
        let s = String::from_utf8_lossy(dict);
        s.contains("/Type /Page") && !s.contains("/Type /Pages")
    });
    let has_decoded_stream = objs
        .values()
        .any(|(_, stream)| stream.as_ref().is_some_and(|st| !st.is_empty()));
    let has_font = objs
        .values()
        .any(|(dict, _)| String::from_utf8_lossy(dict).contains("/BaseFont /Helvetica"));
    vec![
        CheckItem {
            check: "hand_knit_pdf.header_and_eof".to_string(),
            file: file.to_string(),
            ok: header_ok && eof_ok,
            detail: format!("bytes={}", bytes.len()),
        },
        CheckItem {
            check: "hand_knit_pdf.pages_and_winansi_font".to_string(),
            file: file.to_string(),
            ok: has_page && has_decoded_stream && has_font,
            detail: format!("objects={}", objs.len()),
        },
    ]
}

const fn cyc_abbrev(kind: LoopKind) -> &'static str {
    match kind {
        LoopKind::Knit => "k",
        LoopKind::Purl => "p",
        LoopKind::Tuck => "yo/tuck",
        LoopKind::Slip => "sl",
        LoopKind::CastOn => "co",
        LoopKind::BindOff => "bo",
        LoopKind::Increase => "inc",
        LoopKind::Decrease => "k2tog",
        LoopKind::Split => "split",
        LoopKind::Cable => "cbl",
    }
}

fn emit_cyc_symbol_svg(out: &mut String, kind: LoopKind, x: f64, y: f64, s: f64) {
    let cx = x + 0.5 * s;
    let cy = y + 0.5 * s;
    match kind {
        LoopKind::Knit | LoopKind::CastOn | LoopKind::BindOff => {}
        LoopKind::Purl => {
            let _ = write!(
                out,
                r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="#111111"/>"##,
                cx = fnum(cx, 2),
                cy = fnum(cy, 2),
                r = fnum(s * 0.16, 2)
            );
        }
        LoopKind::Tuck => {
            let _ = write!(
                out,
                r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="#111111" stroke-width="0.28"/>"##,
                cx = fnum(cx, 2),
                cy = fnum(cy, 2),
                r = fnum(s * 0.24, 2)
            );
        }
        LoopKind::Decrease => {
            let _ = write!(
                out,
                r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#111111" stroke-width="0.32"/>"##,
                x1 = fnum(x + 0.2 * s, 2),
                y1 = fnum(y + 0.82 * s, 2),
                x2 = fnum(x + 0.8 * s, 2),
                y2 = fnum(y + 0.18 * s, 2)
            );
        }
        LoopKind::Increase | LoopKind::Split => {
            let _ = write!(
                out,
                r##"<polyline points="{x1},{y1} {cx},{y2} {x2},{y1}" fill="none" stroke="#111111" stroke-width="0.3"/>"##,
                x1 = fnum(x + 0.2 * s, 2),
                y1 = fnum(y + 0.22 * s, 2),
                cx = fnum(cx, 2),
                y2 = fnum(y + 0.82 * s, 2),
                x2 = fnum(x + 0.8 * s, 2)
            );
        }
        LoopKind::Slip => {
            let _ = write!(
                out,
                r##"<polyline points="{x1},{y1} {cx},{y2} {x2},{y1}" fill="none" stroke="#111111" stroke-width="0.28"/>"##,
                x1 = fnum(x + 0.22 * s, 2),
                y1 = fnum(y + 0.78 * s, 2),
                cx = fnum(cx, 2),
                y2 = fnum(y + 0.22 * s, 2),
                x2 = fnum(x + 0.78 * s, 2)
            );
        }
        LoopKind::Cable => {
            let _ = write!(
                out,
                r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#111111" stroke-width="0.3"/><line x1="{x1}" y1="{y2}" x2="{x2}" y2="{y1}" stroke="#111111" stroke-width="0.3"/>"##,
                x1 = fnum(x + 0.18 * s, 2),
                y1 = fnum(y + 0.18 * s, 2),
                x2 = fnum(x + 0.82 * s, 2),
                y2 = fnum(y + 0.82 * s, 2)
            );
        }
    }
}

fn emit_cyc_symbol_pdf(cv: &mut crate::pdf::Canvas, kind: LoopKind, x: f64, y: f64, s: f64) {
    let cx = x + 0.5 * s;
    let cy = y + 0.5 * s;
    cv.stroke_gray(0.0);
    cv.fill_gray(0.0);
    match kind {
        LoopKind::Knit | LoopKind::CastOn | LoopKind::BindOff => {}
        LoopKind::Purl => {
            let r = s * 0.16;
            cv.path(
                &[
                    Vec2::new(cx - r, cy),
                    Vec2::new(cx, cy - r),
                    Vec2::new(cx + r, cy),
                    Vec2::new(cx, cy + r),
                ],
                true,
            );
            cv.raw("f");
        }
        LoopKind::Tuck => {
            let r = s * 0.24;
            cv.path(
                &[
                    Vec2::new(cx - r, cy),
                    Vec2::new(cx, cy - r),
                    Vec2::new(cx + r, cy),
                    Vec2::new(cx, cy + r),
                ],
                true,
            );
            cv.raw("S");
        }
        LoopKind::Decrease => {
            cv.path(
                &[
                    Vec2::new(x + 0.2 * s, y + 0.82 * s),
                    Vec2::new(x + 0.8 * s, y + 0.18 * s),
                ],
                false,
            );
            cv.raw("S");
        }
        LoopKind::Increase | LoopKind::Split => {
            cv.path(
                &[
                    Vec2::new(x + 0.2 * s, y + 0.22 * s),
                    Vec2::new(cx, y + 0.82 * s),
                    Vec2::new(x + 0.8 * s, y + 0.22 * s),
                ],
                false,
            );
            cv.raw("S");
        }
        LoopKind::Slip => {
            cv.path(
                &[
                    Vec2::new(x + 0.22 * s, y + 0.78 * s),
                    Vec2::new(cx, y + 0.22 * s),
                    Vec2::new(x + 0.78 * s, y + 0.78 * s),
                ],
                false,
            );
            cv.raw("S");
        }
        LoopKind::Cable => {
            cv.path(
                &[
                    Vec2::new(x + 0.18 * s, y + 0.18 * s),
                    Vec2::new(x + 0.82 * s, y + 0.82 * s),
                ],
                false,
            );
            cv.raw("S");
            cv.path(
                &[
                    Vec2::new(x + 0.18 * s, y + 0.82 * s),
                    Vec2::new(x + 0.82 * s, y + 0.18 * s),
                ],
                false,
            );
            cv.raw("S");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knit::{
        export_brother_ayab, export_calibration_swatch_kit, export_kniterate_kc,
        refuse_proprietary_binary_target,
    };
    use ftx_core::RefusalCode;
    use ftx_pattern::knit::{
        CarrierId, GaugeSpec, MachineProfile, ParametricPanelSpec, ParentRef, SplitDestination,
        WearerAgeClass, compile_knit_doc, draft_calibration_swatch, draft_shaped_panel,
    };

    #[test]
    fn open_neck_instructions_include_the_actual_held_loops_and_shoulder_carriers() {
        let profile = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let doc = draft_shaped_panel(
            &ParametricPanelSpec {
                name: "open_neck_panel".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 180.0,
                chest_width_mm: 180.0,
                length_mm: 120.0,
                armhole_depth_mm: 40.0,
                armhole_inset_total_mm: 30.0,
                neck_width_mm: 60.0,
                neck_depth_mm: 20.0,
                rib_hem_courses: 4,
                cam_setting: 8.0,
                yarn_id: "test-yarn".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
        )
        .unwrap();
        let exported = export_hand_knit_document(&doc, "2026-11-27T08:00").unwrap();
        let guide = &exported.instructions_text;
        assert!(guide.contains(&doc.metadata["manual_finishing"]));
        let start: u32 = doc.metadata["shoulder_start_course"].parse().unwrap();
        assert!(guide.contains(&format!(
            "Start separate shoulder sections at chart course {}",
            start + 1
        )));
        assert!(guide.contains(&format!(
            "Left shoulder: carrier {}, first pass in increasing wale order",
            doc.metadata["left_shoulder_carrier"]
        )));
        assert!(guide.contains(&format!(
            "Right shoulder: carrier {}, first pass in decreasing wale order",
            doc.metadata["right_shoulder_carrier"]
        )));
        let held_ids = &doc.metadata["held_neck_stitch_ids"];
        assert!(guide.contains(&format!("Held neckline source stitch IDs: {held_ids}.")));
        // Split neckline courses must preserve the open center gap rather than merging shoulders!
        assert!(
            guide.contains(", gap "),
            "split shoulder courses must preserve interior neckline gaps in written guide:\n{guide}"
        );
        // PDF stream must include the pure-vector CYC legend alongside the 100 mm square.
        let pdf_streams: String = pdf_objects(&exported.pdf_bytes)
            .values()
            .filter_map(|(_, s)| s.as_ref())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        assert!(pdf_streams.contains(r"Knit \(RS\) / Purl \(WS\)"));
        assert!(pdf_streams.contains("Cable crossing"));
        for id in held_ids.split(',').map(|id| id.parse::<u32>().unwrap()) {
            let source = doc.stitches.iter().find(|stitch| stitch.id == id).unwrap();
            assert_eq!(source.course, start - 1);
            assert!(
                doc.stitches
                    .iter()
                    .all(|stitch| stitch.parents.iter().all(|parent| parent.stitch_id != id))
            );
            assert!(
                exported
                    .svg_text
                    .contains(&format!("id=\"hand-knit-stitch-{id}\""))
            );
        }
    }

    #[test]
    fn front_and_back_stitches_survive_each_chart_and_written_course() {
        let profile = MachineProfile::kniterate_7e();
        let mut doc = draft_calibration_swatch(&profile, "test-yarn", 4, 2, &[6.0]).unwrap();
        let id_offset = doc.stitches.len() as u32;
        let back: Vec<_> = doc
            .stitches
            .iter()
            .cloned()
            .map(|mut stitch| {
                stitch.id += id_offset;
                stitch.bed = Bed::Back;
                for parent in &mut stitch.parents {
                    parent.stitch_id += id_offset;
                }
                if stitch.kind == LoopKind::Knit {
                    stitch.kind = LoopKind::Purl;
                }
                stitch
            })
            .collect();
        doc.stitches.extend(back);
        let exported = export_hand_knit_document(&doc, "2026-11-27T08:00").unwrap();

        let root = parse(&exported.svg_text).unwrap();
        let descendants = root.descendants();
        let cells: Vec<_> = descendants
            .iter()
            .filter(|element| element.get("data-bed").is_some())
            .collect();
        assert_eq!(cells.len(), doc.stitches.len());
        for stitch in &doc.stitches {
            let id = format!("hand-knit-stitch-{}", stitch.id);
            let cell = cells
                .iter()
                .find(|element| element.get("id") == Some(id.as_str()))
                .expect("every source stitch has its own vector cell");
            assert_eq!(cell.get("data-bed"), Some(stitch.bed.knitout_prefix()));
            assert_eq!(
                cell.get("data-course").unwrap().parse::<u32>().unwrap(),
                stitch.course
            );
            assert_eq!(
                cell.get("data-wale").unwrap().parse::<i32>().unwrap(),
                stitch.wale
            );
            if matches!(stitch.kind, LoopKind::Knit | LoopKind::Purl) {
                assert_eq!(
                    cell.children.iter().any(|element| element.name == "circle"),
                    stitch.kind == LoopKind::Purl,
                    "opposite-bed symbol must not replace this stitch"
                );
            }
        }
        assert!(exported.svg_text.contains("Front bed - wales 0 to 3"));
        assert!(exported.svg_text.contains("Back bed - wales 0 to 3"));
        assert!(
            exported
                .instructions_text
                .contains("Course 2 - Front bed: k4")
        );
        assert!(
            exported
                .instructions_text
                .contains("Course 2 - Back bed: p4")
        );
        assert!(!exported.instructions_text.contains("(WS)"));

        let objects = pdf_objects(&exported.pdf_bytes);
        let page_count = objects
            .values()
            .filter(|(dict, _)| {
                let text = String::from_utf8_lossy(dict);
                text.contains("/Type /Page") && !text.contains("/Type /Pages")
            })
            .count();
        assert_eq!(page_count, 2);
        let streams: Vec<_> = objects
            .values()
            .filter_map(|(_, stream)| stream.as_ref())
            .map(|stream| String::from_utf8_lossy(stream))
            .collect();
        for bed in ["Front bed", "Back bed"] {
            assert_eq!(
                streams.iter().filter(|stream| stream.contains(bed)).count(),
                1
            );
        }
        assert!(
            check_hand_knit_svg(&exported.svg_text, "two-beds.svg")
                .iter()
                .all(|check| check.ok)
        );
        assert!(
            check_hand_knit_pdf(&exported.pdf_bytes, "two-beds.pdf")
                .iter()
                .all(|check| check.ok)
        );

        // Source storage order is not chart order; neither bed wins by appearing last.
        doc.stitches.reverse();
        let reordered = export_hand_knit_document(&doc, "2026-11-27T08:00").unwrap();
        assert_eq!(exported.svg_text, reordered.svg_text);
        assert_eq!(exported.pdf_bytes, reordered.pdf_bytes);
        assert_eq!(exported.instructions_text, reordered.instructions_text);
    }

    #[test]
    fn cable_group_width_and_layer_survive_svg_pdf_and_written_instructions() {
        use ftx_pattern::knit::{CableGroup, apply_cable_crossings};

        let profile = MachineProfile::kniterate_7e();
        let plain = draft_calibration_swatch(&profile, "test-yarn", 4, 2, &[6.0]).unwrap();
        for (left_in_front, marks, layer) in [
            (true, ["LB", "RF", "RF"], "in front of"),
            (false, ["LF", "RB", "RB"], "behind"),
        ] {
            let group = CableGroup {
                course: 1,
                left_wales: vec![0, 1],
                right_wales: vec![2],
                left_in_front,
            };
            let mut doc = apply_cable_crossings(&plain, &[group]).unwrap();
            let bundle = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap();
            let streams: String = pdf_objects(&bundle.pdf_bytes)
                .values()
                .filter_map(|(_, stream)| stream.as_ref())
                .map(|stream| String::from_utf8_lossy(stream).into_owned())
                .collect();
            for (wale, mark) in marks.into_iter().enumerate() {
                let cell_start = format!("data-course=\"1\" data-wale=\"{wale}\"");
                let (_, cell) = bundle.svg_text.split_once(&cell_start).unwrap();
                let (cell, _) = cell.split_once("</g>").unwrap();
                assert!(cell.contains(&format!(">{mark}</text>")));
                assert!(streams.contains(&format!("({mark})")));
            }
            assert!(bundle.instructions_text.contains(&format!(
                "Course 2, Front bed: move the loops on wales [0, 1] to the right, {layer} the loops on wales [2], which move to the left."
            )));
            doc.stitches.reverse();
            let reordered = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap();
            assert_eq!(bundle.instructions_text, reordered.instructions_text);
            assert_eq!(bundle.pdf_bytes, reordered.pdf_bytes);
            assert_eq!(bundle.svg_text, reordered.svg_text);

            let mut ungrouped = doc.clone();
            ungrouped.cable_groups.clear();
            assert_eq!(
                export_hand_knit_document(&ungrouped, "2026-11-28T12:00")
                    .unwrap_err()
                    .code,
                RefusalCode::InvalidDocument
            );
            doc.cable_groups[0].course = 0;
            assert_eq!(
                export_hand_knit_document(&doc, "2026-11-28T12:00")
                    .unwrap_err()
                    .code,
                RefusalCode::InvalidDocument
            );
        }
    }

    #[test]
    fn split_guide_preserves_new_and_retained_loop_addresses_and_source_order() {
        let profile = MachineProfile::kniterate_7e();
        let mut doc = draft_calibration_swatch(&profile, "test-yarn", 4, 2, &[6.0]).unwrap();
        let seed = doc.stitches[0].clone();
        doc.name = "split guide regression".into();
        doc.stitches.clear();
        doc.yarn_runs.clear();
        let entries = [
            (0, Bed::Front, 2, LoopKind::CastOn, None, None),
            (0, Bed::Back, 8, LoopKind::CastOn, None, None),
            (
                1,
                Bed::Front,
                2,
                LoopKind::Increase,
                Some(0),
                Some(SplitDestination {
                    bed: Bed::Back,
                    wale: 2,
                }),
            ),
            (
                1,
                Bed::Back,
                8,
                LoopKind::Split,
                Some(1),
                Some(SplitDestination {
                    bed: Bed::Front,
                    wale: 8,
                }),
            ),
            (2, Bed::Front, 2, LoopKind::Knit, Some(2), None),
            (2, Bed::Back, 2, LoopKind::Knit, Some(0), None),
            (2, Bed::Back, 8, LoopKind::Knit, Some(3), None),
            (2, Bed::Front, 8, LoopKind::Knit, Some(1), None),
        ];
        for (id, (course, bed, wale, kind, parent, split_to)) in entries.into_iter().enumerate() {
            let mut stitch = seed.clone();
            stitch.id = id as u32;
            stitch.course = course;
            stitch.bed = bed;
            stitch.wale = wale;
            stitch.kind = kind;
            stitch.parents = parent
                .map(|stitch_id| ParentRef {
                    stitch_id,
                    stack_pos: 0,
                })
                .into_iter()
                .collect();
            stitch.split_to = split_to;
            doc.stitches.push(stitch);
        }
        let exported = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap();
        let guide = &exported.instructions_text;
        let increase = "Course 2, source stitch 2 (inc): form new loop 2 at Front bed wale 2 through parent loop 0; retain parent loop 0 unchanged at Back bed wale 2.";
        let split = "Course 2, source stitch 3 (split): form new loop 3 at Back bed wale 8 through parent loop 1; retain parent loop 1 unchanged at Front bed wale 8.";
        assert!(guide.contains(increase));
        assert!(guide.contains(split));
        assert!(guide.contains("Later references to loop 0 follow that retained loop."));
        assert!(guide.contains("Later references to loop 1 follow that retained loop."));
        assert!(exported.svg_text.contains("Increase / split: see guide"));
        assert!(!exported.svg_text.contains("M1 / Increase"));
        let streams: String = pdf_objects(&exported.pdf_bytes)
            .values()
            .filter_map(|(_, stream)| stream.as_ref())
            .map(|stream| String::from_utf8_lossy(stream).into_owned())
            .collect();
        assert!(streams.contains("Increase / split: see guide"));
        assert!(!streams.contains("M1 / Increase"));
        doc.stitches.reverse();
        let reordered = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap();
        assert_eq!(exported.instructions_text, reordered.instructions_text);
        assert_eq!(exported.svg_text, reordered.svg_text);
        assert_eq!(exported.pdf_bytes, reordered.pdf_bytes);
    }

    #[test]
    fn a4_tiles_preserve_every_cell_and_bed_across_both_page_boundaries() {
        let profile = MachineProfile::kniterate_7e();
        let mut doc = draft_calibration_swatch(&profile, "test-yarn", 4, 2, &[6.0]).unwrap();
        let seed = doc.stitches[0].clone();
        doc.stitches.clear();
        // Sparse, signed-wale geometry straddles both tile boundaries. The last tile is
        // partial in both directions, so missed or duplicated edge cells are observable.
        for bed in [Bed::Front, Bed::Back] {
            for course in [0, 3, 4, 42] {
                for wale in [-5, 47, 48, 51] {
                    let mut stitch = seed.clone();
                    stitch.id = doc.stitches.len() as u32;
                    stitch.bed = bed;
                    stitch.course = course;
                    stitch.wale = wale;
                    doc.stitches.push(stitch);
                }
            }
        }
        let exported = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap();
        let objects = pdf_objects(&exported.pdf_bytes);
        let mut cells = BTreeSet::new();
        let mut stitched = BTreeSet::new();
        let mut pages = 0;
        for (dict, _) in objects.values() {
            let dict = String::from_utf8_lossy(dict);
            if !dict.contains("/FTXKnitTile") {
                continue;
            }
            pages += 1;
            let tokens: Vec<_> = dict.split_whitespace().collect();
            let field = |name: &str| tokens.iter().position(|token| *token == name).unwrap() + 1;
            let media = field("/MediaBox");
            let width: f64 = tokens[media + 2].parse().unwrap();
            let height: f64 = tokens[media + 3].trim_end_matches(']').parse().unwrap();
            assert!((width / crate::pdf::PT_PER_MM - 210.0).abs() < 0.001);
            assert!((height / crate::pdf::PT_PER_MM - 297.0).abs() < 0.001);
            let bed = tokens[field("/Bed")].trim_start_matches('/');
            let wale_field = field("/Wales");
            let first_wale: i32 = tokens[wale_field].trim_start_matches('[').parse().unwrap();
            let last_wale: i32 = tokens[wale_field + 1]
                .trim_end_matches(']')
                .parse()
                .unwrap();
            let course_field = field("/Courses");
            let first_course: u32 = tokens[course_field]
                .trim_start_matches('[')
                .parse()
                .unwrap();
            let last_course: u32 = tokens[course_field + 1]
                .trim_end_matches(']')
                .parse()
                .unwrap();
            assert_eq!(tokens[field("/CellSizeMm")], "3");
            let content_id: u32 = tokens[field("/Contents")].parse().unwrap();
            let stream = String::from_utf8_lossy(objects[&content_id].1.as_ref().unwrap());
            assert!(stream.contains("100 mm x 100 mm Print Scale Verification Square"));
            assert!(stream.contains("Print A4 at 100% / Actual size"));
            let lines: Vec<_> = stream.lines().collect();
            let mut page_cells = 0;
            let mut calibration_squares = 0;
            for pair in lines.windows(2) {
                let coordinates: Vec<_> = pair[0].split_whitespace().collect();
                if coordinates.len() != 13 || coordinates[12] != "h" {
                    continue;
                }
                let x: f64 = coordinates[0].parse().unwrap();
                let y: f64 = coordinates[1].parse().unwrap();
                let right: f64 = coordinates[3].parse().unwrap();
                let bottom: f64 = coordinates[7].parse().unwrap();
                if (right - x - 100.0).abs() < 1e-6 && (bottom - y - 100.0).abs() < 1e-6 {
                    calibration_squares += 1;
                    assert!(x >= 15.0 && right <= 195.0 && y >= 15.0 && bottom <= 282.0);
                }
                if (right - x - 3.0).abs() > 1e-6 || (bottom - y - 3.0).abs() > 1e-6 {
                    continue;
                }
                assert!(x >= 25.0 && right <= 185.0 && y >= 43.0 && bottom <= 161.0);
                let wale = first_wale + ((x - 25.0) / 3.0).round() as i32;
                let course = last_course - ((y - 43.0) / 3.0).round() as u32;
                assert!((first_wale..=last_wale).contains(&wale));
                assert!((first_course..=last_course).contains(&course));
                let address = (bed.to_string(), course, wale);
                assert!(
                    cells.insert(address.clone()),
                    "duplicated chart cell {address:?}"
                );
                if pair[1] == "S" {
                    stitched.insert(address);
                } else {
                    assert_eq!(pair[1], "f", "no-stitch cells remain shaded");
                }
                page_cells += 1;
            }
            assert_eq!(calibration_squares, 1);
            assert_eq!(
                page_cells,
                (last_wale - first_wale + 1) as u32 * (last_course - first_course + 1)
            );
        }
        assert_eq!(pages, 8);
        assert_eq!(cells.len(), 57 * 43 * 2);
        let expected = doc
            .stitches
            .iter()
            .map(|stitch| {
                (
                    stitch.bed.knitout_prefix().to_string(),
                    stitch.course,
                    stitch.wale,
                )
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(stitched, expected);
        assert!(
            exported
                .instructions_text
                .contains("8 pages, 2 tile rows x 2 tile columns per bed")
        );
        assert!(
            exported
                .instructions_text
                .contains("not actual fabric dimensions")
        );
        doc.stitches.reverse();
        let reordered = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap();
        assert_eq!(exported.pdf_bytes, reordered.pdf_bytes);
    }

    #[test]
    fn excessive_a4_page_counts_refuse_before_rendering() {
        let profile = MachineProfile::kniterate_7e();
        let mut doc = draft_calibration_swatch(&profile, "test-yarn", 4, 2, &[6.0]).unwrap();
        let seed = doc.stitches[0].clone();
        doc.stitches.clear();
        for bed in [Bed::Front, Bed::Back] {
            for course in [0, 4999] {
                let mut stitch = seed.clone();
                stitch.id = doc.stitches.len() as u32;
                stitch.bed = bed;
                stitch.course = course;
                stitch.wale = 0;
                doc.stitches.push(stitch);
            }
        }
        let refusal = export_hand_knit_document(&doc, "2026-11-28T12:00").unwrap_err();
        assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
        assert!(refusal.message.contains("512-page limit"));
    }

    #[test]
    fn chart_refuses_same_bed_collisions_and_bounds_all_rendered_panels() {
        let profile = MachineProfile::kniterate_7e();
        let doc = draft_calibration_swatch(&profile, "test-yarn", 4, 2, &[6.0]).unwrap();
        let mut duplicate = doc.clone();
        let mut other = duplicate.stitches[0].clone();
        other.id = duplicate.stitches.len() as u32;
        duplicate.stitches.push(other);
        duplicate.validate().unwrap();
        assert_eq!(
            export_hand_knit_document(&duplicate, "2026-11-27T08:00")
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );

        let mut large = doc;
        large.stitches.truncate(2);
        large.stitches[1].course = 1000;
        large.stitches[1].wale = 299;
        large.stitches[1].bed = Bed::Back;
        large.validate().unwrap();
        assert_eq!(
            export_hand_knit_document(&large, "2026-11-27T08:00")
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
    }

    #[test]
    fn full_tier_a_and_tier_b_knitting_export_suite_passes() {
        // 1. Kniterate 7E actual pass-format swatch with independent read-back.
        let kniterate = MachineProfile::kniterate_7e();
        let kit = export_calibration_swatch_kit(
            &kniterate,
            "wool-200tex",
            "mat-sha-test",
            24,
            10,
            &[6.0, 8.0],
        )
        .unwrap();
        assert!(!kit.knitout.cert.hardware_execution_authorized);
        assert!(!kit.qualification_template.was_washed_and_blocked);

        let compiled =
            compile_knit_doc(&kit.doc, &kniterate, None, Some("mat-sha-test"), None).unwrap();
        assert!(kit.knitout.knitout_text.starts_with(";!knitout-2"));
        let kcode = export_kniterate_kc(&compiled, &kniterate).unwrap();
        assert!(kcode.kc_text.starts_with("HOME\nRACK:0\n"));
        assert_eq!(
            kcode.verification.program_sha256,
            compiled.cert.program_sha256
        );
        assert!(!kcode.verification.hardware_execution_authorized);

        // 2. Brother KH-930 AYAB 1-bit PNG + synchronized checklist
        let kh930 = MachineProfile::brother_kh930_ayab();
        let ayab_doc = draft_calibration_swatch(&kh930, "wool-150tex", 20, 8, &[5.0]).unwrap();
        let ayab_compiled = compile_knit_doc(&ayab_doc, &kh930, None, None, None).unwrap();
        let ayab = export_brother_ayab(&ayab_doc, &kh930, &ayab_compiled).unwrap();
        assert!(ayab.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(ayab.png_bytes[24], 1); // 1-bit depth
        assert_eq!(ayab.png_bytes[25], 3); // indexed palette
        assert!(!ayab.checklist.automated_carriage_control);

        // 3. Human hand-knit pure-vector CYC SVG & PDF + dedicated acceptance checks
        let hand = export_hand_knit_document(&kit.doc, "2026-11-27T08:00").unwrap();
        let svg_checks = check_hand_knit_svg(&hand.svg_text, "swatch.svg");
        assert!(
            svg_checks.iter().all(|c| c.ok),
            "SVG checks: {svg_checks:?}"
        );
        let pdf_checks = check_hand_knit_pdf(&hand.pdf_bytes, "swatch.pdf");
        assert!(
            pdf_checks.iter().all(|c| c.ok),
            "PDF checks: {pdf_checks:?}"
        );

        // 4. Tier-B Shima Seiki direct proprietary binary refused fail-closed
        let shima = MachineProfile::shima_seiki_12e_handoff();
        let err = refuse_proprietary_binary_target(&shima, ".dat").unwrap_err();
        assert_eq!(err.code, RefusalCode::OpaqueProprietaryTarget);
    }

    #[test]
    fn knit_exporters_fail_closed_without_silent_clamping_or_false_svg_negatives() {
        let kniterate = MachineProfile::kniterate_7e();
        let mut doc = draft_calibration_swatch(&kniterate, "wool-200tex", 12, 4, &[6.0]).unwrap();
        // Pattern whose name contains "transform" must NOT trigger SVG no_transform false negative!
        doc.name = "transformer_vest".to_string();
        let hand = export_hand_knit_document(&doc, "2026-11-27T08:00").unwrap();
        assert!(
            check_hand_knit_svg(&hand.svg_text, "vest.svg")
                .iter()
                .all(|c| c.ok)
        );
        // Actual SVG transform attribute MUST still fail!
        let bad_svg = hand.svg_text.replace(
            r#"<g id="cyc-legend">"#,
            r#"<g id="cyc-legend" transform="scale(2)">"#,
        );
        assert!(
            !check_hand_knit_svg(&bad_svg, "bad.svg")
                .iter()
                .all(|c| c.ok)
        );
        // PDF with only /Type /Pages and no page/stream must fail check_hand_knit_pdf
        let fake_pdf =
            b"%PDF-1.4\n1 0 obj\n<< /Type /Pages /BaseFont /Helvetica >>\nendobj\n%%EOF\n";
        assert!(
            !check_hand_knit_pdf(fake_pdf, "fake.pdf")
                .iter()
                .all(|c| c.ok)
        );

        // Extreme wale span refused cleanly with BudgetExceeded instead of overflowing/OOMing
        let mut huge_doc = doc.clone();
        huge_doc.stitches[0].wale = i32::MIN + 1;
        huge_doc.stitches[1].wale = i32::MAX - 1;
        assert_eq!(
            export_hand_knit_document(&huge_doc, "2026-11-27T08:00")
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );

        // Kniterate validates the program digest and machine before its backend refusal.
        let compiled = compile_knit_doc(&doc, &kniterate, None, None, None).unwrap();
        let mut tampered = compiled.clone();
        tampered
            .program
            .ops
            .push(ftx_pattern::knit::KnitoutOp::Comment {
                text: "tamper".to_string(),
            });
        assert_eq!(
            export_kniterate_kc(&tampered, &kniterate).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        let mut bad_prof = kniterate.clone();
        bad_prof.min_carrier_spacing = 1;
        assert_eq!(
            export_kniterate_kc(&compiled, &bad_prof).unwrap_err().code,
            RefusalCode::MachineStateInfeasible
        );

        // Brother AYAB refuses mismatched cert machine hash
        let kh930 = MachineProfile::brother_kh930_ayab();
        assert_eq!(
            export_brother_ayab(&doc, &kh930, &compiled)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // Short-row turns appear explicitly in written hand-knit instructions, and comment-only
        // SVG ids cannot spoof check_hand_knit_svg.
        let mut sr_doc = doc.clone();
        sr_doc
            .short_row_turns
            .push(ftx_pattern::knit::ShortRowTurn {
                course: 2,
                turn_wale: 5,
                dir_after: ftx_pattern::knit::CourseDir::Minus,
                anchored: true,
            });
        let sr_hand = export_hand_knit_document(&sr_doc, "2026-11-27T08:00").unwrap();
        assert!(sr_hand.instructions_text.contains("## Short-row turns"));
        assert!(
            sr_hand
                .instructions_text
                .contains("Chart course 3: turn at wale 5")
        );
        let spoofed_svg = sr_hand
            .svg_text
            .replace(r#"<g id="cyc-legend">"#, r#"<!-- id="cyc-legend" --><g>"#);
        assert!(
            !check_hand_knit_svg(&spoofed_svg, "spoofed.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            sr_hand
                .svg_text
                .contains(r#"xmlns="http://www.w3.org/2000/svg""#),
            "hand-knit SVG must declare the W3C SVG XML namespace so browsers and vector editors render it"
        );
        let bad_ns_svg = sr_hand.svg_text.replace(
            r#"xmlns="http://www.w3.org/2000/svg""#,
            r#"xmlns="urn:fabric-pattern:export:1""#,
        );
        assert!(
            !check_hand_knit_svg(&bad_ns_svg, "bad_ns.svg")
                .iter()
                .all(|c| c.ok),
            "check_hand_knit_svg must reject non-W3C root SVG namespaces"
        );
    }

    #[test]
    fn repeat_folding_column_numbers_carrier_tinting_and_yarn_bom_render_cleanly() {
        use ftx_pattern::knit::{
            CarrierId, GaugeSpec, MachineProfile, ParametricPanelSpec, StitchTexture, TextureZone,
            WearerAgeClass, apply_stitch_texture, draft_shaped_panel,
        };

        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(1.6),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "fair_isle_hand_chart".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            hem_width_mm: 80.0,
            chest_width_mm: 80.0,
            length_mm: 50.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 4.0,
            yarn_id: "merino-cream".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let base = draft_shaped_panel(&spec, &gauge, &profile).unwrap();
        let fair_isle = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-navy".to_string(),
                motif_rows: vec!["..##".to_string(), "##..".to_string()],
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats: false,
            },
            &TextureZone::default(),
            &profile,
        )
        .unwrap();
        let exported = export_hand_knit_document(&fair_isle.doc, "2026-11-30T12:00").unwrap();
        assert!(
            check_hand_knit_svg(&exported.svg_text, "fair-isle.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            check_hand_knit_pdf(&exported.pdf_bytes, "fair-isle.pdf")
                .iter()
                .all(|c| c.ok)
        );
        // Multi-carrier SVG includes pastel tint fill and carrier legend
        assert!(exported.svg_text.contains(r#"id="carrier-legend""#));
        assert!(exported.svg_text.contains(r##"fill="#dbeafe""##));
        assert!(exported.svg_text.contains("Carrier 2: merino-navy"));
        // Multi-carrier A4 PDF tiles also include a grayscale carrier swatch legend
        let pdf_streams: String = pdf_objects(&exported.pdf_bytes)
            .values()
            .filter_map(|(_, s)| s.as_ref())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        assert!(pdf_streams.contains("Yarn Carriers / Colors"));
        assert!(pdf_streams.contains("Carrier 1: merino-cream"));
        assert!(pdf_streams.contains("Carrier 2: merino-navy"));
        // Bold 5x5 guide lines exist in SVG
        assert!(exported.svg_text.contains(r#"stroke-width="0.46""#));
        // Written guide includes yarn BOM, condensed repeat folding, and stitch counts
        assert!(
            exported
                .instructions_text
                .contains("## Pattern summary and yarn estimate")
        );
        assert!(
            exported
                .instructions_text
                .contains("## Condensed row-by-row guide")
        );
        assert!(exported.instructions_text.contains("*[C1] k2, [C2] k2* x"));
        assert!(exported.instructions_text.contains("est "));
        assert!(exported.instructions_text.contains("200 tex"));
    }

    #[test]
    fn manual_gap_multi_branch_and_asymmetric_shoulder_instructions_do_not_contradict_finishing() {
        use ftx_pattern::knit::{
            GaugeSpec, MachineProfile, OutlinePanelSpec, WearerAgeClass, draft_outline_panel,
        };

        let hand_profile = MachineProfile::hand_knit(4.0);
        let hand_gauge = GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: hand_profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: None,
            relaxed_after_wash: true,
        };
        let crown_spec = OutlinePanelSpec {
            name: "three_prong_crown".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: vec![
                [0.0, 0.0],
                [160.0, 0.0],
                [160.0, 110.0],
                [120.0, 110.0],
                [120.0, 60.0],
                [100.0, 60.0],
                [100.0, 110.0],
                [60.0, 110.0],
                [60.0, 60.0],
                [40.0, 60.0],
                [40.0, 110.0],
                [0.0, 110.0],
            ],
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: hand_profile.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        let crown = draft_outline_panel(&crown_spec, &hand_gauge, &hand_profile).unwrap();
        let crown_export = export_hand_knit_document(&crown.doc, "2026-12-03T15:00").unwrap();
        assert!(
            check_hand_knit_svg(&crown_export.svg_text, "crown.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            check_hand_knit_pdf(&crown_export.pdf_bytes, "crown.pdf")
                .iter()
                .all(|c| c.ok)
        );
        let guide = &crown_export.instructions_text;
        assert!(
            guide.contains("Secure and bind off the gap loops before starting the branches"),
            "guide should match manual_before_branches finishing:\n{guide}"
        );
        assert!(
            !guide.contains("Keep the neckline loops on hold"),
            "manual_before_branches guide must not contradict itself by saying keep on hold:\n{guide}"
        );
        assert!(guide.contains("Branch 1 (left): carrier"));
        assert!(guide.contains("Branch 2: carrier"));
        assert!(guide.contains("Branch 3 (right): carrier"));
        assert!(guide.contains("Manually bound-off gap source stitch IDs:"));
        assert!(!guide.contains("Held neckline source stitch IDs:"));

        // Asymmetric 2-branch manual AYAB panel reports distinct branch completion chart courses.
        let ayab = MachineProfile::brother_kh930_ayab();
        let ayab_gauge = GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: ayab.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: None,
            relaxed_after_wash: true,
        };
        let asym_spec = OutlinePanelSpec {
            name: "asymmetric_ayab_shoulders".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: vec![
                [0.0, 0.0],
                [100.0, 0.0],
                [100.0, 130.0],
                [60.0, 130.0],
                [60.0, 60.0],
                [40.0, 60.0],
                [40.0, 100.0],
                [0.0, 100.0],
            ],
            rib_hem_courses: 0,
            cam_setting: 6.0,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: ayab.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        let asym = draft_outline_panel(&asym_spec, &ayab_gauge, &ayab).unwrap();
        let asym_export = export_hand_knit_document(&asym.doc, "2026-12-03T15:00").unwrap();
        let asym_guide = &asym_export.instructions_text;
        assert!(
            asym_guide.contains("Asymmetric branch heights: left branch finishes at chart course"),
            "asymmetric shoulder guide should report unequal branch completion courses:\n{asym_guide}"
        );
        assert!(asym_guide.contains("Manually bound-off gap source stitch IDs:"));
        assert!(!asym_guide.contains("Keep the neckline loops on hold"));
    }

    #[test]
    fn divided_hem_and_asymmetric_three_branch_guides_report_exact_courses_and_carriers() {
        use ftx_pattern::knit::{
            GaugeSpec, MachineProfile, OutlinePanelSpec, WearerAgeClass, draft_outline_panel,
        };

        let hand_profile = MachineProfile::hand_knit(4.0);
        let hand_gauge = GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: hand_profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: None,
            relaxed_after_wash: true,
        };

        // 1. Divided hem (M-hem / two lower sections joining into one body).
        let hem_spec = OutlinePanelSpec {
            name: "divided_hem_panel".to_string(),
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
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: hand_profile.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        let hem = draft_outline_panel(&hem_spec, &hand_gauge, &hand_profile).unwrap();
        let join: u32 = hem.doc.metadata["hem_join_course"].parse().unwrap();
        let hem_export = export_hand_knit_document(&hem.doc, "2026-12-03T20:00").unwrap();
        assert!(
            check_hand_knit_svg(&hem_export.svg_text, "hem.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            check_hand_knit_pdf(&hem_export.pdf_bytes, "hem.pdf")
                .iter()
                .all(|c| c.ok)
        );
        let hem_guide = &hem_export.instructions_text;
        assert!(
            hem_guide.contains("## Divided hem construction")
                && hem_guide.contains(&format!("through chart course {join}"))
                && hem_guide.contains(&format!(
                    "- Left lower hem: carrier {}.",
                    hem.doc.metadata["hem_left_carrier"]
                ))
                && hem_guide.contains(&format!(
                    "- Right lower hem: carrier {}.",
                    hem.doc.metadata["hem_right_carrier"]
                ))
                && hem_guide.contains(&format!(
                    "At chart course {}, join both lower sections into one continuous body row using carrier {} ",
                    join + 1,
                    hand_profile.carrier_ids[0].as_str()
                ))
                && hem_guide.contains("and retire carrier "),
            "divided-hem guide should document both lower sections and the join:\n{hem_guide}"
        );

        // 2. Three-prong crown where outer branches match in height while the middle branch is taller.
        let tall_mid_spec = OutlinePanelSpec {
            name: "tall_middle_crown".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: vec![
                [0.0, 0.0],
                [160.0, 0.0],
                [160.0, 100.0],
                [120.0, 100.0],
                [120.0, 60.0],
                [100.0, 60.0],
                [100.0, 130.0],
                [60.0, 130.0],
                [60.0, 60.0],
                [40.0, 60.0],
                [40.0, 100.0],
                [0.0, 100.0],
            ],
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: hand_profile.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        let crown = draft_outline_panel(&tall_mid_spec, &hand_gauge, &hand_profile).unwrap();
        let crown_export = export_hand_knit_document(&crown.doc, "2026-12-03T20:00").unwrap();
        assert!(
            check_hand_knit_svg(&crown_export.svg_text, "tall_crown.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            check_hand_knit_pdf(&crown_export.pdf_bytes, "tall_crown.pdf")
                .iter()
                .all(|c| c.ok)
        );
        let crown_guide = &crown_export.instructions_text;
        assert!(
            crown_guide.contains(
                "Asymmetric branch heights: Branch 1 (left) finishes at chart course 11; Branch 2 finishes at chart course 14; Branch 3 (right) finishes at chart course 11."
            ),
            "asymmetric 3-branch guide must report every branch completion chart course:\n{crown_guide}"
        );
    }

    #[test]
    fn hand_knit_preserves_plated_multi_carrier_stitches_in_svg_and_guide() {
        let hand = MachineProfile::hand_knit(4.0);
        let mut doc = draft_calibration_swatch(&hand, "merino-main", 6, 4, &[7.0]).unwrap();
        // Add a second carrier yarn run and plate two stitches on course 2 with carriers 1 + 2.
        doc.yarn_runs.push(ftx_pattern::knit::YarnRun {
            run_id: doc.yarn_runs.len() as u32 + 1,
            carrier_id: CarrierId("2".into()),
            yarn_id: "mohair-carry".into(),
            start_course: 2,
            end_course: 2,
            total_yarn_length_m: 0.25,
            cut_tail_mm: None,
        });
        let mut plated_ids = Vec::new();
        for st in doc
            .stitches
            .iter_mut()
            .filter(|st| st.course == 2 && st.kind == LoopKind::Knit && (1..=2).contains(&st.wale))
        {
            st.carrier_ids = vec![CarrierId("1".into()), CarrierId("2".into())];
            plated_ids.push(st.id);
        }
        assert_eq!(plated_ids.len(), 2);

        let bundle = export_hand_knit_document(&doc, "2026-12-03T20:00").unwrap();
        assert!(
            check_hand_knit_svg(&bundle.svg_text, "plated.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            check_hand_knit_pdf(&bundle.pdf_bytes, "plated.pdf")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            bundle.svg_text.contains(r#"data-carrier="1+2""#),
            "SVG must record both plated carriers on data-carrier"
        );
        assert!(
            bundle.svg_text.contains(r##"fill="#dbeafe""##)
                && bundle.svg_text.contains("<polygon points=")
                && bundle
                    .svg_text
                    .contains("Split diagonal cell: plated stitch"),
            "SVG must visually split plated cells with secondary carrier fill and legend entry"
        );
        let pdf_text: String = pdf_objects(&bundle.pdf_bytes)
            .into_values()
            .filter_map(|(_, stream)| stream)
            .map(|s| String::from_utf8_lossy(&s).into_owned())
            .collect();
        assert!(
            pdf_text.contains("Split diagonal: plated"),
            "PDF must include plated-stitch legend entry and split cell visual"
        );
        assert!(
            bundle.svg_text.contains("Carrier 2: mohair-carry"),
            "SVG carrier legend must include the secondary plated carrier from yarn_runs"
        );
        assert!(
            bundle
                .instructions_text
                .contains("## Plated multi-carrier stitches")
                && bundle
                    .instructions_text
                    .contains("2 stitch(es) carry multiple yarns simultaneously")
                && bundle.instructions_text.contains("[C1+2] k2"),
            "written guide must call out plated stitches and emit [C1+2] run tokens:\n{}",
            bundle.instructions_text
        );
    }

    #[test]
    fn carrier_palette_never_wraps_secondary_carriers_back_to_white() {
        assert_eq!(carrier_svg_fill(0), "#ffffff");
        assert!((carrier_pdf_gray(0) - 1.0).abs() < 1e-12);
        for idx in 1..=12 {
            assert_ne!(
                carrier_svg_fill(idx),
                "#ffffff",
                "secondary carrier index {idx} must not wrap to white SVG fill"
            );
            assert!(
                carrier_pdf_gray(idx) < 0.95,
                "secondary carrier index {idx} must not wrap to white PDF gray ({})",
                carrier_pdf_gray(idx)
            );
        }

        // Six-carrier document with carrier 1 + carrier 6 plated must render a distinct
        // non-white secondary gray (0.56) in PDF and non-white tint (#e0e7ff) in SVG.
        let hand = MachineProfile::hand_knit(4.0);
        let mut doc = draft_calibration_swatch(&hand, "merino-1", 6, 4, &[7.0]).unwrap();
        for c in 2..=6 {
            doc.yarn_runs.push(ftx_pattern::knit::YarnRun {
                run_id: doc.yarn_runs.len() as u32 + 1,
                carrier_id: CarrierId(c.to_string()),
                yarn_id: format!("merino-{c}"),
                start_course: 2,
                end_course: 2,
                total_yarn_length_m: 0.2,
                cut_tail_mm: None,
            });
        }
        for st in doc
            .stitches
            .iter_mut()
            .filter(|st| st.course == 2 && st.kind == LoopKind::Knit)
        {
            match st.wale {
                1 => {
                    st.carrier_ids = vec![CarrierId("2".into())];
                    st.yarn_id = "merino-2".into();
                }
                2 => {
                    st.carrier_ids = vec![CarrierId("3".into())];
                    st.yarn_id = "merino-3".into();
                }
                3 => {
                    st.carrier_ids = vec![CarrierId("4".into())];
                    st.yarn_id = "merino-4".into();
                }
                4 => {
                    st.carrier_ids = vec![CarrierId("5".into())];
                    st.yarn_id = "merino-5".into();
                }
                5 => {
                    st.carrier_ids = vec![CarrierId("1".into()), CarrierId("6".into())];
                }
                _ => {}
            }
        }
        let bundle = export_hand_knit_document(&doc, "2026-12-04T18:00").unwrap();
        assert!(
            check_hand_knit_svg(&bundle.svg_text, "six_carrier.svg")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            check_hand_knit_pdf(&bundle.pdf_bytes, "six_carrier.pdf")
                .iter()
                .all(|c| c.ok)
        );
        assert!(
            bundle.svg_text.contains(r#"data-carrier="1+6""#)
                && bundle.svg_text.contains(r##"fill="#e0e7ff""##),
            "SVG must render carrier 6 with distinct pastel fill #e0e7ff"
        );
        let pdf_text: String = pdf_objects(&bundle.pdf_bytes)
            .into_values()
            .filter_map(|(_, stream)| stream)
            .map(|s| String::from_utf8_lossy(&s).into_owned())
            .collect();
        assert!(
            pdf_text.contains("0.56 g"),
            "PDF must render 6th carrier (index 5) with non-white gray 0.56 instead of wrapping to 1.0"
        );
        assert!(
            pdf_text.contains(r"\(+3 more carrier\(s\); see written guide\)"),
            "PDF carrier legend must reserve space for the plated legend row when 6 carriers are present"
        );
    }
}
