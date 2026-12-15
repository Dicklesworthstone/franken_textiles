//! The round-0 audit (spec 04 §10.12–10.13): scale-free checks of a traced (or drafted) pattern, every
//! finding with its class (T topology, S style, M metric), severity, refs, one-line message and route, and
//! the consensus of the sheet's dimension labels.

use std::collections::BTreeSet;

use ftx_core::polyline::cumulative;
use ftx_core::{Vec2, det, np, py};
use ftx_pattern::doc::{Grain, PatternDoc};
use ftx_pattern::{Pattern, PyError};
use serde_json::{Map, Value, json};

use crate::geos::hausdorff;
use crate::length::parse_length;
use crate::refs::{measure_ref, outline, piece_instance};

/// The report's schema.
pub const AUDIT_SCHEMA: &str = "fabric-round0-audit/1";

fn route(class: &str) -> &'static str {
    match class {
        "T" => {
            "topology: regenerate the sheet (regeneration hygiene) or pick a program option; never invent topology silently"
        }
        "S" => {
            "style: transfer the curve character onto the measured block; regenerate only if the user wants another style"
        }
        _ => {
            "metric: fix with vector edits or the measured block; never send numbers back to the image model"
        }
    }
}

/// The audit's tolerances (the reference's keyword defaults).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuditOptions {
    /// Millimetre-equivalent tolerance of every metric check.
    pub tol_mm: f64,
    /// The median seam side's nominal length when nothing else gives the scale.
    pub median_seam_mm: f64,
    /// Relative agreement of two labels' implied scales.
    pub label_tol: f64,
    /// Allowed departure from square where an edge meets the fold.
    pub fold_tol_deg: f64,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            tol_mm: 3.0,
            median_seam_mm: 250.0,
            label_tol: 0.03,
            fold_tol_deg: 5.0,
        }
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(m)) => !m.is_empty(),
    }
}

/// Python `str(value)` of a JSON value in a message.
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => if *b { "True" } else { "False" }.into(),
        Some(Value::Number(n)) => n.as_i64().map_or_else(
            || py::repr_f64(n.as_f64().unwrap_or(f64::NAN)),
            |i| i.to_string(),
        ),
        Some(v) => v.to_string(),
    }
}

/// Python `re.search(r'(\bin\b|inch|"|”|″)', text)`.
fn says_inches(text: &str) -> bool {
    if text.contains("inch") || text.contains(['"', '\u{201d}', '\u{2033}']) {
        return true;
    }
    let c: Vec<char> = text.chars().collect();
    let word = |i: Option<usize>| {
        i.and_then(|i| c.get(i))
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
    };
    (0..c.len().saturating_sub(1))
        .any(|i| c[i] == 'i' && c[i + 1] == 'n' && !word(i.checked_sub(1)) && !word(Some(i + 2)))
}

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// The consensus of the sheet's dimension labels (spec 04 §10.12): every label proposes a scale (exhaustive
/// RANSAC), the largest agreeing group wins (ties by the smallest log spread), a disjoint group as large
/// makes it weak, and the scale is the geometric median of the winners.
#[must_use]
pub fn label_consensus(pattern: &Pattern, labels: &[Value], tol: f64) -> Value {
    let mut rows: Vec<Map<String, Value>> = Vec::new();
    let mut unparseable: Vec<Value> = Vec::new();
    let mut implied: Vec<f64> = Vec::new();
    for lab in labels {
        let text = match lab.get("text") {
            None => String::new(),
            v => py_str(v),
        };
        let flagged = truthy(lab.get("unparseable"));
        let mut v = lab
            .get("value_mm")
            .filter(|x| !x.is_null())
            .and_then(Value::as_f64);
        if v.is_none() && !flagged {
            v = parse_length(&text, None);
        }
        let r = lab.get("ref").filter(|r| truthy(Some(r)));
        let (Some(v), false, Some(r)) = (v, flagged, r) else {
            let why = if v.is_none() {
                "no value"
            } else {
                "a value but no single-piece ref"
            };
            unparseable.push(json!({"text": text, "ref": lab.get("ref").cloned().unwrap_or(Value::Null), "why": why}));
            continue;
        };
        if !v.is_finite() || v <= 0.0 {
            unparseable.push(json!({"text": text, "ref": r, "why": "length must be positive"}));
            continue;
        }
        let measured = match measure_ref(pattern, r.as_str().unwrap_or_default()) {
            Ok(l) => l,
            Err(e) => {
                unparseable.push(json!({"text": text, "ref": r, "why": e.to_string()}));
                continue;
            }
        };
        if !measured.is_finite() || measured <= 0.0 {
            continue;
        }
        let ratio = v / measured;
        if !ratio.is_finite() || ratio <= 0.0 {
            unparseable.push(
                json!({"text": text, "ref": r, "why": "implied scale must be finite and positive"}),
            );
            continue;
        }
        let unit = if says_inches(&text) { "in" } else { "mm" };
        implied.push(ratio);
        let row = json!({"text": text, "ref": r, "value_mm": v, "measured_units": py::round(measured, 4),
                         "implied_mm_per_unit": ratio, "unit": unit});
        rows.push(row.as_object().cloned().unwrap_or_default());
    }
    let mut out = Map::new();
    out.insert("scale_mm_per_unit".into(), Value::Null);
    out.insert("unparseable".into(), Value::Array(unparseable));
    out.insert("inliers".into(), json!([]));
    out.insert("outliers".into(), json!([]));
    let finish = |mut out: Map<String, Value>, rows: Vec<Map<String, Value>>| {
        out.insert(
            "per_label".into(),
            Value::Array(rows.into_iter().map(Value::Object).collect()),
        );
        Value::Object(out)
    };
    if rows.is_empty() {
        return finish(out, rows);
    }
    let s = &implied;
    let n = s.len();
    let mut cands: Vec<((usize, f64), Vec<bool>)> = s
        .iter()
        .map(|&si| {
            let inl: Vec<bool> = s.iter().map(|&sj| (sj / si - 1.0).abs() <= tol).collect();
            let logs: Vec<f64> = s
                .iter()
                .zip(&inl)
                .filter(|(_, ok)| **ok)
                .map(|(&sj, _)| det::ln(sj / si).abs())
                .collect();
            (
                (inl.iter().filter(|x| **x).count(), -np::pairwise_sum(&logs)),
                inl,
            )
        })
        .collect();
    cands.sort_by(|a, b| b.0.0.cmp(&a.0.0).then_with(|| b.0.1.total_cmp(&a.0.1)));
    let (best, inl) = (cands[0].0, cands[0].1.clone());
    let rival = cands[1..]
        .iter()
        .find(|c| c.0.0 == best.0 && !c.1.iter().zip(&inl).any(|(a, b)| *a && *b));
    let agree = best.0;
    out.insert("n_labels".into(), json!(n));
    out.insert("n_agree".into(), json!(agree));
    let need = 2usize.max(n.div_ceil(2));
    out.insert("weak".into(), json!(rival.is_some() || agree < need));
    if let Some(rv) = rival {
        let group: Vec<Value> = rows
            .iter()
            .zip(&rv.1)
            .filter(|(_, ok)| **ok)
            .map(|(r, _)| r["text"].clone())
            .collect();
        out.insert("rival_group".into(), Value::Array(group));
    }
    if agree == 0 || (agree < 2 && n >= 2) {
        out.insert("no_consensus".into(), json!(true));
        for r in &mut rows {
            r.insert("inlier".into(), json!(false));
        }
        out.insert(
            "outliers".into(),
            Value::Array(rows.iter().map(|r| r["text"].clone()).collect()),
        );
        return finish(out, rows);
    }
    let logs: Vec<f64> = s
        .iter()
        .zip(&inl)
        .filter(|(_, ok)| **ok)
        .map(|(&x, _)| det::ln(x))
        .collect();
    let sc = det::exp(median(&logs));
    out.insert("scale_mm_per_unit".into(), json!(sc));
    for (r, ok) in rows.iter_mut().zip(&inl) {
        let mu = r["measured_units"].as_f64().unwrap_or(0.0);
        let value = r["value_mm"].as_f64().unwrap_or(0.0);
        r.insert("inlier".into(), json!(*ok));
        r.insert("fitted_mm".into(), json!(py::round(mu * sc, 2)));
        r.insert(
            "dev_pct".into(),
            json!(py::round((mu * sc / value - 1.0) * 100.0, 2)),
        );
    }
    let texts = |want: bool| -> Value {
        Value::Array(
            rows.iter()
                .filter(|r| r["inlier"].as_bool() == Some(want))
                .map(|r| r["text"].clone())
                .collect(),
        )
    };
    out.insert("inliers".into(), texts(true));
    out.insert("outliers".into(), texts(false));
    finish(out, rows)
}

/// Unit tangent (direction of travel) at the start or end of a polyline: the chord angles over `dist`
/// and `dist / 2` Richardson-extrapolated (`2·a(s/2) − a(s)`).
fn end_tangent(pts: &[Vec2], at_start: bool, dist: f64) -> Vec2 {
    if pts.len() < 2 {
        return Vec2::new(1.0, 0.0);
    }
    let s = cumulative(pts);
    let total = s[s.len() - 1];
    if total <= 0.0 {
        return Vec2::new(1.0, 0.0);
    }
    let dist = dist.min(0.5 * total);
    let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().map(|p| (p.x, p.y)).unzip();
    let chord = |d: f64| {
        if at_start {
            Vec2::new(np::interp(d, &s, &xs), np::interp(d, &s, &ys)) - pts[0]
        } else {
            pts[pts.len() - 1]
                - Vec2::new(
                    np::interp(total - d, &s, &xs),
                    np::interp(total - d, &s, &ys),
                )
        }
    };
    let (full, half) = (chord(dist), chord(dist / 2.0));
    let a_full = det::atan2(full.y, full.x);
    let a_half = a_full
        + det::atan2(
            full.x * half.y - full.y * half.x,
            full.x * half.x + full.y * half.y,
        );
    let a = 2.0 * a_half - a_full;
    Vec2::new(det::cos(a), det::sin(a))
}

/// Python `math.degrees`.
fn degrees(x: f64) -> f64 {
    x * (180.0 / std::f64::consts::PI)
}

struct Findings(Vec<Value>);

impl Findings {
    fn invalid(&mut self, kind: &str, message: String, refs: Vec<Value>) {
        self.add("T", kind, message, refs, "error", vec![]);
    }

    fn add(
        &mut self,
        class: &str,
        kind: &str,
        msg: String,
        refs: Vec<Value>,
        severity: &str,
        extra: Vec<(&str, Value)>,
    ) {
        let mut f = Map::new();
        f.insert("id".into(), json!(format!("F{}", self.0.len() + 1)));
        f.insert("class".into(), json!(class));
        f.insert("kind".into(), json!(kind));
        f.insert("severity".into(), json!(severity));
        f.insert("refs".into(), Value::Array(refs));
        f.insert("message".into(), json!(msg));
        f.insert("route".into(), json!(route(class)));
        for (k, v) in extra {
            f.insert(k.into(), v);
        }
        self.0.push(Value::Object(f));
    }
}

// A band takes precedence over the nominal ratio. A point target is a zero-width band.
fn ratio_bounds(band: Option<&Value>, declared: Option<&Value>) -> Option<(f64, f64)> {
    let positive = |v: &Value| v.as_f64().filter(|r| r.is_finite() && *r > 0.0);
    let Some(band) = band else {
        let r = declared.map_or(Some(1.0), positive)?;
        return Some((r, r));
    };
    let [lo, hi] = band.as_array()?.as_slice() else {
        return None;
    };
    let (lo, hi) = (positive(lo)?, positive(hi)?);
    (lo <= hi).then_some((lo, hi))
}

fn invalid_target(
    band: Option<&Value>,
    declared: Option<&Value>,
) -> (&'static str, &'static str, Value) {
    match band {
        Some(b) => (
            "band",
            "an ordered pair of positive ratios [lo, hi]",
            json!({"band": b}),
        ),
        None => (
            "ratio",
            "a positive numeric ratio",
            json!({"ratio": declared}),
        ),
    }
}

fn fmt_len(mm: f64, unit: &str) -> String {
    if unit == "in" {
        format!("{} in", py::fixed(mm / 25.4, 1))
    } else {
        format!("{} mm", py::fixed(mm, 0))
    }
}

/// The scale-free round-0 audit (spec 04 §10.13). Tolerances are mm-equivalent: millimetres per unit come
/// from a FITTED pattern (1), else a non-weak label consensus, else a nominal median seam side.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn audit(doc: &PatternDoc, labels: Option<&[Value]>, o: &AuditOptions) -> Value {
    let pattern = Pattern::from_doc(doc.clone());
    let meta = doc.meta.clone().unwrap_or_default();
    let mut f = Findings(Vec::new());
    let errs = pattern.structure_errors();
    for e in &errs {
        f.add(
            "T",
            "structure",
            format!("Pattern structure problem: {e}"),
            vec![],
            "error",
            vec![],
        );
    }
    let lab = labels
        .filter(|l| !l.is_empty())
        .map(|l| label_consensus(&pattern, l, o.label_tol));
    // IDs can be missing or repeated in the very documents being audited.
    // Keep measurements beside the declaration, never keyed by an unchecked ID.
    let seams: Vec<_> = pattern
        .seams()
        .iter()
        .map(|s| &s.0)
        .filter(|s| !truthy(s.get("twin_of")))
        .map(|s| {
            let sides = ["a", "b"].map(|key| pattern.side_length(s.get(key)?.as_str()?).ok());
            (s, sides)
        })
        .collect();
    let unscaled = meta.get("scale_status").and_then(Value::as_str) == Some("UNSCALED");
    let lab_scale = lab
        .as_ref()
        .and_then(|l| l["scale_mm_per_unit"].as_f64())
        .filter(|x| *x != 0.0);
    let lab_weak = lab.as_ref().is_some_and(|l| truthy(l.get("weak")));
    let (mpu, basis) = if !unscaled {
        (1.0, json!({"kind": "FITTED", "mm_per_unit": 1.0}))
    } else if let (Some(sc), false) = (lab_scale, lab_weak) {
        let n = lab
            .as_ref()
            .and_then(|l| l["inliers"].as_array())
            .map_or(0, Vec::len);
        (
            sc,
            json!({"kind": "LABELS", "mm_per_unit": sc, "n_labels": n}),
        )
    } else {
        let mut ref_len: Vec<f64> = seams
            .iter()
            .flat_map(|(_, sides)| *sides)
            .flatten()
            .filter(|l| l.is_finite() && *l > 0.0)
            .collect();
        let use_edges = ref_len.is_empty();
        if use_edges {
            for inst in &pattern.instances {
                for e in &inst.edges {
                    if let Ok(l) = inst.edge_length(&e.id)
                        && l.is_finite()
                        && l > 0.0
                    {
                        ref_len.push(l);
                    }
                }
            }
        }
        let med = if ref_len.is_empty() {
            1.0
        } else {
            median(&ref_len)
        };
        let mpu = o.median_seam_mm / med;
        let note = format!(
            "median {} ({} units) taken as {} mm",
            if use_edges { "edge" } else { "seam side" },
            py::fixed(med, 1),
            py::fixed(o.median_seam_mm, 0)
        );
        (
            mpu,
            json!({"kind": "NOMINAL", "mm_per_unit": mpu, "note": note}),
        )
    };
    let eq = if unscaled { "-equiv" } else { "" };

    let mut seam_rows: Vec<Value> = Vec::new();
    for (s, sides) in seams {
        if s.get("id")
            .and_then(Value::as_str)
            .is_none_or(|id| id.trim().is_empty())
        {
            f.invalid(
                "structure",
                "A seam needs a nonempty string ID.".into(),
                vec![],
            );
        }
        let [Some(la), Some(lb)] = sides else {
            continue;
        };
        let (sa, sb) = (
            s.get("a").cloned().unwrap_or(Value::Null),
            s.get("b").cloned().unwrap_or(Value::Null),
        );
        let (ta, tb) = (py_str(s.get("a")), py_str(s.get("b")));
        let id = py_str(s.get("id"));
        let ratio = la / lb;
        if !ratio.is_finite() || ratio <= 0.0 {
            f.invalid(
                "seam_length",
                format!("Seam {id} needs two positive lengths with a finite ratio."),
                vec![sa, sb],
            );
            continue;
        }
        let band = s
            .get("ratio_band")
            .or_else(|| s.get("band"))
            .filter(|b| !b.is_null());
        let declared = s
            .get("ratio")
            .filter(|r| !r.is_null())
            .or_else(|| s.get("ease_ratio"))
            .filter(|r| !r.is_null());
        let gather = matches!(
            s.get("kind").and_then(Value::as_str),
            Some("gather" | "gathered")
        );
        if band.is_none() && gather && declared.is_none() {
            seam_rows.push(json!({"id": s.get("id"), "a": sa, "b": sb, "len_a": la, "len_b": lb, "ratio": ratio,
                                  "expected": "gathered (design ratio, not checked)", "ok": true}));
            continue;
        }
        let Some((lo, hi)) = ratio_bounds(band, declared) else {
            let (kind, reason, expected) = invalid_target(band, declared);
            seam_rows.push(json!({
                "id": s.get("id"), "a": sa, "b": sb,
                "len_a": py::round(la, 3), "len_b": py::round(lb, 3),
                "len_a_mm": py::round(la * mpu, 1), "len_b_mm": py::round(lb * mpu, 1),
                "ratio": py::round(ratio, 4), "expected": expected,
                "dev_mm": Value::Null, "dev_pct": Value::Null, "ok": false
            }));
            f.invalid(
                &format!("seam_{kind}"),
                format!("Seam {id} needs {reason}."),
                vec![sa, sb],
            );
            continue;
        };
        let target = ratio.clamp(lo, hi);
        let expected = if band.is_some() {
            json!({"band": [lo, hi]})
        } else {
            json!({"ratio": target})
        };
        let dev_mm = (la - target * lb) * mpu;
        let dev_pct = (ratio / target - 1.0) * 100.0;
        let ok = dev_mm.is_finite() && dev_mm.abs() <= o.tol_mm;
        seam_rows.push(json!({"id": s.get("id"), "a": sa, "b": sb, "len_a": py::round(la, 3),
            "len_b": py::round(lb, 3), "len_a_mm": py::round(la * mpu, 1), "len_b_mm": py::round(lb * mpu, 1),
            "ratio": py::round(ratio, 4), "expected": expected, "dev_mm": py::round(dev_mm, 2),
            "dev_pct": py::round(dev_pct, 2), "ok": ok}));
        if ok {
            continue;
        }
        let word = if dev_mm > 0.0 { "longer" } else { "shorter" };
        let msg = if band.is_some() {
            format!(
                "Seam {id}: {ta} is {} x {tb}, outside the declared {}-{} band ({} mm{eq} too {} ease). Re-true the curve in the vectors.",
                py::fixed(ratio, 3),
                py::fixed(lo, 2),
                py::fixed(hi, 2),
                py::fixed(dev_mm.abs(), 0),
                if dev_mm > 0.0 { "much" } else { "little" }
            )
        } else if (target - 1.0).abs() < 1e-9 {
            format!(
                "Seam {id} does not walk: {ta} is {} mm{eq} {word} than {tb} ({} %). True the seam lengths in the vector pattern, not by regenerating the image.",
                py::fixed(dev_mm.abs(), 0),
                py::signed_fixed(dev_pct, 1)
            )
        } else {
            format!(
                "Seam {id}: {ta}/{tb} = {} but {} was declared ({} mm{eq} off). Adjust the vector edges.",
                py::fixed(ratio, 3),
                py::fixed(target, 3),
                py::fixed(dev_mm.abs(), 0)
            )
        };
        f.add(
            "M",
            "seam_mismatch",
            msg,
            vec![sa, sb],
            "error",
            vec![
                ("dev_mm", json!(py::round(dev_mm, 2))),
                ("dev_pct", json!(py::round(dev_pct, 2))),
            ],
        );
    }

    let checks = match doc.extra.get("checks") {
        Some(Value::Array(list)) => list.as_slice(),
        None => &[],
        Some(_) => {
            f.invalid("check_ref", "Checks must be a list.".into(), vec![]);
            &[]
        }
    };
    let mut resolved_checks = Vec::new();
    for c in checks {
        let sum = |k: &str| -> Result<(f64, Vec<String>), PyError> {
            let list = c.get(k).ok_or_else(|| PyError::Key(k.to_string()))?;
            let list = list.as_array().filter(|a| !a.is_empty()).ok_or_else(|| {
                PyError::Value(format!("side {k} needs a nonempty list of references"))
            })?;
            let mut refs = Vec::with_capacity(list.len());
            let mut total = 0.0;
            for item in list {
                let r = item
                    .as_str()
                    .ok_or_else(|| PyError::Value(format!("side {k} needs reference strings")))?;
                total += measure_ref(&pattern, r)?;
                refs.push(r.to_string());
            }
            if !total.is_finite() || total <= 0.0 {
                return Err(PyError::Value(format!(
                    "side {k} must have a positive finite length"
                )));
            }
            Ok((total, refs))
        };
        let ((la, ra), (lb, rb)) = match sum("a").and_then(|a| sum("b").map(|b| (a, b))) {
            Ok(x) => x,
            Err(e) => {
                f.invalid(
                    "check_ref",
                    format!("Check {}: {e}", py_str(c.get("id"))),
                    vec![],
                );
                continue;
            }
        };
        let ratio = la / lb;
        if !ratio.is_finite() || ratio <= 0.0 {
            f.invalid(
                "check_ref",
                format!("Check {} has an undefined ratio.", py_str(c.get("id"))),
                ra.iter().chain(&rb).map(|r| json!(r)).collect(),
            );
            continue;
        }
        let band = c.get("band").filter(|b| !b.is_null());
        let Some((lo, hi)) = ratio_bounds(band, c.get("ratio")) else {
            let (kind, reason, expected) = invalid_target(band, c.get("ratio"));
            seam_rows.push(json!({
                "id": c.get("id"), "a": ra, "b": rb,
                "len_a": py::round(la, 3), "len_b": py::round(lb, 3),
                "ratio": py::round(ratio, 4), "expected": expected,
                "dev_mm": Value::Null, "ok": false, "check": true
            }));
            f.invalid(
                &format!("check_{kind}"),
                format!("Check {} needs {reason}.", py_str(c.get("id"))),
                ra.iter().chain(&rb).map(|r| json!(r)).collect(),
            );
            continue;
        };
        let target = ratio.clamp(lo, hi);
        let dev_mm = (la - target * lb) * mpu;
        let ok = dev_mm.is_finite() && dev_mm.abs() <= o.tol_mm;
        seam_rows.push(
            json!({"id": c.get("id"), "a": c.get("a"), "b": c.get("b"), "len_a": py::round(la, 3),
            "len_b": py::round(lb, 3), "ratio": py::round(ratio, 4), "expected": {"band": [lo, hi]},
            "dev_mm": py::round(dev_mm, 2), "ok": ok, "check": true}),
        );
        if !ok {
            let what = c
                .get("note")
                .filter(|n| truthy(Some(n)))
                .map_or_else(|| "ratio check".to_string(), |n| py_str(Some(n)));
            let refs: Vec<Value> = ra.iter().chain(&rb).map(|r| json!(r)).collect();
            f.add(
                "M",
                "ratio_check",
                format!(
                    "{} ({what}): {} is {} x {}, outside {}-{} ({} mm{eq}). Fix in the vectors.",
                    py_str(c.get("id")),
                    ra.join(" + "),
                    py::fixed(ratio, 3),
                    rb.join(" + "),
                    py::fixed(lo, 2),
                    py::fixed(hi, 2),
                    py::fixed(dev_mm.abs(), 0)
                ),
                refs,
                "error",
                vec![("dev_mm", json!(py::round(dev_mm, 2)))],
            );
        }
        resolved_checks.push((ra, rb));
    }

    // on-fold pieces: the edges that meet the fold must be square to it
    let ppu = meta
        .get("px_per_unit")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x > 0.0)
        .unwrap_or(1.0);
    for p in &doc.pieces {
        let Some(fold) = p.on_fold() else { continue };
        if !errs.is_empty() {
            continue;
        }
        let inst = piece_instance(p);
        let Some(i) = p.edges.iter().position(|e| e.id == fold) else {
            continue;
        };
        let n = p.edges.len();
        let (prev_e, next_e) = (&p.edges[(i + n - 1) % n], &p.edges[(i + 1) % n]);
        let Ok(f_pts) = inst.edge_dense(fold, 200) else {
            continue;
        };
        let span = (15.0 / mpu).max(10.0 / ppu);
        for (other, at_start) in [(prev_e, true), (next_e, false)] {
            let Ok(o_pts) = inst.edge_dense(&other.id, 200) else {
                continue;
            };
            let (t_in, t_out) = if at_start {
                (
                    end_tangent(&o_pts, false, span),
                    end_tangent(&f_pts, true, span),
                )
            } else {
                (
                    end_tangent(&f_pts, false, span),
                    end_tangent(&o_pts, true, span),
                )
            };
            let turn = degrees(det::atan2(
                t_in.x * t_out.y - t_in.y * t_out.x,
                t_in.x * t_out.x + t_in.y * t_out.y,
            ));
            let interior = 180.0 - turn;
            if (interior - 90.0).abs() > o.fold_tol_deg {
                let shape = if interior < 90.0 {
                    "a point"
                } else {
                    "a V-shaped dip"
                };
                f.add("M", "fold_not_square",
                    format!("{}: edge {} meets the fold ({fold}) at {} deg, not 90: unfolded, the piece gets {shape} at the fold. Square the corner (~2 cm) unless that shape is intended.",
                        p.id, other.id, py::fixed(interior, 0)),
                    vec![json!(format!("{}/{}", p.id, other.id))], "error",
                    vec![("angle_deg", json!(py::round(interior, 1)))]);
            }
        }
    }

    // declared-symmetric pieces: the halves must mirror
    for p in &doc.pieces {
        if !truthy(p.extra.get("symmetric")) {
            continue;
        }
        let Ok(o80) = outline(p, 80) else { continue };
        if o80.is_empty() {
            continue;
        }
        let ang = match p.grain.as_ref().and_then(Grain::points) {
            Some([g0, g1]) => det::atan2(g1.y - g0.y, g1.x - g0.x),
            None => 90.0 * (std::f64::consts::PI / 180.0),
        };
        let u = Vec2::new(det::cos(ang), det::sin(ang));
        let nrm = Vec2::new(-u.y, u.x);
        let mut sum = Vec2::new(0.0, 0.0);
        for q in &o80 {
            sum = Vec2::new(sum.x + q.x, sum.y + q.y);
        }
        let c0 = Vec2::new(sum.x / o80.len() as f64, sum.y / o80.len() as f64);
        let proj: Vec<f64> = o80
            .iter()
            .map(|q| (q.x - c0.x) * nrm.x + (q.y - c0.y) * nrm.y)
            .collect();
        let width = proj.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - proj.iter().copied().fold(f64::INFINITY, f64::min);
        let mut best: Option<f64> = None;
        for t in np::linspace(-0.1, 0.1, 41) {
            let off = t * width;
            let c = Vec2::new(c0.x + off * nrm.x, c0.y + off * nrm.y);
            let m: Vec<Vec2> = o80
                .iter()
                .map(|q| {
                    let d = (q.x - c.x) * nrm.x + (q.y - c.y) * nrm.y;
                    Vec2::new(q.x - 2.0 * (d * nrm.x), q.y - 2.0 * (d * nrm.y))
                })
                .collect();
            let h = hausdorff(&o80, &m);
            if best.is_none_or(|b| h < b) {
                best = Some(h);
            }
        }
        let hmm = best.unwrap_or(0.0) * mpu;
        if hmm > o.tol_mm {
            f.add("M", "asymmetric",
                format!("{} should mirror about its {} but its halves differ by up to {} mm{eq}. Make the halves match (draft one half, mirror it).",
                    p.id, if p.grain.is_some() { "grain line" } else { "vertical axis" }, py::fixed(hmm, 0)),
                vec![json!(format!("{}:width", p.id))], "error",
                vec![("hausdorff_mm", json!(py::round(hmm, 2)))]);
        }
    }

    // inventory and topology
    let mut roles: Vec<(String, Vec<String>)> = Vec::new();
    for p in &doc.pieces {
        if let Some(role) = p.role.as_deref().filter(|r| !r.is_empty()) {
            match roles.iter_mut().find(|(r, _)| r == role) {
                Some((_, ids)) => ids.push(p.id.clone()),
                None => roles.push((role.to_string(), vec![p.id.clone()])),
            }
        }
        let tr = p.extra.get("trace");
        if truthy(tr.and_then(|t| t.get("touches_border"))) {
            let erased = truthy(tr.and_then(|t| t.get("touches_erased")));
            let place = if erased {
                "an erased (UI-covered) region"
            } else {
                "the image/crop border"
            };
            f.add("T", "cut_off",
                format!("{} touches {place}, so part of its outline is missing or invented. Re-crop, or regenerate with every piece fully inside the frame.", p.id),
                vec![json!(format!("{}:width", p.id))], "error", vec![]);
        }
    }
    let role = |r: &str| -> Vec<String> {
        roles
            .iter()
            .find(|(k, _)| k == r)
            .map_or_else(Vec::new, |(_, v)| v.clone())
    };
    let stem = |r: &str| -> String {
        let s = r
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("");
        let s = s.strip_suffix(".R").unwrap_or(s);
        s.strip_suffix(".L").unwrap_or(s).to_string()
    };
    let mut joined: Vec<(String, BTreeSet<String>)> = Vec::new();
    let join = |a: String, b: &[String], joined: &mut Vec<(String, BTreeSet<String>)>| match joined
        .iter_mut()
        .find(|(k, _)| *k == a)
    {
        Some((_, set)) => set.extend(b.iter().cloned()),
        None => joined.push((a, b.iter().cloned().collect())),
    };
    for p in &doc.pieces {
        if !joined.iter().any(|(k, _)| *k == p.id) {
            joined.push((p.id.clone(), BTreeSet::new()));
        }
    }
    for s in pattern.seams() {
        let [Some(a), Some(b)] = ["a", "b"].map(|key| s.0.get(key)?.as_str()) else {
            continue;
        };
        if !errs.is_empty() && (pattern.side(a).is_err() || pattern.side(b).is_err()) {
            continue;
        }
        let (a, b) = (stem(a), stem(b));
        join(a.clone(), std::slice::from_ref(&b), &mut joined);
        join(b, std::slice::from_ref(&a), &mut joined);
    }
    for (ra, rb) in resolved_checks {
        let set = |refs: &[String]| -> Vec<String> {
            let mut v: Vec<String> = refs
                .iter()
                .filter_map(|r| crate::refs::measurement_ref(doc, r).ok())
                .map(stem)
                .collect();
            v.sort();
            v.dedup();
            v
        };
        let (sa, sb) = (set(&ra), set(&rb));
        for a in &sa {
            join(a.clone(), &sb, &mut joined);
        }
        for b in &sb {
            join(b.clone(), &sa, &mut joined);
        }
    }
    let bodice: BTreeSet<String> = role("bodice_front")
        .into_iter()
        .chain(role("bodice_back"))
        .collect();
    for sl in role("sleeve") {
        if bodice.is_empty() {
            f.add("T", "inventory",
                format!("The sleeve '{sl}' has no bodice to sew into: the sheet has no front/back bodice piece."),
                vec![json!(format!("{sl}:width"))], "error", vec![]);
        } else if joined
            .iter()
            .find(|(k, _)| *k == sl)
            .is_none_or(|(_, set)| set.is_disjoint(&bodice))
        {
            f.add("T", "inventory",
                format!("The sleeve '{sl}' has no armhole partner: no seam or check joins its cap to a bodice armhole. Declare the cap/armhole seam (and a cap-ease check) or the sleeve does not belong."),
                vec![json!(format!("{sl}:width"))], "error", vec![]);
        }
    }
    for (a, b, what) in [
        ("bodice_front", "bodice_back", "bodice"),
        ("pant_front", "pant_back", "trouser"),
        ("skirt_front", "skirt_back", "skirt"),
    ] {
        let (ra, rb) = (role(a), role(b));
        if ra.is_empty() != rb.is_empty() {
            let (have, miss, ids) = if ra.is_empty() {
                (b, a, rb)
            } else {
                (a, b, ra)
            };
            f.add("T", "inventory",
                format!("There is a {} ({}) but no {}: a {what} piece seems to be missing from the sheet.",
                    have.replace('_', " "), ids.join(", "), miss.replace('_', " ")),
                vec![], "error", vec![]);
        }
    }
    if !role("waistband").is_empty()
        && role("pant_front").is_empty()
        && role("skirt_front").is_empty()
        && role("pant_back").is_empty()
    {
        f.add(
            "T",
            "inventory",
            "There is a waistband but no trouser or skirt piece for it to finish.".into(),
            vec![],
            "error",
            vec![],
        );
    }
    if pattern.seams().is_empty() {
        f.add("T", "no_seams",
            "No seams declared yet: view overlay.png, then declare seam pairs in names.json and re-run annotate so the seam-walk ratios can be checked.".into(),
            vec![], "info", vec![]);
    } else {
        for (pid, partners) in &joined {
            if doc.pieces.iter().any(|p| p.id == *pid) && partners.is_empty() {
                f.add("T", "unsewn",
                    format!("{pid} is not sewn to anything in the declared seams (missing seam, or not a piece?)."),
                    vec![json!(format!("{pid}:width"))], "warn", vec![]);
            }
        }
    }

    if let Some(lab) = &lab {
        let sc = lab["scale_mm_per_unit"].as_f64().filter(|x| *x != 0.0);
        let rows: Vec<&Value> = lab["per_label"]
            .as_array()
            .map_or_else(Vec::new, |a| a.iter().collect());
        let inl: Vec<&Value> = rows
            .iter()
            .copied()
            .filter(|r| truthy(r.get("inlier")))
            .collect();
        let weak = truthy(lab.get("weak"));
        if weak && sc.is_some() {
            let rival = match lab
                .get("rival_group")
                .and_then(Value::as_array)
                .filter(|g| !g.is_empty())
            {
                Some(g) => format!(
                    "; an equally large group disagrees ({})",
                    g.iter()
                        .map(|t| py::repr_str(&py_str(Some(t))))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => String::new(),
            };
            f.add("M", "labels_inconsistent",
                format!("Only {} of {} dimension labels agree on any one scale{rival}. The sheet's numbers are mutually inconsistent, so none of them can size the pattern; size it from the body.",
                    py_str(lab.get("n_agree")), py_str(lab.get("n_labels"))),
                inl.iter().map(|r| r["ref"].clone()).collect(), "error", vec![]);
        }
        for r in &rows {
            if truthy(r.get("inlier")) {
                continue;
            }
            let (text, rf) = (py_str(r.get("text")), py_str(r.get("ref")));
            if let Some(sc) = sc {
                let others: Vec<String> = inl
                    .iter()
                    .take(3)
                    .map(|x| format!("'{}'", py_str(x.get("text"))))
                    .collect();
                let unit = py_str(r.get("unit"));
                let mu = r["measured_units"].as_f64().unwrap_or(0.0);
                let value = r["value_mm"].as_f64().unwrap_or(0.0);
                let dev = r["dev_pct"].as_f64().unwrap_or(0.0);
                let mut refs = vec![r["ref"].clone()];
                refs.extend(inl.iter().take(3).map(|x| x["ref"].clone()));
                f.add("M", "label_contradiction",
                    format!("Label '{text}' ({rf}) contradicts {} ({}): at their common scale that feature measures {}, not {} ({} %). These labels cannot all hold for the drawn geometry; dimensions come from the measured block.",
                        if weak { "the largest agreeing group" } else { "the other labels" }, others.join(", "),
                        fmt_len(mu * sc, &unit), fmt_len(value, &unit), py::signed_fixed(dev, 0)),
                    refs, "error", vec![("dev_pct", r["dev_pct"].clone())]);
            } else {
                f.add("M", "label_contradiction",
                    format!("Label '{text}' ({rf}) agrees with no other label: the sheet's dimension labels contradict each other, so none of them can be trusted."),
                    vec![r["ref"].clone()], "error", vec![]);
            }
        }
        for u in lab["unparseable"]
            .as_array()
            .map_or_else(Vec::new, Clone::clone)
        {
            let text = py_str(u.get("text"));
            let class = if text.to_lowercase().contains("cut") {
                "T"
            } else {
                "M"
            };
            let tail = if class == "T" {
                "Cut quantities come from the pattern program, not the image."
            } else {
                ""
            };
            let msg = format!(
                "Label '{text}' carries no usable dimension ({}): metadata or garble, not geometry. {tail}",
                py_str(u.get("why"))
            );
            let refs = if truthy(u.get("ref")) {
                vec![u["ref"].clone()]
            } else {
                vec![]
            };
            f.add(
                class,
                "label_unparseable",
                msg.trim().to_string(),
                refs,
                "warn",
                vec![],
            );
        }
    }

    let count = |c: &str| {
        f.0.iter()
            .filter(|x| x["class"] == c && x["severity"] != "info")
            .count()
    };
    let ok = !f.0.iter().any(|x| x["severity"] == "error");
    let summary = json!({"T": count("T"), "S": count("S"), "M": count("M"), "ok": ok});
    let mut report = json!({
        "schema": AUDIT_SCHEMA,
        "pattern": doc.extra.get("name").cloned().unwrap_or(Value::Null),
        "scale_status": meta.get("scale_status").cloned().unwrap_or_else(|| json!("FITTED")),
        "scale_basis": basis,
        "tol_mm": o.tol_mm,
        "seams": seam_rows,
        "labels": lab.clone().unwrap_or(Value::Null),
        "findings": f.0,
        "summary": summary,
    });
    if let (Some(sc), true, false) = (lab_scale, unscaled, lab_weak) {
        report["suggested_scale"] = json!({"mm_per_unit": sc, "note": "label consensus; prefer known body/seam targets for scale-fit"});
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square_doc() -> PatternDoc {
        serde_json::from_value(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "meta": {"scale_status": "UNSCALED"},
            "pieces": [{
                "id": "p1",
                "vertices": {
                    "c1": [0.0, 0.0],
                    "c2": [100.0, 0.0],
                    "c3": [100.0, 100.0],
                    "c4": [0.0, 100.0]
                },
                "edges": [
                    {"id": "e1", "from": "c1", "to": "c2"},
                    {"id": "e2", "from": "c2", "to": "c3"},
                    {"id": "e3", "from": "c3", "to": "c4"},
                    {"id": "e4", "from": "c4", "to": "c1"}
                ]
            }]
        }))
        .unwrap()
    }

    #[test]
    fn label_consensus_excludes_non_positive_values_without_poisoning_scale() {
        let doc = square_doc();
        let pat = Pattern::from_doc(doc.clone());
        let labels = vec![
            json!({"text": "0 cm", "ref": "p1/e1"}),
            json!({"text": "-50 mm", "value_mm": -50.0, "ref": "p1/e2"}),
            json!({"text": "200 mm", "value_mm": 200.0, "ref": "p1/e3"}),
            json!({"text": "200 mm", "value_mm": 200.0, "ref": "p1/e4"}),
        ];
        let consensus = label_consensus(&pat, &labels, 0.03);
        let scale = consensus["scale_mm_per_unit"].as_f64().unwrap();
        assert!((scale - 2.0).abs() < 1e-12, "got {consensus}");
        assert_eq!(consensus["unparseable"].as_array().unwrap().len(), 2);
        assert_eq!(consensus["inliers"].as_array().unwrap().len(), 2);

        // Single label with NaN or negative tolerance must not panic in median(&[]).
        for bad_tol in [f64::NAN, -0.05] {
            let one = label_consensus(
                &pat,
                &[json!({"text": "200 mm", "value_mm": 200.0, "ref": "p1/e3"})],
                bad_tol,
            );
            assert_eq!(one["scale_mm_per_unit"], Value::Null);
            assert_eq!(one["no_consensus"], json!(true));
        }

        // Also ensure audit() produces finite nominal scale and never panics on empty symmetric pieces.
        let mut degenerate = doc;
        degenerate.pieces[0].edges.clear();
        degenerate.pieces[0]
            .extra
            .insert("symmetric".into(), json!(true));
        let report = audit(&degenerate, None, &AuditOptions::default());
        assert!(
            report["scale_basis"]["mm_per_unit"]
                .as_f64()
                .unwrap()
                .is_finite()
        );
    }

    #[test]
    fn audit_checks_each_seam_even_if_ids_are_missing_or_repeated() {
        let mut doc = square_doc();
        doc.seams = serde_json::from_value(json!([
            {"a":"p1/e1","b":"p1/e2","ratio":1.5}
        ]))
        .unwrap();
        let report = audit(&doc, None, &AuditOptions::default());
        assert_eq!(report["summary"]["ok"], false, "{report}");
        assert_eq!(report["seams"][0]["ok"], false);
        doc.seams = serde_json::from_value(json!([
            {"id":"s","a":"p1/e1+e2","b":"p1/e3"},
            {"id":"s","a":"p1/e3","b":"p1/e4"}
        ]))
        .unwrap();
        let report = audit(&doc, None, &AuditOptions::default());
        assert_eq!(report["seams"][0]["ratio"], 2.0, "{report}");
        assert_eq!(report["seams"][1]["ratio"], 1.0);
    }

    #[test]
    fn audit_honours_explicit_gather_ease_and_skips_only_unspecified_gathers() {
        let mut doc = square_doc();
        doc.seams = serde_json::from_value(json!([
            {"id":"s","a":"p1/e1","b":"p1/e2","kind":"gather","ratio":null,"ease_ratio":1.5},
            {"id":"t","a":"p1/e3","b":"p1/e4","kind":"gathered"}
        ]))
        .unwrap();
        let report = audit(&doc, None, &AuditOptions::default());
        assert_eq!(report["seams"][0]["ok"], false, "{report}");
        assert_eq!(report["seams"][0]["expected"]["ratio"], 1.5);
        assert_eq!(report["seams"][1]["ok"], true);
        assert!(report["seams"][1]["expected"].is_string());
    }

    #[test]
    fn zero_length_gathers_and_invalid_point_targets_are_errors() {
        let mut doc = square_doc();
        doc.seams = serde_json::from_value(json!([
            {"id":"s","a":"p1/e1","b":"p1/e2","kind":"gather"},
            {"id":"t","a":"p1/e3","b":"p1/e4","ratio":"oops"}
        ]))
        .unwrap();
        doc.pieces[0].vertices.insert("c2", Vec2::ZERO);
        let report = audit(&doc, None, &AuditOptions::default());
        let findings = report["findings"].as_array().unwrap();
        for kind in ["seam_length", "seam_ratio"] {
            assert!(findings.iter().any(|f| f["kind"] == kind), "{report}");
        }
    }

    #[test]
    fn null_seam_ratio_defaults_to_one_and_null_band_overrides_legacy_band() {
        let mut doc = square_doc();
        doc.seams = serde_json::from_value(json!([
            {"id":"s","a":"p1/e1","b":"p1/e2","ratio":null,"ratio_band":null,"band":[1.5,2]}
        ]))
        .unwrap();
        let report = audit(&doc, None, &AuditOptions::default());
        assert_eq!(report["seams"][0]["ok"], true, "{report}");
        assert_eq!(report["seams"][0]["expected"]["ratio"], 1.0);
    }

    #[test]
    fn audit_does_not_pass_missing_or_undefined_ratio_checks() {
        let mut doc = square_doc();
        for checks in [
            json!({}),
            json!([{"a":"p1/e1","b":"p1/e2"}]),
            json!([{"a":[],"b":[]}]),
            json!([{"a":["p1:c1-c2:y"],"b":["p1:c1-c2:y"]}]),
            json!([{"a":["p1/e1"],"b":["p1/e2"],"ratio":"bad"}]),
        ] {
            doc.extra.insert("checks".into(), checks);
            let report = audit(&doc, None, &AuditOptions::default());
            assert_eq!(report["summary"]["ok"], false, "{report}");
        }
    }

    #[test]
    fn an_unresolved_side_cannot_supply_a_sleeves_armhole_partner() {
        let mut doc = square_doc();
        doc.pieces[0].role = Some("sleeve".into());
        let mut front = doc.pieces[0].clone();
        front.id = "front".into();
        front.role = Some("bodice_front".into());
        doc.pieces.push(front);
        let check_partner = |doc: &PatternDoc, missing: bool| {
            let report = audit(doc, None, &AuditOptions::default());
            let findings = report["findings"].as_array().unwrap();
            assert_eq!(
                findings.iter().any(|f| f["message"]
                    .as_str()
                    .unwrap()
                    .contains("no armhole partner")),
                missing,
                "{report}"
            );
        };
        for (edge, missing) in [("front/bad", true), ("front/e1", false)] {
            doc.seams = serde_json::from_value(json!([{"id":"cap","a":"p1/e1","b":edge}])).unwrap();
            check_partner(&doc, missing);
            doc.seams = None;
            doc.extra.insert(
                "checks".into(),
                json!([{"id":"cap", "a":["p1/e1"], "b":[edge]}]),
            );
            check_partner(&doc, missing);
            doc.extra.remove("checks");
        }
        // A check may refer to a measured edge via a seam local to the front.
        doc.seams = serde_json::from_value(json!([
            {"id":"local","a":"front/e1","b":"front/e2"}
        ]))
        .unwrap();
        doc.extra.insert(
            "checks".into(),
            json!([{"id":"cap","a":["p1/e1"],"b":["seam:local:b"]}]),
        );
        check_partner(&doc, false);
    }

    #[test]
    fn audit_flags_malformed_or_inverted_ratio_bands_instead_of_silently_passing() {
        for bad_band in [
            json!([1.0]),
            json!(["bad", "bad"]),
            json!([1.2, 0.8]),
            json!([]),
            json!(false),
            json!([-1, 1]),
        ] {
            let mut doc = square_doc();
            doc.meta = Some(
                json!({"scale_status": "FITTED"})
                    .as_object()
                    .unwrap()
                    .clone(),
            );
            doc.seams = Some(vec![
                serde_json::from_value(json!({
                    "id": "s1",
                    "a": "p1/e1",
                    "b": "p1/e2",
                    "ratio_band": bad_band
                }))
                .unwrap(),
            ]);
            doc.extra.insert(
                "checks".into(),
                json!([{
                    "id": "c1",
                    "a": ["p1/e1"],
                    "b": ["p1/e2"],
                    "band": bad_band
                }]),
            );
            let report = audit(&doc, None, &AuditOptions::default());
            assert_eq!(
                report["summary"]["ok"],
                json!(false),
                "band={bad_band}: {report}"
            );
            let rows = report["seams"].as_array().unwrap();
            assert_eq!(rows.len(), 2);
            assert!(rows.iter().all(|r| r["ok"] == json!(false)), "{rows:?}");
            let kinds: Vec<&str> = report["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x["kind"].as_str())
                .collect();
            assert!(kinds.contains(&"seam_band"), "{kinds:?}");
            assert!(kinds.contains(&"check_band"), "{kinds:?}");
        }
    }
}
