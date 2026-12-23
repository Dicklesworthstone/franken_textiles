//! The export context (`docs/spec/03` §1.2): options, the names every file uses and the master layout.

use std::cell::OnceCell;

use ftx_core::polyline::signed_area;
use ftx_core::{Refusal, RefusalCode, py};
use ftx_pattern::{Instance, Pattern, Side};
use serde_json::Value;

use crate::geom::{Geom, Source, build_geom, cut_text};
use crate::layout::{Layout, shelf_layout};
use crate::outline::{DEFAULT_SA, cut_outline};
use crate::pyjson::PyJson;
use crate::text::{ascii_text, safe_name};

/// Export options (the CLI's flags).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    /// Show pieces cut on the fold unfolded in the master, tiles, copy shop and HPGL.
    pub unfold: bool,
    /// Mitre limit in multiples of the seam allowance.
    pub mitre_limit: f64,
    /// Projector sheet width (mm).
    pub projector_width: f64,
    /// Master layout width (mm); automatic when `None`.
    pub layout_width: Option<f64>,
    /// Keep blank tiles.
    pub keep_blank: bool,
    /// Seam allowance override (mm).
    pub sa: Option<f64>,
    /// HPGL turned 90°.
    pub hpgl_rotate90: bool,
    /// HPGL mirrored.
    pub hpgl_mirror: bool,
    /// Creation time (`YYYY-MM-DDTHH:MM`) for file dates and the manifest; the pattern's `meta.created` when
    /// `None`.
    pub created: Option<String>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            unfold: false,
            mitre_limit: 4.0,
            projector_width: 1500.0,
            layout_width: None,
            keep_blank: false,
            sa: None,
            hpgl_rotate90: false,
            hpgl_mirror: false,
            created: None,
        }
    }
}

/// What every export of one pattern shares.
pub struct Ctx<'a> {
    /// The pattern.
    pub pattern: &'a Pattern,
    /// `safe_name(style)` (20 characters): every file stem.
    pub style: String,
    /// The size label as ASCII (`base` when empty).
    pub size: String,
    /// The default seam allowance.
    pub sa: f64,
    /// The options.
    pub opts: ExportOptions,
    /// Creation time (`YYYY-MM-DDTHH:MM`; empty when neither the options nor the pattern give one).
    pub created: String,
    master: OnceCell<Layout>,
}

/// The first instance of a piece with side C, else R, else the first.
#[must_use]
pub fn primary_instance<'a>(pattern: &'a Pattern, pid: &str) -> Option<&'a Instance> {
    let insts: Vec<&Instance> = pattern
        .instances
        .iter()
        .filter(|i| i.piece == pid)
        .collect();
    [Side::C, Side::R]
        .iter()
        .find_map(|s| insts.iter().find(|i| i.side == *s).copied())
        .or_else(|| insts.first().copied())
}

impl<'a> Ctx<'a> {
    /// The context of a pattern.
    ///
    /// # Errors
    /// `unscaled` for a pattern traced in pixels (`meta.scale_status` UNSCALED): every file claims true
    /// size.
    pub fn new(pattern: &'a Pattern, opts: ExportOptions) -> Result<Self, Refusal> {
        let raw = pattern.raw();
        let meta = &raw["meta"];
        if meta["scale_status"] == "UNSCALED" {
            return Err(Refusal::new(
                RefusalCode::Unscaled,
                "pattern is UNSCALED (1 unit = 1 px of the traced sheet): run `vectorize scale-fit` before \
                 exporting; its PDFs and machine files would be printed and cut at the wrong size",
            ));
        }
        let style = match raw.get("style") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(v) if !v.is_null() && v != &Value::Bool(false) => v.to_string(),
            _ => "STYLE".to_string(),
        };
        let size_label = match meta.get("size_label") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => "base".to_string(),
        };
        let size = ascii_text(&size_label);
        let sa = match opts.sa {
            Some(v) => {
                if !v.is_finite() || v < 0.0 {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!("seam allowance override must be finite and >= 0 mm, got {v}"),
                    ));
                }
                v
            }
            None => match meta.get("sa_mm") {
                None | Some(Value::Null) => DEFAULT_SA,
                Some(v) => v
                    .as_f64()
                    .filter(|x| x.is_finite() && *x >= 0.0)
                    .ok_or_else(|| {
                        Refusal::new(
                            RefusalCode::InvalidDocument,
                            "meta.sa_mm must be a finite number >= 0",
                        )
                    })?,
            },
        };
        if !opts.mitre_limit.is_finite() || opts.mitre_limit <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "mitre_limit must be finite and > 0, got {}",
                    opts.mitre_limit
                ),
            ));
        }
        if !opts.projector_width.is_finite() || opts.projector_width <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "projector_width must be finite and > 0 mm, got {}",
                    opts.projector_width
                ),
            ));
        }
        if let Some(w) = opts.layout_width
            && (!w.is_finite() || w <= 0.0)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("layout_width must be finite and > 0 mm, got {w}"),
            ));
        }
        let created = opts
            .created
            .clone()
            .or_else(|| meta["created"].as_str().map(str::to_string))
            .unwrap_or_default();
        Ok(Self {
            pattern,
            created,
            style: safe_name(&style, 20),
            size: if size.is_empty() { "base".into() } else { size },
            sa,
            opts,
            master: OnceCell::new(),
        })
    }

    /// The geometry of a piece or an instance at a text size.
    ///
    /// # Errors
    /// As [`build_geom`].
    pub fn geom(&self, src: Source, text_size: f64) -> Result<Geom, Refusal> {
        build_geom(self.pattern, src, self.sa, self.opts.mitre_limit, text_size)
    }

    /// Every instance's geometry (the cutter files, flat DXF, DST): the main label's cut line names the side
    /// (`Cut 1 (R)`, `Cut 1 (L, mirrored)`) of a mirror pair.
    ///
    /// # Errors
    /// As [`build_geom`].
    pub fn instance_geoms(&self, text_size: f64) -> Result<Vec<Geom>, Refusal> {
        self.pattern
            .instances
            .iter()
            .map(|inst| {
                let mut g = self.geom(Source::Instance(inst), text_size)?;
                if matches!(inst.side, Side::R | Side::L) {
                    let cut = cut_text(g.meta.fold_mode, g.meta.qty);
                    let side = format!(
                        "Cut 1 ({}{})",
                        inst.side.as_str(),
                        if inst.mirrored { ", mirrored" } else { "" }
                    );
                    // its own line, or inside one of a label set in other line breaks
                    let mut facts = g.labels[0].lines.iter_mut().skip(1);
                    if let Some((line, _, _)) = facts.find(|l| l.0.contains(&cut)) {
                        *line = line.replacen(&cut, &side, 1);
                    }
                }
                Ok(g)
            })
            .collect()
    }

    /// The manifest's `pieces`: per piece, keyed by its DXF block name (`safe_name(id)`, on a collision
    /// `safe_name(id, 17)_k`), the primary instance and its sew and cut line perimeters and areas.
    ///
    /// # Errors
    /// As [`cut_outline`].
    pub fn piece_reference(&self) -> Result<PyJson, Refusal> {
        let doc = self.pattern.doc.as_ref().ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "the pattern has no typed document",
            )
        })?;
        let mut items: Vec<(String, PyJson)> = Vec::new();
        for piece in &doc.pieces {
            let inst = primary_instance(self.pattern, &piece.id).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("{}: no instance", piece.id),
                )
            })?;
            let mut name = safe_name(&piece.id, 20);
            let mut k = 2;
            while items.iter().any(|(n, _)| *n == name) {
                name = format!("{}_{k}", safe_name(&piece.id, 17));
                k += 1;
            }
            let (cut, _) = cut_outline(
                inst,
                &doc.pieces[inst.piece_index],
                None,
                self.sa,
                self.opts.mitre_limit,
            )?;
            let py_err =
                |e: ftx_pattern::PyError| Refusal::new(RefusalCode::InvalidDocument, e.to_string());
            let lengths: Vec<f64> = cut
                .iter()
                .zip(cut.iter().cycle().skip(1))
                .map(|(a, b)| ((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)).sqrt())
                .collect();
            let perimeter = ftx_core::np::pairwise_sum(&lengths);
            items.push((
                name,
                PyJson::dict(vec![
                    ("piece", PyJson::str(&piece.id)),
                    ("instance", PyJson::str(&inst.id)),
                    (
                        "sew_perimeter",
                        PyJson::Float(py::round(inst.perimeter().map_err(py_err)?, 3)),
                    ),
                    (
                        "sew_area",
                        PyJson::Float(py::round(
                            signed_area(&inst.outline(200).map_err(py_err)?),
                            2,
                        )),
                    ),
                    ("cut_perimeter", PyJson::Float(py::round(perimeter, 3))),
                    ("cut_area", PyJson::Float(py::round(signed_area(&cut), 2))),
                ]),
            ));
        }
        Ok(PyJson::Dict(items))
    }

    /// The master layout (master SVG, tiles, copy shop, HPGL): per piece its drafted half when cut on the fold
    /// (unless `unfold`), else its primary instance; shelves 15 mm apart, 10 mm margin.
    ///
    /// # Errors
    /// As [`build_geom`].
    pub fn master(&self) -> Result<&Layout, Refusal> {
        if let Some(l) = self.master.get() {
            return Ok(l);
        }
        let doc = self.pattern.doc.as_ref().ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "the pattern has no typed document",
            )
        })?;
        let mut geoms = Vec::new();
        for (i, piece) in doc.pieces.iter().enumerate() {
            let fold = piece.on_fold().filter(|f| !f.is_empty());
            let src = if self.opts.unfold || fold.is_none() {
                let inst = primary_instance(self.pattern, &piece.id).ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::InvalidDocument,
                        format!("{}: no instance", piece.id),
                    )
                })?;
                Source::Instance(inst)
            } else {
                Source::Piece(i)
            };
            geoms.push(self.geom(src, 6.0)?);
        }
        let lay = shelf_layout(&geoms, 15.0, 10.0, self.opts.layout_width, false, true, 0.0);
        if !lay.width.is_finite()
            || !lay.height.is_finite()
            || lay.items.iter().any(Geom::has_non_finite)
        {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "master layout dimensions or geometry overflowed finite bounds",
            ));
        }
        Ok(self.master.get_or_init(|| lay))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn minimal_pattern(meta: Value) -> Pattern {
        Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "style": "TEST",
            "units": "mm",
            "meta": meta,
            "pieces": [{
                "id": "p1",
                "vertices": {"a": [0, 0], "b": [100, 0], "c": [100, 80], "d": [0, 80]},
                "edges": [
                    {"id": "e0", "from": "a", "to": "b"},
                    {"id": "e1", "from": "b", "to": "c"},
                    {"id": "e2", "from": "c", "to": "d"},
                    {"id": "e3", "from": "d", "to": "a"}
                ],
                "cut": {"qty": 1}
            }]
        }))
    }

    #[test]
    fn ctx_refuses_malformed_or_out_of_range_export_options_and_sa_mm() {
        let ok = minimal_pattern(json!({"sa_mm": 0.0}));
        assert_eq!(Ctx::new(&ok, ExportOptions::default()).unwrap().sa, 0.0);

        for bad_meta in [json!({"sa_mm": -5.0}), json!({"sa_mm": "10"})] {
            let pat = minimal_pattern(bad_meta);
            let err = Ctx::new(&pat, ExportOptions::default()).err().unwrap();
            assert_eq!(err.code, RefusalCode::InvalidDocument);
        }

        let pat = minimal_pattern(json!({"sa_mm": 10.0}));
        for bad_opts in [
            ExportOptions {
                sa: Some(-1.0),
                ..ExportOptions::default()
            },
            ExportOptions {
                sa: Some(f64::NAN),
                ..ExportOptions::default()
            },
            ExportOptions {
                mitre_limit: 0.0,
                ..ExportOptions::default()
            },
            ExportOptions {
                mitre_limit: f64::INFINITY,
                ..ExportOptions::default()
            },
            ExportOptions {
                projector_width: -100.0,
                ..ExportOptions::default()
            },
            ExportOptions {
                layout_width: Some(0.0),
                ..ExportOptions::default()
            },
            ExportOptions {
                layout_width: Some(f64::NAN),
                ..ExportOptions::default()
            },
        ] {
            let err = Ctx::new(&pat, bad_opts).err().unwrap();
            assert_eq!(err.code, RefusalCode::OutOfRange);
        }
    }
}
