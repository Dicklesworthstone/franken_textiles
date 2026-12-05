//! Saved-round visual reviews exercise the real CLI, not a synthetic report-writing harness.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use ftx_pattern::alter;
use serde_json::{Value, json};

fn setup(kind: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ftx-review-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    let cases: Value = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/oracle/draft/programs.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let c = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == format!("{kind}-920"))
        .unwrap();
    save(&dir, "pattern.json", &c["output"]["pattern"]);
    save(&dir, "fit.json", &c["output"]["fit_spec"]);
    save(&dir, "measurements.json", &c["input"]["measurements"]);
    dir
}

fn save(dir: &Path, file: &str, value: &Value) {
    std::fs::write(dir.join(file), serde_json::to_vec(value).unwrap()).unwrap();
}

fn read(dir: &Path, file: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(file)).unwrap()).unwrap()
}

fn text(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

/// Pixels of the flat preview PNG in the failing-seam red, (220, 30, 30).
fn red_pixels(dir: &Path, file: &str) -> usize {
    let img = ftx_trace::raster::load_png(&std::fs::read(dir.join(file)).unwrap()).unwrap();
    img.data
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| **p == [30, 30, 220])
        .count()
}

fn run(dir: &Path, options: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ftx"))
        .current_dir(dir)
        .args([
            "round",
            "ws",
            "--pattern",
            "pattern.json",
            "--fit",
            "fit.json",
            "--measurements",
            "measurements.json",
            "--as-of",
            "2026-10-13",
            "--json",
        ])
        .args(options)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn completed_export_round_has_portable_previews_and_downloadable_files() {
    let dir = setup("fez");
    let r = run(
        &dir,
        &["--export", "--note", "<script>alert(1)</script>"],
        0,
    );
    let html = text(&dir, "ws/report.html");
    assert!(html.contains("Construction review"));
    for basis in [
        "Flat construction",
        "Drape prediction",
        "Manufacturing checks",
        "Measurement evidence",
    ] {
        assert!(html.contains(basis));
    }
    assert!(html.contains("READY_REFERENCE"));
    assert!(html.contains("Reference chart only"));
    assert!(html.contains("not proof of fit"));
    assert!(!html.contains("Body used for draping — MODEL_FIT"));
    assert!(!html.contains("Original accepted body fit"));
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
    for name in ["preview.svg", "preview_dark.svg"] {
        assert!(html.contains(&format!("src=\"rounds/000/{name}\"")));
        assert!(text(&dir, &format!("ws/rounds/000/{name}")).contains("not for cutting"));
    }
    assert!(html.contains("_LETTER.pdf"));
    assert!(html.contains("_master_mm.svg"));
    assert_eq!(r["result"]["preview"], "rounds/000/preview.svg");
    // the same review as pixels, for readers that cannot open SVG (spec 04 §11.8 preview.png)
    assert_eq!(r["result"]["preview_png"], "rounds/000/preview.png");
    assert_eq!(red_pixels(&dir, "ws/rounds/000/preview.png"), 0);
    assert_eq!(r["result"], read(&dir, "ws/rounds/000/round.json"));
}

#[test]
fn successive_reviews_keep_old_failures_visible_after_a_corrected_round() {
    let dir = setup("zouave_bolero");
    let original = read(&dir, "pattern.json");
    save(
        &dir,
        "pattern.json",
        &alter::move_vertex(&original, "front", "side_hem", 0.0, -20.0).unwrap(),
    );
    run(&dir, &["--note", "damaged"], 2);
    let first = text(&dir, "ws/rounds/000/preview.svg");
    let record = text(&dir, "ws/rounds/000/round.json");
    assert!(first.contains("data-seam=\"side_R\" data-side=\"a\" data-failing=\"true\""));
    save(&dir, "pattern.json", &original);
    run(&dir, &["--note", "repaired"], 0);
    assert_eq!(text(&dir, "ws/rounds/000/preview.svg"), first);
    assert_eq!(text(&dir, "ws/rounds/000/round.json"), record);
    assert!(!text(&dir, "ws/rounds/001/preview.svg").contains("data-failing=\"true\""));
    assert!(red_pixels(&dir, "ws/rounds/000/preview.png") > 100);
    assert_eq!(red_pixels(&dir, "ws/rounds/001/preview.png"), 0);
    let html = text(&dir, "ws/report.html");
    assert!(html.contains("Round 0 — NOT_CONVERGED"));
    assert!(html.contains("Round 1 — CONVERGED"));
    assert!(html.contains("rounds/000/preview.svg"));
    assert!(html.contains("rounds/001/preview.svg"));
}

#[test]
fn unready_and_blocked_rounds_publish_explanations_not_cutting_approval() {
    let dir = setup("zouave_bolero");
    let mut m = read(&dir, "measurements.json");
    m["wearer"]["reference"] = json!(false);
    save(&dir, "measurements.json", &m);
    let r = run(&dir, &[], 2);
    assert_eq!(r["result"]["status"], "MEASUREMENTS_NOT_READY");
    let html = text(&dir, "ws/report.html");
    assert!(html.contains("Measurement readiness: NOT_READY"));
    assert!(html.contains("hand_pass"));
    let mut p = read(&dir, "pattern.json");
    p["meta"]["scale_status"] = json!("UNSCALED");
    p["pieces"][0]["edges"][0]["from"] = json!("<unsafe-id>");
    save(&dir, "pattern.json", &p);
    let r = run(&dir, &["--export"], 2);
    assert_eq!(r["result"]["status"], "BLOCKED");
    assert!(!dir.join("ws/rounds/001/exports").exists());
    let svg = text(&dir, "ws/rounds/001/preview.svg");
    assert!(svg.contains("BLOCKED — UNSCALED"));
    assert!(!svg.contains("data-instance="));
    // no pixels drawn from untrustworthy geometry, and the round says so
    assert!(!dir.join("ws/rounds/001/preview.png").exists());
    assert_eq!(r["result"]["preview_png"], Value::Null);
    assert!(
        r["result"]["auto_notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n
                .as_str()
                .unwrap()
                .starts_with("preview.png not drawn: a BLOCKED pattern")),
        "{}",
        r["result"]["auto_notes"]
    );
    assert!(text(&dir, "ws/report.html").contains("&lt;unsafe-id&gt;"));
}

#[test]
fn failed_physics_is_distinct_from_flat_success_in_the_review() {
    let dir = setup("zouave_bolero");
    let r = run(&dir, &["--sim", "--model", "missing.ftxbody"], 2);
    assert_eq!(r["result"]["basis"]["flat"], "CONVERGED");
    assert_eq!(r["result"]["status"], "SIM_GATING_FLAGS");
    let html = text(&dir, "ws/report.html");
    assert!(html.contains("simulation failed:"));
    assert!(html.contains("gating flags (simulation failed)"));
    assert!(!html.contains("Open drape viewer"));
    assert!(!html.contains("Original accepted body fit"));
    assert!(!dir.join("ws/rounds/000/sim/sim_report.json").exists());
}

#[test]
fn a_round_judged_by_a_fit_contract_without_points_says_no_ease_was_checked() {
    let dir = setup("zouave_bolero");
    let mut fit = read(&dir, "fit.json");
    fit["points"] = json!([]);
    save(&dir, "fit.json", &fit);
    let r = run(&dir, &[], 0);
    // the reference's verdict (validation of no points), with the basis said out loud
    assert_eq!(r["result"]["basis"]["flat"], "CONVERGED");
    let notes = read(&dir, "ws/rounds/000/round.json")["auto_notes"].clone();
    assert!(
        notes.as_array().unwrap().iter().any(|n| n
            .as_str()
            .unwrap()
            .starts_with("the fit contract has no points: no ease is checked")),
        "{notes}"
    );
}

#[test]
fn preview_draws_a_pattern_with_the_ids_alter_takes_and_never_replaces_a_file() {
    let dir = setup("zouave_bolero");
    let ftx = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ftx"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap()
    };
    let original = read(&dir, "pattern.json");
    save(
        &dir,
        "pattern.json",
        &alter::move_vertex(&original, "front", "side_hem", 0.0, -20.0).unwrap(),
    );
    run(&dir, &[], 2);
    let out = ftx(&[
        "preview",
        "pattern.json",
        "--validation",
        "ws/rounds/000/validation.json",
        "--labels",
        "--out",
        "labelled.png",
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["result"]["labels"], true);
    assert!(red_pixels(&dir, "labelled.png") > 100);
    let img =
        ftx_trace::raster::load_png(&std::fs::read(dir.join("labelled.png")).unwrap()).unwrap();
    // vertex dots and ids in (170, 30, 30)
    assert!(
        img.data
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| **p == [30, 30, 170])
            .count()
            > 200
    );
    // `ftx validate --json` output works as it is; a document that is no report is refused
    let validated = ftx(&[
        "validate",
        "pattern.json",
        "--measurements",
        "measurements.json",
        "--fit",
        "fit.json",
        "--json",
    ]);
    std::fs::write(dir.join("validated.json"), &validated.stdout).unwrap();
    let out = ftx(&[
        "preview",
        "pattern.json",
        "--validation",
        "validated.json",
        "--out",
        "env.png",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(red_pixels(&dir, "env.png") > 100);
    // Non-report JSON documents (including ones carrying a top-level string `status`, such as
    // round.json, readiness.json, or a saved `ftx validate --json` refusal) must be refused
    // without writing a misleading zero-red-seam preview.
    let refused_validate = ftx(&[
        "validate",
        "pattern.json",
        "--measurements",
        "measurements.json",
        "--json",
    ]);
    assert_ne!(refused_validate.status.code(), Some(0));
    std::fs::write(dir.join("validate_refusal.json"), &refused_validate.stdout).unwrap();
    save(
        &dir,
        "bogus_converged_struct.json",
        &json!({"status": "CONVERGED", "structure_errors": []}),
    );
    for (wrong_input, out_name) in [
        ("fit.json", "wrong_fit.png"),
        ("ws/rounds/000/round.json", "wrong_round.png"),
        ("ws/rounds/000/readiness.json", "wrong_readiness.png"),
        ("validate_refusal.json", "wrong_refusal.png"),
        ("bogus_converged_struct.json", "wrong_bogus_struct.png"),
    ] {
        let out = ftx(&[
            "preview",
            "pattern.json",
            "--validation",
            wrong_input,
            "--out",
            out_name,
        ]);
        assert_ne!(out.status.code(), Some(0), "{wrong_input} must be refused");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("not a validation report"),
            "{wrong_input}: {stderr}"
        );
        if wrong_input == "ws/rounds/000/round.json" {
            assert!(
                stderr.contains("ws/rounds/000/validation.json"),
                "expected sibling validation.json repair: {stderr}"
            );
        }
        assert!(
            !dir.join(out_name).exists(),
            "{wrong_input} must not write {out_name}"
        );
    }
    // A full validation report blocked solely on missing measurements (valid structure) still
    // marks failing seams red.
    let mut missing_meas_val = read(&dir, "ws/rounds/000/validation.json");
    missing_meas_val["status"] = json!("BLOCKED");
    missing_meas_val["missing_measurements"] = json!(["chest"]);
    save(&dir, "missing_meas_validation.json", &missing_meas_val);
    let out = ftx(&[
        "preview",
        "pattern.json",
        "--validation",
        "missing_meas_validation.json",
        "--out",
        "missing_meas.png",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(red_pixels(&dir, "missing_meas.png") > 100);
    // without a validation nothing is red; missing parent directories are created on success
    assert_eq!(
        ftx(&["preview", "pattern.json", "--out", "nested/sub/plain.png"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(red_pixels(&dir, "nested/sub/plain.png"), 0);
    // trailing directory syntax and existing directories refuse without creating parent directories
    let bad_dir = ftx(&["preview", "pattern.json", "--out", "stray_parent/out.png/"]);
    assert_ne!(bad_dir.status.code(), Some(0));
    assert!(!dir.join("stray_parent").exists());
    let existing_dir = ftx(&["preview", "pattern.json", "--out", "nested"]);
    assert_ne!(existing_dir.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&existing_dir.stderr).contains("--out must name a regular file"),
        "{}",
        String::from_utf8_lossy(&existing_dir.stderr)
    );
    // an existing picture is never replaced
    let before = std::fs::read(dir.join("nested/sub/plain.png")).unwrap();
    let again = ftx(&[
        "preview",
        "pattern.json",
        "--labels",
        "--out",
        "nested/sub/plain.png",
    ]);
    assert_ne!(again.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&again.stderr).contains("never overwritten"),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    assert_eq!(
        std::fs::read(dir.join("nested/sub/plain.png")).unwrap(),
        before
    );

    // Passing a malformed --fit on an existing workspace (which already has ws/fit_spec.json)
    // must refuse fail-closed rather than silently comparing a non-fit document and creating a round.
    save(&dir, "bad_fit.json", &json!({"not_a_fit_spec": true}));
    let bad_fit = ftx(&["round", "ws", "--fit", "bad_fit.json", "--json"]);
    assert_eq!(
        bad_fit.status.code(),
        Some(3),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&bad_fit.stdout),
        String::from_utf8_lossy(&bad_fit.stderr)
    );
    let bad_fit_out: Value = serde_json::from_slice(&bad_fit.stdout).unwrap();
    assert!(
        bad_fit_out["refusal"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("fit spec must be an object with a points list"),
        "{bad_fit_out}"
    );
    assert!(
        !dir.join("ws/rounds/001").exists(),
        "refused --fit must not create a new round directory"
    );
}
