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
}
