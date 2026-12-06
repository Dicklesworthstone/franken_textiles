//! `ftx annotate`, `ftx scale-fit` and `ftx audit`: the reference's `vectorize.py` commands on a traced draft
//! (spec 04 §10.1), on `ftx-trace`. Documents are read as text so vertex and `names.json` order survive.

use std::path::Path;

use ftx_core::{Refusal, RefusalCode, py};
use ftx_export::pyjson::PyJson;
use ftx_pattern::doc::PatternDoc;
use ftx_trace::{AuditOptions, OValue, annotate_py, audit, fit_scale_py, parse_length};
use serde_json::{Value, json};

use super::{Args, bad_input, known_options, make_dir, required, workspace};

fn unused(path: &Path) -> Result<(), Refusal> {
    match crate::round::symlink_metadata(path) {
        Ok(_) => Err(bad_input(format!(
            "{} already exists; choose a new review output",
            path.display()
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(workspace::io_error(path, e)),
    }
}

fn unused_file(path: &Path) -> Result<(), Refusal> {
    if path.as_os_str().is_empty()
        || crate::round::has_trailing_dir_syntax(path)
        || path.file_name().is_none()
    {
        return Err(bad_input(format!(
            "{} must name a new regular file",
            path.display()
        )));
    }
    unused(path)
}

fn save_new(path: &Path, bytes: &[u8]) -> Result<(), Refusal> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        make_dir(parent)?;
    }
    workspace::write_new(path, bytes)
}

fn review_out_dir(out: &Path) -> Result<(), Refusal> {
    if out.as_os_str().is_empty() {
        return Err(bad_input("--out must name a directory"));
    }
    if !crate::round::regular(out, true)?
        && (crate::has_trailing_dot_dir(out) || out.file_name().is_none())
    {
        return Err(bad_input(format!(
            "{}: --out must name a directory",
            out.display()
        )));
    }
    Ok(())
}

fn publish(out: &Path, files: &[(String, Vec<u8>)]) -> Result<(), Refusal> {
    // Compute every artifact before publication. Existing unrelated files in the destination
    // are allowed, but no artifact or dangling link may be replaced. JSON is written last.
    review_out_dir(out)?;
    for (name, _) in files {
        unused(&out.join(name))?;
    }
    for (name, bytes) in files {
        save_new(&out.join(name), bytes)?;
    }
    Ok(())
}

fn source_image(args: &Args) -> Result<Option<ftx_trace::raster::Bgr>, Refusal> {
    args.options
        .get("image")
        .map(|p| {
            // Never follow a filename embedded in pattern metadata. Only --image authorizes I/O.
            let bytes = crate::read_regular_bounded(Path::new(p), 64 * 1024 * 1024, "trace image")?;
            ftx_trace::raster::image::load_image_with_limit(&bytes, 16_000_000).map_err(bad_input)
        })
        .transpose()
}

fn read_text(path: &str) -> Result<String, Refusal> {
    let bytes = crate::read_regular_bounded(Path::new(path), 64 * 1024 * 1024, "trace input")?;
    String::from_utf8(bytes).map_err(|e| bad_input(format!("{path}: {e}")))
}

fn read_doc(path: &str) -> Result<PatternDoc, Refusal> {
    serde_json::from_str(&read_text(path)?).map_err(|e| bad_input(format!("{path}: {e}")))
}

/// A pattern both typed and in its key order (from the same text).
fn read_ordered(path: &str) -> Result<(PyJson, PatternDoc), Refusal> {
    let text = read_text(path)?;
    let doc = serde_json::from_str(&text).map_err(|e| bad_input(format!("{path}: {e}")))?;
    let ordered = PyJson::parse(&text).map_err(|e| bad_input(format!("{path}: {e}")))?;
    Ok((ordered, doc))
}

fn write_text(path: &Path, text: &str) -> Result<(), Refusal> {
    crate::write_regular_atomic(path, text.as_bytes())
}

fn input<'a>(args: &'a Args, command: &str, what: &str) -> Result<&'a str, Refusal> {
    match args.positional.as_slice() {
        [_, only] => Ok(only.as_str()),
        [_] | [] => Err(bad_input(format!("ftx {command} needs {what}"))),
        _ => Err(bad_input(format!(
            "ftx {command} needs exactly one input ({what}), got {}",
            args.positional.len() - 1
        ))),
    }
}

/// `ftx annotate DRAFT --names N --out P`: `names.json` applied to a traced draft; the result passes the
/// structure check. Prints the output path, the piece and seam ids and the annotation notes.
pub(super) fn cmd_annotate(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "annotate", &["names", "out", "overlay", "image"])?;
    if args.options.contains_key("image") && !args.options.contains_key("overlay") {
        return Err(bad_input("annotate --image requires --overlay PNG"));
    }
    let draft_path = input(args, "annotate", "a traced draft")?;
    let names_path = required(args, "names")?;
    let out = required(args, "out")?;
    if let Some(path) = args.options.get("overlay") {
        unused_file(Path::new(out))?;
        unused_file(Path::new(path))?;
        if Path::new(out) == Path::new(path) {
            return Err(bad_input("pattern and overlay must be different files"));
        }
    } else {
        crate::check_regular_output_path(Path::new(out))?;
    }
    let (ordered, draft) = read_ordered(draft_path)?;
    let names: OValue = serde_json::from_str(&read_text(names_path)?)
        .map_err(|e| bad_input(format!("{names_path}: {e}")))?;
    // the reference's file: its key order, written as json.dump(…, indent=1)
    let (written, data) = annotate_py(&ordered, &draft, &names).map_err(bad_input)?;
    let text = written.dumps(Some(1)) + "\n";
    if let Some(path) = args.options.get("overlay") {
        let image = source_image(args)?;
        let png = ftx_trace::review::overlay(&data, image.as_ref())?;
        save_new(Path::new(path), &png)?;
        if let Err(err) = save_new(Path::new(out), text.as_bytes()) {
            let _ = std::fs::remove_file(path);
            return Err(err);
        }
    } else {
        write_text(Path::new(out), &text)?;
    }
    let pieces: Vec<&str> = data.pieces.iter().map(|p| p.id.as_str()).collect();
    let seams: Vec<String> = data
        .seams()
        .iter()
        .map(|s| s.id().map_or_else(|| s.id_text(), str::to_string))
        .collect();
    let notes = data
        .meta
        .as_ref()
        .and_then(|m| m.get("annotated"))
        .and_then(|a| a.get("notes"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    let mut text = format!(
        "annotated {} pieces ({}) and {} seams -> {out}",
        pieces.len(),
        pieces.join(", "),
        seams.len()
    );
    for n in notes
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        text.push_str("\n  note: ");
        text.push_str(n);
    }
    Ok((
        json!({"out": out, "pieces": pieces, "seams": seams, "notes": notes}),
        0,
        text,
    ))
}

/// `REF=LEN` (units allowed, millimetres by default).
fn target(s: &str) -> Result<(String, f64), Refusal> {
    let Some((r, val)) = s.rsplit_once('=') else {
        return Err(bad_input(format!(
            "target {} must be REF=MM",
            py::repr_str(s)
        )));
    };
    let mm = parse_length(val, Some("mm")).ok_or_else(|| {
        bad_input(format!(
            "target {}: cannot parse length {}",
            py::repr_str(s),
            py::repr_str(val)
        ))
    })?;
    Ok((r.trim().to_string(), mm))
}

/// `ftx scale-fit PATTERN --target REF=LEN [--target …] --out S`: the least-squares uniform scale from known
/// lengths; writes the FITTED pattern and prints the report.
pub(super) fn cmd_scale_fit(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "scale-fit", &["target", "out"])?;
    let pattern_path = input(args, "scale-fit", "a pattern")?;
    let out = required(args, "out")?;
    let Some(given) = args.options.get("target") else {
        return Err(bad_input("scale-fit needs at least one --target REF=MM"));
    };
    let targets = given
        .split('\n')
        .map(target)
        .collect::<Result<Vec<_>, _>>()?;
    crate::check_regular_output_path(Path::new(out))?;
    let (ordered, doc) = read_ordered(pattern_path)?;
    let (written, _, data) = fit_scale_py(&ordered, &doc, &targets)
        .map_err(|e| bad_input(format!("scale-fit failed: {e}")))?;
    write_text(Path::new(out), &(written.dumps(Some(1)) + "\n"))?;
    let report = data
        .meta
        .as_ref()
        .and_then(|m| m.get("scale_fit"))
        .cloned()
        .unwrap_or_default();
    let mut result = json!({"out": out});
    if let (Some(r), Some(rep)) = (result.as_object_mut(), report.as_object()) {
        r.extend(rep.clone());
    }
    let mut text = format!(
        "k = {} ({} mm per source px), rms {} % -> {out}",
        py::repr_f64(report["k"].as_f64().unwrap_or(f64::NAN)),
        report["mm_per_px"]
            .as_f64()
            .map_or_else(|| "?".into(), |x| format!("{x:.4}")),
        report["rms_pct"]
    );
    if let Some(w) = report["warning"].as_str() {
        text.push_str("\n  warning: ");
        text.push_str(w);
    }
    Ok((result, 0, text))
}

fn positive(args: &Args, key: &str, default: f64) -> Result<f64, Refusal> {
    match args.options.get(key) {
        None => Ok(default),
        Some(v) => match v.parse::<f64>() {
            Ok(x) if x.is_finite() && x > 0.0 => Ok(x),
            _ => Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("--{key} must be a positive number, got {v}"),
            )),
        },
    }
}

/// `ftx audit PATTERN --out DIR [--labels L] [--tol-mm 3] [--median-seam-mm 250] [--label-tol 0.03]`: the
/// scale-free round-0 audit, written as `DIR/round0_audit.json`. Exits 2 when a finding is an error.
pub(super) fn cmd_audit(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "audit",
        &[
            "out",
            "labels",
            "tol-mm",
            "median-seam-mm",
            "label-tol",
            "image",
        ],
    )?;
    let pattern_path = input(args, "audit", "a pattern")?;
    let out = Path::new(required(args, "out")?);
    review_out_dir(out)?;
    for name in ["round0_audit.png", "round0_audit.json"] {
        unused(&out.join(name))?;
    }
    let doc = read_doc(pattern_path)?;
    let labels: Option<Vec<Value>> = match args.options.get("labels") {
        None => None,
        Some(p) => Some(
            serde_json::from_str(&read_text(p)?)
                .map_err(|e| bad_input(format!("{p}: a JSON list of labels expected ({e})")))?,
        ),
    };
    let opts = AuditOptions {
        tol_mm: positive(args, "tol-mm", 3.0)?,
        median_seam_mm: positive(args, "median-seam-mm", 250.0)?,
        label_tol: positive(args, "label-tol", 0.03)?,
        ..AuditOptions::default()
    };
    let report = audit(&doc, labels.as_deref(), &opts);
    let source = source_image(args)?;
    let png = ftx_trace::review::audit_image(&doc, &report, source.as_ref())?;
    let file = out.join("round0_audit.json");
    let picture = out.join("round0_audit.png");
    publish(
        out,
        &[
            ("round0_audit.png".into(), png),
            ("round0_audit.json".into(), workspace::json_bytes(&report)?),
        ],
    )?;
    let findings: Vec<String> = report["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            format!(
                "{} [{}] {}",
                f["id"].as_str().unwrap_or(""),
                f["class"].as_str().unwrap_or(""),
                f["message"].as_str().unwrap_or("")
            )
        })
        .collect();
    let ok = report["summary"]["ok"].as_bool().unwrap_or(false);
    let mut text = format!(
        "round-0 audit: T {} S {} M {} ({}), scale basis {}",
        report["summary"]["T"],
        report["summary"]["S"],
        report["summary"]["M"],
        if ok { "ok" } else { "errors" },
        report["scale_basis"]["kind"].as_str().unwrap_or("?")
    );
    for f in &findings {
        text.push_str("\n  ");
        text.push_str(f);
    }
    let result = json!({"summary": report["summary"], "scale_basis": report["scale_basis"],
                        "findings": findings, "files": [file.display().to_string(),picture.display().to_string()]});
    Ok((result, if ok { 0 } else { 2 }, text))
}

/// `ftx trace`'s flags.
pub(super) const BOOLEAN_OPTIONS: &[&str] = &["invert", "no-invert", "no-dashes"];

fn numbers<const N: usize>(key: &str, s: &str) -> Result<[f64; N], Refusal> {
    let v: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| {
            bad_input(format!(
                "--{key} takes {N} comma-separated numbers, got {}",
                py::repr_str(s)
            ))
        })?;
    if !v.iter().all(|x| x.is_finite()) {
        return Err(bad_input(format!(
            "--{key} takes {N} finite comma-separated numbers, got {}",
            py::repr_str(s)
        )));
    }
    v.try_into().map_err(|_| {
        bad_input(format!(
            "--{key} takes {N} comma-separated numbers, got {}",
            py::repr_str(s)
        ))
    })
}

fn finite_number(args: &Args, key: &str) -> Result<Option<f64>, Refusal> {
    args.options
        .get(key)
        .map(|v| {
            let parsed = v
                .parse::<f64>()
                .map_err(|_| bad_input(format!("--{key}: invalid value {}", py::repr_str(v))))?;
            if !parsed.is_finite() {
                return Err(bad_input(format!(
                    "--{key}: must be a finite number, got {}",
                    py::repr_str(v)
                )));
            }
            Ok(parsed)
        })
        .transpose()
}

fn number<T: std::str::FromStr>(args: &Args, key: &str) -> Result<Option<T>, Refusal> {
    args.options
        .get(key)
        .map(|v| {
            v.parse::<T>()
                .map_err(|_| bad_input(format!("--{key}: invalid value {}", py::repr_str(v))))
        })
        .transpose()
}

/// `ftx trace IMAGE --out DIR [--crop X,Y,W,H] [--channel C] [--threshold otsu] [--bg R,G,B] [--stroke PX]
/// [--close PX] [--open PX] [--corner-deg D] [--soft-deg D] [--simplify-frac F] [--smooth SIGMA]
/// [--min-area-frac F] [--erase X,Y,W,H ...] [--invert | --no-invert] [--no-dashes] [--mask EDITED.png]`: a
/// pattern sheet (PNG, JPEG or WebP) traced into an UNSCALED draft, the reference's `vectorize.py trace`.
/// Writes `DIR/draft.pattern.json` (the reference's text) and `DIR/mask.png`, and reports each piece as the
/// reference does; exits 3 when no piece was found. Review images use the native stroke renderer, not
/// OpenCV's text pixels. `--mask` traces again from an earlier run's `mask.png` after it was edited (stray
/// marks painted black, gaps in an outline painted white), with the same image and `--crop`; it replaces the
/// channel stage, so the flags that only steer that stage are refused with it.
pub(super) fn cmd_trace(args: &Args) -> Result<(Value, i32, String), Refusal> {
    use ftx_trace::raster::image::{encode_png_gray, load_image};
    use ftx_trace::{TraceOptions, trace_edited_mask, trace_image};
    known_options(
        args,
        "trace",
        &[
            "out",
            "crop",
            "min-area-frac",
            "channel",
            "invert",
            "no-invert",
            "threshold",
            "bg",
            "stroke",
            "close",
            "open",
            "corner-deg",
            "soft-deg",
            "simplify-frac",
            "smooth",
            "erase",
            "no-dashes",
            "px-out",
            "mask",
        ],
    )?;
    let edited_mask = args.options.get("mask");
    if edited_mask.is_some() {
        for flag in ["channel", "invert", "no-invert", "threshold", "bg", "close"] {
            if args.options.contains_key(flag) {
                return Err(bad_input(format!(
                    "--{flag} steers how the image becomes a mask; with --mask the edited mask is used as painted"
                ))
                .repair(format!(
                    "drop --{flag}, or trace without --mask to make a new mask from the image"
                )));
            }
        }
    }
    let image = input(args, "trace", "an image")?;
    let out = Path::new(required(args, "out")?);
    review_out_dir(out)?;
    // A previous labels directory could contain extra pieces from another run.
    unused(&out.join("labels"))?;
    for name in ["mask.png", "overlay.png", "draft.pattern.json"] {
        unused(&out.join(name))?;
    }
    let px_external = args.options.get("px-out").map(Path::new);
    if let Some(file) = px_external {
        crate::check_regular_output_path(file)?;
    } else {
        unused(&out.join("trace_px.json"))?;
    }
    if args.options.contains_key("invert") && args.options.contains_key("no-invert") {
        return Err(bad_input(
            "argument --no-invert: not allowed with argument --invert",
        ));
    }
    let d = TraceOptions::default();
    let opts = TraceOptions {
        crop: args
            .options
            .get("crop")
            .map(|s| numbers::<4>("crop", s))
            .transpose()?,
        min_area_frac: finite_number(args, "min-area-frac")?.unwrap_or(d.min_area_frac),
        channel: args.options.get("channel").cloned().unwrap_or(d.channel),
        invert: if args.options.contains_key("invert") {
            Some(true)
        } else if args.options.contains_key("no-invert") {
            Some(false)
        } else {
            None
        },
        threshold: args
            .options
            .get("threshold")
            .cloned()
            .unwrap_or(d.threshold),
        bg_rgb: args
            .options
            .get("bg")
            .map(|s| numbers::<3>("bg", s))
            .transpose()?,
        stroke: finite_number(args, "stroke")?,
        close_px: number(args, "close")?.unwrap_or(d.close_px),
        open_px: number(args, "open")?,
        corner_deg: finite_number(args, "corner-deg")?.unwrap_or(d.corner_deg),
        soft_deg: finite_number(args, "soft-deg")?.unwrap_or(d.soft_deg),
        simplify_frac: finite_number(args, "simplify-frac")?.unwrap_or(d.simplify_frac),
        smooth_px: finite_number(args, "smooth")?.unwrap_or(d.smooth_px),
        erase: args
            .options
            .get("erase")
            .map(|s| {
                s.split('\n')
                    .map(|r| numbers::<4>("erase", r))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default(),
        marks: true,
        dashes: !args.options.contains_key("no-dashes"),
    };
    let bytes = crate::read_regular_bounded(Path::new(image), 64 * 1024 * 1024, "trace image")?;
    let img = load_image(&bytes).map_err(|e| bad_input(format!("{image}: {e}")))?;
    let source = std::fs::canonicalize(image)
        .map_or_else(|_| image.to_string(), |p| p.display().to_string());
    let traced = match edited_mask {
        None => trace_image(&img, Some(&source), &opts),
        Some(path) => {
            let bytes =
                crate::read_regular_bounded(Path::new(path), 64 * 1024 * 1024, "edited mask")?;
            let edited = load_image(&bytes).map_err(|e| bad_input(format!("{path}: {e}")))?;
            let name = std::fs::canonicalize(path)
                .map_or_else(|_| path.clone(), |p| p.display().to_string());
            trace_edited_mask(&img, Some(&source), &edited, &name, &opts)
        }
    }
    .map_err(bad_input)?;
    let draft = out.join("draft.pattern.json");
    let mask = out.join("mask.png");
    let data = traced.pattern.to_value();
    // each piece's stroke-centre polygon (crop px, y down, closed): what the label crops are cut along
    let px = args
        .options
        .get("px-out")
        .map_or_else(|| out.join("trace_px.json"), std::path::PathBuf::from);
    let rings: serde_json::Map<String, Value> = data["pieces"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(&traced.polys)
        .map(|(p, ring)| {
            let pts: Vec<Value> = ring.iter().map(|q| json!([q.x, q.y])).collect();
            (
                p["id"].as_str().unwrap_or("").to_string(),
                Value::Array(pts),
            )
        })
        .collect();
    let px_doc = json!({"schema": "ftx-trace-px/1", "units": "crop px, y down", "pieces": rings});
    let doc: PatternDoc =
        serde_json::from_value(data.clone()).map_err(|e| bad_input(e.to_string()))?;
    let overlay = out.join("overlay.png");
    let label_dir = out.join("labels");
    let mut artifacts = vec![
        ("mask.png".into(), encode_png_gray(&traced.mask)),
        (
            "overlay.png".into(),
            ftx_trace::review::overlay(&doc, Some(&img))?,
        ),
    ];
    let px_bytes = (px_doc.to_string() + "\n").into_bytes();
    // `--px-out FILE` keeps the polygons out of DIR (the skill's wrapper, whose DIR matches vectorize.py's).
    // Never write `--px-out` before `publish(out, &artifacts)` succeeds, and never follow a symlink there.
    if px_external.is_none() {
        artifacts.push(("trace_px.json".into(), px_bytes.clone()));
    }
    for (i, label) in ftx_trace::review::label_crops(&traced, &img)?
        .into_iter()
        .enumerate()
    {
        if label.piece_id != format!("p{}", i + 1) {
            return Err(bad_input("trace label ids must follow pN order"));
        }
        artifacts.push((format!("labels/{}.png", label.piece_id), label.png));
    }
    let mut pieces = Vec::new();
    let mut lines = Vec::new();
    for (p, piece) in data["pieces"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(&doc.pieces)
    {
        let area = ftx_trace::piece_instance(piece)
            .area()
            .map_err(|e| bad_input(e.message().to_string()))?;
        let count = |k: &str| p[k].as_array().map_or(0, Vec::len);
        let curved = p["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e.get("curve").is_some())
            .count();
        let row = json!({
            "id": p["id"], "mode": p["trace"]["mode"], "stroke_px": p["trace"]["stroke_px"],
            "vertices": p["vertices"].as_object().map_or(0, serde_json::Map::len), "edges": count("edges"),
            "curved": curved, "notches": count("notches"), "grain": p.get("grain").is_some(),
            "touches_border": p["trace"]["touches_border"], "area_px": py::round(area, 1),
        });
        lines.push(format!(
            "  {} {} stroke {} px: {} vertices, {} edges ({curved} curved), {} notches{}{}",
            p["id"].as_str().unwrap_or("?"),
            p["trace"]["mode"].as_str().unwrap_or("?"),
            p["trace"]["stroke_px"],
            row["vertices"],
            row["edges"],
            row["notches"],
            if row["grain"] == true { ", grain" } else { "" },
            if p["trace"]["touches_border"] == true {
                ", touches the border"
            } else {
                ""
            },
        ));
        pieces.push(row);
    }
    let diag = traced.diagnostics.to_value();
    artifacts.push((
        "draft.pattern.json".into(),
        (traced.pattern.dumps(Some(1)) + "\n").into_bytes(),
    ));
    publish(out, &artifacts)?;
    if let Some(file) = px_external {
        crate::write_regular_atomic(file, &px_bytes)?;
    }
    let files = json!({"draft": draft.display().to_string(), "mask": mask.display().to_string(),
                       "polygons": px.display().to_string(),"overlay":overlay.display().to_string(),"labels":label_dir.display().to_string()});
    let text = format!(
        "traced {} pieces -> {}{}{}",
        pieces.len(),
        draft.display(),
        if lines.is_empty() {
            String::new()
        } else {
            format!("\n{}", lines.join("\n"))
        },
        diag["retries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|r| format!("\n  retry: {r}"))
            .collect::<String>()
    );
    let code = if pieces.is_empty() { 3 } else { 0 };
    Ok((
        json!({"pieces": pieces, "files": files, "bg_rgb": diag["bg_rgb"], "retries": diag["retries"]}),
        code,
        text,
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn write_text_refuses_live_and_dangling_symlinks() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("ftx-trace-symlink-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&root).unwrap();

        let victim = root.join("victim.json");
        std::fs::write(&victim, b"untouched").unwrap();
        let live_link = root.join("live.json");
        symlink(&victim, &live_link).unwrap();
        let err = write_text(&live_link, "overwritten").unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");

        let missing = root.join("never_created.json");
        let dangling_link = root.join("dangling.json");
        symlink(&missing, &dangling_link).unwrap();
        let err = write_text(&dangling_link, "created").unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(!missing.exists());

        let regular_out = root.join("sub/out.json");
        write_text(&regular_out, "ok\n").unwrap();
        assert_eq!(std::fs::read_to_string(&regular_out).unwrap(), "ok\n");

        let real_dir = root.join("real_review");
        std::fs::create_dir(&real_dir).unwrap();
        let dir_link = root.join("linked_review");
        symlink(&real_dir, &dir_link).unwrap();
        let trailing = std::path::PathBuf::from(format!("{}/", dir_link.display()));
        let err = publish(&trailing, &[("out.json".into(), b"{}".to_vec())]).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(std::fs::read_dir(&real_dir).unwrap().next().is_none());

        let stray_parent = root.join("stray_parent");
        let bad_trailing_file =
            std::path::PathBuf::from(format!("{}/out/", stray_parent.display()));
        let err = write_text(&bad_trailing_file, "nope").unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(!stray_parent.exists());

        for bad in ["", "/", ".", "..", "sub/out/", "sub/out/."] {
            let err = write_text(Path::new(bad), "nope").unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "write_text({bad:?})"
            );
            let err = unused_file(Path::new(bad)).unwrap_err();
            assert_eq!(err.code, RefusalCode::InvalidDocument, "{bad:?}");
        }
        let err = write_text(&real_dir, "nope").unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(std::fs::read_dir(&root).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")
        }));

        // Both annotate and scale-fit must preflight --out before opening missing inputs or
        // creating stray parent directories.
        let ann_bad = crate::parse(
            &[
                "annotate",
                root.join("missing_draft.json").to_str().unwrap(),
                "--names",
                root.join("missing_names.json").to_str().unwrap(),
                "--out",
                bad_trailing_file.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let err = cmd_annotate(&ann_bad).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument, "{err}");
        assert!(!stray_parent.exists());

        let scale_bad = crate::parse(
            &[
                "scale-fit",
                root.join("missing_pattern.json").to_str().unwrap(),
                "--target",
                "back/e1=100mm",
                "--out",
                real_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let err = cmd_scale_fit(&scale_bad).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument, "{err}");

        // publish, audit, and trace must refuse empty, regular-file, symlinked, or occupied
        // --out directories and bad --px-out files before opening missing inputs.
        for bad_dir in [Path::new(""), victim.as_path(), dir_link.as_path()] {
            let err = publish(bad_dir, &[("out.json".into(), b"{}".to_vec())]).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "publish({bad_dir:?}): {err}"
            );
        }

        let nonexistent_dot = format!("{}/sub/.", stray_parent.display());
        let nonexistent_dotdot = format!("{}/sub/..", stray_parent.display());
        let occupied_audit = root.join("occupied_audit");
        std::fs::create_dir(&occupied_audit).unwrap();
        std::fs::write(occupied_audit.join("round0_audit.json"), b"keep\n").unwrap();
        for bad_out in [
            "",
            victim.to_str().unwrap(),
            dir_link.to_str().unwrap(),
            occupied_audit.to_str().unwrap(),
            nonexistent_dot.as_str(),
            nonexistent_dotdot.as_str(),
        ] {
            let args = crate::parse(
                &[
                    "audit",
                    root.join("missing_pattern.json").to_str().unwrap(),
                    "--out",
                    bad_out,
                ]
                .map(String::from),
            )
            .unwrap();
            let err = cmd_audit(&args).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "audit --out {bad_out:?}: {err}"
            );
        }
        assert_eq!(
            std::fs::read(occupied_audit.join("round0_audit.json")).unwrap(),
            b"keep\n"
        );

        let occupied_trace = root.join("occupied_trace");
        std::fs::create_dir(&occupied_trace).unwrap();
        std::fs::write(occupied_trace.join("overlay.png"), b"keep\n").unwrap();
        for bad_out in [
            "",
            victim.to_str().unwrap(),
            dir_link.to_str().unwrap(),
            occupied_trace.to_str().unwrap(),
            nonexistent_dot.as_str(),
            nonexistent_dotdot.as_str(),
        ] {
            let args = crate::parse(
                &[
                    "trace",
                    root.join("missing_sheet.png").to_str().unwrap(),
                    "--out",
                    bad_out,
                ]
                .map(String::from),
            )
            .unwrap();
            let err = cmd_trace(&args).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "trace --out {bad_out:?}: {err}"
            );
        }
        assert_eq!(
            std::fs::read(occupied_trace.join("overlay.png")).unwrap(),
            b"keep\n"
        );

        let fresh_trace_out = root.join("fresh_trace_out");
        for bad_px in [
            "",
            real_dir.to_str().unwrap(),
            live_link.to_str().unwrap(),
            bad_trailing_file.to_str().unwrap(),
        ] {
            let args = crate::parse(
                &[
                    "trace",
                    root.join("missing_sheet.png").to_str().unwrap(),
                    "--out",
                    fresh_trace_out.to_str().unwrap(),
                    "--px-out",
                    bad_px,
                ]
                .map(String::from),
            )
            .unwrap();
            let err = cmd_trace(&args).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "trace --px-out {bad_px:?}: {err}"
            );
        }
        assert!(!fresh_trace_out.exists());
        assert!(!stray_parent.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
