//! Read completed native drapes and diagnose corner heights, without rerunning the solver.

use std::{fs::File, io::Read, path::Path};

use ftx_core::{Refusal, RefusalCode, py, receipt::sha256_hex};
use ftx_drape::{
    point_cache::{MAX_CACHE_BYTES, PointCache},
    render::{ColouredMesh, read_obj},
};
use ftx_pattern::{
    Pattern,
    draft::form::{Meas, landmarks},
};
use serde_json::{Value, json};

use crate::{Args, bad_input, known_options, required, workspace};

const DOCUMENT_LIMIT: usize = 16 * 1024 * 1024;
const PATTERN_DOCUMENT_LIMIT: usize = crate::fabric::MAX_SNAPSHOT_BYTES;

fn read_bounded(mut reader: impl Read, path: &Path, limit: usize) -> Result<Vec<u8>, Refusal> {
    let mut out = Vec::new();
    reader
        .by_ref()
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| workspace::io_error(path, e))?;
    if out.len() > limit {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("{}: exceeds {limit} byte input budget", path.display()),
        ));
    }
    Ok(out)
}

pub(super) fn bytes(path: &Path, limit: usize) -> Result<Vec<u8>, Refusal> {
    let io = |e| workspace::io_error(path, e);
    let not_regular = || bad_input(format!("{}: expected a regular input file", path.display()));
    let budget = || {
        Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("{}: exceeds {limit} byte input budget", path.display()),
        )
    };
    let meta = std::fs::metadata(path).map_err(io)?;
    if !meta.is_file() {
        return Err(not_regular());
    }
    if meta.len() > limit as u64 {
        return Err(budget());
    }
    let f = File::open(path).map_err(io)?;
    let fd_meta = f.metadata().map_err(io)?;
    if !fd_meta.is_file() {
        return Err(not_regular());
    }
    if fd_meta.len() > limit as u64 {
        return Err(budget());
    }
    read_bounded(f, path, limit)
}

pub(super) fn document(path: &Path) -> Result<(Value, Vec<u8>), Refusal> {
    document_with_limit(path, DOCUMENT_LIMIT)
}

/// Pattern files may carry frozen material-binding snapshots up to `fabric::MAX_SNAPSHOT_BYTES`.
pub(super) fn pattern_document(path: &Path) -> Result<(Value, Vec<u8>), Refusal> {
    document_with_limit(path, PATTERN_DOCUMENT_LIMIT)
}

fn parse_document(path: &Path, raw: Vec<u8>) -> Result<(Value, Vec<u8>), Refusal> {
    let value =
        serde_json::from_slice(&raw).map_err(|e| bad_input(format!("{}: {e}", path.display())))?;
    Ok((value, raw))
}

fn document_with_limit(path: &Path, limit: usize) -> Result<(Value, Vec<u8>), Refusal> {
    parse_document(path, bytes(path, limit)?)
}

pub(super) fn mesh(path: &Path) -> Result<ColouredMesh, Refusal> {
    let raw = bytes(path, 64 * 1024 * 1024)?;
    let text =
        std::str::from_utf8(&raw).map_err(|e| bad_input(format!("{}: {e}", path.display())))?;
    let m = read_obj(text).map_err(|e| bad_input(format!("{}: {e}", path.display())))?;
    if m.vertices.is_empty()
        || m.triangles.is_empty()
        || m.vertices.iter().any(|p| !p.is_finite())
        || m.colours
            .iter()
            .flatten()
            .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
    {
        return Err(bad_input(format!(
            "{}: expected a nonempty finite mesh with valid colours",
            path.display()
        )));
    }
    Ok(m)
}

pub(super) fn floor(body: &ColouredMesh) -> f64 {
    // Ignore unused OBJ vertices; only the displayed skin establishes its floor.
    body.triangles
        .iter()
        .flatten()
        .map(|&i| body.vertices[i].z)
        .fold(f64::INFINITY, f64::min)
}

pub(super) fn check_map(map: &Value, cache: &PointCache<'_>) -> Result<(), Refusal> {
    if map["units"] != "m" || map["vertices"].as_u64() != Some(cache.points() as u64) {
        return Err(bad_input(
            "mesh_map units/count do not match the metric PC2 cache",
        ));
    }
    if let Some(frames) = map.get("frames") {
        let total = ["fold", "zip", "sew", "drape"]
            .iter()
            .try_fold(0_u64, |a, k| {
                frames[*k].as_u64().and_then(|n| a.checked_add(n))
            });
        if total != Some(cache.frames() as u64) {
            return Err(bad_input(
                "mesh_map segment counts do not match PC2 samples",
            ));
        }
    }
    Ok(())
}

fn sim_entry(dir: &Path, name: &str) -> Result<std::path::PathBuf, Refusal> {
    let path = dir.join(name);
    crate::round::regular(&path, false)?;
    Ok(path)
}

pub(super) fn sim_points(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "sim-points", &["pattern", "measurements"])?;
    if args.positional.len() != 2 {
        return Err(bad_input("ftx sim-points needs exactly one SIMDIR"));
    }
    let dir = Path::new(&args.positional[1]);
    let pattern = Pattern::new(pattern_document(Path::new(required(args, "pattern")?))?.0);
    let errors = pattern.structure_errors();
    if !errors.is_empty() {
        return Err(bad_input(errors.join("; ")));
    }
    if pattern.raw()["units"] == "px" {
        return Err(Refusal::new(
            RefusalCode::Unscaled,
            "sim-points needs a metric pattern",
        ));
    }
    let (measurements, raw_measurements) = document(Path::new(required(args, "measurements")?))?;
    let measurements = crate::current_measurements(measurements)?;
    let levels = landmarks(Meas(&measurements))?;
    crate::round::regular(dir, true)?;
    let (map, _) = document(&sim_entry(dir, "mesh_map.json")?)?;
    let raw = bytes(&sim_entry(dir, "fold.pc2")?, MAX_CACHE_BYTES)?;
    let cache = PointCache::read(&raw)?;
    check_map(&map, &cache)?;
    let body = mesh(&sim_entry(dir, "body.obj")?)?;
    let floor = floor(&body);
    let count = cache.frames().min(15);
    let positions = cache.mean_tail(count)?;
    let corners = map["corners"]
        .as_object()
        .ok_or_else(|| bad_input("mesh_map has no corner map"))?;
    let mut rows = Vec::new();
    let mut ordered: Vec<_> = corners.iter().collect();
    ordered.sort_by(|a, b| a.0.cmp(b.0));
    for (key, value) in ordered {
        let (id, vertex) = key
            .split_once(':')
            .ok_or_else(|| bad_input("corner keys must be INSTANCE:VERTEX"))?;
        let inst = pattern
            .instance(id)
            .ok_or_else(|| bad_input(format!("unknown corner instance '{id}'")))?;
        let p = inst
            .verts
            .get(vertex)
            .ok_or_else(|| bad_input(format!("unknown corner '{key}'")))?;
        let index = value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&i| i < cache.points())
            .ok_or_else(|| bad_input(format!("'{key}': corner index is outside PC2")))?;
        let range = map["inst_range"][id]
            .as_array()
            .filter(|r| r.len() == 2)
            .ok_or_else(|| bad_input(format!("'{id}': missing instance range")))?;
        if !matches!((range[0].as_u64(), range[1].as_u64()), (Some(lo), Some(hi)) if lo <= index as u64 && (index as u64) < hi && hi <= cache.points() as u64)
        {
            return Err(bad_input(format!(
                "'{key}': corner does not belong to its instance range"
            )));
        }
        let placement = &pattern.raw()["pieces"][inst.piece_index]["placement"];
        if placement["part"].as_str().unwrap_or("torso") != "torso" {
            continue;
        }
        let y0 = match placement.get("y0") {
            None => 0.0,
            Some(v) => v
                .as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| bad_input("placement.y0 must be finite"))?,
        };
        let drafted = levels.get(placement["y0_landmark"].as_str().unwrap_or("waist"))? - y0 + p.y;
        let final_z = (positions[index].z - floor) * 1000.0;
        let rise = final_z - drafted;
        if !drafted.is_finite() || !final_z.is_finite() || !rise.is_finite() {
            return Err(bad_input("non-finite corner height"));
        }
        rows.push(json!({"point":key, "drafted_z":py::round(drafted, 1), "final_z":py::round(final_z, 1), "rise":py::round(rise, 1)}));
    }
    if rows.is_empty() {
        return Err(bad_input("no torso corners in this fold-up"));
    }
    let mut text = format!(
        "{:<32} {:>11} {:>11} {:>9}\n",
        "point", "drafted z", "final z", "rise"
    );
    for r in &rows {
        text.push_str(&format!(
            "{:<32} {:>11.1} {:>11.1} {:>9.1}\n",
            r["point"].as_str().unwrap(),
            r["drafted_z"].as_f64().unwrap(),
            r["final_z"].as_f64().unwrap(),
            r["rise"].as_f64().unwrap()
        ));
    }
    let no_claim = "Millimetres above the saved body's floor. Drafted levels use the supplied flat pattern and measurements, without sim_scale. Tail means are not a settledness or fit verdict.";
    text.push_str(no_claim);
    Ok((
        json!({"schema":"ftx-sim-points/1", "sim":dir, "frames_averaged":count, "floor_z_m":floor, "measurements_sha256":sha256_hex(&raw_measurements), "rows":rows, "no_claim":no_claim}),
        0,
        text,
    ))
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                s.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// `ftx viewer SIMDIR [--out HTML] [--pattern P]`: rebuilds `fold_viewer.html` from a completed
/// simulation directory (`sim_report.json`, `mesh_map.json`, `fold.pc2`, `body.obj`, `garment.obj`,
/// `garment_strain.obj`) without rerunning the solver (spec 04 §9.7).
pub(super) fn cmd_viewer(args: &Args) -> Result<(Value, i32, String), Refusal> {
    use ftx_core::Vec3;
    use ftx_core::np::linspace;
    use ftx_drape::animation::viewer_html;
    use std::path::PathBuf;

    known_options(args, "viewer", &["out", "pattern", "check-contact", "view"])?;
    if args.positional.len() != 2 {
        return Err(bad_input("ftx viewer needs exactly one SIMDIR"));
    }
    let check_only = args.options.contains_key("check-contact");
    let view = args.options.get("view").map(String::as_str);
    if view.is_some() && !check_only {
        return Err(bad_input("--view requires --check-contact"));
    }
    if check_only && (args.options.contains_key("out") || args.options.contains_key("pattern")) {
        return Err(bad_input(
            "--check-contact takes the simulation directory and an optional --view",
        ));
    }
    let strain = view.map(crate::render::strain_view).transpose()?;
    let dir = Path::new(&args.positional[1]);
    crate::round::regular(dir, true)?;
    let out = args
        .options
        .get("out")
        .map_or_else(|| dir.join("fold_viewer.html"), PathBuf::from);
    if !check_only {
        crate::check_regular_output_path(&out)?;
    }
    let resolved_dir = dir
        .canonicalize()
        .map_err(|e| workspace::io_error(dir, e))?;
    let (report, _) = document(&sim_entry(dir, "sim_report.json")?)?;
    let (map, _) = document(&sim_entry(dir, "mesh_map.json")?)?;
    let raw_pc2 = bytes(&sim_entry(dir, "fold.pc2")?, MAX_CACHE_BYTES)?;
    let cache = PointCache::read(&raw_pc2)?;
    check_map(&map, &cache)?;
    let body = mesh(&sim_entry(dir, "body.obj")?)?;
    let garment = mesh(&sim_entry(dir, "garment.obj")?)?;
    if garment.vertices.len() != cache.points() {
        return Err(bad_input(
            "garment.obj vertex count does not match fold.pc2",
        ));
    }
    let n = cache.frames();
    let fold_n = map["frames"]["fold"].as_u64().unwrap_or(30) as usize;
    let zip_n = map["frames"]["zip"].as_u64().unwrap_or(18) as usize;
    let sew_n = map["frames"]["sew"].as_u64().unwrap_or(12) as usize;
    let starts = [0, fold_n, fold_n + zip_n, fold_n + zip_n + sew_n];
    let contact = report["self_contact"]["enabled"] == true;
    if check_only && !contact {
        return Err(bad_input("--check-contact needs a contact-protected drape"));
    }
    if contact && !map["frames"].is_object() {
        return Err(bad_input(
            "a contact-protected replay requires the frame counts in mesh_map.json",
        ));
    }
    let physical_start = (fold_n + zip_n).saturating_sub(1);
    let marker = report["animation"].get("first_physical_frame");
    if marker.is_some_and(|v| !contact || v.as_u64() != Some(physical_start as u64)) {
        return Err(bad_input(
            "the reported first physical frame disagrees with the contact replay",
        ));
    }
    if let Some(strain) = strain {
        if strain {
            crate::render::checked_strain(dir, &garment)?;
        }
        let endpoint = cache.frame(n - 1)?;
        // Native OBJ retains f64 coordinates. The replay stores the same positions in f32.
        for (saved, recorded) in garment.vertices.iter().zip(&endpoint) {
            if [saved.x, saved.y, saved.z].map(|v| f64::from(v as f32))
                != [recorded.x, recorded.y, recorded.z]
            {
                return Err(bad_input(
                    "garment.obj positions do not match the last recorded PC2 frame",
                )
                .repair("use the body, garment and point cache from the same saved drape"));
            }
        }
    }
    if contact {
        let mut display =
            ftx_drape::animation::ReplayContact::new(&body.vertices, &body.triangles)?;
        for frame in physical_start..n {
            display.check(&cache.frame(frame)?, &garment.triangles, frame)?;
        }
    }
    if check_only {
        let checked = n - physical_start;
        let mut result = json!({"source_frames":n, "first_physical_frame":physical_start, "checked_frames":checked});
        if let Some(view) = view {
            result["endpoint_view"] = json!(view);
        }
        return Ok((
            result,
            0,
            format!("checked {checked} recorded physical frames against the full body and cloth"),
        ));
    }
    let stations = marker.is_some();
    let strain_path = dir.join("garment_strain.obj");
    let strain = if crate::round::regular(&strain_path, false)? {
        Some(crate::render::checked_strain(dir, &garment)?)
    } else {
        None
    };
    let pat_doc = if let Some(explicit) = args.options.get("pattern") {
        let doc = if let Some(hash) = report.get("effective_pattern_sha256") {
            let (value, _) = pattern_document(Path::new(explicit))?;
            let canonical = serde_json::to_vec(&value).map_err(|e| bad_input(e.to_string()))?;
            if hash.as_str() != Some(sha256_hex(&canonical).as_str()) {
                return Err(bad_input(
                    "explicit pattern differs from the simulated material-bound pattern",
                ));
            }
            value
        } else {
            pattern_document(Path::new(explicit))?.0
        };
        let pat = Pattern::new(doc.clone());
        let errors = pat.structure_errors();
        if !errors.is_empty() {
            return Err(bad_input(errors.join("; ")));
        }
        Some(doc)
    } else if let Some(hash) = report.get("effective_pattern_sha256") {
        let path = dir.join("effective_pattern.json");
        crate::round::regular(&path, false)?;
        let snapshot = bytes(&path, crate::fabric::MAX_SNAPSHOT_BYTES)?;
        if hash.as_str() != Some(sha256_hex(&snapshot).as_str()) {
            return Err(bad_input(
                "effective_pattern.json differs from the simulated pattern",
            ));
        }
        let doc: Value = serde_json::from_slice(&snapshot)
            .map_err(|e| bad_input(format!("{}: {e}", path.display())))?;
        let errors = Pattern::new(doc.clone()).structure_errors();
        if !errors.is_empty() {
            return Err(bad_input(errors.join("; ")));
        }
        Some(doc)
    } else if let Some(parent) = resolved_dir.parent().filter(|parent| {
        resolved_dir.file_name().is_some_and(|name| name == "sim")
            && report["style"]
                .as_str()
                .and_then(|style| style.strip_prefix("KAT_BAND_"))
                .is_some_and(|ease| {
                    parent
                        .file_name()
                        .and_then(|name| name.to_str())
                        .and_then(|name| name.strip_prefix("band_"))
                        == Some(ease)
                })
    }) {
        // A qualification band moves with its saved input when it is archived.
        let path = parent.join("pattern.json");
        crate::round::regular(&path, false)?;
        Some(pattern_document(&path)?.0)
    } else {
        let candidate = report["pattern"]
            .as_str()
            .map(PathBuf::from)
            .filter(|p| crate::round::regular(p, false).ok() == Some(true))
            .or_else(|| {
                dir.parent()
                    .map(|p| p.join("pattern.json"))
                    .filter(|p| crate::round::regular(p, false).ok() == Some(true))
            });
        match candidate {
            Some(p) => pattern_document(&p).ok().map(|(d, _)| d),
            None => None,
        }
    };
    let title = pat_doc
        .as_ref()
        .and_then(|p| p["meta"]["title"].as_str().or_else(|| p["style"].as_str()))
        .or_else(|| report["style"].as_str())
        .unwrap_or("Garment");
    let keep = 60usize;
    let mut kept: Vec<usize> = linspace(0.0, n.saturating_sub(1) as f64, keep.min(n))
        .into_iter()
        .map(|v| v.round_ties_even() as usize)
        .chain(starts.iter().map(|&s| s.min(n.saturating_sub(1))))
        .chain(contact.then_some(physical_start))
        .chain(std::iter::once(n.saturating_sub(1)))
        .collect();
    kept.sort_unstable();
    kept.dedup();

    let mut kept_frames = Vec::with_capacity(kept.len());
    for &k in &kept {
        // Older PC2 setup paths flew through adjacent panels. Use their original flat
        // pattern board until the accepted pose. New contact runs carry separated stations.
        let source = if contact && !stations && k < physical_start {
            0
        } else {
            k
        };
        kept_frames.push(cache.frame(source)?);
    }
    let (mut lo, mut hi) = (
        Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    for frame in &kept_frames {
        for p in frame {
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    let span = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z].map(|d| d.max(1e-9));
    let (lo3, hi3) = ([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]);
    let mut q = Vec::with_capacity(kept.len() * cache.points() * 6);
    for frame in &kept_frames {
        for p in frame {
            for (i, c) in [p.x, p.y, p.z].into_iter().enumerate() {
                let v = ((c - lo3[i]) / span[i] * 65535.0)
                    .round_ties_even()
                    .clamp(0.0, 65535.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                q.extend_from_slice(&(v as u16).to_le_bytes());
            }
        }
    }
    let tris: Vec<u8> = garment
        .triangles
        .iter()
        .flatten()
        .flat_map(|&i| u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes())
        .collect();
    let encode_rgb = |c: &[[f64; 3]]| -> String {
        let bytes: Vec<u8> = c
            .iter()
            .flatten()
            .map(|v| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let b = (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
                b
            })
            .collect();
        b64(&bytes)
    };
    let default_seam = vec![[0.55, 0.06, 0.06]; cache.points()];
    let default_strain = vec![[1.0, 1.0, 1.0]; cache.points()];
    let seam_rgb = encode_rgb(if garment.colours.len() == cache.points() {
        &garment.colours
    } else {
        &default_seam
    });
    let strain_rgb = encode_rgb(
        strain
            .as_ref()
            .map(|m| m.colours.as_slice())
            .filter(|c| c.len() == cache.points())
            .unwrap_or(&default_strain),
    );
    let names = [
        "Flat pattern: the pieces leave the board and roll up",
        "Seams pulled together",
        "Sewn (no gravity yet)",
        "Draped under gravity",
    ];
    let phase: Vec<&str> = kept
        .iter()
        .map(|&k| names[starts.iter().rposition(|&s| s <= k).unwrap_or(0)])
        .collect();
    let body_v: Vec<u8> = body
        .vertices
        .iter()
        .flat_map(|p| [p.x, p.y, p.z])
        .flat_map(|c| {
            #[allow(clippy::cast_possible_truncation)]
            let f = c as f32;
            f.to_le_bytes()
        })
        .collect();
    let body_t: Vec<u8> = body
        .triangles
        .iter()
        .flatten()
        .flat_map(|&i| u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes())
        .collect();
    let gating: Vec<String> = report["gating"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let advisory: Vec<String> = if let Some(arr) = report["advisory"].as_array() {
        arr.iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect()
    } else {
        report["flags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .filter(|f| !gating.contains(f))
            .collect()
    };
    let arm_pose = report
        .get("arm_pose")
        .map(|value| {
            let arms: ftx_body::drape::ArmPose = serde_json::from_value(value.clone())
                .map_err(|e| bad_input(format!("saved drape arm_pose: {e}")))?;
            arms.validate()?;
            Ok::<_, Refusal>(arms)
        })
        .transpose()?;
    let arm_deg = match report.get("arm_deg") {
        Some(value) => {
            let deg = value
                .as_f64()
                .filter(|v| v.is_finite() && (0.0..=180.0).contains(v))
                .ok_or_else(|| {
                    bad_input("saved drape arm_deg must be a finite angle in 0..=180 degrees")
                })?;
            match arm_pose {
                Some(arms) if arms.left_abduction_deg == arms.right_abduction_deg => {
                    arms.left_abduction_deg + 0.0
                }
                _ => deg + 0.0,
            }
        }
        None => match arm_pose {
            Some(arms) => 0.5 * (arms.left_abduction_deg + arms.right_abduction_deg) + 0.0,
            None => 35.0,
        },
    };
    let r6 = |v: f64| (v * 1e6).round() / 1e6;
    let mut payload = json!({
        "schema": "fabric-fold-viewer/1",
        "title": title,
        "vertices": cache.points(),
        "frames": kept.len(),
        "source_frames": n,
        "lo": lo3.map(r6),
        "hi": hi3.map(r6),
        "positions": b64(&q),
        "triangles": b64(&tris),
        "colours": {
            "seam_rgb": seam_rgb,
            "strain_rgb": strain_rgb,
        },
        "phase": phase,
        "body": {"vertices": b64(&body_v), "triangles": b64(&body_t)},
        "report": {
            "gating": gating,
            "advisory": advisory,
            "settled": report["settled"].as_bool().unwrap_or(false),
            "arm_deg": arm_deg,
        },
    });
    if let Some(arms) = arm_pose {
        payload["report"]["arm_pose"] = json!(arms);
    }
    if contact {
        let cut = kept.partition_point(|&k| k < physical_start);
        let setup = if stations {
            "Shape the panels separately"
        } else {
            "Flat pattern board"
        };
        ftx_drape::animation::add_contact_replay(
            &mut payload,
            cut,
            kept_frames[cut..].iter().flatten(),
            setup,
        );
    }
    let html = viewer_html(crate::VIEWER_TEMPLATE, &payload).map_err(bad_input)?;
    crate::write_regular_atomic(&out, html.as_bytes())?;
    let text = format!("wrote {}", out.display());
    Ok((
        json!({
            "viewer": out,
            "vertices": cache.points(),
            "frames": kept.len(),
            "source_frames": n,
        }),
        0,
        text,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn bounded_document_reader_enforces_limit_and_invalid_document_errors() {
        const {
            assert!(PATTERN_DOCUMENT_LIMIT == crate::fabric::MAX_SNAPSHOT_BYTES);
            assert!(PATTERN_DOCUMENT_LIMIT > DOCUMENT_LIMIT);
        }

        let path = Path::new("pattern.json");
        let valid = br#"{"schema":"fabric-pattern/1"}"#;
        let raw = read_bounded(Cursor::new(valid), path, valid.len()).unwrap();
        let (parsed, bytes_out) = parse_document(path, raw).unwrap();
        assert_eq!(parsed["schema"], "fabric-pattern/1");
        assert_eq!(bytes_out, valid);

        let over = read_bounded(Cursor::new(valid), path, valid.len() - 1).unwrap_err();
        assert_eq!(over.code, RefusalCode::BudgetExceeded);

        let broken = parse_document(path, b"{not json".to_vec()).unwrap_err();
        assert_eq!(broken.code, RefusalCode::InvalidDocument);
    }

    #[cfg(unix)]
    #[test]
    fn viewer_refuses_symlinked_effective_pattern_snapshot() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("ftx-viewer-symlink-{}-{stamp}", std::process::id()));
        let sim = root.join("sim");
        fs::create_dir_all(&sim).unwrap();

        let outside = root.join("outside_pattern.json");
        let pat_bytes = br#"{"schema":"fabric-pattern/1","units":"mm","pieces":[]}"#;
        fs::write(&outside, pat_bytes).unwrap();
        symlink(&outside, sim.join("effective_pattern.json")).unwrap();

        let body = "v -0.3 0 0\nv 0.3 0 0\nv -0.3 0 1.5\nf 1 2 3\n";
        let cloth = "v -0.3 -0.1 0.2\nv 0.3 -0.1 0.2\nv -0.3 -0.1 1.2\nf 1 2 3\n";
        fs::write(sim.join("body.obj"), body).unwrap();
        fs::write(sim.join("garment.obj"), cloth).unwrap();
        let frame = vec![
            ftx_core::Vec3::new(-0.3, -0.1, 0.2),
            ftx_core::Vec3::new(0.3, -0.1, 0.2),
            ftx_core::Vec3::new(-0.3, -0.1, 1.2),
        ];
        fs::write(sim.join("fold.pc2"), ftx_drape::animation::pc2(&[frame])).unwrap();
        fs::write(
            sim.join("mesh_map.json"),
            serde_json::to_vec(&json!({
                "units": "m",
                "vertices": 3,
                "frames": {"fold": 0, "zip": 0, "sew": 0, "drape": 1}
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            sim.join("sim_report.json"),
            serde_json::to_vec(&json!({
                "style": "test",
                "settled": true,
                "gating": [],
                "advisory": [],
                "self_contact": {"enabled": false},
                "effective_pattern_sha256": sha256_hex(pat_bytes)
            }))
            .unwrap(),
        )
        .unwrap();

        let argv: Vec<String> = ["viewer", sim.to_str().unwrap()]
            .into_iter()
            .map(String::from)
            .collect();
        let err = cmd_viewer(&crate::parse(&argv).unwrap()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("regular file"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn viewer_and_sim_points_refuse_symlinked_simdir_and_core_artifacts() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("ftx-fold-symlinks-{}-{stamp}", std::process::id()));
        let sim = root.join("sim");
        fs::create_dir_all(&sim).unwrap();

        let body = "v -0.3 0 0\nv 0.3 0 0\nv -0.3 0 1.5\nf 1 2 3\n";
        let cloth = "v -0.3 -0.1 0.5\nv 0.3 -0.1 0.5\nv -0.3 -0.1 0.6\nf 1 2 3\n";
        let frame = vec![
            ftx_core::Vec3::new(-0.3, -0.1, 0.5),
            ftx_core::Vec3::new(0.3, -0.1, 0.5),
            ftx_core::Vec3::new(-0.3, -0.1, 0.6),
        ];
        let pc2_bytes = ftx_drape::animation::pc2(&[frame]);
        let mesh_map_bytes = serde_json::to_vec(&json!({
            "units": "m",
            "vertices": 3,
            "frames": {"fold": 0, "zip": 0, "sew": 0, "drape": 1},
            "inst_range": {"panel": [0, 3]},
            "corners": {"panel:a": 0}
        }))
        .unwrap();
        let sim_report_bytes = serde_json::to_vec(&json!({
            "style": "test",
            "settled": true,
            "gating": [],
            "advisory": [],
            "self_contact": {"enabled": false}
        }))
        .unwrap();
        let core_files: [(&str, &[u8]); 5] = [
            ("sim_report.json", &sim_report_bytes),
            ("mesh_map.json", &mesh_map_bytes),
            ("fold.pc2", &pc2_bytes),
            ("body.obj", body.as_bytes()),
            ("garment.obj", cloth.as_bytes()),
        ];
        for (name, bytes) in core_files {
            fs::write(sim.join(name), bytes).unwrap();
        }

        let pat_path = root.join("pattern.json");
        fs::write(
            &pat_path,
            serde_json::to_vec(&json!({
                "schema": "fabric-pattern/1",
                "units": "mm",
                "style": "test",
                "seams": [],
                "pieces": [{
                    "id": "panel",
                    "vertices": {"a": [0, 0], "b": [100, 0], "c": [0, 100]},
                    "edges": [
                        {"id": "ab", "from": "a", "to": "b"},
                        {"id": "bc", "from": "b", "to": "c"},
                        {"id": "ca", "from": "c", "to": "a"}
                    ],
                    "cut": {"qty": 1},
                    "placement": {
                        "part": "torso",
                        "theta_deg": 0.0,
                        "x0": 0.0,
                        "y0_landmark": "waist",
                        "y0": 0.0
                    }
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        let meas_path = root.join("measurements.json");
        fs::write(
            &meas_path,
            serde_json::to_vec(&json!({
                "stature": 920.0, "chest": 540.0, "waist": 510.0, "hip": 550.0,
                "neck_base": 250.0, "shoulder_length": 72.0, "shoulder_slope_deg": 18.0,
                "across_back": 220.0, "back_neck_to_waist": 225.0, "armscye_depth": 110.0,
                "waist_height": 510.0, "crotch_height": 380.0, "knee_height": 235.0,
                "head": 495.0, "upper_arm": 160.0, "arm_length": 310.0,
                "chest_width": 175.0, "hip_width": 180.0
            }))
            .unwrap(),
        )
        .unwrap();

        // Sanity: both commands succeed on the regular simulation directory.
        let ok_html = root.join("ok.html");
        let viewer_ok: Vec<String> = [
            "viewer",
            sim.to_str().unwrap(),
            "--out",
            ok_html.to_str().unwrap(),
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(cmd_viewer(&crate::parse(&viewer_ok).unwrap()).unwrap().1, 0);

        let points_ok: Vec<String> = [
            "sim-points",
            sim.to_str().unwrap(),
            "--pattern",
            pat_path.to_str().unwrap(),
            "--measurements",
            meas_path.to_str().unwrap(),
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(sim_points(&crate::parse(&points_ok).unwrap()).unwrap().1, 0);

        // Both commands refuse a symlinked SIMDIR directory.
        let alias = root.join("sim-alias");
        symlink(&sim, &alias).unwrap();
        let viewer_alias: Vec<String> = [
            "viewer",
            alias.to_str().unwrap(),
            "--out",
            root.join("alias.html").to_str().unwrap(),
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let err = cmd_viewer(&crate::parse(&viewer_alias).unwrap()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("regular directory"), "{err}");

        let points_alias: Vec<String> = [
            "sim-points",
            alias.to_str().unwrap(),
            "--pattern",
            pat_path.to_str().unwrap(),
            "--measurements",
            meas_path.to_str().unwrap(),
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let err = sim_points(&crate::parse(&points_alias).unwrap()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("regular directory"), "{err}");

        // Each core simulation file replaced with a symlink must be refused.
        for (idx, (linked_name, _)) in core_files.iter().enumerate() {
            let case_dir = root.join(format!("case-{idx}"));
            fs::create_dir(&case_dir).unwrap();
            for (name, bytes) in core_files {
                if name == *linked_name {
                    symlink(sim.join(name), case_dir.join(name)).unwrap();
                } else {
                    fs::write(case_dir.join(name), bytes).unwrap();
                }
            }
            let viewer_case: Vec<String> = [
                "viewer",
                case_dir.to_str().unwrap(),
                "--out",
                root.join(format!("case-{idx}.html")).to_str().unwrap(),
            ]
            .into_iter()
            .map(String::from)
            .collect();
            let err = cmd_viewer(&crate::parse(&viewer_case).unwrap()).unwrap_err();
            assert_eq!(err.code, RefusalCode::InvalidDocument, "{linked_name}");
            assert!(err.message.contains("regular file"), "{linked_name}: {err}");

            if matches!(*linked_name, "mesh_map.json" | "fold.pc2" | "body.obj") {
                let points_case: Vec<String> = [
                    "sim-points",
                    case_dir.to_str().unwrap(),
                    "--pattern",
                    pat_path.to_str().unwrap(),
                    "--measurements",
                    meas_path.to_str().unwrap(),
                ]
                .into_iter()
                .map(String::from)
                .collect();
                let err = sim_points(&crate::parse(&points_case).unwrap()).unwrap_err();
                assert_eq!(err.code, RefusalCode::InvalidDocument, "{linked_name}");
                assert!(err.message.contains("regular file"), "{linked_name}: {err}");
            }
        }
    }

    #[test]
    fn viewer_preflights_invalid_out_without_creating_parents_or_temp_files() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "ftx-viewer-out-preflight-{}-{stamp}",
            std::process::id()
        ));
        let sim = root.join("empty_sim");
        let existing_dir = root.join("existing_dir");
        std::fs::create_dir_all(&sim).unwrap();
        std::fs::create_dir(&existing_dir).unwrap();

        let stray_parent = root.join("stray_parent");
        let trailing = format!("{}/viewer.html/", stray_parent.display());

        let mut bad_outputs = vec![
            "".to_string(),
            ".".to_string(),
            "..".to_string(),
            existing_dir.display().to_string(),
            trailing,
        ];
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = root.join("viewer_link.html");
            symlink(root.join("never.html"), &link).unwrap();
            bad_outputs.push(link.display().to_string());
        }

        for bad in bad_outputs {
            let argv = vec![
                "viewer".to_string(),
                sim.display().to_string(),
                "--out".to_string(),
                bad.clone(),
            ];
            let err = cmd_viewer(&crate::parse(&argv).unwrap()).unwrap_err();
            assert_eq!(err.code, RefusalCode::InvalidDocument, "{bad:?}: {err}");
        }
        assert!(!stray_parent.exists());
        assert!(std::fs::read_dir(&root).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")
        }));
        let _ = std::fs::remove_dir_all(&root);
    }
}
