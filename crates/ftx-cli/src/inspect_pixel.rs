//! Trace a pixel in a native drape or refusal still back to an editable source edge.
use std::{
    io::Read,
    path::{Path, PathBuf},
};

use ftx_core::{Refusal, Vec3};
use ftx_drape::render::{ColouredMesh, StillHit, pick_still};
use ftx_pattern::Pattern;
use serde_json::{Value, json};

use crate::{Args, bad_input, fold, known_options, required};

fn garment_hit(
    pattern_path: &Path,
    map: &Value,
    cloth: &ColouredMesh,
    indices: [usize; 3],
    point: Vec3,
) -> Result<Value, Refusal> {
    if map["vertices"].as_u64() != Some(cloth.vertices.len() as u64) {
        return Err(bad_input("mesh_map vertex count differs from garment.obj"));
    }
    let ranges = map["inst_range"]
        .as_object()
        .ok_or_else(|| bad_input("missing panel ranges"))?;
    let mut owner = None;
    for (name, value) in ranges {
        let [lo, hi]: [usize; 2] =
            serde_json::from_value(value.clone()).map_err(|_| bad_input("invalid panel range"))?;
        if lo >= hi || hi > cloth.vertices.len() {
            return Err(bad_input("invalid panel range"));
        }
        if indices.iter().any(|i| (lo..hi).contains(i)) {
            if owner.is_some() || !indices.iter().all(|i| (lo..hi).contains(i)) {
                return Err(bad_input("triangle has inconsistent panel ownership"));
            }
            owner = Some((name, lo..hi));
        }
    }
    let (id, range) = owner.ok_or_else(|| bad_input("triangle has no panel in mesh_map"))?;
    crate::round::regular(pattern_path, false)?;
    let (raw, _) = fold::pattern_document(pattern_path)?;
    let pattern = Pattern::new(raw);
    let inst = pattern
        .instance(id)
        .ok_or_else(|| bad_input(format!("pattern has no instance {id}")))?;
    let mut nearest = None;
    for edge in &inst.edges {
        let key = format!("{id}/{}", edge.id);
        let samples: Vec<usize> = serde_json::from_value(map["edges"][&key].clone())
            .map_err(|_| bad_input(format!("missing or invalid sampled edge {key}")))?;
        if samples.len() < 2 || samples.iter().any(|i| !range.contains(i)) {
            return Err(bad_input(format!(
                "sampled edge {key} is outside its panel"
            )));
        }
        for pair in samples.windows(2) {
            let a = cloth.vertices[pair[0]];
            let segment = cloth.vertices[pair[1]] - a;
            let length2 = segment.norm2();
            let t = if length2 == 0.0 {
                0.0
            } else {
                ((point - a).dot(segment) / length2).clamp(0.0, 1.0)
            };
            let distance = (point - (a + segment * t)).norm();
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, edge));
            }
        }
    }
    let (distance, edge) = nearest.ok_or_else(|| bad_input("panel has no sampled edges"))?;
    let source = &pattern.raw()["pieces"][inst.piece_index];
    let authored = &source["edges"][edge.source];
    let endpoint = |key: &str| -> Result<Value, Refusal> {
        let vertex = authored[key]
            .as_str()
            .ok_or_else(|| bad_input("missing source edge endpoint"))?;
        Ok(json!({"vertex":vertex, "xy_mm":source["vertices"][vertex]}))
    };
    Ok(
        json!({"surface":"garment","instance":id,"piece":inst.piece,"position_m":[point.x,point.y,point.z],
        "nearest_edge":{"instance_edge":edge.id,"source_edge":authored["id"],
            "posed_distance_mm":distance*1000.0,"from":endpoint("from")?,"to":endpoint("to")?}}),
    )
}

/// A still to read a pixel from: the image, the directory holding the `body.obj` and `garment.obj` it
/// was drawn from (and, for a completed run, `mesh_map.json`), and the width and height the run recorded
/// for it, when it recorded them.
struct Still<'a> {
    scene: &'a Path,
    path: &'a Path,
    dimensions: Option<&'a Value>,
    view: &'a str,
    pixel: [usize; 2],
}

/// The still's size and what its pixel shows: the body, the background, or a garment point with the
/// nearest authored edge of `pattern` (when there is no pattern, the refusal a garment pixel gets). A
/// refused scene names its garment only through `diagnostic_map` (`unmapped` says why there is none);
/// a completed scene through its own `mesh_map.json`.
fn hit_at(
    still: &Still<'_>,
    diagnostic_map: Option<&Value>,
    unmapped: Option<&str>,
    pattern: Result<&Path, &Refusal>,
) -> Result<([usize; 2], Value), Refusal> {
    let Still {
        scene,
        path,
        dimensions,
        view,
        pixel,
    } = *still;
    crate::round::regular(scene, true)?;
    crate::round::regular(path, false)?;
    let mut header = [0; 24];
    let mut file = std::fs::File::open(path).map_err(|e| crate::workspace::io_error(path, e))?;
    if !file
        .metadata()
        .map_err(|e| crate::workspace::io_error(path, e))?
        .is_file()
    {
        return Err(bad_input(format!(
            "{}: expected a regular still image file",
            path.display()
        )));
    }
    file.read_exact(&mut header)
        .map_err(|e| crate::workspace::io_error(path, e))?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return Err(bad_input("invalid native PNG header"));
    }
    let size = [
        u32::from_be_bytes(header[16..20].try_into().unwrap()) as usize,
        u32::from_be_bytes(header[20..24].try_into().unwrap()) as usize,
    ];
    if dimensions.is_some_and(|d| d["width"] != size[0] || d["height"] != size[1]) {
        return Err(bad_input("still dimensions differ from the saved round"));
    }
    if pixel[0] >= size[0] || pixel[1] >= size[1] {
        return Err(bad_input(format!(
            "pixel outside {}x{} still",
            size[0], size[1]
        )));
    }
    for name in ["body.obj", "garment.obj"] {
        crate::round::regular(&scene.join(name), false)?;
    }
    let body = fold::mesh(&scene.join("body.obj"))?;
    let cloth = fold::mesh(&scene.join("garment.obj"))?;
    let hit = match pick_still(&body, &cloth, view, size, pixel)
        .ok_or_else(|| bad_input("invalid still pixel"))?
    {
        StillHit::Body => json!({"surface":"body"}),
        StillHit::Background => json!({"surface":"background"}),
        StillHit::Garment {
            vertices,
            position_m,
        } => {
            let normal_map;
            let map = if let Some(map) = diagnostic_map {
                map
            } else if let Some(why) = unmapped {
                return Err(bad_input(why));
            } else {
                let map_path = scene.join("mesh_map.json");
                crate::round::regular(&map_path, false)?;
                normal_map = fold::document(&map_path)?.0;
                &normal_map
            };
            garment_hit(
                pattern.map_err(Refusal::clone)?,
                map,
                &cloth,
                vertices,
                position_m,
            )?
        }
    };
    Ok((size, hit))
}

/// One line for a hit: the panel and authored edge under a garment pixel, else what the pixel shows.
fn describe(view: &str, hit: &Value) -> String {
    if let Some(edge) = hit.get("nearest_edge") {
        format!(
            "{} on {}, nearest edge {} ({:.1} mm on the posed mesh); source {} / {}",
            view,
            hit["instance"].as_str().unwrap_or(""),
            edge["instance_edge"].as_str().unwrap_or(""),
            edge["posed_distance_mm"].as_f64().unwrap_or_default(),
            hit["piece"].as_str().unwrap_or(""),
            edge["source_edge"].as_str().unwrap_or("")
        )
    } else {
        format!("{view}: {}", hit["surface"].as_str().unwrap_or(""))
    }
}

/// A plain `ftx drape --out DIR`, which has no round.json (`fab round` keeps one as `rounds/NNN/sim`): a
/// completed run's stills beside its `sim_report.json` (drawn by `ftx render DIR`), or a refused run's
/// under `DIR/refused/` (a refused start: `DIR/refused/start/`) with that pose's source-edge map. The
/// pattern is `--pattern`, else the absolute path the report names, else `../pattern.json` (a
/// `fab round` round). The result names the file it read: the mesh is tied to it by panel and edge ids,
/// so an edit made since the run can show.
fn drape(
    args: &Args,
    dir: &Path,
    view: &str,
    pixel: [usize; 2],
) -> Result<(Value, i32, String), Refusal> {
    if !crate::round::regular(dir, true)? {
        return Err(bad_input(format!("{}: no such directory", dir.display())));
    }
    let report_path = dir.join("sim_report.json");
    let refused_dir = dir.join("refused");
    let report = if crate::round::regular(&report_path, false)? {
        Some(fold::document(&report_path)?.0)
    } else {
        None
    };
    // A refused step keeps its last accepted pose in refused/; a refused start keeps the start it could
    // not admit in refused/start/ (beside refused/wrap/, which has no map).
    let start_dir = refused_dir.join("start");
    let refused_scene = if report.is_some() {
        None
    } else if crate::round::regular(&refused_dir, true)? {
        if crate::round::regular(&refused_dir.join("mesh_map.json"), false)? {
            Some(refused_dir.as_path())
        } else if crate::round::regular(&start_dir, true)?
            && crate::round::regular(&start_dir.join("mesh_map.json"), false)?
        {
            Some(start_dir.as_path())
        } else {
            return Err(bad_input(
                "this refused drape kept no source-edge map; look at its stills under refused/",
            ));
        }
    } else {
        return Err(bad_input(format!(
            "{} is neither a saved round (round.json) nor an ftx drape directory (sim_report.json or refused/)",
            dir.display()
        )));
    };
    let start = refused_scene == Some(start_dir.as_path());
    let diagnostic_map = match refused_scene {
        Some(folder) => {
            let (map, _) = fold::document(&folder.join("mesh_map.json"))?;
            let pose = &map["refused_pose"];
            if pose["phase"].as_str().is_none()
                || pose["accepted_steps"].as_u64().is_none()
                || start != (pose["phase"] == "placement")
                || (start && pose["accepted_steps"] != 0)
            {
                return Err(bad_input(
                    "the source-edge map does not identify a refused pose",
                ));
            }
            Some(map)
        }
        None => None,
    };
    let scene = refused_scene.unwrap_or(dir);
    let standard = scene.join(format!("still_{view}.png"));
    let legible = scene.join(format!("still_{view}_legible.png"));
    let path = if crate::round::regular(&standard, false)? {
        standard
    } else if report.is_some() && crate::round::regular(&legible, false)? {
        legible
    } else if report.is_some() {
        return Err(
            bad_input(format!("{} has no still_{view}.png", dir.display()))
                .repair(format!("draw the stills: ftx render {}", dir.display())),
        );
    } else {
        return Err(bad_input(format!(
            "{} has no still_{view}.png",
            scene.display()
        )));
    };
    // The file the run read, when its report names it by an absolute path that is still a regular file
    // (a relative one was relative to a working directory this command does not know); else the round's
    // own copy beside the drape directory, which a refused run (no report) can only be read against.
    let recorded = report
        .as_ref()
        .and_then(|r| r["pattern"].as_str())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && crate::round::regular(p, false).ok() == Some(true));
    let pattern = match args.options.get("pattern").map(PathBuf::from).or(recorded) {
        Some(path) => Some(path),
        None => {
            let beside = if dir.file_name().is_some() {
                dir.parent().map(|parent| parent.join("pattern.json"))
            } else {
                Some(dir.join("..").join("pattern.json"))
            };
            // Taken if it is there at all: a garment pixel then refuses it if it is not a regular
            // file, as a saved round's own pattern.json is refused; a body pixel never reads it.
            beside.filter(|path| std::fs::symlink_metadata(path).is_ok())
        }
    };
    let still = Still {
        scene,
        path: &path,
        dimensions: diagnostic_map.as_ref().map(|map| &map["refused_pose"]),
        view,
        pixel,
    };
    // What a garment pixel is told when there is no pattern: the path the report recorded and why it
    // was not read, so the caller can pass it (a relative path is not guessed from this directory).
    let mut repair = "give --pattern PATTERN.json, the pattern it was draped from".to_string();
    if let Some(named) = report.as_ref().and_then(|r| r["pattern"].as_str()) {
        repair.push_str(&format!(
            "; its report names {named}, {}",
            if Path::new(named).is_absolute() {
                "which is not a regular file here"
            } else {
                "relative to the directory the drape ran in"
            }
        ));
    }
    let missing =
        bad_input("no pattern for this drape directory (no --pattern, no ../pattern.json)")
            .repair(repair);
    let (size, hit) = hit_at(
        &still,
        diagnostic_map.as_ref(),
        None,
        pattern.as_deref().ok_or(&missing),
    )?;
    let mut text = describe(view, &hit);
    let mut result = json!({"directory":dir.display().to_string(), "image":path.display().to_string(),
            "size_px":size, "pixel":pixel, "hit":hit});
    let traced = result["hit"].get("nearest_edge").is_some();
    if let Some(pattern) = pattern.filter(|_| traced) {
        // Named in the text as well: which file was read is a choice this command made.
        text.push_str(&format!(" in {}", pattern.display()));
        result["pattern"] = json!(pattern.display().to_string());
    }
    match (&report, &diagnostic_map) {
        (Some(report), _) => {
            // As sim_report.json names them: `flags` is every flag, `gating` the ones that gate.
            for key in ["settled", "gating", "flags"] {
                result[key] = report[key].clone();
            }
            Ok((result, 0, text))
        }
        (None, Some(map)) => {
            result["refused_pose"] = map["refused_pose"].clone();
            let label = if start {
                "Refused start"
            } else {
                "Refused pose"
            };
            Ok((result, 0, format!("{label} · {text}")))
        }
        (None, None) => Err(bad_input("no completed or refused drape to inspect")),
    }
}

pub(super) fn run(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "inspect-pixel", &["view", "pixel", "pattern"])?;
    if args.positional.len() != 2 {
        return Err(bad_input(
            "inspect-pixel needs one saved round directory or ftx drape directory",
        ));
    }
    let dir = Path::new(&args.positional[1]);
    let view = required(args, "view")?;
    if ![
        "front",
        "side",
        "back",
        "three_quarter",
        "strain_front",
        "strain_back",
    ]
    .contains(&view)
    {
        return Err(bad_input("unknown native still view"));
    }
    let (x, y) = required(args, "pixel")?
        .split_once(',')
        .ok_or_else(|| bad_input("give --pixel X,Y"))?;
    let coordinate = |s: &str| {
        s.parse::<usize>()
            .map_err(|_| bad_input("pixel coordinates must be non-negative integers"))
    };
    let pixel = [coordinate(x)?, coordinate(y)?];
    let round_path = dir.join("round.json");
    if !crate::round::regular(&round_path, false)? {
        return drape(args, dir, view, pixel);
    }
    if args.options.contains_key("pattern") {
        return Err(bad_input(
            "a saved round is inspected against its own pattern.json; --pattern is for an ftx drape directory",
        ));
    }
    let (round, _) = fold::document(&round_path)?;
    let n = round["round"]
        .as_u64()
        .ok_or_else(|| bad_input("missing round number"))?;
    let refused = round["sim"]["refusal"].is_object();
    let standard_file = format!("still_{view}.png");
    crate::round::regular(&dir.join("sim"), true)?;
    let folder = if refused {
        let diagnosis = dir.join("sim/refused");
        crate::round::regular(&diagnosis, true)?;
        let placement = diagnosis.join("placement.json");
        if round["sim"]["refusal"]["code"] == "intersecting_start"
            && crate::round::regular(&placement, false)?
        {
            let (report, _) = fold::document(&placement)?;
            let expected = Path::new("start").join(&standard_file);
            if !report["stills"]["start"].as_array().is_some_and(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|name| Path::new(&name.replace('\\', "/")).ends_with(&expected))
            }) {
                return Err(bad_input(
                    "the placement report did not publish this start view",
                ));
            }
            "sim/refused/start"
        } else {
            "sim/refused"
        }
    } else {
        "sim"
    };
    let start = folder == "sim/refused/start";
    let scene = dir.join(folder);
    let (file, image) = if refused {
        let image = format!("rounds/{n:03}/{folder}/{standard_file}");
        (standard_file, image)
    } else {
        if round["rendering"]["status"] != "PASS"
            || !round["sim"].is_object()
            || round["sim"].get("refusal").is_some()
        {
            return Err(bad_input(
                "this round did not publish the requested still; run a fresh round with --stills",
            ));
        }
        let images = round["images"].as_array();
        let has = |candidate: &str| {
            images.is_some_and(|list| list.iter().any(|entry| entry == candidate))
        };
        let standard_image = format!("rounds/{n:03}/{folder}/{standard_file}");
        let legible_file = format!("still_{view}_legible.png");
        let legible_image = format!("rounds/{n:03}/{folder}/{legible_file}");
        if has(&standard_image) {
            (standard_file, standard_image)
        } else if has(&legible_image) {
            (legible_file, legible_image)
        } else {
            return Err(bad_input(
                "this round did not publish the requested still; run a fresh round with --stills",
            ));
        }
    };
    crate::round::regular(&scene, true)?;
    let path = scene.join(&file);
    crate::round::regular(&path, false)?;
    let map_path = scene.join("mesh_map.json");
    let diagnostic_map = if refused && crate::round::regular(&map_path, false)? {
        let (map, _) = fold::document(&map_path)?;
        let pose = &map["refused_pose"];
        if pose["phase"].as_str().is_none()
            || pose["accepted_steps"].as_u64().is_none()
            || start != (pose["phase"] == "placement")
            || (start && pose["accepted_steps"] != 0)
        {
            return Err(bad_input(
                "the source-edge map does not identify a refused pose",
            ));
        }
        Some(map)
    } else {
        None
    };
    let dimensions = if refused {
        diagnostic_map.as_ref().map(|map| &map["refused_pose"])
    } else {
        Some(&round["rendering"])
    };
    let still = Still {
        scene: &scene,
        path: &path,
        dimensions,
        view,
        pixel,
    };
    let unmapped = refused.then_some(
        "this refused round has no diagnostic source-edge map; compare its saved views or run a fresh round to trace the garment edge",
    );
    let source = dir.join("pattern.json");
    let (size, hit) = hit_at(
        &still,
        diagnostic_map.as_ref(),
        unmapped,
        Ok(source.as_path()),
    )?;
    let text = describe(view, &hit);
    let mut result = json!({"round":n,"image":image,"size_px":size,"pixel":pixel,"hit":hit,
        "basis":round["basis"], "gating":round["sim"]["gating"],"advisory":round["sim"]["advisory"]});
    if refused {
        if let Some(map) = diagnostic_map {
            result["refused_pose"] = map["refused_pose"].clone();
        } else if start {
            result["refused_pose"] = json!({"phase":"placement","accepted_steps":0});
        }
        result["refusal"] = round["sim"]["refusal"].clone();
        let label = if start {
            "Refused start"
        } else {
            "Refused pose"
        };
        return Ok((
            result,
            0,
            format!(
                "{label} · {text}\n{}",
                round["sim"]["refusal"]["message"].as_str().unwrap_or("")
            ),
        ));
    }
    Ok((result, 0, text))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use ftx_core::RefusalCode;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn inspect_pixel_refuses_symlinked_round_json_and_pattern_json() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "ftx-inspect-pixel-symlink-{}-{stamp}",
            std::process::id()
        ));
        let round_dir = root.join("rounds/000");
        fs::create_dir_all(&round_dir).unwrap();
        let outside = root.join("outside.json");
        fs::write(&outside, r#"{"round":0}"#).unwrap();
        symlink(&outside, round_dir.join("round.json")).unwrap();

        let argv: Vec<String> = [
            "inspect-pixel",
            round_dir.to_str().unwrap(),
            "--view",
            "front",
            "--pixel",
            "0,0",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let err = run(&crate::parse(&argv).unwrap()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("regular file"), "{err}");

        // Garment hit must also refuse a symlinked pattern.json.
        let pat_dir = root.join("rounds/001");
        fs::create_dir_all(&pat_dir).unwrap();
        symlink(&outside, pat_dir.join("pattern.json")).unwrap();
        let cloth = ColouredMesh {
            vertices: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            triangles: vec![[0, 1, 2]],
            colours: vec![[0.5, 0.5, 0.5]; 3],
        };
        let map = json!({"vertices": 3, "inst_range": {"panel": [0, 3]}});
        let pat_err = garment_hit(
            &pat_dir.join("pattern.json"),
            &map,
            &cloth,
            [0, 1, 2],
            Vec3::ZERO,
        )
        .unwrap_err();
        assert_eq!(pat_err.code, RefusalCode::InvalidDocument);
        assert!(pat_err.message.contains("regular file"), "{pat_err}");
        let _ = fs::remove_dir_all(&root);
    }
}
