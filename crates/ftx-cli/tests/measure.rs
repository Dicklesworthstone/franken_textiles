//! Command-level measurement workflow tests; all inputs are fictional/specification examples.

use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

fn file(name: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ftx-measure-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name).to_string_lossy().into_owned()
}
fn run(args: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .arg("measure")
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{:?}\nstdout {}\nstderr {}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let envelope: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(envelope["schema"], "ftx-cli/1");
    assert_eq!(envelope["command"], "measure");
    assert_eq!(envelope["exit"], code);
    assert_eq!(envelope["ok"], code == 0);
    envelope
}
fn init(path: &str) {
    run(
        &[
            "init",
            "--out",
            path,
            "--label",
            "fictional example",
            "--stature",
            "92cm",
            "--age-months",
            "30",
            "--taken-on",
            "2026-10-01",
        ],
        0,
    );
}

#[test]
fn init_preserves_optional_mass_inputs_on_the_wearer() {
    let path = file("mass.json");
    let result = run(
        &[
            "init",
            "--out",
            &path,
            "--label",
            "synthetic",
            "--stature",
            "92cm",
            "--weight-kg",
            "13.5",
            "--bmi",
            "16",
        ],
        0,
    );
    let data = &result["result"];
    assert_eq!(data["wearer"]["weight_kg"], 13.5);
    assert_eq!(data["wearer"]["bmi"], 16.0);
    assert_eq!(data["records"].as_array().unwrap().len(), 1);
    let original = std::fs::read(&path).unwrap();
    for (flag, bad) in [("--weight-kg", "0"), ("--bmi", "-1"), ("--bmi", "inf")] {
        run(
            &["init", "--out", &path, "--label", "synthetic", flag, bad],
            3,
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
}

#[test]
fn init_add_repeat_fuse_and_ready_round_trip() {
    let path = file("measurements.json");
    init(&path);
    let d = run(
        &[
            "add",
            &path,
            "--name",
            "head-girth",
            "--value",
            "49cm",
            "--value",
            "49.2cm",
            "--value",
            "48.8cm",
        ],
        0,
    );
    assert_eq!(d["result"]["records"].as_array().unwrap().len(), 4);
    assert_eq!(d["result"]["records"][1]["name"], "head");
    let fused = file("fused.json");
    let f = run(&["fuse", &path, "--no-priors", "--out", &fused], 0);
    assert_eq!(f["result"]["fused"]["head"]["value_mm"], 490.0);
    assert_eq!(f["result"]["fused"]["head"]["sigma_mm"], 5.0);
    assert_eq!(f["result"]["fused"]["head"]["sources"][0]["n_repeats"], 3);
    let written: Value = serde_json::from_slice(&std::fs::read(&fused).unwrap()).unwrap();
    assert_eq!(written, f["result"]); // File is not a CLI envelope.
    let r = run(
        &["ready", &fused, "--garment", "hat", "--as-of", "2026-10-12"],
        0,
    );
    assert_eq!(r["result"]["status"], "READY");
    let r = run(
        &[
            "ready",
            &fused,
            "--garment",
            "bodice",
            "--as-of",
            "2026-10-12",
        ],
        3,
    );
    assert_eq!(r["result"]["status"], "NOT_READY");
    assert_eq!(run(&["validate", &path], 0)["result"]["valid"], true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn reference_priors_and_garment_guidance_are_exposed() {
    let path = file("reference.json");
    let r = run(
        &[
            "reference",
            "--stature-mm",
            "920",
            "--age-months",
            "30",
            "--out",
            &path,
        ],
        0,
    );
    assert_eq!(r["result"]["records"].as_array().unwrap().len(), 35);
    let r = run(
        &[
            "ready",
            &path,
            "--garment",
            "zouave",
            "--cuff-level",
            "knee",
            "--nappies",
            "--elastic-waist",
            "--as-of",
            "2026-10-12",
        ],
        0,
    );
    assert_eq!(r["result"]["status"], "READY_REFERENCE");
    assert_eq!(r["result"]["for_real_child"].as_array().unwrap().len(), 9);
    assert_eq!(r["result"]["blocking"], json!([]));
    assert_eq!(
        run(&["catalogue"], 0)["result"].as_object().unwrap().len(),
        35
    );
    let c = run(&["catalogue", "--garment", "sirwal"], 0);
    assert_eq!(c["result"]["garment"], "full_trousers_gathered");
    assert_eq!(c["result"]["must"].as_array().unwrap().len(), 5);
    assert_eq!(c["result"]["targets_override"]["hip"], 20.0);
    assert_eq!(
        run(&["prior", "--stature-mm", "920", "--age-months", "30"], 0)["result"]["chest"]["value_mm"],
        540.0
    );
}

#[test]
fn invalid_edits_preserve_original_bytes_and_refuse_ambiguous_units() {
    let path = file("original.json");
    init(&path);
    let before = std::fs::read(&path).unwrap();
    for values in [vec!["49"], vec!["49cm", "NaNcm"]] {
        let mut args = vec!["add", path.as_str(), "--name", "head"];
        for v in &values {
            args.extend(["--value", v]);
        }
        assert!(run(&args, 3).get("refusal").is_some());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    run(
        &[
            "add",
            &path,
            "--name",
            "shoulder_slope",
            "--value",
            "18",
            "--provenance",
            "PHOTO_ESTIMATED",
        ],
        3,
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let d = run(
        &[
            "add",
            &path,
            "--name",
            "shoulder_slope",
            "--value",
            "18deg",
            "--sigma",
            "2deg",
            "--provenance",
            "PHOTO_ESTIMATED",
        ],
        0,
    );
    assert_eq!(d["result"]["records"][1]["value_deg"], 18.0);
    assert_eq!(d["result"]["records"][1]["sigma_deg"], 2.0);
    let bad = file("must-not-be-created.json");
    run(&["reference", "--stature-mm", "1800", "--out", &bad], 3);
    assert!(!PathBuf::from(bad).exists());
}

#[test]
fn nonpositive_lengths_refuse_add_fusion_and_readiness_without_publishing_evidence() {
    let path = file("original.json");
    init(&path);
    let before = std::fs::read(&path).unwrap();
    for value in ["0mm", "-49cm"] {
        let result = run(&["add", &path, "--name", "head-girth", "--value", value], 3);
        assert!(
            result["refusal"]["message"]
                .as_str()
                .unwrap()
                .contains("positive")
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    for value in [0.0, -490.0] {
        let invalid = file("invalid.json");
        let document = json!({"schema":"fabric-measurements/1",
            "wearer":{"stature_mm":920.0,"age_months":30.0},"taken_on":"2026-10-01",
            "records":[{"name":"head","value_mm":value,"sigma_mm":1.0,
                "provenance":"MEASURED_TAPE","method":"tape"}],
            "fused":{"head":{"value_mm":490.0,"sigma_mm":1.0,
                "primary_provenance":"MEASURED_TAPE","flags":[]}}});
        let original = serde_json::to_vec(&document).unwrap();
        std::fs::write(&invalid, &original).unwrap();
        assert_eq!(run(&["validate", &invalid], 3)["result"]["valid"], false);
        for command in ["fuse", "ready"] {
            let output = file("must-not-exist.json");
            let mut args = vec![command, invalid.as_str(), "--out", output.as_str()];
            if command == "ready" {
                args.extend(["--garment", "hat", "--as-of", "2026-10-12"]);
            }
            let result = run(&args, 3);
            assert!(result.get("refusal").is_some());
            assert!(result.get("result").is_none());
            assert!(!PathBuf::from(&output).exists());
            assert_eq!(std::fs::read(&invalid).unwrap(), original);
        }
        run(&["add", &invalid, "--name", "head", "--value", "49cm"], 3);
        assert_eq!(std::fs::read(&invalid).unwrap(), original);
    }
}

#[test]
fn demo_measurements_cannot_clear_another_wearers_blocking_items() {
    let demo = file("chart.json");
    let wearer = file("wearer.json");
    let empty = file("empty.json");
    run(
        &[
            "reference",
            "--stature-mm",
            "920",
            "--age-months",
            "30",
            "--out",
            &demo,
        ],
        0,
    );
    init(&wearer);
    let gate = run(
        &[
            "ready",
            &wearer,
            "--garment",
            "bodice",
            "--as-of",
            "2026-10-13",
        ],
        3,
    );
    assert!(
        gate["result"]["blocking"]
            .as_array()
            .unwrap()
            .contains(&json!("chest"))
    );
    for (first, second) in [(&demo, &wearer), (&wearer, &demo)] {
        for command in ["fuse", "ready"] {
            let out = file("mixed.json");
            let mut args = vec![command, first.as_str(), second.as_str(), "--out", &out];
            if command == "ready" {
                args.extend(["--garment", "bodice"]);
            }
            assert!(
                run(&args, 3)["refusal"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("reference")
            );
            assert!(!std::path::Path::new(&out).exists());
        }
    }
    let mut anonymous = json!({"schema":"fabric-measurements/1","wearer":{},"records":[]});
    std::fs::write(&empty, anonymous.to_string()).unwrap();
    assert_eq!(
        run(&["ready", &empty, &demo, "--garment", "bodice"], 0)["result"]["status"],
        "READY_REFERENCE"
    );
    anonymous["records"] = serde_json::from_slice::<Value>(&std::fs::read(&wearer).unwrap())
        .unwrap()["records"]
        .clone();
    std::fs::write(&empty, anonymous.to_string()).unwrap();
    assert!(run(&["fuse", &empty, &demo], 3)["refusal"].is_object());
}

#[test]
fn merging_files_and_clearing_stale_cache_keeps_original_evidence() {
    let first = file("first.json");
    let second = file("second.json");
    std::fs::write(&first,serde_json::to_vec(&json!({"schema":"fabric-measurements/1","wearer":{"label":null},"taken_on":null,"records":[],"fused":{},"photo":{"obsolete":true}})).unwrap()).unwrap();
    init(&second);
    run(&["add", &second, "--name", "head", "--value", "49cm"], 0);
    let original = std::fs::read(&second).unwrap();
    let r = run(&["fuse", &first, &second, "--no-priors"], 0);
    assert_eq!(r["result"]["wearer"]["stature_mm"], 920.0);
    assert_eq!(r["result"]["taken_on"], "2026-10-01");
    assert!(r["result"].get("photo").is_none());
    assert_eq!(std::fs::read(&second).unwrap(), original);
    run(&["fuse", &second, "--out", &second], 0);
    let r = run(&["add", &second, "--name", "head", "--value", "49.1cm"], 0);
    assert_eq!(r["result"]["fused"], json!({}));
    assert!(r["result"].get("fusion").is_none());
    assert_eq!(r["result"]["records"].as_array().unwrap().len(), 3);
    // Either file may ask for no chart values; merging must not lose that.
    let mut own: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&second).unwrap()).unwrap();
    own["chart_priors"] = json!(false);
    std::fs::write(&second, own.to_string()).unwrap();
    let r = run(&["fuse", &first, &second], 0);
    assert_eq!(r["result"]["chart_priors"], false);
    assert!(r["result"]["fused"].get("chest").is_none());
}

#[test]
fn malformed_arguments_and_documents_have_non_success_json_envelopes() {
    for args in [
        vec!["prior", "--stature-mm"],
        vec!["prior", "--stature-mm", "NaN"],
        vec!["catalogue", "--garmnet", "bodice"],
        vec!["fuse"],
        vec!["init", "--label", "example", "--out", "--nappies"],
    ] {
        assert!(run(&args, 3).get("refusal").is_some());
    }
    let path = file("invalid.json");
    std::fs::write(&path, b"{}").unwrap();
    let r = run(&["validate", &path], 3);
    assert_eq!(r["result"]["valid"], false);
    assert!(!r["result"]["errors"].as_array().unwrap().is_empty());
}
