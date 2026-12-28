//! The page's round, the reference's `webapp.py` (`program_info`, `form_fields`, `body_file`, `run`): a body
//! from a size chart, tape readings or a measurements file; a measured draft, or someone else's pattern; flat
//! validation, the measurement gate, every export with its acceptance checks, the round status and its
//! basis; the documents, the exports and one zip, all in memory. The clock is an input (`today` dates tape
//! files and judges staleness, `created` stamps the exports), so a page and a test give the same answer.

use ftx_core::py;
use ftx_export::text::safe_name;
use ftx_export::{Ctx, ExportOptions, PyJson, Target, check_files, export_targets};
use ftx_measure::{
    CHART_STATURE_MM, canonical_name, catalogue, fuse, garment_checks, make_record, readiness,
    reference_wearer, round_readiness, unit, validate as validate_measurements,
};
use ftx_pattern::draft::{self, PROGRAMS};
use ftx_pattern::round::round_status;
use ftx_pattern::{Measurements, Pattern, default_fit_spec, format_table, validate};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LABELS: [&str; 3] = [
    "Zouave jacket (open bolero, set-in sleeves)",
    "Zouave trousers (full legs, elastic waist, cuffs)",
    "Fez (cone crown, round tip)",
];

/// The files a home sewist or a cutting service asks for first; everything is also in the zip.
const KEY_FILES: [(&str, &str); 8] = [
    ("_LETTER.pdf", "Print at home, US Letter (tiled, 100 %)"),
    ("_A4.pdf", "Print at home, A4 (tiled, 100 %)"),
    ("_PROJECTOR.pdf", "Projector (full size)"),
    ("_COPYSHOP_A0.pdf", "Copy shop, A0"),
    ("_master_mm.svg", "Master SVG (mm)"),
    ("_AAMA_METRIC.dxf", "DXF-AAMA for cutting services"),
    ("_plot.plt", "HPGL plotter / cutter"),
    (
        "_soutache_README.txt",
        "Soutache: how to use the embroidery-machine files (DST, in the zip)",
    ),
];

// Preserved verbatim from the reference `webapp.py` (`web/webapp` oracle fixture asserts this
// exact `basis.sim` string when a flat round runs without an interactive browser fold-up).
const BROWSER_SIM: &str =
    "not run (the Blender fold-up needs the command line: `fab round WS --sim`)";
const FLAT_ONLY: &str = "not applicable (no piece has a fold-up placement; judged flat)";

/// The statures the page takes (mm).
const STATURE_MM: std::ops::RangeInclusive<f64> = 500.0..=2200.0;

/// What a reader can do about readings no chart fills; the names are the page's own labels.
const PREDICT_THE_REST: &str = ". Measure them, or open “Use a fitted body”, load the body model and tick “Use \
    this body for drafting and flat checks”: it predicts them from the readings you have (predictions, not \
    measurements). The hand or foot passage must still be measured.";

/// A finished round: what the page shows, the files written (`/`-separated paths) and their zip.
#[derive(Clone, Debug)]
pub struct Round {
    /// The page's result, in the reference's key order.
    pub page: PyJson,
    /// The documents and the exports (`exports/…`), in the order made.
    pub files: Vec<(String, Vec<u8>)>,
    /// The zip's file name (empty for a BLOCKED pattern).
    pub zip_name: String,
    /// Every file in one zip (empty for a BLOCKED pattern).
    pub zip: Vec<u8>,
}

fn msg(r: ftx_core::Refusal) -> String {
    r.message
}

/// Python truthiness of a JSON value.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Python `float(x)` of a JSON number or numeric string, refusing non-finite values.
fn number(v: &PyJson) -> Result<f64, String> {
    let value = match v {
        PyJson::Int(i) => *i as f64,
        PyJson::UInt(i) => *i as f64,
        PyJson::Float(f) => *f,
        PyJson::Str(s) => s
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("could not convert string to float: {}", py::repr_str(s)))?,
        PyJson::Bool(b) => f64::from(u8::from(*b)),
        _ => {
            return Err(format!(
                "float() argument must be a string or a real number, not {v:?}"
            ));
        }
    };
    if !value.is_finite() {
        return Err(format!("non-finite number: {}", py_str(v)));
    }
    Ok(value)
}

/// Python `str(x)` of a JSON scalar.
fn py_str(v: &PyJson) -> String {
    match v {
        PyJson::Int(i) => i.to_string(),
        PyJson::UInt(i) => i.to_string(),
        PyJson::Float(f) => py::repr_f64(*f),
        PyJson::Str(s) => s.clone(),
        PyJson::Bool(b) => if *b { "True" } else { "False" }.into(),
        PyJson::Null => "None".into(),
        other => other.dumps(None),
    }
}

/// Python `format(x, "g")`: six significant digits, trailing zeros dropped, exponent outside 1e-4..1e6.
fn py_g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let sci = format!("{x:.5e}");
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let trim = |s: String| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    if (-4..6).contains(&exp) {
        trim(format!("{:.*}", (5 - exp).max(0) as usize, x))
    } else {
        format!(
            "{}e{}{:02}",
            trim(mant.to_string()),
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    }
}

fn style_defaults(program: &str) -> Value {
    match program {
        "zouave_bolero" => draft::bolero::defaults(),
        "zouave_trousers" => draft::trousers::defaults(),
        "fez" => draft::fez::defaults(),
        _ => json!({}),
    }
}

/// `program_info()`: per program its label and style defaults, in the registry's order.
#[must_use]
pub fn program_info() -> PyJson {
    PyJson::Dict(
        PROGRAMS
            .iter()
            .zip(LABELS)
            .map(|(p, label)| {
                let info = PyJson::dict(vec![
                    ("label", PyJson::str(label)),
                    ("style", PyJson::from_value(&style_defaults(p))),
                ]);
                ((*p).to_string(), info)
            })
            .collect(),
    )
}

fn must_first(mut rows: Vec<Value>) -> Vec<Value> {
    rows.sort_by_key(|r| r["role"] != "must");
    rows
}

/// `form_fields(program, stature_cm, age_months, nappies)`: the tape measurements a garment needs (musts
/// first), with how to take each and its chart value; for someone else's pattern (no or an unknown program)
/// what any of the programs needs. Outside the charts' statures no row has a chart value, and the readings
/// the draft itself needs follow, because no chart fills them.
///
/// # Errors
/// A stature outside 50–220 cm, or an age the charts do not cover at a stature they do.
pub fn form_fields(
    program: Option<&str>,
    stature_cm: f64,
    age_months: Option<f64>,
    nappies: bool,
    today: &str,
) -> Result<Vec<Value>, String> {
    let Some(program) = program.filter(|p| PROGRAMS.contains(p)) else {
        let mut union: Vec<Value> = Vec::new();
        for p in PROGRAMS {
            for r in form_fields(Some(p), stature_cm, age_months, nappies, today)? {
                match union.iter_mut().find(|u| u["name"] == r["name"]) {
                    Some(slot) if r["role"] == "must" => *slot = r,
                    Some(_) => {}
                    None => union.push(r),
                }
            }
        }
        return Ok(must_first(union));
    };
    let stature = stature_cm * 10.0;
    let charted = CHART_STATURE_MM.contains(&stature) || !STATURE_MM.contains(&stature);
    // The chart body only says which readings the garment needs, and a nominal child says the same.
    let mut reference = if charted {
        reference_wearer(stature, age_months, None, None)
    } else {
        reference_wearer(1000.0, None, None, None)
    }
    .map_err(msg)?;
    reference["wearer"]["nappies"] = json!(nappies);
    let (pattern, _) = draft::draft(program, &reference, None).map_err(msg)?;
    let mut rows = Vec::new();
    let mut seen = vec!["stature".to_string()];
    for (kind, options) in garment_checks(&pattern) {
        let rep = readiness(&reference, kind, &options, today).map_err(msg)?;
        for item in rep["items"].as_array().into_iter().flatten() {
            let name = item["name"].as_str().unwrap_or("").to_string();
            if seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            let deg = unit(&name) == "deg";
            let v = &reference["fused"][&name];
            let chart = if deg {
                v["value_deg"].as_f64()
            } else {
                v["value_mm"].as_f64().map(|x| x / 10.0)
            }
            .filter(|_| charted);
            rows.push(
                json!({"name": name, "role": item["role"], "unit": if deg { "deg" } else { "cm" },
                "how": catalogue()[&name]["how"], "chart": chart.map(|c| py::round(c, 1))}),
            );
        }
    }
    if !charted {
        for name in draft::missing_measurements(program, &json!({}), None) {
            if !seen.iter().any(|s| s == name) {
                rows.push(json!({"name": name, "role": "should",
                    "unit": if unit(name) == "deg" { "deg" } else { "cm" },
                    "how": catalogue()[name]["how"], "chart": null}));
            }
        }
    }
    Ok(must_first(rows))
}

/// `body_file(body)`: a fused `fabric-measurements/1` file from the page's body section.
///
/// # Errors
/// The reference's messages: a stature outside 50–220 cm, an unknown measurement, a reading that is not a
/// measurement, an invalid file.
pub fn body_file(body: &PyJson, today: &str) -> Result<Value, String> {
    let mut data = base_body_file(body, today)?;
    let Some(sources) = body.get("supplemental_measurements") else {
        return Ok(data);
    };
    let PyJson::List(sources) = sources else {
        return Err("supplemental measurements must be a list of original JSON text".into());
    };
    if sources.is_empty() {
        return Ok(data);
    }
    if sources.len() > 8
        || !matches!(
            body.get("supplemental_same_wearer"),
            Some(PyJson::Bool(true))
        )
    {
        return Err("associate 1–8 supplemental files with this same wearer explicitly".into());
    }
    if truthy(&data["wearer"]["reference"]) {
        return Err("supplemental measurements cannot be combined with a size-chart demo".into());
    }
    let mut imports = match data.get("measurement_imports") {
        None => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err("measurement_imports must be an array".into()),
    };
    let mut bytes = 0usize;
    if data.get("measurement_primary_taken_on").is_none() {
        data["measurement_primary_taken_on"] = data["taken_on"].clone();
    }
    for source in sources {
        let PyJson::Str(text) = source else {
            return Err("supplemental measurements must be original JSON text".into());
        };
        bytes = bytes.saturating_add(text.len());
        if bytes > 16 * 1024 * 1024 {
            return Err("supplemental measurement text exceeds 16 MiB".into());
        }
        if imports.iter().any(|s| s.as_str() == Some(text)) {
            return Err("the same supplemental measurement file was supplied twice".into());
        }
        let next: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let errors = validate_measurements(&next);
        if !errors.is_empty() {
            return Err(format!("supplemental measurements: {}", errors.join("; ")));
        }
        if truthy(&next["wearer"]["reference"]) {
            return Err("a reference wearer cannot supply real-wearer evidence".into());
        }
        let records = next["records"].as_array().unwrap();
        let combined = data["records"].as_array_mut().unwrap();
        if combined.len().saturating_add(records.len()) > 4096 {
            return Err("combined measurements exceed 4096 records".into());
        }
        combined.extend(records.iter().cloned());
        // An unknown source date must not inherit today's tape-entry date.
        data["taken_on"] = match (data["taken_on"].as_str(), next["taken_on"].as_str()) {
            (Some(a), Some(b)) => json!(a.min(b)),
            _ => Value::Null,
        };
        if next["chart_priors"] == false {
            data["chart_priors"] = json!(false);
        }
        imports.push(json!(text));
    }
    data["measurement_imports"] = json!(imports);
    fuse(&data, true).map_err(msg)
}

fn base_body_file(body: &PyJson, today: &str) -> Result<Value, String> {
    let get = |k: &str| body.get(k).cloned().unwrap_or(PyJson::Null);
    let mode = match get("mode") {
        PyJson::Str(s) => s,
        PyJson::Null => "chart".into(),
        other => return Err(format!("unknown body mode {}", py_str(&other))),
    };
    if mode == "file" {
        let data = get("measurements").to_value();
        let errs = validate_measurements(&data);
        if !errs.is_empty() {
            return Err(format!(
                "measurements file: {}",
                errs[..errs.len().min(5)].join("; ")
            ));
        }
        // Uploaded records are authoritative; cached predictions cannot choose the round's body/gate.
        return fuse(&data, true).map_err(msg);
    }
    if mode != "chart" && mode != "tape" {
        return Err(format!("unknown body mode {}", py::repr_str(&mode)));
    }
    let stature = number(&get("stature_cm"))? * 10.0;
    if !STATURE_MM.contains(&stature) {
        return Err(format!(
            "stature {} cm: enter centimetres (50–220)",
            py_g(stature / 10.0)
        ));
    }
    let age = match get("age_months") {
        PyJson::Null => None,
        PyJson::Str(s) if s.is_empty() => None,
        v => Some(number(&v)?),
    };
    let sex = match get("sex") {
        PyJson::Str(s) if !s.is_empty() => Some(s),
        _ => None,
    };
    if mode == "chart" {
        return reference_wearer(stature, age, sex.as_deref(), None).map_err(msg);
    }
    let mut wearer =
        json!({"label": "tape measurements (browser)", "age_months": age, "stature_mm": stature});
    for field in ["weight_kg", "bmi"] {
        if let Some(raw) = body.get(field).filter(|v| !matches!(v, PyJson::Null)) {
            let value = raw
                .to_value()
                .as_f64()
                .filter(|v| v.is_finite() && *v > 0.0)
                .ok_or_else(|| format!("{field} must be a finite positive number"))?;
            wearer[field] = json!(value);
        }
    }
    if let Some(s) = &sex {
        wearer["sex"] = json!(s);
    }
    if truthy(&get("nappies").to_value()) {
        wearer["nappies"] = json!(true);
    }
    let mut records = Vec::new();
    let method = "tape, entered in the browser";
    let sigma = |name: &str| catalogue()[name]["tape_sigma"].as_f64();
    records.push(
        make_record(
            "stature",
            stature,
            sigma("stature").unwrap_or(10.0),
            "MEASURED_TAPE",
            method,
            None,
            "",
        )
        .map_err(msg)?,
    );
    match body.get("tape") {
        None | Some(PyJson::Null) => {}
        Some(PyJson::Dict(tape)) => {
            for (name, value) in tape {
                if matches!(value, PyJson::Null) || matches!(value, PyJson::Str(s) if s.is_empty())
                {
                    continue;
                }
                let name = canonical_name(name);
                if catalogue().get(&name).is_none() {
                    return Err(format!("unknown measurement {}", py::repr_str(&name)));
                }
                let deg = unit(&name) == "deg";
                let v = if deg {
                    number(value)?
                } else {
                    number(value)? * 10.0
                };
                if !v.is_finite() || v <= 0.0 {
                    return Err(format!("{name}: {} is not a measurement", py_str(value)));
                }
                let s = sigma(&name).filter(|&s| s != 0.0).unwrap_or(10.0);
                records.push(
                    make_record(&name, v, s, "MEASURED_TAPE", method, None, "").map_err(msg)?,
                );
            }
        }
        Some(_) => return Err("tape measurements must be an object".into()),
    }
    let raw = json!({"schema": "fabric-measurements/1", "wearer": wearer, "taken_on": today,
        "records": records, "fused": {}});
    let errs = validate_measurements(&raw);
    if !errs.is_empty() {
        return Err(errs[..errs.len().min(5)].join("; "));
    }
    fuse(&raw, true).map_err(msg)
}

fn doc(v: &PyJson) -> Vec<u8> {
    (v.dumps(Some(1)) + "\n").into_bytes()
}

/// The request's optional `export` object: the command line's export flags (`ftx export --unfold --sa MM ...`)
/// under the same names with underscores. An absent object or field keeps the command line's default, so a
/// request without it exports exactly as before; out-of-range values (a negative seam allowance, a nonpositive
/// mitre limit or width) are refused up front as `Ctx::new` refuses them, even when validation skips exports.
fn export_options(req: &PyJson, created: String) -> Result<ExportOptions, String> {
    let mut opts = ExportOptions {
        created: Some(created),
        ..ExportOptions::default()
    };
    let given = req.get("export").map(PyJson::to_value);
    let map = match given {
        None | Some(Value::Null) => return Ok(opts),
        Some(Value::Object(map)) => map,
        Some(_) => return Err("'export' must be an object of export options".into()),
    };
    for (key, value) in &map {
        let number = || {
            value
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("export option {key:?} must be a number"))
        };
        let flag = || {
            value
                .as_bool()
                .ok_or_else(|| format!("export option {key:?} must be true or false"))
        };
        match key.as_str() {
            "unfold" => opts.unfold = flag()?,
            "keep_blank_pages" => opts.keep_blank = flag()?,
            "hpgl_rotate90" => opts.hpgl_rotate90 = flag()?,
            "hpgl_mirror" => opts.hpgl_mirror = flag()?,
            "sa" => opts.sa = Some(number()?),
            "mitre_limit" => opts.mitre_limit = number()?,
            "projector_width" => opts.projector_width = number()?,
            "layout_width" => opts.layout_width = Some(number()?),
            other => {
                return Err(format!(
                    "unknown export option {other:?} (unfold, sa, mitre_limit, projector_width, layout_width, \
                     keep_blank_pages, hpgl_rotate90, hpgl_mirror)"
                ));
            }
        }
    }
    if let Some(sa) = opts.sa
        && sa < 0.0
    {
        return Err(format!(
            "seam allowance override must be finite and >= 0 mm, got {sa}"
        ));
    }
    if opts.mitre_limit <= 0.0 {
        return Err(format!(
            "mitre_limit must be finite and > 0, got {}",
            opts.mitre_limit
        ));
    }
    if opts.projector_width <= 0.0 {
        return Err(format!(
            "projector_width must be finite and > 0 mm, got {}",
            opts.projector_width
        ));
    }
    if let Some(w) = opts.layout_width
        && w <= 0.0
    {
        return Err(format!("layout_width must be finite and > 0 mm, got {w}"));
    }
    Ok(opts)
}

/// Paths compared component by component, as Python sorts `Path`s.
fn path_key(p: &str) -> Vec<&str> {
    p.split('/').collect()
}

fn has_fold_up(data: &Value) -> bool {
    data["pieces"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|p| truthy(&p["placement"]) && p["sim"] != false)
}

/// `run(req)`: one browser round.
///
/// # Errors
/// The request is not JSON, or the reference's message for a body it refuses or an unknown program; a
/// draft or export the library refuses.
#[allow(clippy::too_many_lines)]
pub fn run(req_text: &str, today: &str, created: &str) -> Result<Round, String> {
    run_selected(req_text, today, created, None)
}

/// Draft, validate and export against an explicitly selected accepted body. Measurement fusion and
/// readiness still consume only the original evidence, and no model value is inserted into it.
///
/// # Errors
/// Invalid or excessive source text, invalid body/model association, missing passage values,
/// or the ordinary draft/validation/export refusals.
pub fn run_on_body(
    model: &ftx_body::AnnyModel,
    model_sha256: &str,
    req_text: &str,
    today: &str,
    created: &str,
    accepted_report_text: &str,
) -> Result<Round, String> {
    run_on_selected_body(
        model,
        model_sha256,
        req_text,
        today,
        created,
        Some(accepted_report_text),
    )
}

/// Draft or validate an existing pattern using one explicitly selected model body.
/// Without an accepted report, the existing tape fitter supplies its reference shape.
/// Original measurement evidence remains the separate readiness authority.
///
/// # Errors
/// Excessive inputs, failed model fitting/admission, unavailable required geometry or passage
/// evidence, and the ordinary pattern/export refusals.
pub fn run_on_selected_body(
    model: &ftx_body::AnnyModel,
    model_sha256: &str,
    req_text: &str,
    today: &str,
    created: &str,
    accepted_report_text: Option<&str>,
) -> Result<Round, String> {
    if req_text.len() > 64 * 1024 * 1024
        || accepted_report_text.is_some_and(|text| text.len() > 16 * 1024 * 1024)
    {
        return Err("body-derived draft inputs exceed their 64/16 MiB limits".into());
    }
    run_selected(
        req_text,
        today,
        created,
        Some((model, model_sha256, accepted_report_text)),
    )
}

#[allow(clippy::too_many_lines)]
fn run_selected(
    req_text: &str,
    today: &str,
    created: &str,
    selected_body: Option<(&ftx_body::AnnyModel, &str, Option<&str>)>,
) -> Result<Round, String> {
    let req = PyJson::parse(req_text)?;
    // A misspelt or mistyped export option is refused even when validation later skips the exports.
    export_options(&req, String::new())?;
    let field = |k: &str| req.get(k).cloned().unwrap_or(PyJson::Null);
    let body = field("body");
    let meas = body_file(&body, today)?;
    let pattern_in = field("pattern");
    let mut draft_body = None;
    let mut validation_body = None;
    let mut draft_validation = None;
    let (data, data_doc, spec) = if truthy(&pattern_in.to_value()) {
        let spec = match field("fit_spec").to_value() {
            Value::Null => None,
            spec if spec.is_object() && spec["points"].is_array() => Some(spec),
            _ => return Err("fit spec must be an object with a points list".into()),
        };
        (pattern_in.to_value(), pattern_in, spec)
    } else {
        let program = match field("program") {
            PyJson::Str(s) => s,
            PyJson::Null => return Err("'program'".into()),
            other => py_str(&other),
        };
        if !PROGRAMS.contains(&program.as_str()) {
            return Err(format!("unknown program {}", py::repr_str(&program)));
        }
        // `dict(req.get("style") or {})`: nothing (or anything falsy) is no override; a non-mapping refuses
        let mut style = match field("style").to_value() {
            Value::Object(o) => o,
            v if !truthy(&v) => serde_json::Map::new(),
            // `dict([[key, value], …])`
            Value::Array(pairs)
                if pairs.iter().all(|p| {
                    p.as_array()
                        .is_some_and(|kv| kv.len() == 2 && kv[0].is_string())
                }) =>
            {
                pairs
                    .iter()
                    .map(|p| (p[0].as_str().unwrap_or_default().to_string(), p[1].clone()))
                    .collect()
            }
            v => return Err(format!("style must be an object of overrides, not {v}")),
        };
        if truthy(&body.get("nappies").map_or(Value::Null, PyJson::to_value))
            && style_defaults(&program).get("nappy").is_some()
        {
            style.insert("nappy".into(), json!(true)); // seat over the nappy, a longer rise
        }
        let style = (!style.is_empty()).then_some(Value::Object(style));
        let (d, s) = if let Some((model, hash, accepted)) = selected_body {
            let drafted = ftx_drape::drafting::draft_on_selected_model(
                model,
                hash,
                &program,
                &meas,
                accepted,
                style.as_ref(),
            )
            .map_err(msg)?;
            validation_body = Some(drafted.body.clone());
            draft_body = Some(drafted.body);
            draft_validation = Some((drafted.validation, drafted.validation_table));
            (drafted.pattern, drafted.fit_spec)
        } else {
            draft::draft(&program, &meas, style.as_ref()).map_err(|refusal| {
                let short =
                    !draft::missing_measurements(&program, &meas, style.as_ref()).is_empty();
                msg(refusal) + if short { PREDICT_THE_REST } else { "" }
            })?
        };
        let dd = PyJson::from_value(&d);
        (d, dd, Some(s))
    };
    let pat = Pattern::new(data.clone());
    let errs = pat.structure_errors();
    if !errs.is_empty() {
        let page = PyJson::dict(vec![
            ("status", PyJson::str("BLOCKED")),
            (
                "errors",
                PyJson::List(errs.into_iter().map(PyJson::Str).collect()),
            ),
        ]);
        return Ok(Round {
            page,
            files: Vec::new(),
            zip_name: String::new(),
            zip: Vec::new(),
        });
    }
    if selected_body.is_none() && data["meta"].get("draft_body").is_some() {
        return Err(
            "This pattern was drafted on a model body. Load its model and explicitly select body-based flat checking; model-derived drafts cannot silently switch to analytic measurements."
                .into(),
        );
    }
    let spec = spec.unwrap_or_else(|| default_fit_spec(&pat, "generic"));
    let (val_v, table) = if let Some(selected) = draft_validation {
        selected
    } else if let Some((model, hash, accepted)) = selected_body {
        let mut passage_names: Vec<_> = spec["points"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|point| point["body"].as_str())
            .filter(|name| matches!(*name, "hand_pass" | "foot_pass"))
            .collect();
        passage_names.sort_unstable();
        passage_names.dedup();
        let selected = ftx_drape::drafting::PreparedPatternBody::prepare(
            model,
            hash,
            &meas,
            accepted,
            &passage_names,
        )
        .map_err(msg)?;
        let val = validate(&pat, &spec, &selected);
        validation_body = Some(selected.evidence());
        (
            serde_json::to_value(&val).map_err(|e| e.to_string())?,
            format_table(&val),
        )
    } else {
        let val = validate(&pat, &spec, &Measurements(meas.clone()));
        (
            serde_json::to_value(&val).map_err(|e| e.to_string())?,
            format_table(&val),
        )
    };
    let flat = val_v["status"].as_str().unwrap_or("BLOCKED").to_string();
    let ready = round_readiness(&data, &meas, today);
    let ready_status = ready["status"]
        .as_str()
        .unwrap_or("NOT_CHECKED")
        .to_string();
    let style = data["style"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("STYLE");
    let stem = safe_name(style, 20);
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("pattern.json".into(), doc(&data_doc)),
        ("fit_spec.json".into(), doc(&PyJson::from_value(&spec))),
        ("measurements.json".into(), doc(&PyJson::from_value(&meas))),
        ("validation.json".into(), doc(&PyJson::from_value(&val_v))),
        ("readiness.json".into(), doc(&PyJson::from_value(&ready))),
    ];
    if let Some(evidence) = &draft_body {
        files.push(("draft_body.json".into(), doc(&PyJson::from_value(evidence))));
    }
    if let Some(evidence) = &validation_body {
        files.push((
            "validation_body.json".into(),
            doc(&PyJson::from_value(evidence)),
        ));
    }
    if let Some((_, _, Some(accepted))) = selected_body {
        files.push(("body_fit.json".into(), accepted.as_bytes().to_vec()));
    }
    let unscaled = data["meta"]["scale_status"] == "UNSCALED";
    let (exports, skip) = if flat == "BLOCKED" {
        (None, Some("skipped (validation BLOCKED)"))
    } else if unscaled {
        (
            None,
            Some("skipped (pattern UNSCALED: true-size files need `vectorize scale-fit` first)"),
        )
    } else {
        // `created or meta.get("created") or now`: an empty stamp falls through to the clock
        let stamp = data["meta"]["created"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(created)
            .to_string();
        let ctx = Ctx::new(&pat, export_options(&req, stamp)?).map_err(msg)?;
        let set = export_targets(&ctx, &Target::ALL, None).map_err(msg)?;
        let map: BTreeMap<String, Vec<u8>> = set.files.iter().cloned().collect();
        let items = check_files(&map, "exports", Some(&pat));
        let passed = items.iter().filter(|i| i.ok).count();
        let ok = passed == items.len();
        let failures: Vec<PyJson> = items
            .iter()
            .filter(|i| !i.ok)
            .map(|i| PyJson::Str(format!("FAIL {} [{}] {}", i.check, i.file, i.detail)))
            .collect();
        let checks = format!(
            "{}: {passed}/{} checks",
            if ok { "PASS" } else { "FAIL" },
            items.len()
        );
        files.extend(
            set.files
                .into_iter()
                .map(|(name, bytes)| (format!("exports/{name}"), bytes)),
        );
        let ex = PyJson::dict(vec![
            ("pass", PyJson::Bool(ok)),
            ("checks", PyJson::str(checks)),
            ("failures", PyJson::List(failures)),
            ("skipped", PyJson::List(Vec::new())),
        ]);
        (Some(ex), None)
    };
    let ex_v = exports.as_ref().map(PyJson::to_value);
    let status = round_status(
        &flat,
        None,
        ex_v.as_ref(),
        &ready_status,
        skip.is_some_and(|s| s.contains("UNSCALED")),
    );
    let ex_basis = match (&exports, skip) {
        (Some(e), _) => e.get("checks").cloned().unwrap_or(PyJson::Null),
        (None, Some(s)) => PyJson::str(s),
        (None, None) => PyJson::Null,
    };
    let basis = PyJson::dict(vec![
        ("flat", PyJson::str(&flat)),
        (
            "sim",
            PyJson::str(if has_fold_up(&data) {
                BROWSER_SIM
            } else {
                FLAT_ONLY
            }),
        ),
        ("exports", ex_basis),
        ("measurements", PyJson::str(&ready_status)),
    ]);
    let zip_name = format!("{stem}_pattern_files.zip");
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| path_key(&a.0).cmp(&path_key(&b.0)));
    let owned: Vec<(String, Vec<u8>)> = sorted.into_iter().cloned().collect();
    let zip = crate::zip::zip(&owned, created);
    let file = |name: &str| files.iter().find(|(n, _)| n == name).map(|(_, b)| b);
    let mut key: Vec<PyJson> = KEY_FILES
        .iter()
        .filter_map(|(suffix, label)| {
            let name = format!("{stem}{suffix}");
            file(&format!("exports/{name}")).map(|b| {
                PyJson::dict(vec![
                    ("label", PyJson::str(*label)),
                    ("name", PyJson::str(&name)),
                    (
                        "bytes",
                        PyJson::Int(i64::try_from(b.len()).unwrap_or(i64::MAX)),
                    ),
                ])
            })
        })
        .collect();
    if validation_body.is_some() {
        for (name, label) in [
            ("draft_body.json", "Draft body and model dimensions"),
            (
                "validation_body.json",
                "Flat-check body, dimensions and residuals",
            ),
            ("body_fit.json", "Original accepted body fit"),
        ] {
            if let Some(bytes) = file(name) {
                key.push(PyJson::dict(vec![
                    ("label", PyJson::str(label)),
                    ("name", PyJson::str(name)),
                    ("bytes", PyJson::Int(bytes.len() as i64)),
                ]));
            }
        }
    }
    let svg = file(&format!("exports/{stem}_master_mm.svg"))
        .map(|b| String::from_utf8_lossy(b).into_owned());
    let meta = &data["meta"];
    let title = meta["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map_or(stem.clone(), str::to_string);
    let mut page_items = vec![
        ("status", PyJson::str(status)),
        ("basis", basis),
        ("validation", PyJson::from_value(&val_v)),
        ("readiness", PyJson::from_value(&ready)),
        ("exports", exports.unwrap_or(PyJson::Null)),
        ("table", PyJson::str(table)),
        ("solved", PyJson::from_value(&meta["solved"])),
        ("title", PyJson::str(title)),
        ("zip", PyJson::str(&zip_name)),
        ("files", PyJson::List(key)),
        ("preview_svg", svg.map_or(PyJson::Null, PyJson::Str)),
    ];
    if let Some(evidence) = draft_body {
        page_items.push(("draft_body", PyJson::from_value(&evidence)));
    }
    if let Some(evidence) = validation_body {
        page_items.push(("validation_body", PyJson::from_value(&evidence)));
    }
    let page = PyJson::dict(page_items);
    Ok(Round {
        page,
        files,
        zip_name,
        zip,
    })
}

#[cfg(test)]
mod tests {
    use super::py_g;

    #[test]
    fn python_g_format() {
        for (x, s) in [
            (9.0, "9"),
            (9.5, "9.5"),
            (250.0, "250"),
            (0.0001, "0.0001"),
            (1e-5, "1e-05"),
            (2_500_000.0, "2.5e+06"),
        ] {
            assert_eq!(py_g(x), s);
        }
    }

    #[test]
    fn a_baby_and_an_adult_get_every_row_the_draft_needs_and_no_chart_value() {
        use super::{draft, form_fields, run};
        use serde_json::json;
        const TODAY: &str = "2026-10-13";
        for program in super::PROGRAMS {
            let child = form_fields(Some(program), 92.0, None, false, TODAY).unwrap();
            assert!(child.iter().all(|row| !row["chart"].is_null()), "{program}");
            for (stature, age) in [(62.0, Some(4.0)), (165.0, Some(360.0)), (178.0, None)] {
                let rows = form_fields(Some(program), stature, age, false, TODAY).unwrap();
                assert!(rows.iter().all(|row| row["chart"].is_null()), "{program}");
                let named = |name: &str| rows.iter().filter(|r| r["name"] == name).count();
                for row in &child {
                    assert_eq!(named(row["name"].as_str().unwrap()), 1, "{program}");
                }
                for name in draft::missing_measurements(program, &json!({}), None) {
                    assert_eq!(named(name), usize::from(name != "stature"), "{name}");
                }
            }
        }
        for stature in [49.0, 221.0, f64::NAN] {
            assert!(form_fields(Some("fez"), stature, None, false, TODAY).is_err());
        }
        let short = r#"{"program":"zouave_bolero","body":{"mode":"tape","stature_cm":165,"age_months":360,
            "tape":{"chest":90,"hand_pass":20.5}}}"#;
        let refusal = run(short, TODAY, "2026-10-13T12:00").unwrap_err();
        assert!(
            refusal.starts_with("missing measurements 'shoulder_slope_deg', "),
            "{refusal}"
        );
        // The adult chart fills what the survey measured, and says nothing about the waist's height.
        assert!(!refusal.contains("'head'"), "{refusal}");
        assert!(refusal.contains("'waist_height'"), "{refusal}");
        assert!(refusal.ends_with("must still be measured."), "{refusal}");
    }

    #[test]
    fn body_file_refuses_non_finite_numeric_strings() {
        use super::{PyJson, body_file};
        for raw in [
            r#"{"mode":"tape","stature_cm":"NaN","tape":{}}"#,
            r#"{"mode":"tape","stature_cm":92,"age_months":"NaN","tape":{}}"#,
            r#"{"mode":"tape","stature_cm":92,"tape":{"chest":"NaN"}}"#,
            r#"{"mode":"tape","stature_cm":92,"tape":{"chest":"Infinity"}}"#,
        ] {
            let body = PyJson::parse(raw).unwrap();
            let err = body_file(&body, "2026-10-13").unwrap_err();
            assert!(
                err.contains("non-finite") || err.contains("not a measurement"),
                "{raw} -> {err}"
            );
        }
    }
}
