//! `tests/fixtures/oracle/web/webapp.json` (captured by `tools/oracle/capture_webapp.py` from the reference's
//! `webapp.py` with the clock at 2026-10-13 12:00) against `ftx_wasm::page`: program_info, form_fields and
//! run, what the page shows and the documents written, every refusal's message.

use std::path::Path;

use ftx_export::PyJson;
use serde_json::{Value, json};

const TODAY: &str = "2026-10-13";
const CREATED: &str = "2026-10-13T12:00";

#[test]
fn optional_mass_constraints_are_wearer_inputs_in_tape_mode() {
    let mut body = json!({"mode":"tape","stature_cm":92,"age_months":30,"tape":{}});
    let file = |body: &Value| ftx_wasm::page::body_file(&PyJson::from_value(body), TODAY);
    let ordinary = file(&body).unwrap();
    for (key, value) in [("bmi", 16.0), ("weight_kg", 13.5)] {
        body[key] = json!(value);
        let result = file(&body).unwrap();
        assert_eq!(result["wearer"][key], value);
        assert_eq!(result["records"], ordinary["records"]);
        assert_eq!(result["fused"], ordinary["fused"]);
        for bad in [json!(true), json!("13.5"), json!(0), json!(-1)] {
            body[key] = bad;
            assert!(file(&body).unwrap_err().contains(key));
        }
        body[key] = Value::Null;
        assert_eq!(file(&body).unwrap(), ordinary);
    }
    body["mode"] = json!("chart");
    body["weight_kg"] = json!(13.5);
    assert!(file(&body).unwrap()["wearer"].get("weight_kg").is_none());
}

fn get<'a>(v: &'a PyJson, k: &str) -> &'a PyJson {
    v.get(k).unwrap_or_else(|| panic!("missing {k}"))
}

/// A JSON tree with every float rounded to 1e-9 relative (the oracle's numbers went through Python's repr).
fn close(a: &Value, b: &Value, path: &str, fails: &mut Vec<String>) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > 1e-9 * x.abs().max(y.abs()).max(1.0) {
                fails.push(format!("{path}: {x} vs {y}"));
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                close(p, q, &format!("{path}[{i}]"), fails);
            }
        }
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            for (k, p) in x {
                match y.get(k) {
                    Some(q) => close(p, q, &format!("{path}.{k}"), fails),
                    None => fails.push(format!("{path}: key {k} only in ftx")),
                }
            }
        }
        _ if a == b => {}
        _ => fails.push(format!("{path}: {} vs {}", short(a), short(b))),
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 160 {
        format!("{}…", &s[..160])
    } else {
        s
    }
}

#[test]
fn the_page_round_matches_webapp_py() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/oracle/web/webapp.json");
    let doc = PyJson::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let PyJson::List(cases) = get(&doc, "cases") else {
        panic!("cases")
    };
    let mut fails = Vec::new();
    for case in cases {
        let PyJson::Str(id) = get(case, "id") else {
            panic!("id")
        };
        let PyJson::Str(f) = get(case, "fn") else {
            panic!("fn")
        };
        let (input, want) = (get(case, "input"), get(case, "output").to_value());
        let mut here = Vec::new();
        match f.as_str() {
            "program_info" => close(
                &ftx_wasm::page::program_info().to_value(),
                &want,
                id,
                &mut here,
            ),
            "form_fields" => {
                let i = input.to_value();
                let got = ftx_wasm::page::form_fields(
                    i["program"].as_str(),
                    i["stature_cm"].as_f64().unwrap(),
                    i["age_months"].as_f64(),
                    i["nappies"].as_bool().unwrap(),
                    TODAY,
                );
                match got {
                    Ok(rows) => close(&Value::Array(rows), &want, id, &mut here),
                    Err(e) => here.push(format!("{id}: refused {e}")),
                }
            }
            "run" => match (
                ftx_wasm::page::run(&input.dumps(None), TODAY, CREATED),
                want.get("error"),
            ) {
                (Err(e), Some(_)) => {
                    if e != want["message"] {
                        here.push(format!("{id}: message {e:?} vs {}", want["message"]));
                    }
                }
                (Err(e), None) => here.push(format!("{id}: refused {e}")),
                (Ok(_), Some(_)) => here.push(format!(
                    "{id}: ran; the reference refused: {}",
                    want["message"]
                )),
                (Ok(round), None) => {
                    let mut page = round.page.to_value();
                    if let Some(o) = page.as_object_mut() {
                        o.remove("zip");
                        if let Some(svg) = o.get("preview_svg").map(|s| !s.is_null()) {
                            o.insert("preview_svg".into(), json!(svg));
                        }
                        if let Some(Value::Array(files)) = o.get_mut("files") {
                            for f in files {
                                f.as_object_mut().unwrap().remove("bytes");
                            }
                        }
                    }
                    close(&page, &want["page"], &format!("{id} page"), &mut here);
                    for (name, w) in want["documents"].as_object().into_iter().flatten() {
                        let got = round.files.iter().find(|(n, _)| n == name).map(|(_, b)| b);
                        match got {
                            Some(b) => {
                                let g: Value = serde_json::from_slice(b).unwrap();
                                close(&g, w, &format!("{id} {name}"), &mut here);
                            }
                            None => here.push(format!("{id}: no {name}")),
                        }
                    }
                }
            },
            other => panic!("{other}"),
        }
        if here.is_empty() {
            println!("{id}: same");
        } else {
            println!("{id}: {} differences, first {}", here.len(), here[0]);
        }
        fails.extend(here);
    }
    assert!(
        fails.is_empty(),
        "{} differences:\n{}",
        fails.len(),
        fails
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn file_request() -> Value {
    let oracle: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/oracle/web/webapp.json"
    ))
    .unwrap();
    oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "file-pattern-spec")
        .unwrap()["input"]
        .clone()
}

#[test]
fn direct_browser_alterations_preserve_the_captured_reference_bytes_for_all_five_ops() {
    let fixture = PyJson::parse(include_str!(
        "../../../tests/fixtures/oracle/alter/alterations.json"
    ))
    .unwrap();
    let PyJson::List(cases) = get(&fixture, "cases") else {
        panic!("cases")
    };
    let mut operations = std::collections::BTreeSet::new();
    let mut checked = 0;
    for case in cases {
        let input = get(case, "input");
        let output = get(case, "output");
        let wanted = output.to_value();
        if wanted.get("error").is_some() || wanted["structure_errors"] != json!([]) {
            continue;
        }
        // A cut above the sleeve: the reference writes it unchanged, ftx refuses it (FEATURE_PARITY.md;
        // `ftx-conformance/tests/alterations.rs` checks the refusal).
        if get(case, "id").dumps(None) == "\"slash_sleeve_length-800\"" {
            continue;
        }
        let typed = input.to_value();
        let op = typed["op"].as_str().unwrap();
        let source_text = get(input, "pattern").dumps(None);
        let mut request = typed["args"].clone();
        let args = request.as_object_mut().unwrap();
        args.insert("op".into(), json!(op));
        if let Some(seam) = args.remove("seam_id") {
            args.insert("seam".into(), seam);
        }
        if let Some(from) = args.remove("src_ref") {
            args.insert("from".into(), from);
        }
        if let Some(to) = args.remove("dst_ref") {
            args.insert("to".into(), to);
        }
        let other = input.get("source").map(|s| s.dumps(None));
        let result =
            ftx_wasm::alteration::apply(&source_text, &request.to_string(), other.as_deref())
                .unwrap_or_else(|e| panic!("{}: {e}", get(case, "id").dumps(None)));
        let result: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            result["pattern_json"],
            get(output, "doc").dumps(Some(1)) + "\n"
        );
        assert_eq!(result["why"], wanted["why"]);
        assert_eq!(source_text, get(input, "pattern").dumps(None));
        operations.insert(op.to_string());
        checked += 1;
    }
    assert_eq!(operations.len(), 5);
    assert!(
        checked >= 10,
        "only {checked} reference documents exercised"
    );
}

#[test]
fn direct_alterations_refuse_invalid_candidates_and_keep_exact_source_metadata_through_a_round() {
    let mut request = file_request();
    request["pattern"]["meta"]["source_sequence"] = json!(u64::MAX);
    request["pattern"]["meta"]["user_note"] = json!("original provenance");
    let source = request["pattern"].to_string();
    let moved: Value = serde_json::from_str(
        &ftx_wasm::alteration::apply(
            &source,
            r#"{"op":"move","piece":"front","vertex":"side_hem","dx":0,"dy":-2}"#,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let moved_text = moved["pattern_json"].as_str().unwrap();
    let spread: Value = serde_json::from_str(
        &ftx_wasm::alteration::apply(
            moved_text,
            r#"{"op":"slash-spread","piece":"front","axis":"x","at":50,"add":3}"#,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let final_text = spread["pattern_json"].as_str().unwrap();
    request["pattern"] = serde_json::from_str(final_text).unwrap();
    let history = request["pattern"]["meta"]["history"].as_array().unwrap();
    assert_eq!(history[history.len() - 2]["op"], "move");
    assert_eq!(history.last().unwrap()["op"], "slash-spread");
    let round = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap();
    let (_, bytes) = round
        .files
        .iter()
        .find(|(name, _)| name == "pattern.json")
        .unwrap();
    let saved: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(saved, request["pattern"]);
    assert_eq!(saved["meta"]["source_sequence"].as_u64(), Some(u64::MAX));
    assert_eq!(saved["meta"]["user_note"], "original provenance");
    assert!(
        round
            .files
            .iter()
            .any(|(name, _)| name == "validation.json")
    );
    assert!(round.files.iter().any(|(name, _)| name == "readiness.json"));
    for op in [
        r#"{"op":"move","piece":"front","vertex":"missing","dx":0,"dy":2}"#,
        r#"{"op":"slash-spread","piece":"front","axis":"z","at":0,"add":2}"#,
        r#"{"op":"move","piece":"front","vertex":"side_hem","dx":0,"dy":2,"ignored":true}"#,
        r#"{"op":"transfer-curve","from":"front.R/armhole","to":"front/armhole"}"#,
        r#"{"op":"cap-ease","piece":"sleeve","seams":["armhole_f_R","armhole_b_R"],"target":1000000}"#,
    ] {
        assert!(
            ftx_wasm::alteration::apply(&source, op, None).is_err(),
            "{op}"
        );
    }
    let square = r#"{"schema":"fabric-pattern/1","units":"mm","pieces":[{"id":"p","cut":{"qty":1},"vertices":{"a":[0,0],"b":[10,0],"c":[10,10],"d":[0,10]},"edges":[{"id":"ab","from":"a","to":"b"},{"id":"bc","from":"b","to":"c"},{"id":"cd","from":"c","to":"d"},{"id":"da","from":"d","to":"a"}]}],"seams":[]}"#;
    let refused = ftx_wasm::alteration::apply(
        square,
        r#"{"op":"slash-spread","piece":"p","axis":"x","at":5,"add":-10}"#,
        None,
    )
    .unwrap_err();
    assert!(refused.message.contains("structure errors"));
    assert!(
        ftx_wasm::alteration::targets(square).is_ok(),
        "source remains usable"
    );
}

#[test]
fn direct_alteration_targets_include_real_mirrored_and_unfolded_edges_and_text_budgets() {
    let source = file_request()["pattern"].to_string();
    let targets: Value =
        serde_json::from_str(&ftx_wasm::alteration::targets(&source).unwrap()).unwrap();
    let instances = targets["instances"].as_array().unwrap();
    for id in ["front.R", "front.L", "sleeve.R", "sleeve.L"] {
        assert!(instances.iter().any(|i| i["id"] == id), "{id}");
    }
    let back = instances.iter().find(|i| i["id"] == "back").unwrap();
    assert!(
        back["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e.as_str().unwrap().ends_with(".L"))
    );
    assert!(
        targets["seams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "side_R")
    );
    let front = targets["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "front")
        .unwrap();
    let controls = front["controls"].as_array().unwrap();
    assert!(
        !controls.is_empty(),
        "curved bolero front must expose controls"
    );
    let first = &controls[0];
    let moved: Value = serde_json::from_str(
        &ftx_wasm::alteration::apply(
            &source,
            &json!({
                "op": "move-control",
                "piece": "front",
                "edge": first["edge"],
                "control": first["control"],
                "dx": 2.0,
                "dy": -1.5
            })
            .to_string(),
            None,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(moved["why"].as_str().unwrap().contains("Moved control"));
    assert_eq!(moved["targets"]["pieces"], targets["pieces"]);
    assert!(ftx_wasm::alteration::targets(&" ".repeat(4 * 1024 * 1024 + 1)).is_err());
    assert!(ftx_wasm::alteration::apply(&source, &" ".repeat(16 * 1024 + 1), None).is_err());
}

#[test]
fn full_width_photo_seed_and_source_metadata_survive_an_ordinary_round() {
    let mut request = file_request();
    let mut photo = ftx_wasm::photo::Photo::new(
        include_bytes!("../../../tests/fixtures/photo/plain-letter-exif6.jpg"),
        "letter",
    )
    .unwrap()
    .measure(
        r#"{"arm_length":[[30,400],[530,400]]}"#,
        r#"{"seed":18446744073709551615}"#,
    )
    .unwrap();
    assert_eq!(photo["photo"]["bootstrap"]["seed"].as_u64(), Some(u64::MAX));
    // Synthetic photo evidence plus the public-prior records makes a complete primary file.
    let prior = &request["body"]["measurements"];
    photo["wearer"] = prior["wearer"].clone();
    photo["records"]
        .as_array_mut()
        .unwrap()
        .extend(prior["records"].as_array().unwrap().iter().cloned());
    request["body"]["measurements"] = photo;
    request["pattern"]["meta"]["source_sequence"] = json!(u64::MAX - 1);
    request["fit_spec"]["source_sequence"] = json!(u64::MAX);
    let original = request.clone();
    let round = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap();
    let saved = |name: &str| -> Value {
        serde_json::from_slice(&round.files.iter().find(|(n, _)| n == name).unwrap().1).unwrap()
    };
    let measurements = saved("measurements.json");
    assert_eq!(
        measurements["photo"]["bootstrap"]["seed"].as_u64(),
        Some(u64::MAX)
    );
    assert_eq!(
        measurements["photo"]["measurement_options"]["seed"].as_u64(),
        Some(u64::MAX)
    );
    assert_eq!(
        saved("pattern.json")["meta"]["source_sequence"].as_u64(),
        Some(u64::MAX - 1)
    );
    assert_eq!(
        saved("fit_spec.json")["source_sequence"].as_u64(),
        Some(u64::MAX)
    );
    assert_eq!(request, original);
}

#[test]
fn uploaded_records_override_a_poisoned_cache_in_every_round_document() {
    let fresh = file_request();
    let expected = ftx_wasm::page::run(&fresh.to_string(), TODAY, CREATED).unwrap();
    let mut stale = fresh.clone();
    stale["body"]["measurements"]["fused"]["chest"]["value_mm"] = json!(1111.0);
    stale["body"]["measurements"]["fused"]["waist"]["value_mm"] = json!(1234.0);
    let original = stale.clone();
    let got = ftx_wasm::page::run(&stale.to_string(), TODAY, CREATED).unwrap();
    assert!(
        got.files == expected.files,
        "round file bytes changed after cache poisoning"
    );
    assert!(
        got.zip == expected.zip,
        "ZIP bytes changed after cache poisoning"
    );
    assert!(
        got.page == expected.page,
        "page changed after cache poisoning"
    );
    assert_eq!(stale, original, "an upload is not rewritten");
}

#[test]
fn an_edited_record_drives_the_uploaded_body_and_bad_records_still_refuse() {
    let mut request = file_request();
    let data = &mut request["body"]["measurements"];
    data["wearer"]["reference"] = json!(false);
    let chest = data["records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["name"] == "chest")
        .unwrap();
    chest["value_mm"] = json!(620.0);
    chest["sigma_mm"] = json!(1.0);
    chest["provenance"] = json!("MEASURED_TAPE");
    chest["method"] = json!("test: synthetic edited tape target");
    let original = request.clone();
    let body = PyJson::from_value(&request["body"]);
    let got = ftx_wasm::page::body_file(&body, TODAY).unwrap();
    assert!(
        got["fused"]["chest"]["value_mm"].as_f64().unwrap() > 600.0,
        "{got}"
    );
    assert_eq!(got["fused"]["chest"]["primary_provenance"], "MEASURED_TAPE");
    assert_eq!(request, original);
    request["body"]["measurements"]["records"][0]["sigma_mm"] = json!(-1.0);
    let refused = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap_err();
    assert!(refused.contains("sigma"), "{refused}");
}

#[test]
fn a_ready_cache_cannot_promote_model_records_to_independent_evidence() {
    let mut request = file_request();
    let data = &mut request["body"]["measurements"];
    data["wearer"]["reference"] = json!(false);
    for record in data["records"].as_array_mut().unwrap() {
        record["provenance"] = json!("MEASURED_TAPE");
        record["method"] = json!("test: synthetic independent tape control");
        let sigma = if record.get("sigma_deg").is_some() {
            "sigma_deg"
        } else {
            "sigma_mm"
        };
        record[sigma] = json!(1.0);
    }
    let measured = ftx_measure::fuse(data, true).unwrap();
    *data = measured;
    let control = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap();
    assert_eq!(control.page.to_value()["readiness"]["status"], "READY");
    for record in request["body"]["measurements"]["records"]
        .as_array_mut()
        .unwrap()
    {
        record["provenance"] = json!("MODEL_FIT");
        record["method"] = json!("test: model estimate, not an independent measurement");
    }
    let got = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap();
    assert_eq!(got.page.to_value()["readiness"]["status"], "NOT_READY");
    assert_eq!(got.page.to_value()["status"], "MEASUREMENTS_NOT_READY");
    let bytes = &got
        .files
        .iter()
        .find(|(name, _)| name == "measurements.json")
        .unwrap()
        .1;
    let saved: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(saved["fused"]["chest"]["primary_provenance"], "MODEL_FIT");
}

fn photo_body() -> (Value, String) {
    let photo = ftx_wasm::photo::Photo::new(
        include_bytes!("../../../tests/fixtures/photo/plain-letter-exif6.jpg"),
        "letter",
    )
    .unwrap()
    .measure(r#"{"arm_length":[[30,400],[530,400]]}"#, "{}")
    .unwrap();
    let text = serde_json::to_string_pretty(&photo).unwrap() + "\n";
    (
        json!({"mode":"tape","stature_cm":92,"age_months":30,
            "tape":{"chest":54,"waist":50},
            "supplemental_same_wearer":true,"supplemental_measurements":[text]}),
        text,
    )
}

#[test]
fn supplemental_photo_records_join_tape_through_ordinary_fusion_and_the_full_round() {
    let (body, text) = photo_body();
    let original = body.clone();
    let got = ftx_wasm::page::body_file(&PyJson::from_value(&body), TODAY).unwrap();
    let mut base = body.clone();
    base.as_object_mut()
        .unwrap()
        .remove("supplemental_measurements");
    let mut expected = ftx_wasm::page::body_file(&PyJson::from_value(&base), TODAY).unwrap();
    let photo: Value = serde_json::from_str(&text).unwrap();
    expected["records"]
        .as_array_mut()
        .unwrap()
        .extend(photo["records"].as_array().unwrap().clone());
    let fused = ftx_measure::fuse(&expected, true).unwrap();
    assert_eq!(got["fused"], fused["fused"]);
    assert_eq!(got["records"], expected["records"]);
    assert_eq!(got["measurement_imports"], json!([text]));
    assert!(got["taken_on"].is_null());
    assert_eq!(got["measurement_primary_taken_on"], TODAY);
    assert_eq!(
        got["fused"]["arm_length"]["primary_provenance"],
        "PHOTO_ESTIMATED"
    );
    assert_eq!(body, original);
    let request = json!({"body":body,"program":"zouave_bolero"});
    let round = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap();
    let direct = ftx_wasm::page::run(
        &json!({"body":{"mode":"file","measurements":got},
        "program":"zouave_bolero"})
        .to_string(),
        TODAY,
        CREATED,
    )
    .unwrap();
    assert_eq!(round.files, direct.files);
    assert_eq!(round.zip, direct.zip);
    assert_eq!(round.page, direct.page);
    if let Some(dir) = std::env::var_os("FTX_EVIDENCE_REPLAY_DIR") {
        use std::io::Write;
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [
            ("request.json".to_string(), request.to_string().into_bytes()),
            ("photo-measurements.json".to_string(), text.into_bytes()),
        ]
        .into_iter()
        .chain(round.files.into_iter().filter(|(name, _)| {
            [
                "measurements.json",
                "pattern.json",
                "readiness.json",
                "fit_spec.json",
            ]
            .contains(&name.as_str())
        })) {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(name))
                .unwrap();
            file.write_all(&bytes).unwrap();
        }
    }
}

#[test]
fn supplemental_dates_caches_and_readiness_keep_the_original_evidence_authority() {
    let (mut body, text) = photo_body();
    let mut photo: Value = serde_json::from_str(&text).unwrap();
    photo["taken_on"] = json!("2026-08-01");
    photo["fused"]["arm_length"] = json!({"value_mm":9999});
    body["supplemental_measurements"] = json!([photo.to_string()]);
    let got = ftx_wasm::page::body_file(&PyJson::from_value(&body), TODAY).unwrap();
    assert_eq!(got["taken_on"], "2026-08-01");
    assert!(got["fused"]["arm_length"]["value_mm"].as_f64().unwrap() < 300.0);
    photo["records"] = json!([ftx_measure::make_record(
        "chest",
        700.0,
        1.0,
        "PHOTO_ESTIMATED",
        "synthetic conflicting observation",
        None,
        ""
    )
    .unwrap()]);
    body["supplemental_measurements"] = json!([photo.to_string()]);
    let conflict = ftx_wasm::page::body_file(&PyJson::from_value(&body), TODAY).unwrap();
    assert!(
        conflict["fused"]["chest"]["flags"]
            .as_array()
            .unwrap()
            .contains(&json!("REMEASURE"))
    );

    let mut ready = file_request()["body"]["measurements"].clone();
    ready["wearer"]["reference"] = json!(false);
    for r in ready["records"].as_array_mut().unwrap() {
        r["provenance"] = json!("MODEL_FIT");
        r["sigma_mm"] = json!(1.0);
    }
    body = json!({"mode":"file","measurements":ready,"supplemental_same_wearer":true,
        "supplemental_measurements":[text]});
    let round = ftx_wasm::page::run(
        &json!({"body":body,"program":"zouave_bolero"}).to_string(),
        TODAY,
        CREATED,
    )
    .unwrap();
    assert_eq!(round.page.to_value()["readiness"]["status"], "NOT_READY");
    let body = ftx_wasm::page::body_file(&PyJson::from_value(&body), TODAY).unwrap();
    assert_eq!(body["fused"]["chest"]["primary_provenance"], "MODEL_FIT");
}

#[test]
fn a_known_forms_own_values_come_back_unchanged_when_its_file_asks_for_no_chart() {
    let mut form = file_request()["body"]["measurements"].clone();
    form["wearer"]["reference"] = json!(false);
    for r in form["records"].as_array_mut().unwrap() {
        r["provenance"] = json!("MODEL_FIT");
        if let Some(mm) = r["value_mm"].as_f64() {
            r["value_mm"] = json!(mm + 7.0);
        }
    }
    let fused = |form: &Value| {
        let body = json!({"mode":"file","measurements":form});
        ftx_wasm::page::body_file(&PyJson::from_value(&body), TODAY).unwrap()
    };
    let hip = |v: &Value| v["fused"]["hip"]["value_mm"].as_f64().unwrap();
    let own = form["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "hip")
        .unwrap()["value_mm"]
        .as_f64()
        .unwrap();
    assert!((hip(&fused(&form)) - own).abs() > 1.0);
    form["chart_priors"] = json!(false);
    assert!((hip(&fused(&form)) - own).abs() < 0.06);
    // The round saves the choice with the records: the drape and the body check read that file.
    let round = ftx_wasm::page::run(
        &json!({"body":{"mode":"file","measurements":form},"program":"zouave_bolero"}).to_string(),
        TODAY,
        CREATED,
    )
    .unwrap();
    let (_, saved) = round
        .files
        .iter()
        .find(|(name, _)| name == "measurements.json")
        .unwrap();
    let saved: Value = serde_json::from_slice(saved).unwrap();
    assert_eq!(saved["chart_priors"], false);
    assert_eq!(
        ftx_measure::fuse(&saved, true).unwrap()["fused"],
        saved["fused"]
    );
}

#[test]
fn supplemental_sources_refuse_bad_identity_schema_records_and_budgets() {
    let (body, text) = photo_body();
    let reject = |b: Value, message: &str| {
        let error = ftx_wasm::page::body_file(&PyJson::from_value(&b), TODAY).unwrap_err();
        assert!(error.contains(message), "{error}");
    };
    let mut b = body.clone();
    b["supplemental_same_wearer"] = json!(false);
    reject(b, "same wearer");
    let mut b = body.clone();
    b["mode"] = json!("chart");
    reject(b, "size-chart demo");
    let mut b = body.clone();
    b["supplemental_measurements"] = json!({});
    reject(b, "list");
    let mut b = body.clone();
    b["supplemental_measurements"] = json!([{}]);
    reject(b, "JSON text");
    let mut b = body.clone();
    b["supplemental_measurements"] = json!(["{}"]);
    reject(b, "schema");
    let mut b = body.clone();
    b["supplemental_measurements"] = json!([text, text]);
    reject(b, "twice");
    let mut b = body.clone();
    b["supplemental_measurements"] = json!(vec![text.clone(); 9]);
    reject(b, "1–8");
    let mut b = body.clone();
    b["supplemental_measurements"] = json!([" ".repeat(16 * 1024 * 1024 + 1)]);
    reject(b, "16 MiB");
    let mut photo: Value = serde_json::from_str(&text).unwrap();
    photo["wearer"]["reference"] = json!(true);
    let mut b = body.clone();
    b["supplemental_measurements"] = json!([photo.to_string()]);
    reject(b, "reference wearer");
    photo["wearer"]["reference"] = json!(false);
    photo["records"][0]["sigma_mm"] = json!(-1);
    let mut b = body.clone();
    b["supplemental_measurements"] = json!([photo.to_string()]);
    reject(b, "sigma");
    photo["records"][0]["sigma_mm"] = json!(3);
    photo["records"] = json!(vec![photo["records"][0].clone(); 4096]);
    let mut b = body;
    b["supplemental_measurements"] = json!([photo.to_string()]);
    reject(b, "4096");
}

#[test]
fn the_page_round_takes_the_command_line_export_options() {
    // The reference webapp's taped bolero round (183 export checks pass); its request has no `export` object.
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/oracle/web/webapp.json");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let base = doc["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "tape-bolero")
        .unwrap()["input"]
        .clone();
    let with = |export: Value| {
        let mut request = base.clone();
        request["export"] = export;
        request
    };
    let master = |request: &Value| -> Vec<u8> {
        let round = ftx_wasm::page::run(&request.to_string(), TODAY, CREATED).unwrap();
        round
            .files
            .iter()
            .find(|(name, _)| name.starts_with("exports/") && name.ends_with("_master_mm.svg"))
            .unwrap()
            .1
            .clone()
    };
    let plain = master(&base);
    // An empty object, or the defaults spelt out, exports exactly what no object does.
    assert_eq!(master(&with(json!({}))), plain);
    assert_eq!(
        master(&with(
            json!({"mitre_limit": 4, "projector_width": 1500, "unfold": false})
        )),
        plain
    );
    // A seam allowance of 25 mm redraws every cut line in the master.
    assert_ne!(master(&with(json!({"sa": 25}))), plain);
    // Misspelt, mistyped and out-of-range options are refused, as the flags are.
    for (bad, says) in [
        (json!({"seam_allowance": 10}), "unknown export option"),
        (json!({"sa": "ten"}), "must be a number"),
        (json!({"unfold": 1}), "true or false"),
        (json!([1]), "must be an object"),
        (json!({"sa": -1}), "seam allowance"),
        (json!({"mitre_limit": 0}), "mitre_limit"),
        (json!({"projector_width": 0}), "projector"),
        (json!({"layout_width": -10}), "layout_width"),
    ] {
        let err = ftx_wasm::page::run(&with(bad.clone()).to_string(), TODAY, CREATED).unwrap_err();
        assert!(err.contains(says), "{bad} -> {err}");
    }
    // Out-of-range export options also refuse up front when validation skips exports (e.g. UNSCALED).
    let unscaled = json!({
        "body": {"mode": "chart", "stature_cm": 92},
        "pattern": {
            "schema": "fabric-pattern/1",
            "style": "UNSCALED",
            "units": "mm",
            "meta": {"scale_status": "UNSCALED"},
            "pieces": [{
                "id": "p1",
                "name": "P1",
                "cut": {"qty": 1},
                "vertices": {"a": [0, 0], "b": [100, 0], "c": [100, 100], "d": [0, 100]},
                "edges": [
                    {"id": "e1", "from": "a", "to": "b"},
                    {"id": "e2", "from": "b", "to": "c"},
                    {"id": "e3", "from": "c", "to": "d"},
                    {"id": "e4", "from": "d", "to": "a"}
                ]
            }],
            "seams": []
        },
        "export": {"sa": -1}
    });
    let err = ftx_wasm::page::run(&unscaled.to_string(), TODAY, CREATED).unwrap_err();
    assert!(err.contains("seam allowance"), "{err}");
}

#[test]
fn browser_round_refuses_malformed_fit_spec_unknown_body_mode_and_non_object_tape() {
    let pattern = json!({
        "schema": "fabric-pattern/1",
        "style": "PANEL",
        "units": "mm",
        "pieces": [{
            "id": "p1",
            "name": "P1",
            "cut": {"qty": 1},
            "grain": [[10, 10], [10, 90]],
            "vertices": {"a": [0, 0], "b": [100, 0], "c": [100, 100], "d": [0, 100]},
            "edges": [
                {"id": "e1", "from": "a", "to": "b"},
                {"id": "e2", "from": "b", "to": "c"},
                {"id": "e3", "from": "c", "to": "d"},
                {"id": "e4", "from": "d", "to": "a"}
            ]
        }],
        "seams": []
    });

    // Omitted and null fit_spec still fall back to default_fit_spec.
    for extra in [None, Some(Value::Null)] {
        let mut req = json!({
            "body": {"mode": "chart", "stature_cm": 92},
            "pattern": pattern,
        });
        if let Some(v) = extra {
            req["fit_spec"] = v;
        }
        let round = ftx_wasm::page::run(&req.to_string(), TODAY, CREATED).unwrap();
        assert_eq!(round.page.to_value()["basis"]["flat"], "CONVERGED");
    }

    // Swapped or malformed fit_spec must refuse rather than silently validating zero points.
    for bad in [
        json!({}),
        json!([]),
        json!("fit"),
        json!({"schema": "fabric-measurements/1", "records": []}),
        json!({"points": "oops"}),
        json!({"points": null}),
    ] {
        let req = json!({
            "body": {"mode": "chart", "stature_cm": 92},
            "pattern": pattern,
            "fit_spec": bad,
        });
        let err = ftx_wasm::page::run(&req.to_string(), TODAY, CREATED).unwrap_err();
        assert!(
            err.contains("fit spec must be an object with a points list"),
            "{bad} -> {err}"
        );
    }

    // Unknown or mistyped body modes must refuse instead of falling through to tape/chart.
    for bad_mode in [json!("charts"), json!("files"), json!(123), json!(false)] {
        let req = json!({
            "body": {"mode": bad_mode, "stature_cm": 92},
            "program": "fez",
        });
        let err = ftx_wasm::page::run(&req.to_string(), TODAY, CREATED).unwrap_err();
        assert!(err.contains("unknown body mode"), "{bad_mode} -> {err}");
    }

    // Non-object tape payloads must refuse instead of silently dropping all readings.
    for bad_tape in [json!([54, 53]), json!("chest=54"), json!(54)] {
        let req = json!({
            "body": {"mode": "tape", "stature_cm": 92, "tape": bad_tape},
            "program": "fez",
        });
        let err = ftx_wasm::page::run(&req.to_string(), TODAY, CREATED).unwrap_err();
        assert!(
            err.contains("tape measurements must be an object"),
            "{bad_tape} -> {err}"
        );
    }
}

#[test]
fn flat_preview_png_matches_trace_review_highlights_failures_and_refuses_bad_reports() {
    let req = json!({"body": {"mode": "chart", "stature_cm": 92}, "program": "zouave_bolero"});
    let round = ftx_wasm::page::run(&req.to_string(), TODAY, CREATED).unwrap();
    let pattern_text = String::from_utf8(
        round
            .files
            .iter()
            .find(|(name, _)| name == "pattern.json")
            .unwrap()
            .1
            .clone(),
    )
    .unwrap();
    let validation_text = String::from_utf8(
        round
            .files
            .iter()
            .find(|(name, _)| name == "validation.json")
            .unwrap()
            .1
            .clone(),
    )
    .unwrap();
    let pattern = ftx_pattern::Pattern::new(serde_json::from_str(&pattern_text).unwrap());
    let validation: Value = serde_json::from_str(&validation_text).unwrap();

    let labelled =
        ftx_wasm::alteration::flat_preview_png(&pattern_text, Some(&validation_text), true)
            .unwrap();
    let expected = ftx_trace::review::flat_preview(&pattern, Some(&validation), true).unwrap();
    assert_eq!(labelled, expected);

    let count_bgr = |png: &[u8], colour: [u8; 3]| -> usize {
        let img = ftx_trace::raster::load_png(png).unwrap();
        img.data
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|px| **px == colour)
            .count()
    };
    assert_eq!(count_bgr(&labelled, [30, 30, 220]), 0);
    assert!(count_bgr(&labelled, [30, 30, 170]) > 200);
    assert!(count_bgr(&labelled, [190, 80, 25]) > 200);

    // Move front/side_hem so the side seam fails, re-run the browser round, and check red seam pixels.
    let altered = serde_json::from_str::<Value>(
        &ftx_wasm::alteration::apply(
            &pattern_text,
            &json!({"op": "move", "piece": "front", "vertex": "side_hem", "dx": 0.0, "dy": -20.0})
                .to_string(),
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let damaged_text = altered["pattern_json"].as_str().unwrap();
    let damaged_req = json!({
        "body": {"mode": "chart", "stature_cm": 92},
        "pattern": serde_json::from_str::<Value>(damaged_text).unwrap(),
    });
    let damaged_round = ftx_wasm::page::run(&damaged_req.to_string(), TODAY, CREATED).unwrap();
    let damaged_validation = String::from_utf8(
        damaged_round
            .files
            .iter()
            .find(|(name, _)| name == "validation.json")
            .unwrap()
            .1
            .clone(),
    )
    .unwrap();
    let damaged_png =
        ftx_wasm::alteration::flat_preview_png(damaged_text, Some(&damaged_validation), true)
            .unwrap();
    assert!(count_bgr(&damaged_png, [30, 30, 220]) > 100);

    // Omitted validation succeeds with zero failing-seam red pixels.
    let unchecked = ftx_wasm::alteration::flat_preview_png(damaged_text, None, true).unwrap();
    assert_eq!(count_bgr(&unchecked, [30, 30, 220]), 0);

    // Non-validation JSON (fit spec, readiness, round record) and BLOCKED reports refuse fail-closed.
    for bad in [
        json!({}),
        json!({"status": "READY"}),
        json!({"status": "NOT_CONVERGED", "validation": {}}),
        json!({"status": "CONVERGED"}),
        json!({"status": "CONVERGED", "structure_errors": []}),
    ] {
        let err =
            ftx_wasm::alteration::flat_preview_png(&pattern_text, Some(&bad.to_string()), true)
                .unwrap_err();
        assert!(err.message.contains("validation report"), "{bad} -> {err}");
    }
    let blocked = json!({"status": "BLOCKED", "structure_errors": ["front: bad edge"]});
    let err =
        ftx_wasm::alteration::flat_preview_png(&pattern_text, Some(&blocked.to_string()), true)
            .unwrap_err();
    assert!(err.message.contains("BLOCKED"), "{err}");
}
