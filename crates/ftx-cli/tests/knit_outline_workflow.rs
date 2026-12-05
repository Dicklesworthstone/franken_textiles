//! Public CLI outline drafting, coordinate orientation and refusal-before-publication.

use std::fs;
use std::path::Path;
use std::process::Command;

use ftx_pattern::knit::KnitDoc;
use serde_json::{Value, json};

#[test]
fn json_and_svg_path_draft_the_same_panel_and_overlay() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("ftx-outline-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let input = root.join("request.json");
    let path = root.join("front.path");
    let mut request = json!({
        "machine": "hand-knit",
        "gauge": {"wales_per_100mm":20,"courses_per_100mm":25,"needle_pitch_mm":4,
                  "yarn_tex":180,"relaxed_after_wash":true},
        "panel": {"name":"example","wearer_age_class":"adult","yarn_id":"example-yarn",
                  "carrier_id":"1","rib_hem_courses":0,"cam_setting":7,
                  "outline_mm":[[10,20],[50,20],[60,68],[0,68]]}
    });
    fs::write(&input, serde_json::to_vec(&request).unwrap()).unwrap();
    fs::write(&path, "m1e1-20h40l10-48H0z").unwrap();
    let invoke = |out: &Path, svg: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ftx"));
        cmd.args(["knit", "outline"]).arg(&input);
        if svg {
            cmd.arg("--svg-path").arg(&path);
        }
        cmd.arg("--out").arg(out).arg("--json").output().unwrap()
    };
    let native = root.join("native");
    let alternate = root.join("alternate");
    let run = invoke(&native, false);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let envelope: Value = serde_json::from_slice(&run.stdout).unwrap();
    let pattern: KnitDoc =
        serde_json::from_slice(&fs::read(native.join("pattern.knit.json")).unwrap()).unwrap();
    assert_eq!(
        envelope["result"]["doc_sha256"],
        pattern.canonical_sha256().unwrap()
    );
    assert_eq!(envelope["result"]["hardware_execution_authorized"], false);
    let report: Value =
        serde_json::from_slice(&fs::read(native.join("fidelity.json")).unwrap()).unwrap();
    assert_eq!(report["formed_courses"], 12);
    let svg = fs::read_to_string(native.join("overlay.svg")).unwrap();
    assert!(svg.contains(&format!("data-worst-course=\"{}\"", report["worst_course"])));
    assert!(svg.contains("10,-20 50,-20 60,-68 0,-68"));
    assert!(!invoke(&native, false).status.success());
    assert!(
        !invoke(&alternate, true).status.success(),
        "ambiguous geometry"
    );
    assert!(!alternate.exists());

    request["panel"]
        .as_object_mut()
        .unwrap()
        .remove("outline_mm");
    fs::write(&input, serde_json::to_vec(&request).unwrap()).unwrap();
    let run = invoke(&alternate, true);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    for name in ["pattern.knit.json", "fidelity.json", "overlay.svg"] {
        assert_eq!(
            fs::read(native.join(name)).unwrap(),
            fs::read(alternate.join(name)).unwrap()
        );
    }

    let refused = root.join("refused");
    for bad in [
        "M0,0H50V60",
        "M0,0H50V60ZM1,2Z",
        "M0,,0H50V60Z",
        "M0 0A2 3 0 0 1 4 5Z",
        "M0 0C1 2 3 4Z",
        "M0 0C0 1e8 1e8 1e8 1e8 0Z",
    ] {
        fs::write(&path, bad).unwrap();
        assert!(!invoke(&refused, true).status.success(), "{bad}");
        assert!(!refused.exists());
    }
}

#[test]
fn curved_bodice_drafts_a_neckline_and_reviewable_overlay() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("ftx-curved-outline-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let input = root.join("request.json");
    let path = root.join("bodice.path");
    let out = root.join("round");
    let request = json!({
        "machine": "hand-knit",
        "gauge": {"wales_per_100mm":20,"courses_per_100mm":25,"needle_pitch_mm":4,
                  "yarn_tex":180,"relaxed_after_wash":true},
        "panel": {"name":"curved-bodice","wearer_age_class":"adult","yarn_id":"synthetic-yarn",
                  "carrier_id":"1","rib_hem_courses":0,"cam_setting":7}
    });
    fs::write(&input, serde_json::to_vec(&request).unwrap()).unwrap();
    fs::write(&path, "M-100 0H100V-160Q70 -175 70 -220V-240H45Q45 -190 0 -190Q-45 -190 -45 -240H-70V-220Q-70 -175 -100 -160Z").unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .args(["knit", "outline"])
        .arg(&input)
        .arg("--svg-path")
        .arg(&path)
        .arg("--out")
        .arg(&out)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let envelope: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(envelope["result"]["svg_flattening_max_error_mm"], 0.1);
    let doc: KnitDoc =
        serde_json::from_slice(&fs::read(out.join("pattern.knit.json")).unwrap()).unwrap();
    assert_eq!(
        envelope["result"]["doc_sha256"],
        doc.canonical_sha256().unwrap()
    );
    let fidelity: Value =
        serde_json::from_slice(&fs::read(out.join("fidelity.json")).unwrap()).unwrap();
    assert_eq!(fidelity["formed_courses"], 60);
    assert!(fidelity["held_loops"].as_u64().unwrap() > 0);
    assert!(fidelity["max_edge_error_mm"].as_f64().unwrap() < 10.0);
    assert!(
        fidelity["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["target_mm"].as_array().unwrap().len() == 2)
    );
    let svg = fs::read_to_string(out.join("overlay.svg")).unwrap();
    assert!(svg.contains("id=\"target\"") && svg.contains("data-worst-course="));
    assert!(svg.contains("-100,0 100,0 100,-160"));

    let verification = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .args(["knit", "verify"])
        .arg(out.join("pattern.knit.json"))
        .args(["--machine", "hand-knit", "--strict-knitout", "--json"])
        .output()
        .unwrap();
    assert!(
        verification.status.success(),
        "{}",
        String::from_utf8_lossy(&verification.stdout)
    );
    let verified: Value = serde_json::from_slice(&verification.stdout).unwrap();
    assert_eq!(verified["result"]["verified"], true);
    assert_eq!(verified["result"]["strict_knitout"], true);
    assert_eq!(verified["result"]["hardware_execution_authorized"], false);

    // Top-level `"svg_path"` in REQUEST.json replays the exact same curved panel as both
    // `--svg-path` and the portable `ftx_wasm::knit_outline::knit_outline_json` API.
    let mut inline_request = request;
    inline_request["svg_path"] = json!(
        "M-100 0H100V-160Q70 -175 70 -220V-240H45Q45 -190 0 -190Q-45 -190 -45 -240H-70V-220Q-70 -175 -100 -160Z"
    );
    let portable: Value = serde_json::from_str(
        &ftx_wasm::knit_outline::knit_outline_json(&inline_request.to_string()).unwrap(),
    )
    .unwrap();
    let inline_input = root.join("inline_request.json");
    fs::write(&inline_input, serde_json::to_vec(&inline_request).unwrap()).unwrap();
    let inline_out = root.join("round-inline");
    let inline_run = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .args(["knit", "outline"])
        .arg(&inline_input)
        .arg("--out")
        .arg(&inline_out)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        inline_run.status.success(),
        "{}",
        String::from_utf8_lossy(&inline_run.stdout)
    );
    let inline_env: Value = serde_json::from_slice(&inline_run.stdout).unwrap();
    assert_eq!(inline_env["result"]["svg_flattening_max_error_mm"], 0.1);
    assert_eq!(inline_env["result"]["doc_sha256"], portable["doc_sha256"]);
    for name in ["pattern.knit.json", "fidelity.json", "overlay.svg"] {
        assert_eq!(
            fs::read(out.join(name)).unwrap(),
            fs::read(inline_out.join(name)).unwrap(),
            "{name} should match --svg-path byte-for-byte"
        );
    }

    // Supplying both JSON `svg_path` and `--svg-path` refuses without creating `--out`.
    let dual_out = root.join("round-dual");
    let dual_run = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .args(["knit", "outline"])
        .arg(&inline_input)
        .arg("--svg-path")
        .arg(&path)
        .arg("--out")
        .arg(&dual_out)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!dual_run.status.success());
    assert!(!dual_out.exists());
    let dual_env: Value = serde_json::from_slice(&dual_run.stdout).unwrap();
    assert!(
        dual_env["refusal"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("supply geometry once")
    );
}

#[test]
fn native_textures_replay_portable_graphs_reports_and_machine_checks() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "ftx-outline-texture-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let input = root.join("request.json");
    let base = json!({
        "machine":"hand-knit",
        "gauge":{"wales_per_100mm":22,"courses_per_100mm":30,"needle_pitch_mm":4,
                 "yarn_tex":200,"relaxed_after_wash":false},
        "panel":{"name":"synthetic-painted-panel","wearer_age_class":"child3_to14",
                 "yarn_id":"synthetic-yarn","carrier_id":"1","rib_hem_courses":2,
                 "cam_setting":7,"outline_mm":[[-50,20],[50,20],[50,100],[-50,100]]}
    });
    let motif = json!({"kind":"stranded_fair_isle","secondary_carrier":"6",
        "secondary_yarn_id":"synthetic-contrast","motif_rows":["#.......","#......."],
        "tile_wales":true,"tile_courses":true,"trap_long_floats":true});
    let mut cases = vec![("plain", base.clone())];
    for (name, texture) in [
        ("seed", json!({"kind":"seed"})),
        (
            "stripes",
            json!({"kind":"horizontal_stripes","secondary_carrier":"6",
            "secondary_yarn_id":"synthetic-contrast","primary_courses":2,"secondary_courses":2}),
        ),
        ("fair-isle", motif.clone()),
    ] {
        let mut request = base.clone();
        request["texture"] = texture;
        if name == "stripes" {
            request["texture_zone"] = json!({"start_course":3,"end_course":10});
        }
        cases.push((name, request));
    }
    let mut shoulders = base.clone();
    shoulders["panel"]["outline_mm"] = json!([
        [-50, 0],
        [50, 0],
        [50, 100],
        [15, 100],
        [15, 60],
        [-15, 60],
        [-15, 100],
        [-50, 100]
    ]);
    shoulders["texture"] = motif;
    cases.push(("shoulders", shoulders));

    for (name, request) in cases {
        let portable: Value = serde_json::from_str(
            &ftx_wasm::knit_outline::knit_outline_json(&request.to_string()).unwrap(),
        )
        .unwrap();
        fs::write(&input, serde_json::to_vec(&request).unwrap()).unwrap();
        let out = root.join(name);
        let run = Command::new(env!("CARGO_BIN_EXE_ftx"))
            .args(["knit", "outline"])
            .arg(&input)
            .arg("--out")
            .arg(&out)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&run.stdout)
        );
        let native: Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(
            native["result"]["doc_sha256"], portable["doc_sha256"],
            "{name}"
        );
        assert_eq!(
            native["result"]["texture_report"], portable["texture_report"],
            "{name}"
        );
        assert_eq!(
            fs::read_to_string(out.join("pattern.knit.json")).unwrap(),
            portable["pattern_json"].as_str().unwrap(),
            "{name}"
        );
        let fidelity: Value =
            serde_json::from_slice(&fs::read(out.join("fidelity.json")).unwrap()).unwrap();
        assert_eq!(fidelity, portable["fidelity"], "{name}");
        if name == "plain" {
            assert!(!out.join("texture_report.json").exists());
            assert_eq!(native["result"]["files"].as_array().unwrap().len(), 3);
            let svg = fs::read_to_string(out.join("overlay.svg")).unwrap();
            assert!(
                !svg.contains("#235c73"),
                "{name} overlay must omit contrast tint"
            );
        } else {
            let report: Value =
                serde_json::from_slice(&fs::read(out.join("texture_report.json")).unwrap())
                    .unwrap();
            assert_eq!(report, portable["texture_report"], "{name}");
            assert!(report["modified_stitches"].as_u64().unwrap() > 0);
            assert_eq!(native["result"]["files"].as_array().unwrap().len(), 4);
            let svg = fs::read_to_string(out.join("overlay.svg")).unwrap();
            if matches!(name, "stripes" | "fair-isle" | "shoulders") {
                assert!(
                    svg.contains(r##"fill="#235c73""##),
                    "{name} colourwork overlay.svg must draw contrast stitch cells"
                );
            } else {
                assert!(
                    !svg.contains("#235c73"),
                    "{name} single-yarn texture overlay must omit contrast tint"
                );
            }
        }
        let verified = Command::new(env!("CARGO_BIN_EXE_ftx"))
            .args(["knit", "verify"])
            .arg(out.join("pattern.knit.json"))
            .args(["--machine", "hand-knit", "--strict-knitout", "--json"])
            .output()
            .unwrap();
        assert!(
            verified.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&verified.stdout)
        );
        let verified: Value = serde_json::from_slice(&verified.stdout).unwrap();
        assert_eq!(verified["result"]["verified"], true);
        assert_eq!(verified["result"]["hardware_execution_authorized"], false);

        if name == "fair-isle" {
            let mut svg_request = request;
            svg_request["panel"]
                .as_object_mut()
                .unwrap()
                .remove("outline_mm");
            fs::write(&input, serde_json::to_vec(&svg_request).unwrap()).unwrap();
            let path = root.join("rectangle.path");
            fs::write(&path, "M-50 -20H50V-100H-50Z").unwrap();
            let svg_out = root.join("textured-svg");
            let run = Command::new(env!("CARGO_BIN_EXE_ftx"))
                .args(["knit", "outline"])
                .arg(&input)
                .arg("--svg-path")
                .arg(&path)
                .arg("--out")
                .arg(&svg_out)
                .arg("--json")
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stdout)
            );
            for name in [
                "pattern.knit.json",
                "fidelity.json",
                "overlay.svg",
                "texture_report.json",
            ] {
                assert_eq!(
                    fs::read(out.join(name)).unwrap(),
                    fs::read(svg_out.join(name)).unwrap()
                );
            }
        }
    }
}

#[test]
fn invalid_texture_requests_never_publish_and_float_warnings_remain_export_gates() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "ftx-outline-refusal-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let input = root.join("request.json");
    let mut request = json!({
        "machine":"hand-knit",
        "gauge":{"wales_per_100mm":22,"courses_per_100mm":30,"needle_pitch_mm":4,
                 "yarn_tex":200,"relaxed_after_wash":false},
        "panel":{"name":"synthetic-float-panel","wearer_age_class":"child3_to14",
                 "yarn_id":"synthetic-yarn","carrier_id":"1","rib_hem_courses":2,
                 "cam_setting":7,"outline_mm":[[-50,0],[50,0],[50,80],[-50,80]]},
        "texture":{"kind":"stranded_fair_isle","secondary_carrier":"6",
                   "secondary_yarn_id":"synthetic-contrast","motif_rows":["#.......","#......."],
                   "tile_wales":true,"tile_courses":true,"trap_long_floats":false}
    });
    let invoke = |request: &Value, out: &Path| {
        fs::write(&input, serde_json::to_vec(request).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_ftx"))
            .args(["knit", "outline"])
            .arg(&input)
            .arg("--out")
            .arg(out)
            .arg("--json")
            .output()
            .unwrap()
    };
    let out = root.join("reviewable");
    let run = invoke(&request, &out);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let report: Value =
        serde_json::from_slice(&fs::read(out.join("texture_report.json")).unwrap()).unwrap();
    assert!(!report["float_warnings"].as_array().unwrap().is_empty());
    let verified = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .args(["knit", "verify"])
        .arg(out.join("pattern.knit.json"))
        .args(["--machine", "hand-knit", "--strict-knitout", "--json"])
        .output()
        .unwrap();
    assert!(!verified.status.success());
    assert!(String::from_utf8_lossy(&verified.stdout).contains("float"));

    let mut invalid = Vec::new();
    let mut orphan = request.clone();
    orphan.as_object_mut().unwrap().remove("texture");
    orphan["texture_zone"] = json!({"start_course":3});
    invalid.push(orphan);
    let mut reverse = request.clone();
    reverse["texture_zone"] = json!({"start_course":12,"end_course":3});
    invalid.push(reverse);
    let mut duplicate_carrier = request.clone();
    duplicate_carrier["texture"]["secondary_carrier"] = json!("1");
    invalid.push(duplicate_carrier);
    let mut both_geom = request.clone();
    both_geom["svg_path"] = json!("M-50 0H50V-80H-50Z");
    invalid.push(both_geom);
    let mut bad_svg_type = request.clone();
    bad_svg_type["panel"]
        .as_object_mut()
        .unwrap()
        .remove("outline_mm");
    bad_svg_type["svg_path"] = json!(42);
    invalid.push(bad_svg_type);
    request["texture"]["motif_rows"] = json!(["#..", "#"]);
    invalid.push(request);
    for (i, request) in invalid.into_iter().enumerate() {
        let portable = ftx_wasm::knit_outline::knit_outline_json(&request.to_string()).unwrap_err();
        let out = root.join(format!("refused-{i}"));
        let native = invoke(&request, &out);
        assert!(!native.status.success());
        let response: Value = serde_json::from_slice(&native.stdout).unwrap();
        assert_eq!(response["refusal"]["message"], portable.message);
        assert!(!out.exists());
    }
}
