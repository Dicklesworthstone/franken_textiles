//! Optional construction stills of this round's completed simulation, never of a cached old run.
use std::path::Path;

use ftx_core::{Refusal, RefusalCode};
use ftx_drape::render::Shading;
use serde_json::{Value, json};

pub(super) const VIEWS: [(&str, &str); 6] = [
    ("front", "Front"),
    ("side", "Side"),
    ("back", "Back"),
    ("three_quarter", "Three-quarter"),
    ("strain_front", "Front strain"),
    ("strain_back", "Back strain"),
];

/// Which still set(s) `ftx round --stills` publishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RoundShading {
    Standard,
    Legible,
    Both,
}

impl RoundShading {
    pub(super) fn parse(value: Option<&str>) -> Result<Self, Refusal> {
        match value {
            None | Some("standard") => Ok(Self::Standard),
            Some("legible") => Ok(Self::Legible),
            Some("both") => Ok(Self::Both),
            Some(other) => Err(super::bad_input(format!(
                "--shading {other}: give standard, legible or both"
            ))),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Legible => "legible",
            Self::Both => "both",
        }
    }

    fn shadings(self) -> &'static [Shading] {
        match self {
            Self::Standard => &[Shading::Standard],
            Self::Legible => &[Shading::Legible],
            Self::Both => &[Shading::Standard, Shading::Legible],
        }
    }
}

pub(super) fn publish(
    rd: &Path,
    number: u64,
    sim: Option<&Value>,
    size: Option<(usize, usize)>,
    shading: RoundShading,
) -> Result<(Value, Vec<String>), Refusal> {
    let Some((width, height)) = size else {
        return Ok((json!({"status":"NOT_REQUESTED"}), Vec::new()));
    };
    if sim.is_none_or(|s| s.get("refusal").is_some()) {
        return Ok((
            json!({"status":"SKIPPED", "reason":"no completed simulation in this round"}),
            Vec::new(),
        ));
    }
    let dir = rd.join("sim");
    let result = (|| {
        if !super::regular(&dir, true)? {
            return Err(super::bad_input(
                "the current round has no simulation directory",
            ));
        }
        for name in ["body.obj", "garment.obj", "garment_strain.obj"] {
            if !super::regular(&dir.join(name), false)? {
                return Err(super::bad_input(format!(
                    "the current simulation is missing {name}"
                )));
            }
        }
        // Check all destinations before computing or writing; stills from any earlier attempt
        // are evidence, not an invitation to overwrite or mix frames across runs.
        for &mode in shading.shadings() {
            let suffix = mode.suffix();
            for (view, _) in VIEWS {
                let path = dir.join(format!("still_{view}{suffix}.png"));
                if super::regular(&path, false)? {
                    return Err(Refusal::new(
                        RefusalCode::Io,
                        format!("{} already exists; start a new round", path.display()),
                    ));
                }
            }
        }
        let mut all_rendered = Vec::new();
        for &mode in shading.shadings() {
            let suffix = mode.suffix();
            let rendered = crate::render::shaded(&dir, width, height, mode)?;
            let expected: Vec<_> = VIEWS
                .iter()
                .map(|(v, _)| format!("still_{v}{suffix}.png"))
                .collect();
            if rendered.iter().map(|(name, _)| name).ne(expected.iter()) {
                return Err(super::bad_input(
                    "renderer did not produce the complete expected still set",
                ));
            }
            all_rendered.extend(rendered);
        }
        let mut images = Vec::new();
        for (name, png) in all_rendered {
            super::write_new(&dir.join(&name), &png)?;
            images.push(format!("rounds/{number:03}/sim/{name}"));
        }
        Ok(images)
    })();
    match result {
        Ok(images) => {
            let mut report = json!({"status":"PASS", "width":width, "height":height, "views":VIEWS.map(|(v, _)| v),
                "no_claim":"Still images visualize a drape prediction; they do not establish fit. No video was rendered."});
            if shading != RoundShading::Standard {
                report["shading"] = json!(shading.name());
            }
            Ok((report, images))
        }
        Err(refusal) => {
            let failure = json!({"status":"FAILED", "refusal":refusal});
            super::write_json(&rd.join("render_failure.json"), &failure)?;
            Ok((failure, Vec::new()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn scene() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let ws = std::env::temp_dir().join(format!(
            "ftx-round-stills-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let rd = ws.join("rounds/007");
        std::fs::create_dir_all(rd.join("sim")).unwrap();
        let body = "v -0.2 0 0\nv 0.2 0 0\nv 0.2 0 1.5\nv -0.2 0 1.5\nf 1 2 3\nf 1 3 4\n";
        let garment = "v -0.3 -0.1 0.5 0.9 0.1 0.1\nv 0.3 -0.1 0.5 0.9 0.1 0.1\nv 0.3 -0.1 1.2 0.9 0.1 0.1\nv -0.3 -0.1 1.2 0.9 0.1 0.1\nf 1 2 3\nf 1 3 4\n";
        for (name, contents) in [
            ("body.obj", body),
            ("garment.obj", garment),
            ("garment_strain.obj", garment),
        ] {
            std::fs::write(rd.join("sim").join(name), contents).unwrap();
        }
        rd
    }

    #[test]
    fn completed_simulation_renders_six_real_pngs_and_never_overwrites_them() {
        let rd = scene();
        let sim = json!({"settled":true, "gating":[], "advisory":[]});
        let (report, images) =
            publish(&rd, 7, Some(&sim), Some((48, 32)), RoundShading::Standard).unwrap();
        assert_eq!(report["status"], "PASS");
        assert!(report.get("shading").is_none());
        assert_eq!(images.len(), 6);
        assert_eq!(images[0], "rounds/007/sim/still_front.png");
        for (view, _) in VIEWS {
            let bytes = std::fs::read(rd.join(format!("sim/still_{view}.png"))).unwrap();
            let pixels = ftx_trace::raster::image::load_png(&bytes).unwrap();
            assert_eq!((pixels.w, pixels.h), (48, 32));
        }
        let path = rd.join("sim/still_front.png");
        let original = std::fs::read(&path).unwrap();
        let (failure, images) =
            publish(&rd, 7, Some(&sim), Some((48, 32)), RoundShading::Standard).unwrap();
        assert_eq!(failure["status"], "FAILED");
        assert!(images.is_empty());
        assert_eq!(std::fs::read(path).unwrap(), original);
        assert!(rd.join("render_failure.json").is_file());
    }

    #[test]
    fn legible_and_both_shadings_publish_distinct_pngs_and_render_in_report() {
        assert_eq!(RoundShading::parse(None).unwrap(), RoundShading::Standard);
        assert_eq!(
            RoundShading::parse(Some("standard")).unwrap(),
            RoundShading::Standard
        );
        assert_eq!(
            RoundShading::parse(Some("legible")).unwrap(),
            RoundShading::Legible
        );
        assert_eq!(
            RoundShading::parse(Some("both")).unwrap(),
            RoundShading::Both
        );
        assert!(RoundShading::parse(Some("glossy")).is_err());

        let sim = json!({"settled":true, "gating":[], "advisory":[]});

        // Legible-only round writes still_<view>_legible.png and shows the legible section in report.html.
        let rd_leg = scene();
        let ws_leg = rd_leg.parent().unwrap().parent().unwrap();
        let (rep_leg, imgs_leg) = publish(
            &rd_leg,
            7,
            Some(&sim),
            Some((48, 32)),
            RoundShading::Legible,
        )
        .unwrap();
        assert_eq!(rep_leg["status"], "PASS");
        assert_eq!(rep_leg["shading"], "legible");
        assert_eq!(imgs_leg.len(), 6);
        assert_eq!(imgs_leg[0], "rounds/007/sim/still_front_legible.png");
        assert!(!rd_leg.join("sim/still_front.png").exists());
        assert!(rd_leg.join("sim/still_front_legible.png").is_file());
        let entry_leg =
            json!({"round":7,"dir":"rounds/007","sim":sim,"rendering":rep_leg,"images":imgs_leg});
        let html_leg =
            super::super::report::render(ws_leg, std::slice::from_ref(&entry_leg)).unwrap();
        assert_eq!(html_leg.matches("loading=\"lazy\"").count(), 6);
        assert!(html_leg.contains("src=\"rounds/007/sim/still_front_legible.png\""));
        assert!(html_leg.contains("legible shading"));

        // Both-shading round writes all 12 PNGs and renders both sections in report.html.
        let rd_both = scene();
        let ws_both = rd_both.parent().unwrap().parent().unwrap();
        let (rep_both, imgs_both) =
            publish(&rd_both, 7, Some(&sim), Some((48, 32)), RoundShading::Both).unwrap();
        assert_eq!(rep_both["status"], "PASS");
        assert_eq!(rep_both["shading"], "both");
        assert_eq!(imgs_both.len(), 12);
        let std_bytes = std::fs::read(rd_both.join("sim/still_front.png")).unwrap();
        let leg_bytes = std::fs::read(rd_both.join("sim/still_front_legible.png")).unwrap();
        assert_ne!(
            std_bytes, leg_bytes,
            "legible still must differ from standard still"
        );
        let entry_both =
            json!({"round":7,"dir":"rounds/007","sim":sim,"rendering":rep_both,"images":imgs_both});
        let html_both = super::super::report::render(ws_both, &[entry_both]).unwrap();
        assert_eq!(html_both.matches("loading=\"lazy\"").count(), 12);
        assert!(html_both.contains("src=\"rounds/007/sim/still_front.png\""));
        assert!(html_both.contains("src=\"rounds/007/sim/still_front_legible.png\""));

        // inspect-pixel must work on legible-only rounds (which publish only still_<view>_legible.png)
        // and trace the exact same panel/edge as a standard still.
        super::super::write_json(&rd_leg.join("round.json"), &entry_leg).unwrap();
        super::super::write_json(
            &rd_leg.join("pattern.json"),
            &json!({"schema":"fabric-pattern/1","units":"mm","pieces":[{
            "id":"panel","cut":{"qty":2},"vertices":{"A":[0,0],"B":[60,0],"C":[60,70],"D":[0,70]},
            "edges":[{"id":"hem","from":"A","to":"B"},{"id":"outer","from":"B","to":"C"},
            {"id":"upper","from":"C","to":"D"},{"id":"inner","from":"D","to":"A"}]}],"seams":[]}),
        )
        .unwrap();
        super::super::write_json(&rd_leg.join("sim/mesh_map.json"), &json!({"vertices":4,"inst_range":{"panel.L":[0,4]},
            "edges":{"panel.L/hem":[0,1],"panel.L/outer":[1,2],"panel.L/upper":[2,3],"panel.L/inner":[3,0]}})).unwrap();
        let leg_argv = [
            "inspect-pixel",
            rd_leg.to_str().unwrap(),
            "--view",
            "front",
            "--pixel",
            "24,25",
        ]
        .map(String::from);
        let leg_pick = crate::inspect_pixel::run(&crate::parse(&leg_argv).unwrap())
            .unwrap()
            .0;
        assert_eq!(leg_pick["image"], "rounds/007/sim/still_front_legible.png");
        assert_eq!(leg_pick["hit"]["instance"], "panel.L");
        assert_eq!(leg_pick["hit"]["nearest_edge"]["source_edge"], "hem");
    }

    #[test]
    fn inspect_pixel_identifies_the_visible_panel_and_its_authored_edge() {
        let rd = scene();
        let sim = json!({"settled":false,"gating":["moving"]});
        let (rendering, images) =
            publish(&rd, 7, Some(&sim), Some((96, 72)), RoundShading::Standard).unwrap();
        let entry = json!({"round":7,"sim":sim,"rendering":rendering,"images":images});
        super::super::write_json(&rd.join("round.json"), &entry).unwrap();
        super::super::write_json(
            &rd.join("pattern.json"),
            &json!({"schema":"fabric-pattern/1","units":"mm","pieces":[{
            "id":"panel","cut":{"qty":2},"vertices":{"A":[0,0],"B":[60,0],"C":[60,70],"D":[0,70]},
            "edges":[{"id":"hem","from":"A","to":"B"},{"id":"outer","from":"B","to":"C"},
            {"id":"upper","from":"C","to":"D"},{"id":"inner","from":"D","to":"A"}]}],"seams":[]}),
        )
        .unwrap();
        super::super::write_json(&rd.join("sim/mesh_map.json"), &json!({"vertices":4,"inst_range":{"panel.L":[0,4]},
            "edges":{"panel.L/hem":[0,1],"panel.L/outer":[1,2],"panel.L/upper":[2,3],"panel.L/inner":[3,0]}})).unwrap();
        let pick = |view: &str, pixel: &str| {
            let argv = [
                "inspect-pixel",
                rd.to_str().unwrap(),
                "--view",
                view,
                "--pixel",
                pixel,
            ]
            .map(String::from);
            crate::inspect_pixel::run(&crate::parse(&argv).unwrap()).map(|r| r.0)
        };
        let r = pick("front", "48,58").unwrap();
        assert_eq!(r["hit"]["instance"], "panel.L");
        assert_eq!(r["hit"]["piece"], "panel");
        assert_eq!(r["hit"]["nearest_edge"]["source_edge"], "hem");
        assert_eq!(
            r["hit"]["nearest_edge"]["from"],
            json!({"vertex":"A","xy_mm":[0,0]})
        );
        assert_eq!(r["gating"], json!(["moving"]));
        assert_eq!(pick("strain_front", "48,58").unwrap()["hit"], r["hit"]);
        assert_eq!(pick("back", "48,36").unwrap()["hit"]["surface"], "body");
        assert_eq!(
            pick("front", "0,0").unwrap()["hit"]["surface"],
            "background"
        );
        assert!(pick("front", "96,0").is_err());
        assert!(pick("front", "-1,4").is_err());
        assert!(pick("../preview", "0,0").is_err());

        // Apparent success artifacts can survive a failed writer. Only the refused pose owns
        // diagnostic pixels, even when both directories contain a complete set of views.
        let diagnosis = rd.join("sim/refused");
        std::fs::create_dir(&diagnosis).unwrap();
        let original = json!({"code":"not_converged","message":"failed to settle"});
        let failed = json!({"round":7,"sim":{"refusal":original,"gating":["failed to settle"]},
            "rendering":{"status":"SKIPPED"},"images":[]});
        std::fs::write(rd.join("round.json"), failed.to_string()).unwrap();
        assert!(pick("front", "48,58").is_err());
        for name in [
            "body.obj",
            "garment.obj",
            "still_front.png",
            "still_strain_front.png",
        ] {
            std::fs::copy(rd.join("sim").join(name), diagnosis.join(name)).unwrap();
        }
        assert!(
            pick("front", "48,58")
                .unwrap_err()
                .message
                .contains("no diagnostic source-edge map")
        );
        let archived = pick("front", "0,0").unwrap();
        assert_eq!(archived["hit"]["surface"], "background");
        assert_eq!(archived["refusal"], original);
        assert!(archived.get("refused_pose").is_none());
        // Distinct physical copy from the apparent successful endpoint.
        let pose = json!({"phase":"settle","accepted_steps":2,"width":96,"height":72});
        let mut map = json!({"vertices":4,"inst_range":{"panel.R":[0,4]},"refused_pose":pose,
            "edges":{"panel.R/hem":[0,1],"panel.R/outer":[1,2],"panel.R/upper":[2,3],"panel.R/inner":[3,0]}});
        super::super::write_json(&diagnosis.join("mesh_map.json"), &map).unwrap();
        let hit = pick("strain_front", "48,58").unwrap();
        assert_eq!(
            hit["image"],
            "rounds/007/sim/refused/still_strain_front.png"
        );
        assert_eq!(hit["refused_pose"], pose);
        assert_eq!(hit["refusal"], original);
        assert_eq!(hit["hit"]["instance"], "panel.R");
        assert_eq!(hit["hit"]["nearest_edge"]["source_edge"], "hem");
        assert_eq!(
            pick("front", "0,0").unwrap()["hit"]["surface"],
            "background"
        );
        assert!(pick("side", "48,36").is_err());
        map["refused_pose"]["width"] = json!(95);
        std::fs::write(diagnosis.join("mesh_map.json"), map.to_string()).unwrap();
        assert!(
            pick("front", "48,58")
                .unwrap_err()
                .message
                .contains("dimensions")
        );

        // A placement refusal has its own image, geometry and source map even if an
        // interrupted round still contains plausible results in the parent directory.
        let mut failed_start = failed;
        failed_start["sim"]["refusal"]["code"] = json!("intersecting_start");
        std::fs::write(rd.join("round.json"), failed_start.to_string()).unwrap();
        let start = diagnosis.join("start");
        std::fs::create_dir(&start).unwrap();
        for name in ["body.obj", "garment.obj", "still_front.png"] {
            std::fs::copy(diagnosis.join(name), start.join(name)).unwrap();
        }
        super::super::write_json(
            &diagnosis.join("placement.json"),
            &json!({
                "stills":{"start":["relocated/work/start/still_front.png"]}
            }),
        )
        .unwrap();
        assert_eq!(
            pick("front", "0,0").unwrap()["refused_pose"]["phase"],
            "placement"
        );
        assert!(
            pick("front", "48,58")
                .unwrap_err()
                .message
                .contains("source-edge map")
        );
        assert!(
            pick("strain_front", "48,58")
                .unwrap_err()
                .message
                .contains("did not publish")
        );
        super::super::write_json(&start.join("mesh_map.json"), &map).unwrap();
        assert!(pick("front", "48,58").is_err());
        map["refused_pose"] =
            json!({"phase":"placement","accepted_steps":0,"width":96,"height":72});
        std::fs::write(start.join("mesh_map.json"), map.to_string()).unwrap();
        let hit = pick("front", "48,58").unwrap();
        assert_eq!(hit["image"], "rounds/007/sim/refused/start/still_front.png");
        assert_eq!(hit["refusal"]["code"], "intersecting_start");
        assert_eq!(hit["hit"]["instance"], "panel.R");
        assert_eq!(hit["hit"]["nearest_edge"]["source_edge"], "hem");
    }

    #[test]
    fn skipped_and_failed_physics_never_open_apparent_success_artifacts() {
        let rd = scene();
        let failed = json!({"settled":false,"gating":["solver failed"],"refusal":{"code":"io"}});
        for sim in [None, Some(&failed)] {
            let (report, images) =
                publish(&rd, 1, sim, Some((48, 32)), RoundShading::Standard).unwrap();
            assert_eq!(report["status"], "SKIPPED");
            assert!(images.is_empty());
            assert!(!rd.join("sim/still_front.png").exists());
        }
        let (report, _) = publish(&rd, 1, None, None, RoundShading::Standard).unwrap();
        assert_eq!(report["status"], "NOT_REQUESTED");
    }

    #[test]
    fn the_review_shows_only_this_completed_rounds_whitelisted_stills() {
        let rd = scene();
        let ws = rd.parent().unwrap().parent().unwrap();
        let sim = json!({"settled":true, "gating":[], "advisory":[]});
        let (rendering, images) =
            publish(&rd, 7, Some(&sim), Some((48, 32)), RoundShading::Standard).unwrap();
        let mut entry = json!({"round":7,"dir":"rounds/007", "sim":sim,
            "rendering":rendering,"images":images});
        entry["images"]
            .as_array_mut()
            .unwrap()
            .push(json!("https://untrusted.invalid/tracker.png"));
        entry["images"]
            .as_array_mut()
            .unwrap()
            .push(json!("rounds/006/sim/still_front.png"));
        let html = super::super::report::render(ws, &[entry.clone()]).unwrap();
        assert_eq!(html.matches("loading=\"lazy\"").count(), 6);
        assert!(html.contains("src=\"rounds/007/sim/still_front.png\""));
        assert!(!html.contains("untrusted.invalid"));
        assert!(!html.contains("rounds/006"));
        entry["sim"]["refusal"] = json!({"code":"io","message":"solver failed"});
        let diagnostic = rd.join("sim/refused");
        std::fs::create_dir(&diagnostic).unwrap();
        std::fs::copy(
            rd.join("sim/still_front.png"),
            diagnostic.join("still_front.png"),
        )
        .unwrap();
        let html = super::super::report::render(ws, &[entry.clone()]).unwrap();
        assert!(!html.contains("loading=\"lazy\""));
        assert!(html.contains("href=\"rounds/007/sim/refused/still_front.png\""));
        assert!(!html.contains("href=\"rounds/007/sim/refused/still_back.png\""));
        entry["rendering"] = json!({"status":"FAILED","refusal":{"message":"<bad mesh>"}});
        let html = super::super::report::render(ws, &[entry]).unwrap();
        assert!(html.contains("Stills failed"));
        assert!(html.contains("&lt;bad mesh&gt;"));
    }

    #[test]
    fn empty_and_nonfinite_meshes_never_publish_blank_success_images() {
        for contents in ["", "v NaN 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\n"] {
            let rd = scene();
            std::fs::write(rd.join("sim/body.obj"), contents).unwrap();
            let (failure, images) = publish(
                &rd,
                7,
                Some(&json!({"settled":true})),
                Some((48, 32)),
                RoundShading::Standard,
            )
            .unwrap();
            assert_eq!(failure["status"], "FAILED");
            assert!(images.is_empty());
            assert!(!rd.join("sim/still_front.png").exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_input_symlink_is_refused_without_reading_or_replacing_its_target() {
        let root = scene();
        let rd = root.join("next");
        std::fs::create_dir_all(rd.join("sim")).unwrap();
        std::os::unix::fs::symlink(root.join("sim/body.obj"), rd.join("sim/body.obj")).unwrap();
        let (failure, images) = publish(
            &rd,
            2,
            Some(&json!({"settled":true})),
            Some((48, 32)),
            RoundShading::Standard,
        )
        .unwrap();
        assert_eq!(failure["status"], "FAILED");
        assert!(images.is_empty());
        assert!(!root.join("sim/still_front.png").exists());
    }

    /// `fab round` keeps `ftx drape --out sim` beside the round's pattern.json and writes no round.json:
    /// inspect-pixel reads that directory as it is, finished or refused.
    #[test]
    fn inspect_pixel_reads_a_plain_drape_directory_finished_or_refused() {
        let rd = scene();
        let sim = json!({"settled":false,"gating":["moving"]});
        publish(&rd, 7, Some(&sim), Some((96, 72)), RoundShading::Standard).unwrap();
        let drape = rd.join("sim");
        super::super::write_json(
            &drape.join("sim_report.json"),
            &json!({"settled":false,"gating":["moving"],"flags":["moving","unsettled"],
                "pattern":"relative/pattern.json"}),
        )
        .unwrap();
        let edges = json!({"panel.L/hem":[0,1],"panel.L/outer":[1,2],"panel.L/upper":[2,3],"panel.L/inner":[3,0]});
        super::super::write_json(
            &drape.join("mesh_map.json"),
            &json!({"vertices":4,"inst_range":{"panel.L":[0,4]},"edges":edges}),
        )
        .unwrap();
        let pick = |dir: &Path, view: &str, pixel: &str, extra: &[&str]| {
            let mut argv = vec![
                "inspect-pixel".to_string(),
                dir.to_str().unwrap().to_string(),
                "--view".to_string(),
                view.to_string(),
                "--pixel".to_string(),
                pixel.to_string(),
            ];
            argv.extend(extra.iter().map(|s| (*s).to_string()));
            crate::inspect_pixel::run(&crate::parse(&argv).unwrap())
        };
        // No pattern yet: the body and the background still answer, a garment pixel asks for one.
        assert_eq!(
            pick(&drape, "back", "48,36", &[]).unwrap().0["hit"]["surface"],
            "body"
        );
        let missing = pick(&drape, "front", "48,58", &[]).unwrap_err();
        assert!(missing.message.contains("no pattern"), "{missing}");
        assert!(missing.repairs[0].contains("--pattern"), "{missing}");
        assert!(
            missing.repairs[0].ends_with(
                "its report names relative/pattern.json, relative to the directory the drape ran in"
            ),
            "{missing}"
        );
        let pattern = rd.join("pattern.json");
        super::super::write_json(
            &pattern,
            &json!({"schema":"fabric-pattern/1","units":"mm","pieces":[{
            "id":"panel","cut":{"qty":2},"vertices":{"A":[0,0],"B":[60,0],"C":[60,70],"D":[0,70]},
            "edges":[{"id":"hem","from":"A","to":"B"},{"id":"outer","from":"B","to":"C"},
            {"id":"upper","from":"C","to":"D"},{"id":"inner","from":"D","to":"A"}]}],"seams":[]}),
        )
        .unwrap();
        let (r, code, text) = pick(&drape, "front", "48,58", &[]).unwrap();
        assert_eq!(code, 0);
        assert_eq!(r["hit"]["instance"], "panel.L");
        assert_eq!(r["hit"]["nearest_edge"]["source_edge"], "hem");
        assert_eq!(
            r["hit"]["nearest_edge"]["from"],
            json!({"vertex":"A","xy_mm":[0,0]})
        );
        assert_eq!(r["pattern"], pattern.display().to_string());
        assert_eq!(
            r["image"],
            drape.join("still_front.png").display().to_string()
        );
        assert_eq!(r["settled"], false);
        assert_eq!(r["gating"], json!(["moving"]));
        assert_eq!(r["flags"], json!(["moving", "unsettled"]));
        assert!(r.get("round").is_none());
        assert!(text.contains("panel.L") && text.contains("hem"), "{text}");
        assert!(
            text.ends_with(&format!(" in {}", pattern.display())),
            "{text}"
        );
        // A trailing `.` directory path still resolves ../pattern.json rather than ./pattern.json.
        let (dot_r, dot_code, _) = pick(&drape.join("."), "front", "48,58", &[]).unwrap();
        assert_eq!(dot_code, 0);
        assert_eq!(dot_r["hit"]["nearest_edge"]["source_edge"], "hem");
        // An explicit pattern wins; one whose ids do not match the mesh is refused, not guessed.
        let other = rd.join("other.json");
        super::super::write_json(
            &other,
            &json!({"schema":"fabric-pattern/1","units":"mm","pieces":[{
            "id":"yoke","vertices":{"A":[0,0],"B":[60,0],"C":[60,70]},
            "edges":[{"id":"a","from":"A","to":"B"},{"id":"b","from":"B","to":"C"},
            {"id":"c","from":"C","to":"A"}]}],"seams":[]}),
        )
        .unwrap();
        let other_arg = other.to_str().unwrap();
        assert!(
            pick(&drape, "front", "48,58", &["--pattern", other_arg])
                .unwrap_err()
                .message
                .contains("no instance panel.L")
        );
        // The file a report names by an absolute path is the one the run read: it comes before the
        // round's ../pattern.json.
        let recorded = rd.join("recorded.json");
        std::fs::copy(&pattern, &recorded).unwrap();
        std::fs::write(
            drape.join("sim_report.json"),
            json!({"settled":false,"gating":["moving"],"flags":["moving","unsettled"],
                "pattern":recorded.display().to_string()})
            .to_string(),
        )
        .unwrap();
        let (r, _, text) = pick(&drape, "front", "48,58", &[]).unwrap();
        assert_eq!(r["pattern"], recorded.display().to_string());
        assert!(
            text.ends_with(&format!(" in {}", recorded.display())),
            "{text}"
        );
        // A refused drape: its stills and the refused pose's map under refused/, no sim_report.json.
        let refused_run = rd.join("refused-run");
        let refused = refused_run.join("refused");
        std::fs::create_dir_all(&refused).unwrap();
        for name in ["body.obj", "garment.obj", "still_front.png"] {
            std::fs::copy(drape.join(name), refused.join(name)).unwrap();
        }
        let pose = json!({"phase":"drape","accepted_steps":3,"width":96,"height":72});
        super::super::write_json(
            &refused.join("mesh_map.json"),
            &json!({"vertices":4,"inst_range":{"panel.L":[0,4]},"edges":edges,"refused_pose":pose}),
        )
        .unwrap();
        let (hit, _, text) = pick(&refused_run, "front", "48,58", &[]).unwrap();
        assert_eq!(hit["refused_pose"], pose);
        assert_eq!(hit["hit"]["nearest_edge"]["source_edge"], "hem");
        assert!(
            text.starts_with("Refused pose · front on panel.L"),
            "{text}"
        );
        assert!(pick(&refused_run, "side", "48,36", &[]).is_err());
        // A refused start: the start it could not admit under refused/start/, beside refused/wrap/.
        let start_run = rd.join("start-run");
        let start = start_run.join("refused/start");
        std::fs::create_dir_all(&start).unwrap();
        std::fs::create_dir_all(start_run.join("refused/wrap")).unwrap();
        for name in ["body.obj", "garment.obj", "still_front.png"] {
            std::fs::copy(drape.join(name), start.join(name)).unwrap();
        }
        let start_pose = json!({"phase":"placement","accepted_steps":0,"width":96,"height":72});
        let start_map = |pose: &Value| {
            std::fs::write(
                start.join("mesh_map.json"),
                json!({"vertices":4,"inst_range":{"panel.L":[0,4]},"edges":edges,"refused_pose":pose})
                    .to_string(),
            )
            .unwrap();
        };
        start_map(&json!({"phase":"drape","accepted_steps":3,"width":96,"height":72}));
        assert!(
            pick(&start_run, "front", "48,58", &[])
                .unwrap_err()
                .message
                .contains("does not identify a refused pose")
        );
        start_map(&start_pose);
        let (hit, _, text) = pick(&start_run, "front", "48,58", &[]).unwrap();
        assert_eq!(hit["refused_pose"], start_pose);
        assert_eq!(hit["hit"]["nearest_edge"]["source_edge"], "hem");
        assert_eq!(
            hit["image"],
            start.join("still_front.png").display().to_string()
        );
        assert!(
            text.starts_with("Refused start · front on panel.L"),
            "{text}"
        );
        #[cfg(unix)]
        {
            let linked_refused = rd.join("linked-refused");
            std::fs::create_dir(&linked_refused).unwrap();
            std::os::unix::fs::symlink(refused_run.join("refused"), linked_refused.join("refused"))
                .unwrap();
            assert!(
                pick(&linked_refused, "front", "48,58", &[])
                    .unwrap_err()
                    .message
                    .contains("must be a regular directory")
            );
            let linked_start = rd.join("linked-start");
            std::fs::create_dir_all(linked_start.join("refused")).unwrap();
            std::os::unix::fs::symlink(&start, linked_start.join("refused/start")).unwrap();
            assert!(
                pick(&linked_start, "front", "48,58", &[])
                    .unwrap_err()
                    .message
                    .contains("must be a regular directory")
            );
            // A symlinked ../pattern.json: a body pixel still answers, a garment pixel refuses it.
            let linked_round = rd.join("linked-pattern");
            let linked_sim = linked_round.join("sim");
            std::fs::create_dir_all(&linked_sim).unwrap();
            for name in [
                "body.obj",
                "garment.obj",
                "still_front.png",
                "still_back.png",
                "mesh_map.json",
            ] {
                std::fs::copy(drape.join(name), linked_sim.join(name)).unwrap();
            }
            std::fs::write(
                linked_sim.join("sim_report.json"),
                json!({"settled":true,"gating":[],"flags":[]}).to_string(),
            )
            .unwrap();
            std::os::unix::fs::symlink(&pattern, linked_round.join("pattern.json")).unwrap();
            assert_eq!(
                pick(&linked_sim, "back", "48,36", &[]).unwrap().0["hit"]["surface"],
                "body"
            );
            assert!(
                pick(&linked_sim, "front", "48,58", &[])
                    .unwrap_err()
                    .message
                    .contains("must be a regular file")
            );
        }
        // Neither layout, and --pattern on a saved round (which carries its own), are refused.
        let empty = rd.join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(
            pick(&empty, "front", "0,0", &[])
                .unwrap_err()
                .message
                .contains("neither a saved round")
        );
        assert!(
            pick(&rd.join("absent"), "front", "0,0", &[])
                .unwrap_err()
                .message
                .ends_with("absent: no such directory")
        );
        super::super::write_json(&rd.join("round.json"), &json!({"round":7})).unwrap();
        assert!(
            pick(&rd, "front", "0,0", &["--pattern", other_arg])
                .unwrap_err()
                .message
                .contains("its own pattern.json")
        );
    }
}
