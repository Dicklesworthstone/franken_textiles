//! Real-binary rounds over synthetic/public-prior fixtures; no private wearer data.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

fn setup() -> (PathBuf, Value, Value) {
    setup_program("fez-920")
}

fn setup_program(id: &str) -> (PathBuf, Value, Value) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ftx-round-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/oracle/draft/programs.json");
    let fixtures: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let case = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .unwrap();
    let (m, p) = (
        case["input"]["measurements"].clone(),
        case["output"]["pattern"].clone(),
    );
    save(&dir.join("m.json"), &m);
    save(&dir.join("p.json"), &p);
    save(&dir.join("fit_spec.json"), &case["output"]["fit_spec"]);
    (dir, m, p)
}

fn save(path: &Path, v: &Value) {
    std::fs::write(path, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn ftx_bin() -> String {
    std::env::var("FTX_TEST_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_ftx").to_string())
}

fn run(dir: &Path, args: &[&str], code: i32) -> Value {
    let out = Command::new(ftx_bin())
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{args:?}\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let envelope: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(envelope["exit"], code);
    envelope
}

const FIRST: &[&str] = &[
    "round",
    "ws",
    "--pattern",
    "p.json",
    "--measurements",
    "m.json",
    "--as-of",
    "2026-10-13",
];

#[test]
fn a_round_exports_checked_files_and_preserves_its_inputs() {
    let (dir, m, p) = setup();
    let mut args = FIRST.to_vec();
    args.extend([
        "--export",
        "--created",
        "2026-10-13T00:00",
        "--note",
        "first fitting",
    ]);
    let r = run(&dir, &args, 0)["result"].clone();
    assert_eq!(r["status"], "CONVERGED");
    assert_eq!(r["basis"]["measurements"], "READY_REFERENCE");
    assert_eq!(r["basis"]["sim"], "not run");
    assert_eq!(r["exports"]["pass"], true);
    assert_eq!(r["note"], "first fitting");
    let rd = dir.join("ws/rounds/000");
    assert_eq!(read(&rd.join("pattern.json")), p);
    assert_eq!(read(&rd.join("measurements.source.json")), m);
    assert_eq!(read(&rd.join("round.json")), r);
    assert_eq!(read(&rd.join("exports/checks.json"))["status"], "PASS");
    let log = std::fs::read_to_string(dir.join("ws/rounds.jsonl")).unwrap();
    assert_eq!(log.lines().count(), 1);
    assert_eq!(serde_json::from_str::<Value>(&log).unwrap(), r);
}

#[test]
fn repeats_allocate_after_the_highest_round_and_skip_incomplete_drafts() {
    let (dir, _, _) = setup();
    run(&dir, FIRST, 0);
    let prior = std::fs::read(dir.join("ws/rounds/000/round.json")).unwrap();
    std::fs::create_dir(dir.join("ws/rounds/002")).unwrap();
    let r = run(&dir, &["round", "ws", "--as-of", "2026-10-13"], 0);
    assert_eq!(r["result"]["round"], 3);
    assert_eq!(
        std::fs::read(dir.join("ws/rounds/000/round.json")).unwrap(),
        prior
    );
    assert_eq!(
        read(&dir.join("ws/rounds/003/pattern.json")),
        read(&dir.join("p.json"))
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("ws/rounds.jsonl"))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[test]
fn body_changes_require_explicit_adoption_and_keep_collision_safe_backups() {
    let (dir, mut m, _) = setup();
    run(&dir, FIRST, 0);
    let old = std::fs::read(dir.join("ws/measurements.json")).unwrap();
    m["wearer"]["label"] = json!("another synthetic reference");
    save(&dir.join("new.json"), &m);
    let args = [
        "round",
        "ws",
        "--measurements",
        "new.json",
        "--as-of",
        "2026-10-13",
    ];
    let r = run(&dir, &args, 3);
    assert!(
        r["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("one body")
    );
    assert!(!dir.join("ws/rounds/001").exists());
    std::fs::write(
        dir.join("ws/measurements.before-round-001.json"),
        b"previous backup",
    )
    .unwrap();
    let mut update = args.to_vec();
    update.push("--update-measurements");
    run(&dir, &update, 0);
    assert_eq!(
        std::fs::read(dir.join("ws/measurements.before-round-001.001.json")).unwrap(),
        old
    );
    assert_eq!(
        std::fs::read(dir.join("ws/measurements.before-round-001.json")).unwrap(),
        b"previous backup"
    );
    assert_eq!(read(&dir.join("ws/measurements.json")), m);
    assert_eq!(
        std::fs::read(dir.join("ws/rounds/000/measurements.source.json")).unwrap(),
        old
    );
}

#[test]
fn priors_cannot_pass_as_measured_evidence_and_stale_fused_values_are_ignored() {
    let (dir, mut m, _) = setup();
    m["wearer"]["reference"] = json!(false);
    m["fused"]["head"]["value_mm"] = json!(9999);
    save(&dir.join("m.json"), &m);
    let r = run(&dir, FIRST, 2);
    assert_eq!(r["result"]["status"], "MEASUREMENTS_NOT_READY");
    assert_eq!(r["result"]["basis"]["flat"], "CONVERGED");
    assert!(
        r["result"]["readiness"]["blocking"]
            .as_array()
            .unwrap()
            .contains(&json!("head"))
    );
    assert!(
        read(&dir.join("ws/rounds/000/measurements.json"))["fused"]["head"]["value_mm"]
            .as_f64()
            .unwrap()
            < 1000.0
    );
}

#[test]
fn unscaled_or_blocked_patterns_never_get_true_size_exports() {
    for blocked in [false, true] {
        let (dir, _, mut p) = setup();
        p["meta"]["scale_status"] = json!("UNSCALED");
        if blocked {
            p["schema"] = json!("broken");
        }
        save(&dir.join("p.json"), &p);
        let mut args = FIRST.to_vec();
        args.push("--export");
        let r = run(&dir, &args, 2);
        assert_eq!(
            r["result"]["status"],
            if blocked { "BLOCKED" } else { "UNSCALED" }
        );
        assert!(r["result"]["exports"].is_null());
        assert!(!dir.join("ws/rounds/000/exports").exists());
    }
}

#[test]
fn preflight_refuses_bad_inputs_without_changing_the_workspace() {
    let (dir, mut m, _) = setup();
    run(&dir, &["round", "ws"], 3);
    assert!(!dir.join("ws").exists());
    m["records"] = json!("bad evidence");
    save(&dir.join("m.json"), &m);
    run(&dir, FIRST, 3);
    assert!(!dir.join("ws").exists());
}

#[test]
fn non_simulated_hat_and_invalid_patterns_do_not_load_a_body() {
    let (dir, _, _) = setup();
    let mut args = FIRST.to_vec();
    args.extend(["--sim", "--model", "missing.ftxbody"]);
    let r = run(&dir, &args, 0);
    assert!(
        r["result"]["basis"]["sim"]
            .as_str()
            .unwrap()
            .starts_with("not applicable")
    );
    assert!(r["result"]["sim"].is_null());
    assert!(!dir.join("ws/rounds/000/sim").exists());
    for blocked in [false, true] {
        let (dir, _, mut p) = setup_program("zouave_bolero-920");
        p["meta"]["scale_status"] = json!("UNSCALED");
        if blocked {
            p["schema"] = json!("broken");
        }
        save(&dir.join("p.json"), &p);
        let r = run(&dir, &args, 2);
        assert!(
            r["result"]["basis"]["sim"]
                .as_str()
                .unwrap()
                .starts_with("skipped")
        );
        assert!(r["result"]["sim"].is_null());
        assert!(!dir.join("ws/rounds/000/sim").exists());
    }
}

#[test]
fn failed_simulation_cannot_reuse_an_earlier_success() {
    let (dir, _, _) = setup_program("zouave_bolero-920");
    run(&dir, FIRST, 0);
    let old = dir.join("ws/rounds/000/sim");
    std::fs::create_dir(&old).unwrap();
    save(
        &old.join("sim_report.json"),
        &json!({"gating":[], "settled":true}),
    );
    std::fs::write(old.join("fold_viewer.html"), "old successful viewer").unwrap();
    let r = run(
        &dir,
        &[
            "round",
            "ws",
            "--sim",
            "--model",
            "missing.ftxbody",
            "--as-of",
            "2026-10-13",
        ],
        2,
    );
    let r = &r["result"];
    assert_eq!(r["status"], "SIM_GATING_FLAGS");
    assert_eq!(r["sim"]["settled"], false);
    assert!(r["sim"]["refusal"].is_object());
    assert!(r["viewer"].is_null());
    assert!(
        r["sim"]["gating"][0]
            .as_str()
            .unwrap()
            .contains("missing.ftxbody")
    );
    assert_eq!(read(&old.join("sim_report.json"))["settled"], true);
    assert_eq!(read(&dir.join("ws/rounds/001/sim_failure.json")), r["sim"]);
    assert!(!dir.join("ws/rounds/001/sim/fold_viewer.html").exists());
}

#[test]
fn simulation_options_are_checked_before_workspace_mutation() {
    for options in [
        vec!["--self-mu", "0.3"],
        vec!["--model", "model.ftxbody"],
        vec!["--sim", "--self-contact-mm", "NaN"],
        vec!["--sim", "--spacing-mm", "-1"],
        vec!["--spacing-mm", "20"],
        vec!["--sim", "--self-mu", "-0.3"],
        vec!["--sim", "--sew", "0", "--drape", "0"],
    ] {
        let (dir, _, _) = setup();
        let mut args = FIRST.to_vec();
        args.extend(options);
        run(&dir, &args, 3);
        assert!(!dir.join("ws").exists());
    }
}

#[test]
fn stills_imply_simulation_but_do_not_reuse_old_images_on_skip_or_failure() {
    for (program, exit) in [("fez-920", 0), ("zouave_bolero-920", 2)] {
        let (dir, _, _) = setup_program(program);
        let mut args = FIRST.to_vec();
        args.extend([
            "--stills",
            "--arm-deg",
            "0",
            "--res",
            "48x32",
            "--model",
            "missing.ftxbody",
        ]);
        let r = run(&dir, &args, exit)["result"].clone();
        assert_eq!(r["rendering"]["status"], "SKIPPED");
        assert_eq!(r["images"], json!([]));
        assert!(r["video"].is_null());
        assert!(!dir.join("ws/rounds/000/sim/still_front.png").exists());
        if exit == 2 {
            assert!(
                r["sim"]["refusal"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("missing.ftxbody")
            );
        } else {
            assert!(r["sim"].is_null());
        }
    }
}

#[test]
fn pose_and_still_options_are_validated_before_reserving_a_round() {
    for (options, exit) in [
        (vec!["--arm-deg", "50"], 3),
        (vec!["--sim", "--arm-deg", "NaN"], 3),
        (vec!["--stills", "--arm-deg", "181"], 3),
        (vec!["--left-arm-deg", "30", "--right-arm-deg", "70"], 3),
        (vec!["--sim", "--left-arm-deg", "30"], 3),
        (vec!["--stills", "--right-arm-deg", "70"], 3),
        (
            vec!["--sim", "--left-arm-deg", "NaN", "--right-arm-deg", "70"],
            3,
        ),
        (
            vec!["--stills", "--left-arm-deg", "30", "--right-arm-deg", "181"],
            3,
        ),
        (vec!["--stills", "--res", "48X32"], 3),
        (vec!["--stills", "--res", "0x32"], 3),
        (vec!["--res", "48x32"], 3),
        (vec!["--stills", "--res", "8192x8192"], 4),
    ] {
        let (dir, _, _) = setup();
        let mut args = FIRST.to_vec();
        args.extend(options);
        run(&dir, &args, exit);
        assert!(!dir.join("ws").exists());
    }
    let (dir, _, _) = setup();
    let refusal = run(&dir, &["render", "missing", "--res", "8192x8192"], 4);
    assert_eq!(refusal["refusal"]["code"], "budget_exceeded");
}

#[test]
fn report_rebuilds_review_html_without_adding_a_round_and_qualify_validates_inputs() {
    let (dir, _, _) = setup();
    run(&dir, &["report", "missing_ws"], 3);
    run(&dir, FIRST, 0);
    std::fs::write(dir.join("ws/report.html"), "stale placeholder").unwrap();
    let rep = run(&dir, &["report", "ws"], 0)["result"].clone();
    assert_eq!(rep["rounds"], 1);
    let html = std::fs::read_to_string(dir.join("ws/report.html")).unwrap();
    assert!(html.contains("Construction review"));
    assert!(html.contains("Round 0 — CONVERGED"));
    assert_eq!(
        std::fs::read_to_string(dir.join("ws/rounds.jsonl"))
            .unwrap()
            .lines()
            .count(),
        1
    );

    // ftx qualify preflight checks options and workspace arguments before loading a body.
    run(&dir, &["qualify"], 3);
    run(&dir, &["qualify", "ws", "--ws", "ws"], 3);
    run(&dir, &["qualify", "--ws", "ws", "--out", "custom"], 3);
    run(&dir, &["qualify", "--ws", "ws", "--arm-deg", "200"], 3);
    run(&dir, &["qualify", "--ws", "ws", "--legs", "unknown"], 3);
    run(&dir, &["qualify", "--ws", "ws", "--leg-fraction", "2"], 3);
    assert!(!dir.join("ws/qualification").exists());
}

#[test]
fn qualification_recovers_both_sides_of_an_interrupted_handoff() {
    let (dir, _, _) = setup();
    let ws = dir.join("ws");
    let current = ws.join("qualification");
    let previous = ws.join("qualification.previous");
    let old = json!({"schema":"fabric-qualify/1", "rows":[{"ease_mm":0}]});
    std::fs::create_dir_all(&previous).unwrap();
    save(&previous.join("qualify.json"), &old);
    let retry = ["qualify", "--ws", "ws", "--measurements", "missing.json"];
    assert_eq!(run(&dir, &retry, 3)["refusal"]["code"], "io");
    assert_eq!(read(&current.join("qualify.json")), old);
    assert!(!previous.exists());
    assert!(!ws.join("qualification.before-000").exists());

    std::fs::rename(&current, &previous).unwrap();
    std::fs::create_dir(&current).unwrap();
    let new = json!({"schema":"fabric-qualify/1", "rows":[{"ease_mm":20}]});
    save(&current.join("qualify.json"), &new);
    assert_eq!(run(&dir, &retry, 3)["refusal"]["code"], "io");
    assert_eq!(read(&current.join("qualify.json")), new);
    assert_eq!(read(&ws.join("qualification.before-000/qualify.json")), old);
    assert!(!previous.exists());
}

#[test]
#[ignore = "needs the converted Anny asset"]
fn qualify_runs_three_chest_bands_and_writes_qualify_json() {
    let (dir, _, _) = setup_program("zouave_bolero-920");
    run(&dir, FIRST, 0);
    let active = dir.join("ws/qualification");
    std::fs::create_dir(&active).unwrap();
    let earlier = json!({"schema":"fabric-qualify/1", "pass":false, "rows":[]});
    save(&active.join("qualify.json"), &earlier);
    let out = Command::new(ftx_bin())
        .current_dir(&dir)
        .args(["qualify", "--ws", "ws", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let env: Value = serde_json::from_slice(&out.stdout).unwrap();
    let q = &env["result"];
    assert_eq!(
        read(&dir.join("ws/qualification.before-000/qualify.json")),
        earlier
    );
    assert_eq!(q["schema"], "fabric-qualify/1");
    assert_eq!(q["engine"], "ftx");
    assert_eq!(q["pass"], true, "{q}");
    assert_eq!(q["collider_pass"], true, "{q}");
    // Negative Control A: zouave_bolero-920 uses CHART_PRIOR (sigma_mm = 30.0), so the posed
    // collider chest girth (about 520 mm) differs from input chest (540.0 mm) by > 5.0 mm.
    // Collider bands pass, while wearer_target_aligned is false so wearer tightness stays advisory.
    let target = q["input_chest_mm"].as_f64().unwrap();
    let girth = q["posed_chest_girth_mm"].as_f64().unwrap();
    assert_eq!(target, 540.0);
    assert!(girth > 20.0 && (girth - target).abs() > 5.0, "{q}");
    assert_eq!(q["wearer_target_aligned"], false, "{q}");
    assert!(
        (q["chest_girth_residual_mm"].as_f64().unwrap() - (girth - target)).abs() <= 1e-9,
        "{q}"
    );
    let rows = q["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (row, ease) in rows.iter().zip([-20, 0, 20]) {
        assert_eq!(row["ease_mm"], f64::from(ease));
        assert_eq!(row["pass"], true, "{row}");
        let band = dir.join(format!("ws/qualification/band_{ease:+}"));
        let pattern = read(&band.join("pattern.json"));
        assert_eq!(
            read(&band.join("fit_spec.json")),
            json!({"schema":"fabric-fit/1", "points":[{
                "id":"chest", "kind":"girth", "instances":["band_front", "band_back"],
                "landmark":"chest", "dy":-10.0, "body":"chest", "target_mm":[-50,0,50]
            }]})
        );
        let girth_of_band: f64 = pattern["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                p["vertices"]["b"][0].as_f64().unwrap() - p["vertices"]["a"][0].as_f64().unwrap()
            })
            .sum();
        assert!((girth_of_band - (girth + f64::from(ease))).abs() <= 0.01);
        assert!(band.join("sim/sim_report.json").is_file());
    }
    let replay = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "drape",
            "ws/qualification/band_+0/pattern.json",
            "--fit",
            "ws/qualification/band_+0/fit_spec.json",
            "--measurements",
            "ws/measurements.json",
            "--out",
            "band-replay",
            "--sew",
            "70",
            "--drape",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(replay.status.code(), Some(0 | 2)),
        "{}\n{}",
        String::from_utf8_lossy(&replay.stderr),
        String::from_utf8_lossy(&replay.stdout)
    );
    let original = dir.join("ws/qualification/band_+0/sim");
    let replay_report = read(&dir.join("band-replay/sim_report.json"));
    let qualified = read(&original.join("sim_report.json"));
    assert_eq!(
        qualified["pattern"],
        "ws/qualification/band_+0/pattern.json"
    );
    for key in ["landmarks", "seams", "material"] {
        assert_eq!(replay_report[key], qualified[key], "{key}");
    }
    // `ftx qualify` solves each single-sheet chest band without self-contact (so multi-material
    // garments do not require cross-fabric pairwise friction to qualify individual sheets),
    // whereas `ftx drape` enables 2 mm cloth self-contact by default. Verify zero active
    // self-contact pairs on the single-layer band and exact numerical equality once that
    // zero-pair self_contact telemetry slot is normalized to `null`.
    let mut replay_numerical = replay_report["numerical"].clone();
    let samples = replay_numerical["sew"]["samples"]
        .as_array_mut()
        .expect("sew samples array");
    assert!(!samples.is_empty());
    for step in samples {
        let sc = &step["contact"]["self_contact"];
        assert_eq!(
            sc["active_pairs"], 0,
            "single-layer band self-contact: {sc}"
        );
        step["contact"]["self_contact"] = Value::Null;
    }
    assert_eq!(replay_numerical, qualified["numerical"], "numerical");
    let replay_pc2 = std::fs::read(dir.join("band-replay/fold.pc2")).unwrap();
    let original_pc2 = std::fs::read(original.join("fold.pc2")).unwrap();
    assert_eq!(replay_pc2.len(), original_pc2.len(), "fold.pc2 length");
    assert_eq!(&replay_pc2[..32], &original_pc2[..32], "fold.pc2 header");
    // Cosmetic pre-sew fold frames (1..=86) separate panel stations by 40 mm when self-contact is
    // active on `ftx drape`; frame 0 and all 71 physical solver frames (start + 70 sew steps,
    // frames 87..=157) plus final garment.obj must match byte-for-byte.
    let num_pts = u32::from_le_bytes(replay_pc2[16..20].try_into().unwrap()) as usize;
    let num_samples = u32::from_le_bytes(replay_pc2[28..32].try_into().unwrap()) as usize;
    let frame_bytes = num_pts * 12;
    let physical_start = 32 + (num_samples - 71) * frame_bytes;
    assert_eq!(
        &replay_pc2[32..32 + frame_bytes],
        &original_pc2[32..32 + frame_bytes],
        "frame 0"
    );
    assert_eq!(
        &replay_pc2[physical_start..],
        &original_pc2[physical_start..],
        "all 71 physical solver frames in fold.pc2"
    );
    assert_eq!(
        std::fs::read(dir.join("band-replay/garment.obj")).unwrap(),
        std::fs::read(original.join("garment.obj")).unwrap(),
        "final garment.obj"
    );
    let measurements = std::fs::read(dir.join("ws/measurements.json")).unwrap();
    assert_eq!(
        q["measurements_sha256"],
        ftx_core::receipt::sha256_hex(&measurements)
    );
    let active_receipt = std::fs::read(active.join("qualify.json")).unwrap();
    let mut incompatible = read(&dir.join("p.json"));
    incompatible["fabric"]["material_id"] = json!("unknown-qualification-test-material");
    save(&dir.join("incompatible.json"), &incompatible);
    let refusal = run(
        &dir,
        &["qualify", "--ws", "ws", "--pattern", "incompatible.json"],
        3,
    );
    assert!(
        refusal["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("material")
    );
    assert_eq!(
        std::fs::read(active.join("qualify.json")).unwrap(),
        active_receipt
    );
    assert!(!dir.join("ws/qualification.before-001").exists());
    assert!(dir.join("ws/qualification.pending-000").is_dir());
    let round = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "round", "ws", "--sim", "--sew", "40", "--drape", "0", "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(round.status.code(), Some(0 | 2)),
        "{}",
        String::from_utf8_lossy(&round.stderr)
    );
    let sim: Value = serde_json::from_slice(
        &std::fs::read(dir.join("ws/rounds/001/sim/sim_report.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(sim["collider_tightness_qualified"], true);
    assert_eq!(sim["tightness_qualified"], false);
    assert_eq!(sim["qualification_basis"], q["qualification_basis"]);

    // Synthetic MEASURED_TAPE records (sigma_mm = 2.0) fit the posed collider chest girth within
    // <= ±5.0 mm so wearer tightness promotion is positively qualified, then verify pose, legacy,
    // material, and per-piece invalidations plus fold_viewer.html report parity.
    let mut aligned_meas = read(&dir.join("ws/measurements.json"));
    aligned_meas["wearer"]["reference"] = json!(false);
    aligned_meas["wearer"]["label"] = json!("synthetic tape-measured test wearer");
    aligned_meas["taken_on"] = json!("2026-10-13");
    if let Some(recs) = aligned_meas["records"].as_array_mut() {
        for r in recs {
            if r["name"] == "chest" {
                *r = ftx_measure::make_record(
                    "chest",
                    (girth * 10.0).round() / 10.0,
                    2.0,
                    "MEASURED_TAPE",
                    "synthetic tape check",
                    None,
                    "",
                )
                .unwrap();
            } else if r["name"] == "stature" {
                *r = ftx_measure::make_record(
                    "stature",
                    920.0,
                    3.0,
                    "MEASURED_TAPE",
                    "synthetic height check",
                    None,
                    "",
                )
                .unwrap();
            }
        }
    }
    aligned_meas = ftx_measure::fuse(&aligned_meas, true).unwrap();
    save(&dir.join("ws/measurements.json"), &aligned_meas);

    let aligned_qual = Command::new(ftx_bin())
        .current_dir(&dir)
        .args(["qualify", "--ws", "ws", "--pattern", "p.json", "--json"])
        .output()
        .unwrap();
    assert!(
        aligned_qual.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&aligned_qual.stderr),
        String::from_utf8_lossy(&aligned_qual.stdout)
    );
    let aligned_env: Value = serde_json::from_slice(&aligned_qual.stdout).unwrap();
    let aq = &aligned_env["result"];
    assert_eq!(aq["pass"], true, "{aq}");
    assert_eq!(aq["collider_pass"], true, "{aq}");
    assert_eq!(aq["wearer_target_aligned"], true, "{aq}");
    assert!(
        aq["chest_girth_residual_mm"].as_f64().unwrap().abs() <= 5.0,
        "{aq}"
    );

    let aligned_round = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "round",
            "ws",
            "--pattern",
            "p.json",
            "--sim",
            "--sew",
            "40",
            "--drape",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(aligned_round.status.code(), Some(0 | 2)),
        "{}",
        String::from_utf8_lossy(&aligned_round.stderr)
    );
    let sim2 = read(&dir.join("ws/rounds/002/sim/sim_report.json"));
    assert_eq!(sim2["tightness_qualified"], true, "{sim2}");
    assert_eq!(sim2["collider_tightness_qualified"], true, "{sim2}");
    assert_eq!(sim2["qualification_basis"], aq["qualification_basis"]);

    for (number, arm_deg, legacy) in [(3, "55", false), (4, "35", true)] {
        if legacy {
            let mut old = aq.clone();
            old.as_object_mut().unwrap().remove("qualification_basis");
            save(&dir.join("ws/qualification/qualify.json"), &old);
        }
        let output = Command::new(ftx_bin())
            .current_dir(&dir)
            .args([
                "round",
                "ws",
                "--pattern",
                "p.json",
                "--sim",
                "--sew",
                "6",
                "--drape",
                "0",
                "--arm-deg",
                arm_deg,
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            matches!(output.status.code(), Some(0 | 2)),
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        let report = read(&dir.join(format!("ws/rounds/{number:03}/sim/sim_report.json")));
        assert_eq!(report["tightness_qualified"], false, "{report}");
        assert_eq!(
            report["qualification_basis"]["material_sha256"],
            aq["qualification_basis"]["material_sha256"]
        );
        assert_eq!(
            report["qualification_basis"]["body_sha256"]
                == aq["qualification_basis"]["body_sha256"],
            legacy
        );
    }
    save(&dir.join("ws/qualification/qualify.json"), aq);
    let mut changed_pattern = read(&dir.join("p.json"));
    let acquisition: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-friction-sliding.json"
    ))
    .unwrap();
    changed_pattern["fabric"]["material"] = acquisition["target"]["materials"][0].clone();
    for key in ["areal_g_m2", "tensile_N_m", "bending_Nm"] {
        changed_pattern["fabric"]
            .as_object_mut()
            .unwrap()
            .remove(key);
    }
    assert_ne!(
        ftx_drape::qualify::fabric_key(changed_pattern.get("fabric")),
        aq["fabric_key"]
    );
    save(&dir.join("changed_material.json"), &changed_pattern);
    let output = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "round",
            "ws",
            "--pattern",
            "changed_material.json",
            "--sim",
            "--sew",
            "6",
            "--drape",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 2)),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report = read(&dir.join("ws/rounds/005/sim/sim_report.json"));
    assert_eq!(report["tightness_qualified"], false);
    assert_eq!(
        report["qualification_basis"]["body_sha256"],
        aq["qualification_basis"]["body_sha256"]
    );
    assert_ne!(
        report["qualification_basis"]["material_sha256"],
        aq["qualification_basis"]["material_sha256"]
    );

    // Per-piece (`piece.fabric`) qualification and invalidation on the real Anny body.
    let mut per_piece_pat = changed_pattern.clone();
    let mut mat_a = acquisition["target"]["materials"][0].clone();
    mat_a["record"]["id"] = json!("synthetic_shell");
    mat_a["id"] = json!("synthetic_shell");
    mat_a["record"]["properties"]["friction_skin"]["value"] = json!(0.38);
    let mut mat_b = mat_a.clone();
    mat_b["record"]["id"] = json!("synthetic_lining");
    mat_b["id"] = json!("synthetic_lining");
    mat_b["record"]["properties"]["friction_skin"]["value"] = json!(0.32);
    for (idx, piece) in per_piece_pat["pieces"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        if piece["sim"] != false {
            piece["fabric"] =
                json!({"material": if idx == 0 { mat_a.clone() } else { mat_b.clone() }});
        }
    }
    let attach_pair_interface = |pat: &mut Value| {
        if let Some(obj) = pat["fabric"].as_object_mut() {
            obj.remove("interfaces");
        }
        let initial = ftx_drape::material::resolve(
            &ftx_pattern::Pattern::new(pat.clone()),
            &ftx_drape::run::DrapeOptions::default(),
        )
        .unwrap()
        .report;
        let mut shas: Vec<String> = initial["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["record_sha256"].as_str().map(str::to_string))
            .collect();
        shas.sort();
        shas.dedup();
        assert_eq!(
            shas.len(),
            2,
            "expected 2 distinct piece materials: {shas:?}"
        );
        pat["fabric"]["interfaces"] = json!([{
            "materials": [shas[0], shas[1]],
            "friction": {
                "value": 0.22,
                "unit": "1",
                "source": "pair",
                "evidence": "estimate",
                "method": "Synthetic unlike-sheet coefficient",
                "bounds": [0.22, 0.22],
                "conditions": {"orientation": "symmetric scalar, both sides"},
            },
            "sources": {
                "pair": {
                    "reference": "test:round-workflow-pair",
                    "accessed_on": "2026-12-10",
                    "note": "Synthetic interface, not a textile measurement",
                }
            },
            "allow_estimates": true,
        }]);
    };
    attach_pair_interface(&mut per_piece_pat);
    save(&dir.join("per_piece.json"), &per_piece_pat);
    let pp_qual = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "qualify",
            "--ws",
            "ws",
            "--pattern",
            "per_piece.json",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        pp_qual.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&pp_qual.stderr),
        String::from_utf8_lossy(&pp_qual.stdout)
    );
    let pp_env: Value = serde_json::from_slice(&pp_qual.stdout).unwrap();
    let ppq = &pp_env["result"];
    assert_eq!(ppq["pass"], true, "{ppq}");
    assert_eq!(ppq["wearer_target_aligned"], true, "{ppq}");
    assert!(ppq["qualification_basis"]["material_sha256"].is_null());
    assert_eq!(
        ppq["qualification_basis"]["piece_material_sha256s"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(ppq["piece_materials"].as_array().unwrap().len(), 2);
    assert!(
        dir.join("ws/qualification/piece_material_01/band_+0/sim/sim_report.json")
            .is_file()
    );
    assert!(
        dir.join("ws/qualification/piece_material_01/band_+0/fit_spec.json")
            .is_file()
    );

    let pp_round = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "round",
            "ws",
            "--pattern",
            "per_piece.json",
            "--sim",
            "--sew",
            "6",
            "--drape",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(pp_round.status.code(), Some(0 | 2)),
        "{}\n{}",
        String::from_utf8_lossy(&pp_round.stderr),
        String::from_utf8_lossy(&pp_round.stdout)
    );
    let pp_report = read(&dir.join("ws/rounds/006/sim/sim_report.json"));
    assert_eq!(pp_report["tightness_qualified"], true, "{pp_report}");
    assert_eq!(pp_report["qualification_basis"], ppq["qualification_basis"]);

    let mut pp_mutated = per_piece_pat.clone();
    pp_mutated["pieces"][0]["fabric"]["material"]["record"]["properties"]["friction_skin"]["value"] =
        json!(0.49);
    attach_pair_interface(&mut pp_mutated);
    save(&dir.join("per_piece_mutated.json"), &pp_mutated);
    let pp_bad_round = Command::new(ftx_bin())
        .current_dir(&dir)
        .args([
            "round",
            "ws",
            "--pattern",
            "per_piece_mutated.json",
            "--sim",
            "--sew",
            "6",
            "--drape",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(matches!(pp_bad_round.status.code(), Some(0 | 2)));
    let pp_bad_report = read(&dir.join("ws/rounds/007/sim/sim_report.json"));
    assert_eq!(
        pp_bad_report["tightness_qualified"], false,
        "{pp_bad_report}"
    );

    // Seated pose qualification and round parity.
    let seated = Command::new(ftx_bin())
        .current_dir(&dir)
        .args(["qualify", "--ws", "ws", "--pattern", "p.json", "--json"])
        .args(["--legs", "seated", "--leg-fraction", "0.5"])
        .output()
        .unwrap();
    assert!(
        matches!(seated.status.code(), Some(0 | 2)),
        "{}",
        String::from_utf8_lossy(&seated.stderr)
    );
    let envelope: Value = serde_json::from_slice(&seated.stdout).unwrap();
    let seated_q = &envelope["result"];
    assert_ne!(
        seated_q["qualification_basis"]["body_sha256"],
        aq["qualification_basis"]["body_sha256"]
    );
    let round = Command::new(ftx_bin())
        .current_dir(&dir)
        .args(["round", "ws", "--pattern", "p.json", "--sim", "--json"])
        .args(["--sew", "6", "--drape", "0"])
        .args(["--legs", "seated", "--leg-fraction", "0.5"])
        .output()
        .unwrap();
    assert!(
        matches!(round.status.code(), Some(0 | 2)),
        "{}\n{}",
        String::from_utf8_lossy(&round.stderr),
        String::from_utf8_lossy(&round.stdout)
    );
    let report = read(&dir.join("ws/rounds/008/sim/sim_report.json"));
    assert_eq!(report["body"]["legs"], "seated");
    assert_eq!(
        report["qualification_basis"],
        seated_q["qualification_basis"]
    );
    assert_eq!(
        report["collider_tightness_qualified"],
        seated_q["collider_pass"]
    );
    assert_eq!(
        report["tightness_qualified"],
        seated_q["pass"].as_bool() == Some(true)
            && seated_q["wearer_target_aligned"].as_bool() == Some(true)
    );
    let seated_html =
        std::fs::read_to_string(dir.join("ws/rounds/008/sim/fold_viewer.html")).unwrap();
    let (_, rest) = seated_html.split_once("\nconst D = ").unwrap();
    let (escaped, _) = rest.split_once(";\nconst $ = ").unwrap();
    let seated_view: Value = serde_json::from_str(&escaped.replace("<\\/", "</")).unwrap();
    assert_eq!(seated_view["report"]["gating"], report["gating"]);
    assert_eq!(seated_view["report"]["advisory"], report["advisory"]);
    eprintln!(
        "QUALIFY_SUMMARY prior_girth_mm={:.2} prior_residual_mm={:+.2} aligned_girth_mm={:.2} aligned_residual_mm={:+.2} aligned_basis={} per_piece_basis={} aligned_rows={}",
        q["posed_chest_girth_mm"].as_f64().unwrap(),
        q["chest_girth_residual_mm"].as_f64().unwrap(),
        aq["posed_chest_girth_mm"].as_f64().unwrap(),
        aq["chest_girth_residual_mm"].as_f64().unwrap(),
        aq["qualification_basis"],
        ppq["qualification_basis"],
        aq["rows"],
    );
}

/// Drafts from synthetic whole-millimetre tape readings, in the order of `READ`, and drapes six steps.
fn drape_from_tape(program: &str, style: Value, age_months: f64, readings: &[f64]) -> Value {
    const READ: [&str; 19] = [
        "stature",
        "chest",
        "waist",
        "hip",
        "back_neck_to_waist",
        "neck_base",
        "across_back",
        "shoulder_length",
        "arm_length",
        "upper_arm",
        "hand_pass",
        "crotch_height",
        "body_rise",
        "total_crotch_length",
        "thigh",
        "calf",
        "foot_pass",
        "outseam",
        "ankle",
    ];
    let (dir, _, _) = setup();
    let records: Vec<Value> = READ
        .iter()
        .zip(readings)
        .map(|(&name, &mm)| {
            let sigma = if name == "stature" { 10.0 } else { 5.0 };
            ftx_measure::make_record(name, mm, sigma, "MEASURED_TAPE", "", None, "").unwrap()
        })
        .collect();
    let tape = json!({"schema": "fabric-measurements/1", "records": records, "fused": {},
        "wearer": {"label": "synthetic", "age_months": age_months, "stature_mm": readings[0]}});
    save(&dir.join("tape.json"), &tape);
    save(&dir.join("style.json"), &style);
    let draft = ["draft", program, "--measurements", "tape.json"];
    let styled = ["--style", "style.json", "--out", "cut"];
    run(&dir, &[&draft[..], &styled].concat(), 0);
    let out = Command::new(ftx_bin())
        .current_dir(&dir)
        .args(["drape", "cut/pattern.json", "--measurements", "tape.json"])
        .args(["--self-contact-mm", "2", "--sew", "3", "--drape", "3"])
        .args(["--max-settle-steps", "0", "--out", "sim", "--json"])
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(result["refusal"].is_null(), "{}", result["refusal"]);
    read(&dir.join("sim/sim_report.json"))
}

/// The drafted sleeve lies against the back in the armpit. Until the clothing collider made room there
/// (`ftx-jn89`), only relaxing again with the layers held apart kept the two from crossing.
#[test]
#[ignore = "needs the converted Anny asset"]
fn a_bolero_drafted_from_tape_starts_with_its_sleeve_against_the_back() {
    let report = drape_from_tape(
        "zouave_bolero",
        json!({}),
        17.0,
        &[
            800.0, 501.0, 510.0, 559.0, 195.0, 237.0, 197.0, 74.0, 281.0, 144.0, 130.0, 325.0,
            137.0, 327.0, 272.0, 195.0, 192.0, 458.0,
        ],
    );
    assert!(report.get("start_repulsion_repair").is_none());
}

/// Every repair of the ordinary start leaves these full ankle-length legs crossed.
#[test]
#[ignore = "needs the converted Anny asset"]
fn ankle_trousers_drafted_from_tape_start_with_their_layers_held_apart() {
    let report = drape_from_tape(
        "zouave_trousers",
        json!({"cuff_level": "ankle"}),
        49.0,
        &[
            1060.0, 540.0, 516.0, 607.0, 252.0, 265.0, 255.0, 87.0, 358.0, 158.0, 149.0, 443.0,
            190.0, 414.0, 307.0, 213.0, 212.0, 625.0, 148.0,
        ],
    );
    assert_eq!(
        report["start_repulsion_repair"],
        json!({"basis": "layers_held_apart_during_relaxation", "minimum_separation_mm": 4.0})
    );
    assert!(report["numerical"].get("start_self_repulsion").is_none());
}

/// Full legs cross along the middle, and parting them leaves a few crossed triangles at the crotch fork.
#[test]
#[ignore = "needs the converted Anny asset"]
fn trousers_drafted_from_tape_start_when_parting_the_legs_leaves_a_fold() {
    let report = drape_from_tape(
        "zouave_trousers",
        json!({}),
        54.0,
        &[
            1080.0, 556.0, 575.0, 605.0, 252.0, 242.0, 257.0, 100.0, 381.0, 166.0, 148.0, 448.0,
            177.0, 468.0, 332.0, 215.0, 214.0, 650.0,
        ],
    );
    let legs = &report["start_repair"];
    assert!(
        legs["basis"]
            .as_str()
            .is_some_and(|b| b.ends_with("opposing_leg_placement"))
            && legs["moved_welded_vertices"].as_u64() > Some(0),
        "{legs}"
    );
    assert_eq!(
        report["start_local_repair"]["basis"],
        "local_fold_and_display_clearance"
    );
    assert!(report.get("start_repulsion_repair").is_none());
}

#[test]
#[ignore = "needs the converted Anny asset"]
fn a_simulated_round_shows_what_the_fitted_body_missed_and_tape_narrows_it() {
    let (dir, chart, _) = setup_program("zouave_bolero-920");
    // The same values as tape readings of the synthetic wearer; no private data.
    let mut taped = chart.clone();
    taped["wearer"]["reference"] = json!(false);
    taped["wearer"]["label"] = json!("synthetic tape-measured test wearer");
    taped["taken_on"] = json!("2026-10-13");
    for record in taped["records"].as_array_mut().unwrap() {
        let name = record["name"].as_str().unwrap().to_string();
        let sigma = match name.as_str() {
            "stature" => 10.0,
            "chest" | "waist" | "hip" | "shoulder_length" | "crotch_height"
            | "back_neck_to_waist" => 5.0,
            _ => continue,
        };
        let value = record["value_mm"].as_f64().unwrap();
        *record = ftx_measure::make_record(
            &name,
            value,
            sigma,
            "MEASURED_TAPE",
            "synthetic tape check",
            None,
            "",
        )
        .unwrap();
    }
    save(
        &dir.join("taped.json"),
        &ftx_measure::fuse(&taped, true).unwrap(),
    );
    let mut misses = Vec::new();
    for (ws, measurements, evidence) in [
        ("chart", "m.json", "CHART_PRIOR"),
        ("tape", "taped.json", "MEASURED_TAPE"),
    ] {
        let out = Command::new(ftx_bin())
            .current_dir(&dir)
            .args(["round", ws, "--pattern", "p.json", "--measurements"])
            .args([measurements, "--as-of", "2026-10-13"])
            .args(["--sim", "--sew", "3", "--drape", "3"])
            .args(["--max-settle-steps", "0"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            matches!(out.status.code(), Some(0 | 2)),
            "{text}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let tape =
            read(&dir.join(ws).join("rounds/000/sim/sim_report.json"))["body"]["fit"]["tape"]
                .clone();
        eprintln!("{ws}: {tape}");
        let chest = &tape["chest"];
        assert_eq!(chest["target_provenance"], evidence);
        let html = std::fs::read_to_string(dir.join(ws).join("report.html")).unwrap();
        for (name, row) in tape.as_object().unwrap() {
            let shown = format!("<td>{:+.1}</td>", row["residual_mm"].as_f64().unwrap());
            let start = html
                .find(&format!("<td>{}</td>", name.replace('_', " ")))
                .unwrap_or_else(|| panic!("{ws}: {name} is not in report.html"));
            let line = &html[start..start + html[start..].find("</tr>").unwrap()];
            assert!(line.contains(&shown), "{ws}: {name} {shown} not in {line}");
        }
        assert!(text.contains("\nSIM body: "), "{text}");
        misses.push(chest["residual_mm"].as_f64().unwrap());
    }
    assert!((misses[0] + 19.3).abs() < 1.0, "chart chest {misses:?}");
    assert!(misses[1].abs() < 5.0, "taped chest {misses:?}");
}
