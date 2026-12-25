//! Known answers from spec 02 D.5, plus refusal and boundary regressions. All values synthetic.

use ftx_measure::{
    NAMES, canonical_name, catalogue, date_day, definition, fuse, fuse_one, make_record,
    normalize_record, parse_value, validate,
};
use serde_json::{Value, json};

fn record(name: &str, value: f64, sigma: f64, source: &str) -> Value {
    make_record(name, value, sigma, source, source, None, "").unwrap()
}

fn chest(value: f64, sigma: f64, source: &str) -> Value {
    record("chest", value, sigma, source)
}

fn prior() -> Value {
    let mut p = chest(540.0, 30.0, "CHART_PRIOR");
    p["p1_p99_mm"] = json!([470.2, 609.8]);
    p["auto_prior"] = json!(true);
    p
}

#[test]
fn catalogue_units_aliases_and_calendar() {
    assert_eq!(catalogue().as_object().unwrap().len(), 35);
    for name in NAMES {
        let d = definition(name).unwrap();
        assert!(d["how"].as_str().unwrap().len() > 5);
        assert!(d["definition_id"].as_str().is_some());
    }
    assert_eq!(canonical_name(" Upper-Arm Girth "), "upper_arm");
    assert_eq!(canonical_name("custom-field"), "custom_field");
    assert_eq!(parse_value("21.5in", "mm").unwrap(), 546.1);
    assert_eq!(parse_value("55CM", "mm").unwrap(), 550.0);
    assert_eq!(parse_value("18°", "deg").unwrap(), 18.0);
    assert!(parse_value("18", "mm").is_err());
    assert!(parse_value("18cm", "deg").is_err());
    for bad in ["NaNmm", "infmm", "1e3mm", ".5mm", "5.mm", "1 cm junk"] {
        assert!(parse_value(bad, "mm").is_err(), "{bad}");
    }
    assert_eq!(date_day("1970-01-01"), Some(719163));
    assert_eq!(
        date_day("2024-03-01").unwrap() - date_day("2024-02-28").unwrap(),
        2
    );
    for bad in [
        "2026-02-29",
        "1900-02-29",
        "0000-01-01",
        "2026-00-10",
        "99999-01-01",
        "é026-01-01",
    ] {
        assert!(date_day(bad).is_none());
    }
}

#[test]
fn validation_rejects_wrong_dimensions_booleans_and_nonpositive_sigma() {
    let mut data =
        json!({"schema": "fabric-measurements/1", "wearer": {}, "records": [], "fused": {}});
    assert!(validate(&data).is_empty());
    data["records"] = json!([{"name": "shoulder_slope", "value_mm": 18}]);
    assert!(validate(&data)[0].contains("is an angle"));
    data["records"] = json!([chest(550.0, 10.0, "MEASURED_TAPE")]);
    data["records"][0]["value_mm"] = json!(true);
    data["records"][0]["sigma_mm"] = json!(0);
    assert_eq!(validate(&data).len(), 2);
    for bad in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        assert!(make_record("chest", 550.0, bad, "MEASURED_TAPE", "tape", None, "").is_err());
    }
    assert!(make_record("chest", f64::NAN, 10.0, "MEASURED_TAPE", "tape", None, "").is_err());
}

#[test]
fn nonpositive_catalogue_lengths_refuse_at_every_evidence_boundary() {
    for name in NAMES.into_iter().filter(|name| !name.ends_with("_deg")) {
        for value in [-500.0, -0.0, 0.0] {
            assert!(make_record(name, value, 1.0, "MEASURED_TAPE", "tape", None, "").is_err());
            let input = json!({"name":name,"value_mm":value,"sigma_mm":1.0,
                "provenance":"MEASURED_TAPE","method":"tape"});
            assert!(normalize_record(&input).is_err(), "{name} {value}");
            assert!(fuse_one(name, std::slice::from_ref(&input), None, false).is_err());
            let data = json!({"schema":"fabric-measurements/1","wearer":{},"records":[input]});
            assert!(!validate(&data).is_empty(), "{name} {value}");
            assert!(fuse(&data, true).is_err());
        }
    }
    let mut prior = prior();
    prior["value_mm"] = json!(0.0);
    assert!(fuse_one("chest", &[], Some(&prior), true).is_err());
    assert!(make_record("head-girth", -1.0, 1.0, "MEASURED_TAPE", "tape", None, "").is_err());
    for value in [0.0, -920.0] {
        let data = json!({"schema":"fabric-measurements/1","wearer":{"stature_mm":value},
            "records":[record("stature",920.0,1.0,"MEASURED_TAPE")]});
        assert!(!validate(&data).is_empty());
        assert!(fuse(&data, true).is_err());
    }
}

#[test]
fn normalization_cannot_create_an_impossible_length_or_round_a_positive_one_to_zero() {
    for value in [5.0, 10.0, 10.01] {
        let input = make_record(
            "waist",
            value,
            1.0,
            "MEASURED_TAPE",
            "tape",
            Some("CPSC77:66-navel"),
            "",
        )
        .unwrap();
        let normalized = normalize_record(&input);
        if value <= 10.0 {
            assert!(normalized.is_err());
        } else {
            let (normalized, status) = normalized.unwrap();
            assert_eq!(status, "normalized");
            let fused = fuse_one("waist", std::slice::from_ref(&normalized), None, false)
                .unwrap()
                .unwrap();
            assert_eq!(fused["value_mm"], normalized["value_mm"]);
            assert_eq!(fused["sources"][0]["value_mm"], normalized["value_mm"]);
        }
    }
    // Direct callers can supply uncanonicalized aliases: their source receipts keep tiny lengths.
    let alias = json!({"name":"head-girth","value_mm":0.01,"sigma_mm":1.0,
        "provenance":"MEASURED_TAPE","method":"tape"});
    let fused = fuse_one("head-girth", &[alias], None, false)
        .unwrap()
        .unwrap();
    assert_eq!(fused["value_mm"], 0.01);
    assert_eq!(fused["sources"][0]["value_mm"], 0.01);

    // Unknown application fields and signed angles have no catalogue length domain.
    for name in ["shoulder_slope", "custom_offset", "custom_angle_deg"] {
        for value in [-10.0, 0.0] {
            let record = record(name, value, 1.0, "MEASURED_TAPE");
            let data = json!({"schema":"fabric-measurements/1","wearer":{},"records":[record]});
            assert!(validate(&data).is_empty());
            let fused = fuse(&data, false).unwrap();
            let key = format!("value_{}", ftx_measure::unit(name));
            assert_eq!(fused["fused"][canonical_name(name)][key], value);
        }
    }
}

#[test]
fn independent_sources_and_optional_prior_match_d5() {
    let tape = chest(550.0, 10.0, "MEASURED_TAPE");
    let photo = chest(570.0, 20.0, "PHOTO_ESTIMATED");
    let p = prior();
    let f = fuse_one("chest", &[tape.clone(), photo], Some(&p), false)
        .unwrap()
        .unwrap();
    assert_eq!(f["value_mm"], 554.0);
    assert_eq!(f["sigma_mm"], 8.9);
    assert_eq!(f["z_max"], 0.89);
    assert_eq!(f["sources"][0]["weight"], 0.8);
    assert_eq!(f["sources"][1]["weight"], 0.2);
    assert_eq!(f["sources"][2]["used"], false);
    let f = fuse_one("chest", &[tape], Some(&p), true).unwrap().unwrap();
    assert_eq!(f["value_mm"], 549.0);
    assert_eq!(f["sigma_mm"], 9.5);
}

#[test]
fn fusion_preserves_positive_uncertainty_below_display_precision() {
    for (name, value, sigma, displayed, key) in [
        ("chest", 550.0, 0.01, 0.01, "sigma_mm"),
        ("chest", 550.0, 1e-200, 1e-200, "sigma_mm"),
        ("shoulder_slope_deg", 18.0, 0.001, 0.001, "sigma_deg"),
        ("chest", 550.0, 1.234, 1.2, "sigma_mm"),
    ] {
        let data = json!({"schema":"fabric-measurements/1", "wearer":{},
            "records":[record(name, value, sigma, "MEASURED_TAPE")]});
        let fused = fuse(&data, false).unwrap();
        assert_eq!(fused["records"], data["records"]);
        assert_eq!(fused["fused"][name][key], displayed);
        assert_eq!(fused["fused"][name]["sources"][0][key], displayed);
        let saved: Value = serde_json::from_str(&fused.to_string()).unwrap();
        assert_eq!(fuse(&saved, false).unwrap(), fused);
    }

    let fused = fuse_one(
        "chest",
        &[
            chest(550.0, 0.01, "MEASURED_TAPE"),
            chest(550.0, 0.01, "PHOTO_ESTIMATED"),
        ],
        None,
        false,
    )
    .unwrap()
    .unwrap();
    let expected = 0.01 / 2.0_f64.sqrt();
    assert_eq!(fused["sigma_mm"], expected);
    for source in fused["sources"].as_array().unwrap() {
        assert_eq!(source["sigma_mm"], 0.01);
        assert_eq!(source["weight"], 0.5);
    }
}

#[test]
fn disagreement_and_outliers_do_not_hide_behind_the_prior() {
    for (photo, expected, flag) in [(640.0, 550.0, "REMEASURE"), (610.0, 562.0, "Z_WARN")] {
        let f = fuse_one(
            "chest",
            &[
                chest(550.0, 10.0, "MEASURED_TAPE"),
                chest(photo, 20.0, "PHOTO_ESTIMATED"),
            ],
            Some(&prior()),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(f["value_mm"], expected);
        assert_eq!(f["flags"], json!([flag]));
        // notes are a list, as the reference writes them
        assert!(
            f["notes"][0]
                .as_str()
                .unwrap()
                .contains(if flag == "REMEASURE" {
                    "not fused"
                } else {
                    "fused, but check"
                })
        );
    }
    let f = fuse_one(
        "chest",
        &[chest(700.0, 10.0, "MEASURED_TAPE")],
        Some(&prior()),
        true,
    )
    .unwrap()
    .unwrap();
    assert_eq!(f["value_mm"], 700.0);
    assert_eq!(f["flags"], json!(["VERIFY_OUT_OF_BOUNDS"]));
    assert_eq!(f["sources"][1]["weight"], 0.0);
    assert_eq!(f["sources"][1]["used"], false);
}

#[test]
fn repeated_tape_measurements_are_not_independent() {
    let obs: Vec<Value> = [250.0, 255.0, 252.0]
        .into_iter()
        .map(|v| record("neck_base", v, 10.0, "MEASURED_TAPE"))
        .collect();
    let f = fuse_one("neck_base", &obs, None, false).unwrap().unwrap();
    assert_eq!(f["value_mm"], 252.0);
    assert_eq!(f["sigma_mm"], 10.0);
    assert_eq!(f["sources"][0]["n_repeats"], 3);
    assert_eq!(f["sources"][0]["note"], "3 repeats: median, spread 2.5");
    let wide = [
        chest(500.0, 10.0, "MEASURED_TAPE"),
        chest(600.0, 10.0, "MEASURED_TAPE"),
    ];
    let f = fuse_one("chest", &wide, None, false).unwrap().unwrap();
    assert_eq!(f["sigma_mm"], 70.7);
    assert_eq!(f["flags"], json!(["REPEATS_COLLAPSED", "REPEATS_SPREAD"]));
}

#[test]
fn definition_offsets_exclusions_and_prior_only() {
    let r = make_record(
        "waist",
        500.0,
        15.0,
        "MEASURED_TAPE",
        "tape",
        Some("CPSC77:66-navel"),
        "",
    )
    .unwrap();
    let (n, status) = normalize_record(&r).unwrap();
    assert_eq!(status, "normalized");
    let f = fuse_one("waist", &[n], None, false).unwrap().unwrap();
    assert_eq!(f["value_mm"], 490.0);
    assert_eq!(f["sigma_mm"], 15.8);
    let r = make_record(
        "inseam",
        330.0,
        20.0,
        "MEASURED_TAPE",
        "tape",
        Some("ISO8559-1:5.7.6"),
        "",
    )
    .unwrap();
    assert_eq!(normalize_record(&r).unwrap().1, "excluded");
    let p = prior();
    assert_eq!(
        fuse_one("chest", &[], Some(&p), true).unwrap().unwrap()["flags"],
        json!(["PRIOR_ONLY"])
    );
    assert!(fuse_one("chest", &[], None, false).unwrap().is_none());
}

#[test]
fn values_on_a_rounding_tie_and_chart_limits_round_as_the_reference_does() {
    // invented readings; expected values from the reference's `fuse` (measurements.py at 88e03965)
    let rec = |name: &str, value: f64, sigma: f64, source: &str, method: &str, id: Option<&str>| {
        make_record(name, value, sigma, source, method, id, "").unwrap()
    };
    let tape = "MEASURED_TAPE";
    let file = |records: Vec<Value>| json!({"schema": "fabric-measurements/1", "wearer": {"label": "x"}, "records": records});
    let rise = file(vec![rec(
        "body_rise",
        197.05,
        23.8,
        tape,
        "tape",
        Some("SKILL:body-rise-standing"),
    )]);
    assert_eq!(
        fuse(&rise, false).unwrap()["fused"]["body_rise"]["value_mm"],
        212.0
    );
    let shoulder = file(vec![
        rec("shoulder_length", 80.0, 9.6, tape, "photo", None),
        rec(
            "shoulder_length",
            81.6,
            9.6,
            tape,
            "photo",
            Some("OTTOBRE:shoulder-length"),
        ),
        rec(
            "shoulder_length",
            79.9,
            9.6,
            tape,
            "",
            Some("OTTOBRE:shoulder-length"),
        ),
    ]);
    let fused = &fuse(&shoulder, false).unwrap()["fused"]["shoulder_length"];
    assert_eq!(
        (&fused["value_mm"], &fused["sigma_mm"]),
        (&json!(80.4), &json!(6.8))
    );
    // a chart prior written in the file carries no limits of its own: they are computed, then stored to 0.1 mm
    let own_prior = file(vec![
        rec("chest", 551.0, 5.0, tape, "tape", None),
        rec("chest", 540.0, 12.34, "CHART_PRIOR", "chart", None),
    ]);
    let fused = &fuse(&own_prior, true).unwrap()["fused"]["chest"];
    assert_eq!(fused["value_mm"], 549.4);
    assert_eq!(fused["p1_p99_mm"], json!([511.3, 568.7]));
}

#[test]
fn ties_extreme_uncertainty_and_invalid_prior() {
    let f = fuse_one(
        "chest",
        &[
            chest(550.0, 10.0, "MEASURED_TAPE"),
            chest(550.0, 10.0, "PHOTO_ESTIMATED"),
        ],
        None,
        false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(f["primary_provenance"], "MEASURED_TAPE");
    let f = fuse_one(
        "chest",
        &[chest(550.0, 1e-200, "MEASURED_TAPE")],
        None,
        false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(f["value_mm"], 550.0);
    let mut p = prior();
    p["p1_p99_mm"] = json!([600, 400]);
    assert!(fuse_one("chest", &[], Some(&p), true).is_err());
}
