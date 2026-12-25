//! `ftx draft` on the real binary, then the rest of a round's flat half: each program at 92 cm drafts the
//! oracle's pattern and fit spec, validates CONVERGED, and exports files that pass every acceptance check.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

fn workspace() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ftx-draft-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    dir
}

fn programs() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/oracle/draft/programs.json");
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

fn run(dir: &Path, args: &[&str], exit: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["exit"], exit);
    envelope
}

/// Equal, numbers within 1e-9.
fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 1e-9
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| close(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| close(p, q)))
        }
        _ => a == b,
    }
}

#[test]
fn drafts_validate_and_export_like_the_reference() {
    let fx = programs();
    for program in ["zouave_bolero", "zouave_trousers", "fez"] {
        let case = fx["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == format!("{program}-920"))
            .unwrap();
        let dir = workspace();
        std::fs::write(
            dir.join("m.json"),
            serde_json::to_vec(&case["input"]["measurements"]).unwrap(),
        )
        .unwrap();
        let r = run(
            &dir,
            &["draft", program, "--measurements", "m.json", "--out", "d"],
            0,
        );
        assert_eq!(r["result"]["structure_errors"], serde_json::json!([]));
        for (file, key) in [
            ("d/pattern.json", "pattern"),
            ("d/fit_spec.json", "fit_spec"),
        ] {
            let got: Value =
                serde_json::from_slice(&std::fs::read(dir.join(file)).unwrap()).unwrap();
            assert!(
                close(&got, &case["output"][key]),
                "{program}: {file} differs from the oracle's"
            );
        }
        let v = run(
            &dir,
            &[
                "validate",
                "d/pattern.json",
                "--measurements",
                "m.json",
                "--fit",
                "d/fit_spec.json",
            ],
            0,
        );
        assert_eq!(v["result"]["status"], "CONVERGED", "{program}");
        // no fit spec, no ease checked: refused (the reference requires --fit), pointing at the draft's
        let unfit = run(
            &dir,
            &["validate", "d/pattern.json", "--measurements", "m.json"],
            3,
        );
        assert_eq!(
            unfit["refusal"]["message"],
            "--fit is required: without a fit spec no ease is checked"
        );
        assert_eq!(
            unfit["refusal"]["repairs"][0],
            "the fit spec ftx draft wrote beside the pattern: --fit d/fit_spec.json"
        );
        let e = run(
            &dir,
            &[
                "export",
                "all",
                "d/pattern.json",
                "--out",
                "d/exports",
                "--created",
                "2026-10-11T12:00",
            ],
            0,
        );
        assert_eq!(e["result"]["checks"]["status"], "PASS", "{program}");
    }
}

#[test]
fn source_fabric_drafts_and_flat_exports_do_not_require_unused_mechanics() {
    let dir = workspace();
    let fx = programs();
    let case = fx["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "zouave_bolero-920")
        .unwrap();
    std::fs::write(
        dir.join("m.json"),
        serde_json::to_vec(&case["input"]["measurements"]).unwrap(),
    )
    .unwrap();
    let fabric = r#"{"material_id":"fs_il019_natural"}"#;
    std::fs::write(dir.join("fabric.json"), fabric).unwrap();
    run(
        &dir,
        &[
            "draft",
            "zouave_bolero",
            "--measurements",
            "m.json",
            "--out",
            "baseline",
        ],
        0,
    );
    let baseline: Value =
        serde_json::from_slice(&std::fs::read(dir.join("baseline/pattern.json")).unwrap()).unwrap();
    for (destination, directory) in [("--out", "flat"), ("--ws", "workspace")] {
        let result = run(
            &dir,
            &[
                "draft",
                "zouave_bolero",
                "--measurements",
                "m.json",
                "--fabric",
                "fabric.json",
                destination,
                directory,
            ],
            0,
        );
        let pattern_path = result["result"]["pattern"].as_str().unwrap();
        let pattern: Value =
            serde_json::from_slice(&std::fs::read(dir.join(pattern_path)).unwrap()).unwrap();
        assert_eq!(pattern["pieces"], baseline["pieces"]);
        assert_eq!(pattern["seams"], baseline["seams"]);
        let record = ftx_pattern::textile_import::resolve_fabric(&pattern["fabric"])
            .unwrap()
            .unwrap();
        assert!(record.mechanics().is_err());
        assert_eq!(
            pattern["fabric"]["material"]["expected_sha256"],
            record.sha256()
        );
        let parent = dir.join(pattern_path).parent().unwrap().to_owned();
        assert_eq!(
            std::fs::read(parent.join("fabric.source.json")).unwrap(),
            fabric.as_bytes()
        );
    }
    let exported = run(
        &dir,
        &[
            "export",
            "all",
            "flat/pattern.json",
            "--out",
            "exports",
            "--created",
            "2026-10-11T12:00",
        ],
        0,
    );
    assert_eq!(exported["result"]["checks"]["status"], "PASS");
    // The source freeze remains strict even though it does not require unrelated capabilities.
    std::fs::write(
        dir.join("invalid.json"),
        r#"{"material":{"id":"fs_il019_natural","expected_sha256":"stale"}}"#,
    )
    .unwrap();
    let refused = run(
        &dir,
        &[
            "draft",
            "zouave_bolero",
            "--measurements",
            "m.json",
            "--fabric",
            "invalid.json",
            "--out",
            "refused",
        ],
        3,
    );
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("expected_sha256")
    );
    assert!(!dir.join("refused").exists());
}

#[test]
fn unknown_programs_and_style_keys_are_refused() {
    let dir = workspace();
    let fx = programs();
    std::fs::write(
        dir.join("m.json"),
        serde_json::to_vec(&fx["cases"][0]["input"]["measurements"]).unwrap(),
    )
    .unwrap();
    let r = run(
        &dir,
        &["draft", "fedora", "--measurements", "m.json", "--out", "d"],
        3,
    );
    assert_eq!(r["refusal"]["code"], "unknown_parameter");
    std::fs::write(dir.join("s.json"), r#"{"chest_eas": 100}"#).unwrap();
    let r = run(
        &dir,
        &[
            "draft",
            "zouave_bolero",
            "--measurements",
            "m.json",
            "--style",
            "s.json",
            "--out",
            "d",
        ],
        3,
    );
    assert!(
        r["refusal"]["message"]
            .as_str()
            .unwrap()
            .starts_with("unknown style key(s) ['chest_eas']")
    );
    assert!(!dir.join("d").exists(), "a refused draft writes nothing");
}

#[test]
fn standalone_drafting_recomputes_record_evidence_like_workspace_drafting() {
    let dir = workspace();
    let fixtures = programs();
    let case = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "zouave_bolero-920")
        .unwrap();
    let mut input = case["input"]["measurements"].clone();
    input["fused"]["stature"]["value_mm"] = serde_json::json!(9999);
    input["fused"]["chest"]["value_mm"] = serde_json::json!(1111);
    let bytes = serde_json::to_vec(&input).unwrap();
    std::fs::write(dir.join("stale.json"), &bytes).unwrap();
    run(
        &dir,
        &[
            "draft",
            "zouave_bolero",
            "--measurements",
            "stale.json",
            "--out",
            "fresh",
        ],
        0,
    );
    run(
        &dir,
        &[
            "draft",
            "zouave_bolero",
            "--measurements",
            "stale.json",
            "--ws",
            "ws",
            "--as-of",
            "2026-10-24",
        ],
        0,
    );
    for (name, key) in [("pattern.json", "pattern"), ("fit_spec.json", "fit_spec")] {
        let standalone: Value =
            serde_json::from_slice(&std::fs::read(dir.join("fresh").join(name)).unwrap()).unwrap();
        let saved: Value =
            serde_json::from_slice(&std::fs::read(dir.join("ws/rounds/000").join(name)).unwrap())
                .unwrap();
        assert_eq!(
            standalone, saved,
            "{name}: standalone and workspace used different evidence"
        );
        assert!(
            close(&standalone, &case["output"][key]),
            "{name}: poisoned cache changed the draft"
        );
    }
    assert_eq!(std::fs::read(dir.join("stale.json")).unwrap(), bytes);
}

#[test]
fn valid_cache_cannot_hide_invalid_records_before_standalone_publication() {
    let dir = workspace();
    let fixtures = programs();
    let case = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["input"]["program"] == "zouave_bolero")
        .unwrap();
    let mut input = case["input"]["measurements"].clone();
    input["records"][0]["sigma_mm"] = serde_json::json!(-1);
    let bytes = serde_json::to_vec(&input).unwrap();
    std::fs::write(dir.join("invalid.json"), &bytes).unwrap();
    let refused = run(
        &dir,
        &[
            "draft",
            "zouave_bolero",
            "--measurements",
            "invalid.json",
            "--out",
            "invalid",
        ],
        3,
    );
    assert!(refused["refusal"].is_object());
    assert!(!dir.join("invalid").exists());
    std::fs::write(
        dir.join("pattern.json"),
        serde_json::to_vec(&case["output"]["pattern"]).unwrap(),
    )
    .unwrap();
    for args in [
        vec!["body", "--pose", "rest"],
        vec!["drape", "pattern.json"],
    ] {
        let out = format!("invalid-{}", args[0]);
        let mut args = args;
        args.extend([
            "--measurements",
            "invalid.json",
            "--model",
            "must-not-open.ftxbody",
            "--out",
            &out,
        ]);
        let refused = run(&dir, &args, 3);
        assert_eq!(refused["refusal"]["code"], "invalid_document", "{refused}");
        assert!(
            refused["refusal"]["message"]
                .as_str()
                .unwrap()
                .contains("sigma"),
            "the invalid record must be checked before opening a model: {refused}"
        );
        assert!(
            !dir.join(out).exists(),
            "invalid records cannot publish a body/drape"
        );
    }
    assert_eq!(std::fs::read(dir.join("invalid.json")).unwrap(), bytes);
}

#[test]
fn validate_refuses_invalid_records_and_recomputes_stale_fused_cache() {
    let dir = workspace();
    let fixtures = programs();
    let case = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["input"]["program"] == "zouave_bolero")
        .unwrap();
    let pattern_bytes = serde_json::to_vec(&case["output"]["pattern"]).unwrap();
    let fit_bytes = serde_json::to_vec(&case["output"]["fit_spec"]).unwrap();
    std::fs::write(dir.join("pattern.json"), &pattern_bytes).unwrap();
    std::fs::write(dir.join("fit.json"), &fit_bytes).unwrap();
    std::fs::write(
        dir.join("fresh.json"),
        serde_json::to_vec(&case["input"]["measurements"]).unwrap(),
    )
    .unwrap();
    let expected = run(
        &dir,
        &[
            "validate",
            "pattern.json",
            "--measurements",
            "fresh.json",
            "--fit",
            "fit.json",
        ],
        0,
    );

    // Poisoning the cached `fused` block while `records` remain valid must be ignored.
    let mut stale = case["input"]["measurements"].clone();
    stale["fused"]["chest"]["value_mm"] = serde_json::json!(9999.0);
    let stale_bytes = serde_json::to_vec(&stale).unwrap();
    std::fs::write(dir.join("stale.json"), &stale_bytes).unwrap();
    let recomputed = run(
        &dir,
        &[
            "validate",
            "pattern.json",
            "--measurements",
            "stale.json",
            "--fit",
            "fit.json",
        ],
        0,
    );
    assert_eq!(recomputed["result"], expected["result"]);
    assert_eq!(std::fs::read(dir.join("stale.json")).unwrap(), stale_bytes);

    // Invalid `records` cannot be hidden behind an intact `fused` cache.
    let mut invalid = case["input"]["measurements"].clone();
    invalid["records"][0]["sigma_mm"] = serde_json::json!(-1);
    std::fs::write(
        dir.join("invalid.json"),
        serde_json::to_vec(&invalid).unwrap(),
    )
    .unwrap();
    let refused = run(
        &dir,
        &[
            "validate",
            "pattern.json",
            "--measurements",
            "invalid.json",
            "--fit",
            "fit.json",
        ],
        3,
    );
    assert_eq!(refused["refusal"]["code"], "invalid_document", "{refused}");
    assert!(
        refused["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("sigma"),
        "{refused}"
    );

    // Explicit fused-only inputs (no `records` key) retain their supplied targets.
    let mut fused_only = case["input"]["measurements"].clone();
    fused_only.as_object_mut().unwrap().remove("records");
    std::fs::write(
        dir.join("fused-only.json"),
        serde_json::to_vec(&fused_only).unwrap(),
    )
    .unwrap();
    let direct = run(
        &dir,
        &[
            "validate",
            "pattern.json",
            "--measurements",
            "fused-only.json",
            "--fit",
            "fit.json",
        ],
        0,
    );
    assert_eq!(direct["result"], expected["result"]);
}

#[test]
fn validate_out_writes_raw_report_for_preview_and_refuses_bad_outputs() {
    let dir = workspace();
    let fixtures = programs();
    let case = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "zouave_bolero-920")
        .unwrap();
    std::fs::write(
        dir.join("pattern.json"),
        serde_json::to_vec(&case["output"]["pattern"]).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.join("fit.json"),
        serde_json::to_vec(&case["output"]["fit_spec"]).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.join("m.json"),
        serde_json::to_vec(&case["input"]["measurements"]).unwrap(),
    )
    .unwrap();

    // Missing --fit must not create --out or its parent directory.
    let refused = run(
        &dir,
        &[
            "validate",
            "pattern.json",
            "--measurements",
            "m.json",
            "--out",
            "never/validation.json",
        ],
        3,
    );
    assert!(refused["refusal"].is_object());
    assert!(!dir.join("never").exists());

    // CONVERGED (exit 0) writes raw report JSON directly usable by `ftx preview --validation`.
    let ok = run(
        &dir,
        &[
            "validate",
            "pattern.json",
            "--measurements",
            "m.json",
            "--fit",
            "fit.json",
            "--out",
            "reports/validation.json",
        ],
        0,
    );
    let saved_text = std::fs::read_to_string(dir.join("reports/validation.json")).unwrap();
    assert!(saved_text.ends_with('\n'));
    let saved: Value = serde_json::from_str(&saved_text).unwrap();
    assert_eq!(saved, ok["result"]);
    assert_eq!(saved["status"], "CONVERGED");

    // Mutate one seam via `ftx alter` so validation is NOT_CONVERGED (exit 2), write raw report,
    // and feed it straight into `ftx preview --validation`.
    run(
        &dir,
        &[
            "alter",
            "move",
            "pattern.json",
            "--piece",
            "front",
            "--vertex",
            "side_hem",
            "--dy",
            "-20",
            "--out",
            "damaged.json",
        ],
        0,
    );
    let fail = run(
        &dir,
        &[
            "validate",
            "damaged.json",
            "--measurements",
            "m.json",
            "--fit",
            "fit.json",
            "--out",
            "reports/validation.json",
        ],
        2,
    );
    let fail_saved: Value =
        serde_json::from_slice(&std::fs::read(dir.join("reports/validation.json")).unwrap())
            .unwrap();
    assert_eq!(fail_saved, fail["result"]);
    assert_eq!(fail_saved["status"], "NOT_CONVERGED");
    run(
        &dir,
        &[
            "preview",
            "damaged.json",
            "--validation",
            "reports/validation.json",
            "--out",
            "damaged.png",
        ],
        0,
    );
    assert!(dir.join("damaged.png").is_file());
}

/// `ftx materials list --json | head`: the reader leaves before the list (far more than a pipe holds) is written.
#[test]
fn a_reader_that_stops_early_is_not_a_crash() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .args(["materials", "list", "--json"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
}
