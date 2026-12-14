//! Fixed-pattern material substitution through actual manufacturing, not mocked planner outputs.
use ftx_export::{cutting::CutPlan, material_study::Request, sewing::SewPlan};
use ftx_pattern::{Pattern, material_binding::Changes};
use serde_json::{Value, json};

const PATTERN: &str =
    include_str!("../../../tests/fixtures/materials/synthetic-sewing-pattern.json");
const SEW: &str = include_str!("../../../tests/fixtures/materials/synthetic-sewing-options.json");

fn selection(id: &str, width: f64, thickness: f64) -> Value {
    let mut raw: Value = serde_json::from_str(PATTERN).unwrap();
    raw = raw["fabric"]["material"].clone();
    raw["id"] = json!(id);
    raw["record"]["id"] = json!(id);
    for (key, value, unit) in [
        ("width", width, "m"),
        ("thickness", thickness, "mm"),
        ("areal_density", 0.2, "kg/m2"),
    ] {
        raw["record"]["properties"][key] = json!({"value":value,"unit":unit,"evidence":"estimate","source":"test","method":"Synthetic software test observation"});
    }
    raw
}
fn variant(key: &str, selection: Value) -> Value {
    json!({"key":key,"changes":{"schema":"ftx-material-bindings/1","default":selection}})
}
fn quote(id: &str) -> Value {
    json!({"offer_id":format!("synthetic/{id}"),"material_id":id,"supplier":"Synthetic only","sku":id,
        "price":10.,"quantity":1.,"unit":"linear_meter","minimum_quantity":0.1,"order_increment":0.1,
        "currency":"USD","region":"test","quality":"synthetic","terms":"no-shipping",
        "observed_on":"2026-10-15","available":true,"source":"test:study-quote","source_sha256":"0".repeat(64)})
}
fn request() -> Request {
    let mut missing = selection("missing-width", 0.1, 0.4);
    missing["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("width");
    serde_json::from_value(json!({"schema":"ftx-material-study/1",
        "variants":[variant("wide",selection("wide",0.1,0.4)),variant("narrow",selection("narrow",0.06,0.4)),
            variant("thick",selection("thick",0.1,2.)),variant("missing-width",missing),variant("unknown",json!({"id":"no-such-material"}))],
        "cutting":{"copies":1,"gap_mm":2.,"edge_margin_mm":0.,"end_margin_mm":0.},
        "sewing":serde_json::from_str::<Value>(SEW).unwrap(),
        "purchasing":{"quotes":{"schema":"ftx-textile-quotes/1","quotes":[quote("wide"),quote("narrow")]},
            "market":{"currency":"USD","region":"test","quality":"synthetic","terms":"no-shipping","as_of":"2026-10-15","max_age_days":1}}
    })).unwrap()
}
fn evaluate(r: &Request, p: &Pattern) -> Value {
    serde_json::to_value(r.evaluate(p).unwrap()).unwrap()
}
fn row<'a>(report: &'a Value, key: &str) -> &'a Value {
    report["alternatives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"] == key)
        .unwrap()
}

#[test]
fn selected_purchase_objectives_admit_complete_incumbents_and_keep_least_cost_unknown() {
    let mut source: Value =
        serde_json::from_str(include_str!("../../../examples/mixed-cutting/pattern.json")).unwrap();
    let lining = source["pieces"][1].clone();
    source["fabric"] = lining["fabric"].clone();
    source["pieces"] = json!([lining]);
    let pattern = Pattern::new(source);
    let mut request: Value = serde_json::from_str(include_str!(
        "../../../examples/mixed-cutting/split-orders-study.json"
    ))
    .unwrap();
    let job = request
        .as_object_mut()
        .unwrap()
        .remove("cutting_job")
        .unwrap();
    request["cutting"] = job["roll"].clone();
    request["purchasing"] =
        json!({"market":job["purchasing"]["market"],"quotes":job["purchasing"]["quotes"]});
    request["purchasing"]["market"]["split_orders"]["max_search_nodes"] = json!(1);
    request["comparison"] = json!({"basis":"nominal","required_consumers":["purchasing"],
        "objectives":[{"metric":"selected_observed_order_cost","direction":"minimize"}],"constraints":[]});
    let report = evaluate(&serde_json::from_value(request.clone()).unwrap(), &pattern);
    let selected = &report["alternatives"][0];
    assert_eq!(
        selected["purchasing"]["result"]["schema"],
        "ftx-cut-procurement/3"
    );
    assert_eq!(selected["metrics"]["selected_observed_order_total"], 1.0);
    assert!(selected["metrics"]["least_observed_independent_order_total"].is_null());
    assert_eq!(
        selected["purchasing"]["result"]["order_allocation_optimality_proven"],
        false
    );
    assert_eq!(
        report["comparison"]["frontier"],
        json!(["mixed-shell-and-lining"])
    );
    assert_eq!(
        report["comparison"]["alternatives"][0]["readings"]["selected_observed_order_cost"]["value"],
        1.0
    );
    request["comparison"]["objectives"][0]["metric"] = json!("observed_order_cost");
    let unproved = evaluate(&serde_json::from_value(request.clone()).unwrap(), &pattern);
    assert_eq!(unproved["comparison"]["frontier"], json!([]));
    assert_eq!(unproved["alternatives"], report["alternatives"]);
    request["purchasing"]["market"]["split_orders"]["max_search_nodes"] = json!(10000);
    let proved = evaluate(&serde_json::from_value(request.clone()).unwrap(), &pattern);
    assert_eq!(
        proved["comparison"]["frontier"],
        json!(["mixed-shell-and-lining"])
    );
    let metrics = &proved["alternatives"][0]["metrics"];
    assert!((metrics["selected_observed_order_total"].as_f64().unwrap() - 0.09).abs() < 1e-12);
    assert_eq!(
        metrics["selected_observed_order_total"],
        metrics["least_observed_independent_order_total"]
    );
    request["comparison"]["objectives"][0]["metric"] = json!("selected_observed_order_cost");
    for quote in request["purchasing"]["quotes"]["quotes"]
        .as_array_mut()
        .unwrap()
    {
        quote["available"] = json!(false);
    }
    let missing = evaluate(&serde_json::from_value(request).unwrap(), &pattern);
    assert_eq!(missing["comparison"]["frontier"], json!([]));
    assert_eq!(
        missing["alternatives"][0]["purchasing"]["result"]["complete_offer_coverage"],
        false
    );
    assert!(missing["alternatives"][0]["metrics"]["selected_observed_order_total"].is_null());
    assert_eq!(missing["alternatives"][0]["cutting"], selected["cutting"]);
}

#[test]
fn material_changes_reach_real_markers_seams_mass_and_whole_orders_without_geometry_changes() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let original = p.raw().clone();
    let request = request();
    let report = evaluate(&request, &p);
    for key in ["wide", "narrow"] {
        let r = row(&report, key);
        let bound = &r["binding"]["result"];
        assert_eq!(
            bound["source_pattern_sha256"],
            report["source_pattern_sha256"]
        );
        assert_eq!(bound["pattern"]["pieces"], original["pieces"]);
        assert_eq!(bound["pattern"]["seams"], original["seams"]);
        let pattern = Pattern::new(bound["pattern"].clone());
        assert_eq!(
            r["cutting"]["result"],
            serde_json::to_value(
                CutPlan::build(&pattern, request.cutting.as_ref().unwrap()).unwrap()
            )
            .unwrap()
        );
        assert_eq!(
            r["sewing"]["result"],
            serde_json::to_value(
                SewPlan::build(&pattern, request.sewing.as_ref().unwrap()).unwrap()
            )
            .unwrap()
        );
        assert_eq!(
            r["cutting"]["result"]["pattern_sha256"],
            bound["pattern_sha256"]
        );
        assert!(r["metrics"]["stock_mass_kg"].as_f64().unwrap() > 0.);
        assert!(
            r["metrics"]["least_observed_independent_order_total"]
                .as_f64()
                .unwrap()
                > 0.
        );
    }
    let wide = row(&report, "wide");
    let narrow = row(&report, "narrow");
    assert!(
        narrow["cutting"]["result"]["rolls"][0]["length_m"]
            .as_f64()
            .unwrap()
            > wide["cutting"]["result"]["rolls"][0]["length_m"]
                .as_f64()
                .unwrap()
    );
    assert_ne!(
        wide["metrics"]["least_observed_independent_order_total"],
        narrow["metrics"]["least_observed_independent_order_total"]
    );
    assert_eq!(p.raw(), &original);
    assert_eq!(report["hardware_execution_authorized"], false);
    assert_eq!(report["geometry_changed"], false);
}

#[test]
fn unavailable_consumers_are_independent_and_missing_prices_are_never_zero() {
    let report = evaluate(&request(), &Pattern::from_json(PATTERN).unwrap());
    let thick = row(&report, "thick");
    assert_eq!(thick["cutting"]["status"], "available");
    assert_eq!(thick["sewing"]["status"], "refused");
    assert!(
        thick["sewing"]["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("stack")
    );
    assert_eq!(thick["purchasing"]["status"], "available");
    assert_eq!(
        thick["purchasing"]["result"]["complete_offer_coverage"],
        false
    );
    assert!(thick["metrics"]["least_observed_independent_order_total"].is_null());
    let missing = row(&report, "missing-width");
    assert_eq!(missing["cutting"]["status"], "refused");
    assert_eq!(missing["sewing"]["status"], "available");
    assert_eq!(missing["purchasing"]["status"], "refused");
    assert!(missing["metrics"]["stock_area_m2"].is_null());
    let unknown = row(&report, "unknown");
    assert_eq!(unknown["binding"]["status"], "refused");
    assert!(unknown["frozen_changes"].is_null());
    assert!(unknown["metrics"]["feed_seconds"].is_null());
}

#[test]
fn frozen_changes_replay_identical_bindings_and_reject_modified_evidence() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let r = request();
    let report = evaluate(&r, &p);
    for key in ["wide", "narrow", "thick", "missing-width"] {
        let row = row(&report, key);
        let changes: Changes = serde_json::from_value(row["frozen_changes"].clone()).unwrap();
        assert_eq!(changes.apply(&p).unwrap(), row["binding"]["result"]);
    }
    let mut r = r;
    r.variants.reverse();
    assert_eq!(evaluate(&r, &p)["alternatives"], report["alternatives"]);
    r.variants[0].changes =
        serde_json::from_value(row(&report, "wide")["frozen_changes"].clone()).unwrap();
    r.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("thickness")
        .unwrap()
        .value = 0.5;
    assert_eq!(
        row(&evaluate(&r, &p), "unknown")["binding"]["status"],
        "refused"
    );
}

#[test]
fn inherited_materials_stay_distinct_and_optional_mass_is_complete_or_unknown() {
    let mut raw: Value = serde_json::from_str(PATTERN).unwrap();
    let mut lining = selection("lining", 0.2, 0.1);
    lining["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("areal_density");
    raw["pieces"][1]["fabric"] = json!({"material":lining,"role":"lining"});
    raw["pieces"][1]["sim"] = json!(false);
    let report = evaluate(&request(), &Pattern::new(raw.clone()));
    let r = row(&report, "wide");
    assert_eq!(r["cutting"]["result"]["rolls"].as_array().unwrap().len(), 2);
    assert_eq!(
        r["binding"]["result"]["pattern"]["pieces"][1]["fabric"]["role"],
        "lining"
    );
    assert_eq!(r["binding"]["result"]["pattern"]["pieces"][1]["sim"], false);
    assert!(r["metrics"]["stock_mass_kg"].is_null());
    assert!(r["metrics"]["stock_area_m2"].as_f64().unwrap() > 0.);
    let frozen: Changes = serde_json::from_value(r["frozen_changes"].clone()).unwrap();
    assert_eq!(
        frozen.apply(&Pattern::new(raw)).unwrap(),
        r["binding"]["result"]
    );
}

#[test]
fn explicit_pair_evidence_reaches_manufacturing_and_frozen_variant_replay_without_rewriting_sources()
 {
    let original_shell = selection("original-shell", 0.1, 0.4);
    let changed_shell = selection("changed-shell", 0.08, 0.6);
    let lining = selection("lining", 0.1, 0.2);
    let db = ftx_pattern::textile_import::catalog().unwrap();
    let hash = |selection: &Value| {
        db.resolve(&serde_json::from_value(selection.clone()).unwrap())
            .unwrap()
            .sha256()
            .to_owned()
    };
    let pair = |shell: &Value| {
        json!({"materials":[hash(&lining),hash(shell)],
        "friction":{"value":0,"unit":"1","evidence":"estimate","source":"test",
            "method":"Synthetic interface substitution; no empirical garment claim"},
        "sources":{"test":{"reference":"test:study-pair","accessed_on":"2026-10-19",
            "note":"Synthetic scalar pair evidence"}}})
    };
    let original_pair = pair(&original_shell);
    let mut changed_pair = pair(&changed_shell);
    changed_pair["friction"]["bounds"] = serde_json::from_str("[-0.0, 0]").unwrap();
    let mut raw: Value = serde_json::from_str(PATTERN).unwrap();
    raw["fabric"]["material"] = original_shell;
    raw["fabric"]["interfaces"] = json!([original_pair]);
    raw["pieces"][1]["fabric"] = json!({"material":lining,"role":"lining"});
    let source = Pattern::new(raw.clone());
    let mut request = request();
    request.purchasing = None;
    request.variants = serde_json::from_value(json!([
        {"key":"inherited","changes":{"schema":"ftx-material-bindings/1"}},
        {"key":"stale-retained","changes":{"schema":"ftx-material-bindings/1","default":changed_shell}},
        {"key":"replaced","changes":{"schema":"ftx-material-bindings/1","default":changed_shell,"interfaces":[changed_pair]}},
        {"key":"cleared","changes":{"schema":"ftx-material-bindings/1","default":changed_shell,"interfaces":[]}},
        {"key":"wrong-pair","changes":{"schema":"ftx-material-bindings/1","default":changed_shell,"interfaces":[original_pair]}}
    ])).unwrap();
    let report = evaluate(&request, &source);
    for key in ["inherited", "stale-retained", "replaced", "cleared"] {
        let row = row(&report, key);
        assert_eq!(row["binding"]["status"], "available");
        assert_eq!(row["cutting"]["status"], "available");
        assert_eq!(row["sewing"]["status"], "available");
        let frozen: Changes = serde_json::from_value(row["frozen_changes"].clone()).unwrap();
        assert_eq!(frozen.apply(&source).unwrap(), row["binding"]["result"]);
        let bound = &row["binding"]["result"]["pattern"];
        assert_eq!(bound["seams"], raw["seams"]);
        assert_eq!(bound["pieces"][1]["fabric"]["role"], "lining");
        if matches!(key, "inherited" | "stale-retained") {
            assert!(row["frozen_changes"].get("interfaces").is_none());
            assert_eq!(bound["fabric"]["interfaces"], raw["fabric"]["interfaces"]);
        } else {
            assert_eq!(
                row["frozen_changes"]["interfaces"],
                bound["fabric"]["interfaces"]
            );
        }
    }
    let replacement = row(&report, "replaced");
    assert_eq!(
        replacement["frozen_changes"]["interfaces"],
        json!([changed_pair])
    );
    assert!(replacement["frozen_changes"]["interfaces"][0]["friction"]["value"].is_u64());
    assert!(
        replacement["frozen_changes"]["interfaces"][0]
            .get("allow_estimates")
            .is_none()
    );
    assert_eq!(
        row(&report, "cleared")["frozen_changes"]["interfaces"],
        json!([])
    );
    let refused = row(&report, "wrong-pair");
    for consumer in ["binding", "cutting", "sewing"] {
        assert_eq!(refused[consumer]["status"], "refused");
    }
    assert!(refused["frozen_changes"].is_null());
    assert_eq!(source.raw(), &raw);
}

#[test]
fn an_outfit_with_all_pieces_assigned_cannot_score_a_phantom_default_swap() {
    let mut raw: Value = serde_json::from_str(PATTERN).unwrap();
    let fabric = json!({"material":selection("wide", 0.1, 0.4)});
    for piece in raw["pieces"].as_array_mut().unwrap() {
        piece["fabric"] = fabric.clone();
    }
    let p = Pattern::new(raw);
    let mut r = request();
    r.variants.truncate(2);
    r.variants[0].changes.default = None;
    let report = evaluate(&r, &p);
    assert_eq!(row(&report, "wide")["cutting"]["status"], "available");
    let blocked = row(&report, "narrow");
    for consumer in ["binding", "cutting", "sewing", "purchasing"] {
        assert_eq!(blocked[consumer]["status"], "refused");
    }
    assert!(
        blocked["binding"]["refusal"]["message"]
            .as_str()
            .unwrap()
            .contains("no source piece inherits")
    );
    let changes = &mut r.variants[1].changes;
    changes
        .pieces
        .insert("front".into(), changes.default.take().unwrap());
    let targeted = evaluate(&r, &p);
    assert_eq!(
        row(&targeted, "narrow")["binding"]["result"]["pieces"][0]["material_id"],
        "narrow"
    );
}

#[test]
fn screening_bridge_does_not_prune_manufacturing_alternatives_without_consent() {
    let mut r = request();
    let a = selection("a", 0.06, 0.4);
    let mut b = selection("b", 0.1, 0.4);
    b["record"]["properties"]["areal_density"]["value"] = json!(0.3);
    r.variants.clear();
    r.screened = Some(
        serde_json::from_value(
            json!({"request":{"schema":"ftx-material-screen/1","basis":"nominal",
        "candidates":[{"key":"a","selection":a},{"key":"b","selection":b}],
        "objectives":[{"attribute":{"key":"areal_density","unit":"kg/m2"},"direction":"minimize"}]},
        "target":{"scope":"default"},"frontier_only":false}),
        )
        .unwrap(),
    );
    let p = Pattern::from_json(PATTERN).unwrap();
    let report = evaluate(&r, &p);
    assert_eq!(report["screening"]["frontier"], json!(["a"]));
    assert_eq!(report["alternatives"].as_array().unwrap().len(), 2);
    r.screened.as_mut().unwrap().frontier_only = true;
    assert_eq!(
        evaluate(&r, &p)["alternatives"].as_array().unwrap().len(),
        1
    );
    r.screened.as_mut().unwrap().target = ftx_export::material_study::Target::Pieces {
        ids: vec!["front".into()],
    };
    let targeted = evaluate(&r, &p);
    let binding = &targeted["alternatives"][0]["binding"]["result"];
    assert_eq!(binding["pieces"][0]["material_id"], "a");
    assert_eq!(
        binding["pieces"][1]["material_id"],
        "synthetic-sewing-sheet"
    );
}

#[test]
fn malformed_targets_duplicate_keys_and_aggregate_work_are_refused() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.variants[1].key = r.variants[0].key.clone();
    assert!(r.evaluate(&p).is_err());
    let mut r = request();
    r.variants = vec![r.variants[0].clone(); 33];
    assert!(r.evaluate(&p).is_err());
    let mut r = request();
    r.cutting.as_mut().unwrap().copies = 4096;
    assert!(r.evaluate(&p).is_err());
    r.cutting = None;
    assert!(r.evaluate(&p).is_err());
    r.purchasing = None;
    let result = evaluate(&r, &p);
    assert_eq!(row(&result, "wide")["cutting"]["status"], "not_requested");
    assert_eq!(
        row(&result, "wide")["purchasing"]["status"],
        "not_requested"
    );
}

#[test]
fn marker_consolidation_reserves_all_study_alternatives_and_mixed_job_roll_routes() {
    let source = Pattern::from_json(PATTERN).unwrap();
    for mixed_job in [false, true] {
        let mut raw = serde_json::to_value(request()).unwrap();
        raw["variants"].as_array_mut().unwrap().truncate(2);
        raw.as_object_mut().unwrap().remove("sewing");
        raw.as_object_mut().unwrap().remove("purchasing");
        raw["cutting"]["maximum_marker_length_m"] = json!(0.2);
        raw["cutting"]["nesting"] = json!({
            "consolidate_markers":{"work_limit":10_000_001}
        });
        if mixed_job {
            let roll = raw.as_object_mut().unwrap().remove("cutting").unwrap();
            raw["cutting_job"] = json!({
                "schema":"ftx-cutting-job/1",
                "routes":[{"piece":"front","stock":"roll"},{"piece":"back","stock":"roll"}],
                "roll":roll
            });
        }
        let mut request: Request = serde_json::from_value(raw).unwrap();
        let mut calls = 0;
        let refusal = request
            .evaluate_with(
                &source,
                &json!({"test":"consolidation admission"}),
                |_, _| {
                    calls += 1;
                    Ok(())
                },
            )
            .unwrap_err();
        assert_eq!(refusal.code, ftx_core::RefusalCode::BudgetExceeded);
        assert!(refusal.message.contains("marker-consolidation work"));
        assert_eq!(
            calls, 0,
            "all work must be reserved before any consumer callback"
        );
        let roll = if mixed_job {
            request.cutting_job.as_mut().unwrap().roll.as_mut().unwrap()
        } else {
            request.cutting.as_mut().unwrap()
        };
        roll.nesting
            .as_mut()
            .unwrap()
            .consolidate_markers
            .as_mut()
            .unwrap()
            .work_limit = 10_000_000;
        let result = request
            .evaluate_with(
                &source,
                &json!({"test":"consolidation admission"}),
                |_, _| {
                    calls += 1;
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(calls, 2, "the exact aggregate allowance remains admissible");
        let result = serde_json::to_value(result).unwrap();
        for alternative in result["manufacturing"]["alternatives"].as_array().unwrap() {
            let plan = if mixed_job {
                assert_eq!(alternative["cutting_job"]["status"], "available");
                &alternative["cutting_job"]["result"]["roll"]
            } else {
                assert_eq!(alternative["cutting"]["status"], "available");
                &alternative["cutting"]["result"]
            };
            assert_eq!(plan["marker_consolidation"]["work_limit"], 10_000_000);
        }
    }
}

#[test]
fn additional_production_consumer_uses_frozen_bindings_and_preserves_independent_failures() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let request = request();
    let mut called = Vec::new();
    let scenario = json!({"body_sha256":"synthetic-fixed-body", "environment":{"outside_c":10.0}});
    let result = request
        .evaluate_with(&source, &scenario, |key, bound| {
            called.push(key.to_string());
            if key == "wide" {
                return Err(ftx_core::Refusal::new(
                    ftx_core::RefusalCode::NotConverged,
                    "synthetic independent refusal",
                ));
            }
            Ok(bound.raw().clone())
        })
        .unwrap();
    let result = serde_json::to_value(result).unwrap();
    assert_eq!(called, vec!["missing-width", "narrow", "thick", "wide"]);
    assert_eq!(result["manufacturing"], evaluate(&request, &source));
    for row in result["simulations"].as_array().unwrap() {
        let key = row["key"].as_str().unwrap();
        if key == "unknown" || key == "wide" {
            assert_eq!(row["evaluation"]["status"], "refused");
        } else {
            assert_eq!(
                row["evaluation"]["result"],
                self::row(&result["manufacturing"], key)["binding"]["result"]["pattern"]
            );
        }
    }
    let changed = request
        .evaluate_with(
            &source,
            &json!({"environment":{"outside_c":11.0}}),
            |_, _| Ok(()),
        )
        .unwrap();
    assert_ne!(result["request_sha256"], changed.request_sha256);
}

#[test]
fn explicit_additional_consumer_allows_mechanics_only_without_weakening_ordinary_studies() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = request();
    request.cutting = None;
    request.sewing = None;
    request.purchasing = None;
    assert!(request.evaluate(&source).is_err());
    let result = request
        .evaluate_with(&source, &json!({"test":"additional consumer"}), |_, p| {
            Ok(p.raw().clone())
        })
        .unwrap();
    assert_eq!(result.simulations.len(), 5);
    let raw = serde_json::to_value(result).unwrap();
    assert!(
        raw["manufacturing"]["alternatives"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["cutting"]["status"] == "not_requested"
                && r["sewing"]["status"] == "not_requested")
    );
}

fn comparison(r: &mut Request, objectives: Value, constraints: Value, consumers: Value) {
    r.comparison = Some(
        serde_json::from_value(json!({"basis":"nominal", "objectives":objectives,
        "constraints":constraints, "required_consumers":consumers}))
        .unwrap(),
    );
}

fn mass_request() -> ftx_export::assembly_mass::Request {
    serde_json::from_value(json!({"schema":"ftx-assembly-mass/1", "inventory_complete":true,
        "extras":[{"id":"all-thread-and-closures", "allow_estimates":true,
        "mass":{"value":0.02,"unit":"kg","evidence":"estimate","source":"test","method":"Synthetic retained extras"},
        "sources":{"test":{"reference":"test:study-extras","accessed_on":"2026-10-16","note":"Synthetic only"}}}]})).unwrap()
}

#[test]
fn full_assembly_mass_matches_direct_consumer_without_changing_other_plans() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    let without = evaluate(&r, &p);
    assert!(row(&without, "wide").get("assembly_mass").is_none());
    r.assembly_mass = Some(mass_request());
    let report = evaluate(&r, &p);
    for key in ["wide", "narrow", "thick", "missing-width"] {
        let a = row(&report, key);
        for consumer in ["binding", "cutting", "sewing", "purchasing"] {
            assert_eq!(a[consumer], row(&without, key)[consumer]);
        }
        let bound = Pattern::new(a["binding"]["result"]["pattern"].clone());
        assert_eq!(
            a["assembly_mass"]["result"],
            serde_json::to_value(r.assembly_mass.as_ref().unwrap().evaluate(&bound).unwrap())
                .unwrap()
        );
        let total = a["metrics"]["assembly_mass_kg"].as_f64().unwrap();
        assert!((total - (0.0096 * 0.2 + 0.02)).abs() < 1e-12);
    }
    assert_eq!(
        row(&report, "unknown")["assembly_mass"]["status"],
        "refused"
    );
    assert_eq!(
        row(&report, "missing-width")["cutting"]["status"],
        "refused"
    );
    assert_eq!(row(&report, "thick")["sewing"]["status"], "refused");
    assert_eq!(report, evaluate(&r, &p));
    r.cutting.as_mut().unwrap().copies = 3;
    let many = evaluate(&r, &p);
    assert_eq!(
        row(&many, "wide")["assembly_mass"],
        row(&report, "wide")["assembly_mass"]
    );
    assert!(
        row(&many, "wide")["metrics"]["stock_mass_kg"]
            .as_f64()
            .unwrap()
            > row(&report, "wide")["metrics"]["stock_mass_kg"]
                .as_f64()
                .unwrap()
    );
}

#[test]
fn mass_only_frontier_counts_unsimulated_lining_and_does_not_require_width_or_body() {
    let mut p: Value = serde_json::from_str(PATTERN).unwrap();
    p["pieces"][1]["sim"] = json!(false);
    p["pieces"][1]["fabric"] = json!({"material":selection("fixed-lining", 0.1, 0.4)});
    let p = Pattern::new(p);
    let mut r = request();
    r.cutting = None;
    r.sewing = None;
    r.purchasing = None;
    r.assembly_mass = Some(mass_request());
    r.variants.clear();
    for (key, density) in [
        ("light", Some(0.1)),
        ("heavy", Some(0.3)),
        ("unknown", None),
    ] {
        let mut material = selection(key, 0.1, 0.4);
        material["record"]["properties"]
            .as_object_mut()
            .unwrap()
            .remove("width");
        if let Some(density) = density {
            material["record"]["properties"]["areal_density"]["value"] = json!(density);
        } else {
            material["record"]["properties"]
                .as_object_mut()
                .unwrap()
                .remove("areal_density");
        }
        r.variants
            .push(serde_json::from_value(variant(key, material)).unwrap());
    }
    comparison(
        &mut r,
        json!([{"metric":"assembly_mass_kg", "direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    let report = evaluate(&r, &p);
    assert_eq!(report["comparison"]["frontier"], json!(["light"]));
    assert_eq!(
        row(&report["comparison"], "heavy")["dominated_by"],
        json!(["light"])
    );
    assert_eq!(row(&report["comparison"], "unknown")["eligible"], false);
    assert_eq!(row(&report, "light")["cutting"]["status"], "not_requested");
    let mass = &row(&report, "light")["assembly_mass"]["result"];
    assert_eq!(mass["pieces"].as_array().unwrap().len(), 2);
    assert!(
        (mass["assembly_mass"]["kg"].as_f64().unwrap() - (0.0048 * (0.1 + 0.2) + 0.02)).abs()
            < 1e-12
    );
    let failed_sim = r
        .evaluate_with(&p, &json!({"body":"unavailable"}), |_, _| {
            Err::<Value, _>(ftx_core::Refusal::new(
                ftx_core::RefusalCode::NotConverged,
                "synthetic body failure",
            ))
        })
        .unwrap();
    let failed_sim = serde_json::to_value(failed_sim).unwrap();
    assert_eq!(
        failed_sim["comparison"]["frontier"],
        report["comparison"]["frontier"]
    );
    assert!(
        failed_sim["simulations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["evaluation"]["status"] == "refused")
    );
}

#[test]
fn incomplete_mass_is_not_a_winning_zero_or_a_successful_required_consumer() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.assembly_mass = Some(mass_request());
    comparison(
        &mut r,
        json!([{"metric":"assembly_mass_kg", "direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    assert!(
        !evaluate(&r, &p)["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    r.assembly_mass.as_mut().unwrap().inventory_complete = false;
    let incomplete = evaluate(&r, &p);
    assert_eq!(incomplete["comparison"]["frontier"], json!([]));
    assert!(row(&incomplete, "wide")["assembly_mass"]["result"]["sheet_mass"]["kg"].is_number());
    assert!(row(&incomplete, "wide")["metrics"]["assembly_mass_kg"].is_null());
    comparison(
        &mut r,
        json!([{"metric":"stock_area_m2", "direction":"minimize"}]),
        json!([]),
        json!(["assembly_mass"]),
    );
    assert_eq!(evaluate(&r, &p)["comparison"]["frontier"], json!([]));
    r.assembly_mass.as_mut().unwrap().inventory_complete = true;
    r.assembly_mass.as_mut().unwrap().extras[0].mass = None;
    let unknown = evaluate(&r, &p);
    assert_eq!(unknown["comparison"]["frontier"], json!([]));
    assert_ne!(unknown["request_sha256"], incomplete["request_sha256"]);
    r.comparison.as_mut().unwrap().required_consumers.clear();
    assert!(
        !evaluate(&r, &p)["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn mass_comparison_respects_density_protocols_constraints_and_same_cut_geometry() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.variants
        .retain(|v| ["wide", "narrow"].contains(&v.key.as_str()));
    r.assembly_mass = Some(mass_request());
    comparison(
        &mut r,
        json!([{"metric":"assembly_mass_kg", "direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    // Width qualifiers are unrelated to retained mass and must not block this comparison.
    let material = r.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap();
    material.properties.get_mut("width").unwrap().method =
        "Different irrelevant width method".into();
    assert_eq!(evaluate(&r, &p)["comparison"]["incomparable"], json!([]));
    let material = r.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap();
    material
        .properties
        .get_mut("areal_density")
        .unwrap()
        .conditions
        .insert("conditioning".into(), "different".into());
    assert_eq!(
        evaluate(&r, &p)["comparison"]["incomparable"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    r.comparison.as_mut().unwrap().allow_mixed_protocols = true;
    r.assembly_mass.as_mut().unwrap().seam_allowance_mm = Some(10.);
    assert!(
        !evaluate(&r, &p)["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    r.assembly_mass.as_mut().unwrap().seam_allowance_mm = Some(11.);
    let mismatch = evaluate(&r, &p);
    assert_eq!(mismatch["comparison"]["frontier"], json!([]));
    assert_eq!(row(&mismatch, "wide")["cutting"]["status"], "available");
    assert_eq!(row(&mismatch, "wide")["assembly_mass"]["status"], "refused");
    r.cutting.as_mut().unwrap().seam_allowance_mm = Some(11.);
    let matched = evaluate(&r, &p);
    let mass = row(&matched, "wide")["metrics"]["assembly_mass_kg"]
        .as_f64()
        .unwrap();
    r.comparison.as_mut().unwrap().constraints = vec![
        serde_json::from_value(json!({"metric":"assembly_mass_kg","minimum":mass,"maximum":mass}))
            .unwrap(),
    ];
    assert!(
        !evaluate(&r, &p)["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    r.comparison.as_mut().unwrap().constraints[0].minimum = None;
    r.comparison.as_mut().unwrap().constraints[0].maximum = Some(mass * 0.99);
    assert_eq!(evaluate(&r, &p)["comparison"]["frontier"], json!([]));
    r.assembly_mass = None;
    assert!(r.evaluate(&p).is_err());
}

#[test]
fn fixed_liquid_mass_and_retention_protocol_reach_the_actual_material_frontier() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.variants
        .retain(|v| ["wide", "narrow"].contains(&v.key.as_str()));
    r.assembly_mass = Some(mass_request());
    r.sewing = None;
    r.purchasing = None;
    comparison(
        &mut r,
        json!([{"metric":"assembly_mass_kg","direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    for variant in &mut r.variants {
        let mut selection =
            serde_json::to_value(variant.changes.default.as_ref().unwrap()).unwrap();
        let record = &mut selection["record"];
        record["structure"]["mechanical_mass_model"] =
            json!(ftx_pattern::material_mass::RETAINED_LIQUID_MODEL);
        record["properties"]["areal_density"]["conditions"] = json!({"specimen_id":"synthetic-liquid",
            "conditioning":"closed numerical test", "reference_area_basis":"dry_textile_reference_area",
            "mass_basis":"dry_textile_excluding_retained_liquid"});
        record["properties"]["retained_liquid_areal_density"] = json!({"value":0.1,"unit":"kg/m2",
            "evidence":"estimate","source":"test","method":"Synthetic source liquid-loading method",
            "conditions":{"specimen_id":"synthetic-liquid", "conditioning":"closed numerical test",
                "reference_area_basis":"dry_textile_reference_area", "mass_basis":"additional_retained_liquid",
                "retention_basis":"closed_co_moving_no_exchange", "qualification":"Explicit synthetic fixed-liquid retention"}});
        variant.changes.default = Some(serde_json::from_value(selection).unwrap());
    }
    let matched = evaluate(&r, &p);
    assert_eq!(matched["comparison"]["incomparable"], json!([]));
    assert!(
        (row(&matched, "wide")["metrics"]["assembly_mass_kg"]
            .as_f64()
            .unwrap()
            - (0.0096 * 0.3 + 0.02))
            .abs()
            < 1e-12
    );
    let material = r.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap();
    material
        .properties
        .get_mut("retained_liquid_areal_density")
        .unwrap()
        .method = "Different liquid acquisition protocol".into();
    let mixed = evaluate(&r, &p);
    assert_eq!(
        mixed["comparison"]["incomparable"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(row(&mixed, "wide")["assembly_mass"]["status"], "available");
    r.comparison.as_mut().unwrap().allow_mixed_protocols = true;
    assert!(
        !evaluate(&r, &p)["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    r.comparison.as_mut().unwrap().allow_mixed_protocols = false;
    let material = r.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap();
    material
        .properties
        .get_mut("retained_liquid_areal_density")
        .unwrap()
        .method = "Synthetic source liquid-loading method".into();
    material.structure.remove("mechanical_mass_model");
    let regimes = evaluate(&r, &p);
    assert_eq!(
        regimes["comparison"]["incomparable"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        (row(&regimes, "wide")["metrics"]["assembly_mass_kg"]
            .as_f64()
            .unwrap()
            - (0.0096 * 0.2 + 0.02))
            .abs()
            < 1e-12
    );
}

#[test]
fn aggregate_extra_inventory_is_admitted_before_any_study_evaluation() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.assembly_mass = Some(mass_request());
    let extra = r.assembly_mass.as_ref().unwrap().extras[0].clone();
    r.assembly_mass.as_mut().unwrap().extras = (0..1024)
        .map(|i| {
            let mut e = extra.clone();
            e.id = format!("group-{i}");
            e
        })
        .collect();
    assert_eq!(
        r.evaluate(&p).unwrap_err().code,
        ftx_core::RefusalCode::BudgetExceeded
    );
}

fn attached_inventory_study(group_count: usize) -> (Pattern, Request) {
    let mut source: Value = serde_json::from_str(PATTERN).unwrap();
    let template = mass_request().extras[0].clone();
    let groups: Vec<Value> = (0..group_count)
        .map(|i| {
            let mut extra = template.clone();
            extra.id = format!("attached-group-{i}");
            json!({"extra":extra,
                "targets":[{"instance":"front","vertex":"a","fraction":1.0}]})
        })
        .collect();
    source["attached_mass"] = json!({"schema":"ftx-attached-mass/1","groups":groups});
    let mut request = request();
    let template = request.variants[0].clone();
    request.variants = (0..32)
        .map(|i| {
            let mut variant = template.clone();
            variant.key = format!("variant-{i}");
            variant
        })
        .collect();
    request.sewing = None;
    request.purchasing = None;
    request.assembly_mass = Some(mass_request());
    request.assembly_mass.as_mut().unwrap().extras.clear();
    (Pattern::new(source), request)
}

#[test]
fn source_attachment_inventory_is_budgeted_before_any_study_callback() {
    let (source, request) = attached_inventory_study(129);
    let original = source.raw().clone();
    let mut callbacks = 0;
    let refusal = request
        .evaluate_with(&source, &json!({"test":"attachment budget"}), |_, _| {
            callbacks += 1;
            Ok(())
        })
        .unwrap_err();
    // 129 source-only groups * 32 alternatives = 4,128, above the 4,096 study limit.
    assert_eq!(refusal.code, ftx_core::RefusalCode::BudgetExceeded);
    assert!(refusal.message.contains("extra inventory budget"));
    assert_eq!(callbacks, 0);
    assert_eq!(source.raw(), &original);
}

#[test]
fn identical_source_and_request_extras_share_the_exact_study_budget_and_mass() {
    let (source, mut request) = attached_inventory_study(128);
    let original = source.raw().clone();
    request.assembly_mass.as_mut().unwrap().extras = source.raw()["attached_mass"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| serde_json::from_value(group["extra"].clone()).unwrap())
        .collect();
    // 128 distinct observations * 32 alternatives exactly fills the 4,096 study budget.
    // The same 128 observations in both inventories must not be charged twice.
    let report = evaluate(&request, &source);
    let alternatives = report["alternatives"].as_array().unwrap();
    assert_eq!(alternatives.len(), 32);
    for alternative in alternatives {
        assert_eq!(alternative["cutting"]["status"], "available");
        assert_eq!(alternative["assembly_mass"]["status"], "available");
        let mass = &alternative["assembly_mass"]["result"];
        assert_eq!(mass["extras"].as_array().unwrap().len(), 128);
        let sheet = mass["sheet_mass"]["kg"].as_f64().unwrap();
        let total = mass["assembly_mass"]["kg"].as_f64().unwrap();
        assert!((total - sheet - 128.0 * 0.02).abs() < 1e-12);
    }
    assert_eq!(source.raw(), &original);
}

#[test]
fn attachment_inventory_conflicts_refuse_mass_without_erasing_valid_cutting() {
    let (source, mut request) = attached_inventory_study(1);
    let original = source.raw().clone();
    request.variants.truncate(2);
    let mut extra: ftx_export::assembly_mass::Extra =
        serde_json::from_value(source.raw()["attached_mass"]["groups"][0]["extra"].clone())
            .unwrap();
    extra.mass.as_mut().unwrap().value = 0.03;
    request.assembly_mass.as_mut().unwrap().extras.push(extra);
    let report = evaluate(&request, &source);
    let alternatives = report["alternatives"].as_array().unwrap();
    assert_eq!(alternatives.len(), 2);
    for alternative in alternatives {
        assert_eq!(alternative["binding"]["status"], "available");
        assert_eq!(alternative["cutting"]["status"], "available");
        assert_eq!(alternative["assembly_mass"]["status"], "refused");
        assert!(
            alternative["assembly_mass"]["refusal"]["message"]
                .as_str()
                .unwrap()
                .contains("conflicts")
        );
        assert!(alternative["metrics"]["assembly_mass_kg"].is_null());
    }
    assert_eq!(source.raw(), &original);
}

fn reported_mass_study() -> Request {
    let mut r = request();
    r.cutting = None;
    r.sewing = None;
    r.purchasing = None;
    r.assembly_mass = Some(mass_request());
    r.assembly_mass.as_mut().unwrap().extras[0]
        .mass
        .as_mut()
        .unwrap()
        .bounds = Some([0.0199, 0.0201]);
    r.variants.clear();
    for (key, density, bounds) in [
        ("light", 0.1, Some([0.08, 0.12])),
        ("overlap", 0.12, Some([0.10, 0.14])),
        ("heavy", 0.3, Some([0.28, 0.32])),
        ("unbounded", 0.07, None),
    ] {
        let mut material = selection(key, 0.1, 0.4);
        material["record"]["properties"]["areal_density"]["value"] = json!(density);
        if let Some(bounds) = bounds {
            material["record"]["properties"]["areal_density"]["bounds"] = json!(bounds);
        }
        r.variants
            .push(serde_json::from_value(variant(key, material)).unwrap());
    }
    r.comparison = Some(
        serde_json::from_value(json!({"basis":"reported_bounds",
        "objectives":[{"metric":"assembly_mass_kg","direction":"minimize"}]}))
        .unwrap(),
    );
    r
}

#[test]
fn bounded_stock_mass_uses_each_placed_rolls_gross_area() {
    let pattern = Pattern::from_json(PATTERN).unwrap();
    let mut r = reported_mass_study();
    r.cutting = request().cutting;
    r.cutting.as_mut().unwrap().copies = 2;
    r.cutting.as_mut().unwrap().maximum_marker_length_m = Some(0.15);
    r.comparison = Some(
        serde_json::from_value(json!({
            "basis":"reported_bounds",
            "objectives":[{"metric":"stock_mass_kg","direction":"minimize"}]
        }))
        .unwrap(),
    );
    let report = evaluate(&r, &pattern);
    let markers = row(&report, "light")["cutting"]["result"]["rolls"]
        .as_array()
        .unwrap();
    assert!(markers.len() > 1);
    let area: f64 = markers
        .iter()
        .map(|m| m["stock_area_m2"].as_f64().unwrap())
        .sum();
    let candidate = row(&report["comparison"], "light");
    assert_eq!(candidate["eligible"], true);
    let bounds = &candidate["readings"]["stock_mass_kg"]["reported_bounds"];
    for (i, rho) in [0.08, 0.12].iter().enumerate() {
        assert!((bounds[i].as_f64().unwrap() - rho * area).abs() < 1e-13);
    }
    assert_eq!(
        report["comparison"]["frontier"],
        json!(["light", "overlap"])
    );
    let missing = row(&report["comparison"], "unbounded");
    assert_eq!(missing["eligible"], false);
    assert!(missing["readings"]["stock_mass_kg"]["value"].is_number());
}

#[test]
fn bounded_finite_stock_mass_ignores_unused_inventory() {
    let pattern = Pattern::from_json(PATTERN).unwrap();
    let mut raw = serde_json::to_value(finite_inventory_study()).unwrap();
    raw["variants"][0]["changes"]["default"]["record"]["properties"]["areal_density"]["bounds"] =
        json!([0.45, 0.55]);
    raw["finite_stock"]["stocks"][0]["material"] = raw["variants"][0]["changes"]["default"].clone();
    raw["comparison"] = json!({"basis":"reported_bounds","objectives":[
        {"metric":"used_stock_mass_kg","direction":"minimize"}]});
    let report = evaluate(&serde_json::from_value(raw).unwrap(), &pattern);
    let candidate = row(&report["comparison"], "hide");
    assert_eq!(candidate["eligible"], true);
    let bounds = &candidate["readings"]["used_stock_mass_kg"]["reported_bounds"];
    for (i, rho) in [0.45, 0.55].iter().enumerate() {
        assert!((bounds[i].as_f64().unwrap() - 0.08 * 0.26 * rho).abs() < 1e-13);
    }
    let remnant = row(&report["comparison"], "remnant");
    assert_eq!(remnant["eligible"], false);
    assert!(remnant["readings"]["used_stock_mass_kg"]["value"].is_number());
}

#[test]
fn bounded_mixed_stock_mass_requires_source_ranges_on_both_routes() {
    let mut source: Value =
        serde_json::from_str(include_str!("../../../examples/mixed-cutting/pattern.json")).unwrap();
    let mut r: Value =
        serde_json::from_str(include_str!("../../../examples/mixed-cutting/study.json")).unwrap();
    source["fabric"]["material"]["record"]["properties"]["areal_density"]["bounds"] =
        json!([0.4, 0.6]);
    r["cutting_job"]["finite_stock"]["stocks"][0]["material"] =
        source["fabric"]["material"].clone();
    r["comparison"] = json!({"basis":"reported_bounds","objectives":[
        {"metric":"cutting_job_stock_mass_kg","direction":"minimize"}]});
    let request: Request = serde_json::from_value(r.clone()).unwrap();
    let missing = evaluate(&request, &Pattern::new(source.clone()));
    let candidate = &missing["comparison"]["alternatives"][0];
    assert_eq!(candidate["eligible"], false);
    assert!(candidate["readings"]["cutting_job_stock_mass_kg"]["value"].is_number());
    source["pieces"][1]["fabric"]["material"]["record"]["properties"]["areal_density"]["bounds"] =
        json!([0.15, 0.25]);
    let pattern = Pattern::new(source);
    let report = evaluate(&request, &pattern);
    let candidate = &report["comparison"]["alternatives"][0];
    assert_eq!(candidate["eligible"], true);
    let bounds = &candidate["readings"]["cutting_job_stock_mass_kg"]["reported_bounds"];
    // The 100 mm square hide includes its defect, and the lining uses the 100 x 29 mm roll marker.
    for (i, expected) in [0.01 * 0.4 + 0.0029 * 0.15, 0.01 * 0.6 + 0.0029 * 0.25]
        .iter()
        .enumerate()
    {
        assert!((bounds[i].as_f64().unwrap() - expected).abs() < 1e-13);
    }
    r["comparison"]["constraints"] =
        json!([{"metric":"cutting_job_stock_mass_kg","maximum":0.006}]);
    let rejected = evaluate(&serde_json::from_value(r).unwrap(), &pattern);
    assert_eq!(rejected["comparison"]["frontier"], json!([]));
    assert_eq!(rejected["alternatives"], report["alternatives"]);
}

#[test]
fn reported_mass_constraints_admit_the_whole_range_instead_of_only_nominal_mass() {
    use ftx_export::material_study::comparison::Basis;
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = reported_mass_study();
    r.variants.retain(|v| v.key == "light");
    let baseline = evaluate(&r, &p);
    let observed = &row(&baseline["comparison"], "light")["readings"]["assembly_mass_kg"];
    let nominal = observed["value"].as_f64().unwrap();
    let bounds: [f64; 2] = serde_json::from_value(observed["reported_bounds"].clone()).unwrap();
    for (actual, expected) in bounds
        .into_iter()
        .zip([0.0096 * 0.08 + 0.0199, 0.0096 * 0.12 + 0.0201])
    {
        assert!((actual - expected).abs() < 1e-12);
    }
    assert!(bounds[0] < nominal && nominal < bounds[1]);
    assert_eq!(
        observed["reported_bounds"],
        row(&baseline, "light")["assembly_mass"]["result"]["assembly_mass"]["reported_bounds_kg"]
    );
    r.comparison.as_mut().unwrap().constraints = vec![
        serde_json::from_value(json!({
        "metric":"assembly_mass_kg", "maximum":nominal}))
        .unwrap(),
    ];
    r.comparison.as_mut().unwrap().basis = Basis::Nominal;
    let admitted_nominal = evaluate(&r, &p);
    assert_eq!(admitted_nominal["comparison"]["frontier"], json!(["light"]));
    assert!(
        row(&admitted_nominal["comparison"], "light")["readings"]["assembly_mass_kg"]
            .get("reported_bounds")
            .is_none()
    );
    r.comparison.as_mut().unwrap().basis = Basis::ReportedBounds;
    let rejected_upper = evaluate(&r, &p);
    assert_eq!(rejected_upper["comparison"]["frontier"], json!([]));
    assert!(
        row(&rejected_upper["comparison"], "light")["exclusions"]
            .to_string()
            .contains("reported range")
    );
    assert_eq!(
        row(&admitted_nominal, "light")["assembly_mass"],
        row(&rejected_upper, "light")["assembly_mass"]
    );
    let constraint = &mut r.comparison.as_mut().unwrap().constraints[0];
    constraint.minimum = Some(bounds[0]);
    constraint.maximum = Some(bounds[1]);
    assert_eq!(evaluate(&r, &p)["comparison"]["frontier"], json!(["light"]));
    r.comparison.as_mut().unwrap().constraints[0].minimum = Some(nominal);
    assert_eq!(evaluate(&r, &p)["comparison"]["frontier"], json!([]));
}

#[test]
fn explicit_constraint_basis_preserves_objective_ranges_and_inherited_wire_shape() {
    use ftx_export::material_study::comparison::Basis;
    let pattern = Pattern::from_json(PATTERN).unwrap();
    let mut request = reported_mass_study();
    request.variants.retain(|variant| variant.key == "light");
    let original = evaluate(&request, &pattern);
    let mass = &row(&original["comparison"], "light")["readings"]["assembly_mass_kg"];
    let nominal = mass["value"].as_f64().unwrap();
    let upper = mass["reported_bounds"][1].as_f64().unwrap();
    request.comparison.as_mut().unwrap().constraints = vec![
        serde_json::from_value(json!({
        "metric":"assembly_mass_kg","basis":"nominal","maximum":nominal}))
        .unwrap(),
    ];
    let mixed = evaluate(&request, &pattern);
    assert_eq!(mixed["comparison"]["frontier"], json!(["light"]));
    assert_eq!(
        row(&mixed["comparison"], "light")["readings"]["assembly_mass_kg"],
        *mass
    );
    assert_eq!(mixed["comparison"]["policy"]["basis"], "reported_bounds");
    assert_eq!(
        mixed["comparison"]["policy"]["constraints"][0]["basis"],
        "nominal"
    );
    assert_ne!(
        mixed["comparison"]["context_sha256"],
        original["comparison"]["context_sha256"]
    );
    assert_eq!(mixed["alternatives"], original["alternatives"]);
    let replay: Request = serde_json::from_value(serde_json::to_value(&request).unwrap()).unwrap();
    assert_eq!(mixed, evaluate(&replay, &pattern));

    request.comparison.as_mut().unwrap().constraints[0].basis = None;
    let inherited = evaluate(&request, &pattern);
    assert_eq!(inherited["comparison"]["frontier"], json!([]));
    assert!(
        inherited["comparison"]["policy"]["constraints"][0]
            .get("basis")
            .is_none()
    );
    assert!(
        row(&inherited["comparison"], "light")["exclusions"]
            .to_string()
            .contains("reported range")
    );

    request.comparison.as_mut().unwrap().basis = Basis::Nominal;
    request.comparison.as_mut().unwrap().constraints[0].basis = Some(Basis::ReportedBounds);
    let bounded_guard = evaluate(&request, &pattern);
    assert_eq!(bounded_guard["comparison"]["frontier"], json!([]));
    assert_eq!(
        row(&bounded_guard["comparison"], "light")["readings"]["assembly_mass_kg"],
        *mass
    );
    request.comparison.as_mut().unwrap().constraints[0].maximum = Some(upper);
    assert_eq!(
        evaluate(&request, &pattern)["comparison"]["frontier"],
        json!(["light"])
    );

    request.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("areal_density")
        .unwrap()
        .bounds = None;
    for (objective, guard) in [
        (Basis::Nominal, Basis::ReportedBounds),
        (Basis::ReportedBounds, Basis::Nominal),
    ] {
        let policy = request.comparison.as_mut().unwrap();
        policy.basis = objective;
        policy.constraints[0].basis = Some(guard);
        let missing = evaluate(&request, &pattern);
        let candidate = row(&missing["comparison"], "light");
        assert_eq!(candidate["eligible"], false);
        assert!(candidate["readings"]["assembly_mass_kg"]["value"].is_number());
        assert!(
            candidate["readings"]["assembly_mass_kg"]
                .get("reported_bounds")
                .is_none()
        );
        assert!(
            candidate["exclusions"]
                .to_string()
                .contains("no complete valid reported bounds")
        );
    }
    request.comparison.as_mut().unwrap().basis = Basis::Nominal;
    assert_eq!(
        evaluate(&request, &pattern)["comparison"]["frontier"],
        json!(["light"])
    );
}

#[test]
fn reported_mass_objective_admits_explicit_nominal_actual_sewing_guards() {
    let pattern = Pattern::from_json(PATTERN).unwrap();
    let mut request = reported_mass_study();
    request.variants.retain(|variant| variant.key == "light");
    request.sewing = Some(serde_json::from_str(SEW).unwrap());
    request.comparison.as_mut().unwrap().constraints = vec![
        serde_json::from_value(json!({
        "metric":"feed_seconds","basis":"nominal","minimum":0}))
        .unwrap(),
    ];
    let report = evaluate(&request, &pattern);
    let candidate = row(&report["comparison"], "light");
    assert_eq!(candidate["eligible"], true);
    let feed = candidate["readings"]["feed_seconds"]["value"]
        .as_f64()
        .unwrap();
    assert!(feed > 0.);
    assert_eq!(
        candidate["readings"]["feed_seconds"]["value"],
        row(&report, "light")["metrics"]["feed_seconds"]
    );
    assert!(
        candidate["readings"]["feed_seconds"]
            .get("reported_bounds")
            .is_none()
    );
    assert!(candidate["readings"]["assembly_mass_kg"]["reported_bounds"].is_array());
    request.comparison.as_mut().unwrap().constraints[0].maximum = Some(feed);
    assert_eq!(
        evaluate(&request, &pattern)["comparison"]["frontier"],
        json!(["light"])
    );
    request.comparison.as_mut().unwrap().constraints[0].maximum = Some(feed / 2.);
    let rejected = evaluate(&request, &pattern);
    assert_eq!(rejected["comparison"]["frontier"], json!([]));
    assert_eq!(rejected["alternatives"], report["alternatives"]);
    assert!(
        row(&rejected["comparison"], "light")["exclusions"]
            .to_string()
            .contains("FeedSeconds")
    );
    request.sewing = None;
    assert!(
        request
            .evaluate(&pattern)
            .unwrap_err()
            .message
            .contains("unrequested Sewing")
    );
}

#[test]
fn reported_mass_overlap_and_absent_sheet_or_extra_bounds_never_imply_certainty() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = reported_mass_study();
    let report = evaluate(&r, &p);
    let comparison = &report["comparison"];
    assert_eq!(comparison["frontier"], json!(["light", "overlap"]));
    assert_eq!(
        row(comparison, "heavy")["dominated_by"],
        json!(["light", "overlap"])
    );
    assert_eq!(
        comparison["incomparable"][0]["alternatives"],
        json!(["light", "overlap"])
    );
    assert!(
        comparison["incomparable"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("overlap")
    );
    let unbounded = row(comparison, "unbounded");
    assert_eq!(unbounded["eligible"], false);
    assert!(unbounded["readings"]["assembly_mass_kg"]["value"].is_number());
    assert!(
        unbounded["readings"]["assembly_mass_kg"]
            .get("reported_bounds")
            .is_none()
    );
    assert!(
        unbounded["exclusions"]
            .to_string()
            .contains("no complete valid reported bounds")
    );
    assert_eq!(comparison["uncertainty_propagated"], false);
    assert_eq!(comparison["physical_validation_claim"], false);
    r.assembly_mass.as_mut().unwrap().extras[0]
        .mass
        .as_mut()
        .unwrap()
        .bounds = None;
    let missing_extra = evaluate(&r, &p);
    assert_eq!(missing_extra["comparison"]["frontier"], json!([]));
    assert!(
        row(&missing_extra, "light")["assembly_mass"]["result"]["assembly_mass"]["kg"].is_number()
    );
    // Identical reported endpoints are inclusive constraints, but are not strict dominance.
    r.variants
        .retain(|v| ["light", "overlap"].contains(&v.key.as_str()));
    r.assembly_mass.as_mut().unwrap().extras[0]
        .mass
        .as_mut()
        .unwrap()
        .bounds = Some([0.02, 0.02]);
    let density = r
        .variants
        .iter_mut()
        .find(|v| v.key == "overlap")
        .unwrap()
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("areal_density")
        .unwrap();
    density.value = 0.14;
    density.bounds = Some([0.12, 0.16]);
    let touching = evaluate(&r, &p);
    assert_eq!(
        row(&touching["comparison"], "light")["readings"]["assembly_mass_kg"]["reported_bounds"][1],
        row(&touching["comparison"], "overlap")["readings"]["assembly_mass_kg"]["reported_bounds"]
            [0]
    );
    assert_eq!(
        touching["comparison"]["frontier"],
        json!(["light", "overlap"])
    );
}

#[test]
fn reported_mass_frontier_keeps_direction_protocol_and_required_consumer_rules() {
    use ftx_pattern::material_screen::Direction;
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = reported_mass_study();
    r.variants
        .retain(|v| ["light", "heavy"].contains(&v.key.as_str()));
    r.comparison.as_mut().unwrap().objectives[0].direction = Direction::Maximize;
    let report = evaluate(&r, &p);
    assert_eq!(report["comparison"]["frontier"], json!(["heavy"]));
    let replay: Request = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(evaluate(&replay, &p), report);
    r.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("areal_density")
        .unwrap()
        .conditions
        .insert("conditioning".into(), "different".into());
    let different = evaluate(&r, &p);
    assert_eq!(
        different["comparison"]["frontier"],
        json!(["heavy", "light"])
    );
    assert!(
        different["comparison"]["incomparable"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("methods, conditions or evidence differ")
    );
    r.comparison.as_mut().unwrap().allow_mixed_protocols = true;
    assert_eq!(evaluate(&r, &p)["comparison"]["frontier"], json!(["heavy"]));
    r.sewing = Some(serde_json::from_str(SEW).unwrap());
    r.variants
        .iter_mut()
        .find(|v| v.key == "heavy")
        .unwrap()
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("thickness")
        .unwrap()
        .value = 2.;
    r.comparison.as_mut().unwrap().required_consumers =
        vec![ftx_export::material_study::comparison::Consumer::Sewing];
    let sewn = evaluate(&r, &p);
    assert_eq!(row(&sewn, "heavy")["sewing"]["status"], "refused");
    assert_eq!(row(&sewn, "heavy")["assembly_mass"]["status"], "available");
    assert_eq!(sewn["comparison"]["frontier"], json!(["light"]));
}

#[test]
fn reported_mass_policy_refuses_unsupported_objectives_and_constraints_before_evaluation() {
    use ftx_export::material_study::comparison::Metric;
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = reported_mass_study();
    r.comparison.as_mut().unwrap().objectives[0].metric = Metric::StockAreaM2;
    let rejected = r
        .evaluate_with(&p, &json!({}), |_, _| -> Result<Value, ftx_core::Refusal> {
            panic!("unsupported interval policy must refuse before any scenario evaluation")
        })
        .unwrap_err();
    assert!(
        rejected.message.contains(
            "other computed objectives and constraints have no propagated reported bounds"
        )
    );
    r.comparison.as_mut().unwrap().objectives[0].metric = Metric::AssemblyMassKg;
    r.comparison.as_mut().unwrap().constraints = vec![
        serde_json::from_value(json!({
        "metric":"feed_seconds", "maximum":10.}))
        .unwrap(),
    ];
    assert!(
        r.evaluate(&p).unwrap_err().message.contains(
            "other computed objectives and constraints have no propagated reported bounds"
        )
    );
}

#[test]
fn computed_pareto_set_keeps_real_cost_mass_tradeoffs_ties_and_frozen_outputs() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut raw = serde_json::to_value(request()).unwrap();
    let mut variants = Vec::new();
    let mut quotes = Vec::new();
    for (key, density, price) in [
        ("a-light", 0.1, 30.),
        ("b-cheap", 0.3, 10.),
        ("c-dominated", 0.4, 40.),
        ("d-tie", 0.1, 30.),
    ] {
        let mut material = selection(key, 0.1, 0.4);
        material["record"]["properties"]["areal_density"]["value"] = json!(density);
        variants.push(variant(key, material));
        let mut q = quote(key);
        q["price"] = json!(price);
        quotes.push(q);
    }
    raw["variants"] = json!(variants);
    raw["purchasing"]["quotes"]["quotes"] = json!(quotes);
    let mut r: Request = serde_json::from_value(raw).unwrap();
    let baseline = evaluate(&r, &p);
    assert!(baseline.get("comparison").is_none());
    comparison(
        &mut r,
        json!([
        {"metric":"stock_mass_kg","direction":"minimize"},
        {"metric":"observed_order_cost","direction":"minimize"}]),
        json!([]),
        json!(["sewing"]),
    );
    let report = evaluate(&r, &p);
    assert_eq!(report["alternatives"], baseline["alternatives"]);
    assert_eq!(
        report["comparison"]["frontier"],
        json!(["a-light", "b-cheap", "d-tie"])
    );
    assert_eq!(
        row(&report["comparison"], "c-dominated")["dominated_by"],
        json!(["a-light", "b-cheap", "d-tie"])
    );
    assert_eq!(report["comparison"]["uncertainty_propagated"], false);
    for candidate in report["comparison"]["alternatives"].as_array().unwrap() {
        let original = row(&report, candidate["key"].as_str().unwrap());
        assert_eq!(
            candidate["readings"]["stock_mass_kg"]["value"],
            original["metrics"]["stock_mass_kg"]
        );
        assert_eq!(
            candidate["readings"]["observed_order_cost"]["value"],
            original["metrics"]["least_observed_independent_order_total"]
        );
        assert_eq!(candidate["readings"]["observed_order_cost"]["unit"], "USD");
    }
    assert_eq!(report, evaluate(&r, &p));
    r.comparison.as_mut().unwrap().objectives[1].direction =
        ftx_pattern::material_screen::Direction::Maximize;
    let different = evaluate(&r, &p);
    assert_ne!(
        report["comparison"]["context_sha256"],
        different["comparison"]["context_sha256"]
    );
    assert_ne!(
        report["comparison"]["frontier"],
        different["comparison"]["frontier"]
    );
    assert_eq!(report["alternatives"], different["alternatives"]);
}

#[test]
fn comparison_excludes_missing_required_values_not_unrelated_consumer_refusals() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    comparison(
        &mut r,
        json!([{ "metric":"stock_mass_kg", "direction":"minimize" }]),
        json!([]),
        json!([]),
    );
    let report = evaluate(&r, &p);
    assert_eq!(row(&report["comparison"], "thick")["eligible"], true);
    assert_eq!(row(&report, "thick")["sewing"]["status"], "refused");
    assert_eq!(
        row(&report["comparison"], "missing-width")["eligible"],
        false
    );
    assert!(
        row(&report["comparison"], "missing-width")["readings"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    r.comparison
        .as_mut()
        .unwrap()
        .required_consumers
        .push(ftx_export::material_study::comparison::Consumer::Sewing);
    let required = evaluate(&r, &p);
    assert_eq!(row(&required["comparison"], "thick")["eligible"], false);
    assert_eq!(required["alternatives"], report["alternatives"]);
    comparison(
        &mut r,
        json!([{ "metric":"observed_order_cost", "direction":"minimize" }]),
        json!([]),
        json!([]),
    );
    let priced = evaluate(&r, &p);
    assert_eq!(row(&priced["comparison"], "thick")["eligible"], false);
    assert!(
        row(&priced["comparison"], "thick")["readings"]
            .get("observed_order_cost")
            .is_none()
    );
}

#[test]
fn selected_supplier_allocation_cost_keeps_a_complete_incumbent_and_charges_study_work() {
    use ftx_pattern::materials::{CATALOG_SCHEMA, Catalog};
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.variants.retain(|v| v.key == "wide");
    r.sewing = None;
    let material = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: vec![],
    }
    .resolve(r.variants[0].changes.default.as_ref().unwrap())
    .unwrap();
    let purchasing = r.purchasing.as_mut().unwrap();
    purchasing.quotes.quotes.retain(|q| q.material_id == "wide");
    purchasing.quotes.quotes[0].material_sha256 = Some(material.sha256().into());
    let mut alternative = purchasing.quotes.quotes[0].clone();
    alternative.offer_id = "synthetic/other".into();
    alternative.supplier = "Another synthetic supplier".into();
    alternative.price *= 2.;
    purchasing.quotes.quotes.push(alternative);
    purchasing.market.split_orders = Some(
        serde_json::from_value(json!({
        "schema":"ftx-cut-order-allocation/1","max_search_nodes":1}))
        .unwrap(),
    );
    comparison(
        &mut r,
        json!([{"metric":"selected_observed_order_cost","direction":"minimize"}]),
        json!([]),
        json!(["purchasing"]),
    );
    let report = evaluate(&r, &p);
    let priced = &row(&report, "wide")["purchasing"]["result"];
    assert_eq!(priced["complete_offer_coverage"], true);
    assert_eq!(priced["order_allocation_optimality_proven"], false);
    assert!(priced["least_observed_independent_order_total"].is_null());
    let candidate = row(&report["comparison"], "wide");
    assert_eq!(candidate["eligible"], true);
    assert_eq!(
        candidate["readings"]["selected_observed_order_cost"]["value"],
        priced["selected_observed_order_total"]
    );
    comparison(
        &mut r,
        json!([{"metric":"observed_order_cost","direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    assert_eq!(
        row(&evaluate(&r, &p)["comparison"], "wide")["eligible"],
        false
    );
    let mut second = r.variants[0].clone();
    second.key = "second".into();
    r.variants.push(second);
    r.purchasing
        .as_mut()
        .unwrap()
        .market
        .split_orders
        .as_mut()
        .unwrap()
        .max_search_nodes = 100_001;
    assert!(
        r.evaluate(&p)
            .unwrap_err()
            .message
            .contains("aggregate supplier-allocation")
    );
}

#[test]
fn comparison_protocol_mismatches_remain_explicit_and_unrelated_properties_do_not_block() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    r.variants
        .retain(|v| ["wide", "narrow"].contains(&v.key.as_str()));
    let narrow = r.variants.iter_mut().find(|v| v.key == "narrow").unwrap();
    narrow
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("width")
        .unwrap()
        .method = "different width protocol".into();
    comparison(
        &mut r,
        json!([{ "metric":"observed_order_cost", "direction":"minimize" }]),
        json!([]),
        json!([]),
    );
    let report = evaluate(&r, &p);
    assert_eq!(report["comparison"]["frontier"], json!(["narrow", "wide"]));
    assert_eq!(
        report["comparison"]["incomparable"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    r.comparison.as_mut().unwrap().allow_mixed_protocols = true;
    let admitted = evaluate(&r, &p);
    assert_eq!(
        admitted["comparison"]["frontier"].as_array().unwrap().len(),
        1
    );
    assert!(
        admitted["comparison"]["incomparable"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // With sewing-only objectives, width protocols (and width-dependent failed cuts) are irrelevant.
    comparison(
        &mut r,
        json!([{ "metric":"feed_seconds", "direction":"minimize" }]),
        json!([]),
        json!([]),
    );
    let sewing = evaluate(&r, &p);
    assert!(
        sewing["comparison"]["incomparable"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn comparison_constraints_use_inclusive_computed_values_and_refuse_invalid_policy() {
    let p = Pattern::from_json(PATTERN).unwrap();
    let mut r = request();
    let value = row(&evaluate(&r, &p), "wide")["metrics"]["stock_mass_kg"]
        .as_f64()
        .unwrap();
    comparison(
        &mut r,
        json!([{ "metric":"stock_mass_kg", "direction":"minimize" }]),
        json!([{ "metric":"stock_mass_kg", "minimum":value, "maximum":value }]),
        json!([]),
    );
    assert_eq!(
        row(&evaluate(&r, &p)["comparison"], "wide")["eligible"],
        true
    );
    r.comparison.as_mut().unwrap().constraints[0].minimum = None;
    r.comparison.as_mut().unwrap().constraints[0].maximum = Some(value * 0.5);
    assert_eq!(
        row(&evaluate(&r, &p)["comparison"], "wide")["eligible"],
        false
    );
    r.comparison.as_mut().unwrap().constraints[0].maximum = Some(f64::NAN);
    assert!(r.evaluate(&p).is_err());
    r.comparison.as_mut().unwrap().constraints.clear();
    let objective = r.comparison.as_ref().unwrap().objectives[0].clone();
    r.comparison.as_mut().unwrap().objectives.push(objective);
    assert!(r.evaluate(&p).is_err());
    r.comparison.as_mut().unwrap().objectives.clear();
    assert!(r.evaluate(&p).is_err());
    comparison(
        &mut r,
        json!([{ "metric":"stock_mass_kg", "direction":"minimize" }]),
        json!([]),
        json!([]),
    );
    r.cutting = None;
    assert!(r.evaluate(&p).is_err());
    let policy: ftx_export::material_study::comparison::Policy =
        serde_json::from_value(json!({"basis":"reported_bounds","objectives":[]})).unwrap();
    assert!(
        policy
            .validate(&r, false)
            .unwrap_err()
            .message
            .contains("1..16 objectives")
    );
}

fn finite_inventory_item(id: &str, material: Value, width: f64, height: f64) -> Value {
    json!({"id":id,"material":material,"outline_mm":[[0,0],[width,0],[width,height],[0,height]],
        "grain_mm":[[0,0],[0,10]],"geometry_source":{"reference":"test:study-inventory",
        "accessed_on":"2026-10-16","note":"Synthetic inventory geometry, not measured stock"}})
}

fn finite_inventory_study() -> Request {
    let mut hide = selection("hide", 0.1, 0.4);
    hide["record"]["form"] = json!("hide");
    hide["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("width");
    hide["record"]["properties"]["areal_density"]["value"] = json!(0.5);
    let remnant = selection("remnant", 0.1, 0.4);
    let mut unused = selection("unused-unknown-mass", 0.1, 0.4);
    unused["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("areal_density");
    let mut raw = serde_json::to_value(request()).unwrap();
    raw["variants"] = json!([
        variant("hide", hide.clone()),
        variant("remnant", remnant.clone()),
        variant("unstocked", selection("unstocked", 0.1, 0.4)),
        variant("unknown", json!({"id":"no-such-material"}))
    ]);
    raw["finite_stock"] = json!({"schema":"ftx-finite-stock-request/1","stocks":[
        finite_inventory_item("hide-001",hide,80.,260.),
        finite_inventory_item("remnant-001",remnant,100.,150.),
        finite_inventory_item("unused-001",unused,100.,150.)],
        "options":{"copies":1,"gap_mm":2.,"boundary_margin_mm":2.,"step_mm":2.,"work_limit":2000000}});
    raw["purchasing"]["quotes"]["quotes"] = json!([quote("remnant"), quote("unstocked")]);
    serde_json::from_value(raw).unwrap()
}

#[test]
fn finite_stock_studies_recompute_real_hide_and_remnant_allocations_with_independent_consumers() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let original = source.raw().clone();
    let mut request = finite_inventory_study();
    let mut identical = request.variants[1].clone();
    identical.key = "same-remnant-again".into();
    request.variants.push(identical);
    let inventory = serde_json::to_value(&request.finite_stock).unwrap();
    let report = evaluate(&request, &source);
    for key in ["hide", "remnant", "same-remnant-again"] {
        let row = row(&report, key);
        let binding = &row["binding"]["result"];
        let bound = Pattern::new(binding["pattern"].clone());
        let actual = request
            .finite_stock
            .as_ref()
            .unwrap()
            .build(&bound)
            .unwrap();
        let direct = serde_json::to_value(&actual).unwrap();
        assert_eq!(row["finite_stock"]["status"], "available");
        assert_eq!(row["finite_stock"]["result"], direct);
        assert_eq!(direct["pattern_sha256"], binding["pattern_sha256"]);
        assert_eq!(binding["pattern"]["pieces"], original["pieces"]);
        assert_eq!(binding["pattern"]["seams"], original["seams"]);
        assert_eq!(
            row["metrics"]["used_stock_count"],
            direct["used_stock_count"]
        );
        assert_eq!(
            row["metrics"]["used_stock_gross_area_m2"],
            direct["used_gross_area_m2"]
        );
        assert_eq!(
            row["metrics"]["finite_stock_external_cut_area_m2"],
            direct["external_cut_area_m2"]
        );
        assert_eq!(
            serde_json::to_value(actual.request().build(&bound).unwrap()).unwrap(),
            direct
        );
        // The unrelated unused stock has unknown density; it cannot erase known used-stock mass.
        assert!(row["metrics"]["used_stock_mass_kg"].as_f64().unwrap() > 0.);
        assert_eq!(row["sewing"]["status"], "available");
    }
    assert_eq!(row(&report, "hide")["cutting"]["status"], "refused");
    assert_eq!(row(&report, "hide")["purchasing"]["status"], "refused");
    assert_eq!(row(&report, "remnant")["cutting"]["status"], "available");
    assert_eq!(
        row(&report, "unstocked")["finite_stock"]["status"],
        "refused"
    );
    assert_eq!(row(&report, "unstocked")["cutting"]["status"], "available");
    assert_eq!(
        row(&report, "unstocked")["purchasing"]["result"]["complete_offer_coverage"],
        true
    );
    assert_eq!(row(&report, "unknown")["finite_stock"]["status"], "refused");
    assert_eq!(
        row(&report, "remnant")["finite_stock"],
        row(&report, "same-remnant-again")["finite_stock"]
    );
    assert_eq!(source.raw(), &original);
    assert_eq!(
        serde_json::to_value(&request.finite_stock).unwrap(),
        inventory
    );
    assert_eq!(report, evaluate(&request, &source));
}

#[test]
fn finite_stock_comparison_uses_exact_used_items_and_rejects_missing_or_stale_materials() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = finite_inventory_study();
    comparison(
        &mut request,
        json!([{"metric":"used_stock_gross_area_m2","direction":"minimize"},
            {"metric":"used_stock_mass_kg","direction":"minimize"}]),
        json!([{"metric":"used_stock_count","minimum":1,"maximum":1},
            {"metric":"finite_stock_external_cut_area_m2","minimum":0.0096}]),
        json!(["finite_stock", "sewing"]),
    );
    let result = evaluate(&request, &source);
    assert_eq!(result["comparison"]["frontier"], json!(["remnant"]));
    assert_eq!(row(&result["comparison"], "hide")["eligible"], true);
    assert_eq!(
        row(&result["comparison"], "hide")["dominated_by"],
        json!(["remnant"])
    );
    assert_eq!(row(&result["comparison"], "unstocked")["eligible"], false);
    assert!(
        row(&result["comparison"], "unstocked")["readings"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    let readings = &row(&result["comparison"], "remnant")["readings"];
    for (metric, unit) in [
        ("used_stock_count", "count"),
        ("used_stock_gross_area_m2", "m2"),
        ("used_stock_mass_kg", "kg"),
        ("finite_stock_external_cut_area_m2", "m2"),
    ] {
        assert_eq!(
            readings[metric]["value"].as_f64(),
            row(&result, "remnant")["metrics"][metric].as_f64()
        );
        assert_eq!(readings[metric]["unit"], unit);
        assert_eq!(readings[metric]["consumer"], "finite_stock");
    }
    // A same-name source edit is a different material. Shared inventory is never rebound for it.
    request.variants[1]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .properties
        .get_mut("thickness")
        .unwrap()
        .value = 0.5;
    let changed = evaluate(&request, &source);
    assert_eq!(
        row(&changed, "remnant")["finite_stock"]["status"],
        "refused"
    );
    assert_eq!(row(&changed, "remnant")["sewing"]["status"], "available");
    assert_eq!(changed["comparison"]["frontier"], json!(["hide"]));
    assert_ne!(
        result["comparison"]["context_sha256"],
        changed["comparison"]["context_sha256"]
    );
}

#[test]
fn heterogeneous_finite_stock_mass_is_unknown_when_any_used_item_lacks_density() {
    let mut source: Value = serde_json::from_str(PATTERN).unwrap();
    let mut missing = selection("lining-without-density", 0.1, 0.1);
    missing["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("areal_density");
    source["pieces"][1]["fabric"] = json!({"material":missing,"role":"lining"});
    let mut request = finite_inventory_study();
    request.finite_stock.as_mut().unwrap().stocks.push(
        serde_json::from_value(finite_inventory_item("lining-001", missing, 100., 150.)).unwrap(),
    );
    comparison(
        &mut request,
        json!([{"metric":"used_stock_mass_kg","direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    let result = evaluate(&request, &Pattern::new(source));
    for key in ["hide", "remnant"] {
        let row = row(&result, key);
        assert_eq!(row["finite_stock"]["status"], "available");
        assert_eq!(row["metrics"]["used_stock_count"], 2);
        assert!(row["metrics"]["used_stock_mass_kg"].is_null());
        assert!(row["metrics"]["used_stock_gross_area_m2"].as_f64().unwrap() > 0.);
        assert_eq!(self::row(&result["comparison"], key)["eligible"], false);
    }
    assert!(
        result["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn finite_stock_and_assembly_mass_share_cut_geometry_and_preserve_both_consumers() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = finite_inventory_study();
    request.assembly_mass = Some(mass_request());
    comparison(
        &mut request,
        json!([{"metric":"used_stock_mass_kg","direction":"minimize"},
            {"metric":"assembly_mass_kg","direction":"minimize"}]),
        json!([]),
        json!(["finite_stock", "assembly_mass"]),
    );
    let result = evaluate(&request, &source);
    for key in ["hide", "remnant"] {
        let candidate = row(&result, key);
        assert_eq!(candidate["finite_stock"]["status"], "available");
        assert_eq!(candidate["assembly_mass"]["status"], "available");
        assert_eq!(row(&result["comparison"], key)["eligible"], true);
        let bound = Pattern::new(candidate["binding"]["result"]["pattern"].clone());
        assert_eq!(
            candidate["assembly_mass"]["result"],
            serde_json::to_value(
                request
                    .assembly_mass
                    .as_ref()
                    .unwrap()
                    .evaluate(&bound)
                    .unwrap()
            )
            .unwrap()
        );
    }
    // A finite-stock-only cut must use the same outline as the assembly whose mass is compared.
    request.cutting = None;
    request.purchasing = None;
    request
        .finite_stock
        .as_mut()
        .unwrap()
        .options
        .seam_allowance_mm = Some(11.);
    let mismatch = evaluate(&request, &source);
    assert_eq!(
        row(&mismatch, "remnant")["finite_stock"]["status"],
        "available"
    );
    assert_eq!(
        row(&mismatch, "remnant")["assembly_mass"]["status"],
        "refused"
    );
    assert_eq!(mismatch["comparison"]["frontier"], json!([]));
    request.assembly_mass.as_mut().unwrap().seam_allowance_mm = Some(11.);
    assert_eq!(
        row(&evaluate(&request, &source), "remnant")["assembly_mass"]["status"],
        "available"
    );

    // The combined production surface now has eight independently requestable consumers.
    request.cutting = self::request().cutting;
    request.purchasing = self::request().purchasing;
    request.comparison.as_mut().unwrap().required_consumers = serde_json::from_value(json!([
        "cutting",
        "finite_stock",
        "sewing",
        "purchasing",
        "assembly_mass",
        "drape",
        "surface",
        "coverage"
    ]))
    .unwrap();
    request
        .comparison
        .as_ref()
        .unwrap()
        .validate(&request, true)
        .unwrap();
}

#[test]
fn finite_stock_only_studies_preserve_scenario_composition_and_bound_aggregate_work() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = finite_inventory_study();
    request.cutting = None;
    request.sewing = None;
    request.purchasing = None;
    comparison(
        &mut request,
        json!([{"metric":"used_stock_count","direction":"minimize"}]),
        json!([]),
        json!([]),
    );
    let standalone = evaluate(&request, &source);
    let scenario = request
        .evaluate_with(&source, &json!({"fixed":"test scenario"}), |_, _| {
            Err::<Value, _>(ftx_core::Refusal::new(
                ftx_core::RefusalCode::NotConverged,
                "synthetic independent simulation refusal",
            ))
        })
        .unwrap();
    let scenario = serde_json::to_value(scenario).unwrap();
    assert_eq!(
        scenario["manufacturing"]["alternatives"],
        standalone["alternatives"]
    );
    assert_eq!(
        scenario["comparison"]["frontier"],
        standalone["comparison"]["frontier"]
    );
    assert_eq!(
        scenario["simulations"][0]["evaluation"]["status"],
        "refused"
    );
    request.finite_stock.as_mut().unwrap().options.work_limit = 20_000_000;
    assert_eq!(
        request.evaluate(&source).unwrap_err().code,
        ftx_core::RefusalCode::BudgetExceeded
    );
    request.finite_stock.as_mut().unwrap().options.work_limit = 2_000_000;
    request.finite_stock.as_mut().unwrap().options.copies = 4096;
    assert_eq!(
        request.evaluate(&source).unwrap_err().code,
        ftx_core::RefusalCode::BudgetExceeded
    );
    request.finite_stock = None;
    assert!(request.evaluate(&source).is_err());
    // Old requests keep their serialization and report shape when this consumer is omitted.
    let legacy = self::request();
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("finite_stock")
            .is_none()
    );
    let legacy_report = evaluate(&legacy, &source);
    assert!(row(&legacy_report, "wide").get("finite_stock").is_none());
    assert!(
        row(&legacy_report, "wide")["metrics"]
            .get("used_stock_count")
            .is_none()
    );
}

fn recipe_study() -> Request {
    let light = selection("light", 0.1, 0.4);
    let heavy = selection("heavy", 0.1, 1.0);
    let mut search: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-sewing-selection.json"
    ))
    .unwrap();
    let catalog = ftx_pattern::textile_import::catalog().unwrap();
    let qualification = |material: &Value, needle: &str, thread: &str| {
        let hash = catalog
            .resolve(&serde_json::from_value(material.clone()).unwrap())
            .unwrap()
            .sha256()
            .to_owned();
        let mut q = search["options"]["qualifications"][0].clone();
        q["id"] = json!(format!("synthetic-{needle}"));
        q["materials"] = json!([hash, hash]);
        q["needle"] = json!(needle);
        q["thread"] = json!(thread);
        q["stitch_mm"] = json!([0.5, 4.0]);
        q["stack_mm"] = json!([0.5, 3.0]);
        q["stitches_per_minute"] = json!([300.0, 900.0]);
        q
    };
    search["options"]["qualifications"] = json!([
        qualification(&light, "light-needle", "light-thread"),
        qualification(&heavy, "heavy-needle", "heavy-thread")
    ]);
    search["options"]["passes"][0]["needle"] = json!("light-needle");
    search["options"]["passes"][0]["thread"] = json!("light-thread");
    search["alternatives"][0]["recipes"] = json!([
        {"id":"light","needle":"light-needle","thread":"light-thread",
            "max_stitch_mm":4.0,"stitches_per_minute":750.0},
        {"id":"heavy","needle":"heavy-needle","thread":"heavy-thread",
            "max_stitch_mm":2.0,"stitches_per_minute":600.0}
    ]);
    serde_json::from_value(json!({"schema":"ftx-material-study/1",
        "variants":[variant("light",light),variant("heavy",heavy),
            variant("unqualified",selection("unqualified",0.1,0.4)),
            variant("unknown",json!({"id":"no-such-material"}))],
        "cutting":{"copies":1,"gap_mm":2.0,"edge_margin_mm":0.0,"end_margin_mm":0.0},
        "sewing_selection":search,
        "comparison":{"basis":"nominal","required_consumers":["sewing"],
            "objectives":[{"metric":"feed_seconds","direction":"minimize"}]}
    }))
    .unwrap()
}

#[test]
fn material_substitution_selects_the_matching_qualified_recipe_through_real_plans() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let original = source.raw().clone();
    let request = recipe_study();
    let result = evaluate(&request, &source);
    for (key, needle, seconds) in [
        ("light", "light-needle", 2.0),
        ("heavy", "heavy-needle", 5.0),
    ] {
        let r = row(&result, key);
        let bound = Pattern::new(r["binding"]["result"]["pattern"].clone());
        let direct = request
            .sewing_selection
            .as_ref()
            .unwrap()
            .select(&bound)
            .unwrap();
        let direct = serde_json::to_value(direct).unwrap();
        assert_eq!(r["sewing"]["status"], "available");
        assert_eq!(r["sewing"]["result"], direct["selected_plan"]);
        assert_eq!(r["metrics"]["feed_seconds"], seconds);
        assert!(r["metrics"].get("sewing_setup_seconds").is_none());
        assert!(r["metrics"].get("sewing_feed_and_setup_seconds").is_none());
        assert_eq!(r["sewing"]["result"]["seams"][0]["pass"]["needle"], needle);
        let search = &r["sewing_selection"]["result"];
        for field in [
            "request",
            "pattern_sha256",
            "candidate_combinations",
            "trials",
            "selected_choices",
            "unresolved_trials",
            "search_complete",
            "budget_exhausted",
            "optimality_proven",
            "no_feasible_listed_recipe",
            "tie_break",
        ] {
            assert_eq!(search[field], direct[field], "{key}: {field}");
        }
        assert!(search.get("selected_plan").is_none());
        assert_eq!(search["selected_choices"]["side"], key);
        assert_eq!(search["optimality_proven"], true);
        assert_eq!(bound.raw()["pieces"], original["pieces"]);
        assert_eq!(bound.raw()["seams"], original["seams"]);
        assert_eq!(
            r["sewing"]["result"]["hardware_execution_authorized"],
            false
        );
    }
    let absent = row(&result, "unqualified");
    assert_eq!(absent["cutting"]["status"], "available");
    assert_eq!(absent["sewing"]["status"], "refused");
    assert_eq!(absent["sewing_selection"]["status"], "available");
    assert_eq!(
        absent["sewing_selection"]["result"]["no_feasible_listed_recipe"],
        true
    );
    assert!(absent["metrics"]["feed_seconds"].is_null());
    assert_eq!(
        row(&result, "unknown")["sewing_selection"]["status"],
        "refused"
    );
    assert_eq!(result["comparison"]["frontier"], json!(["light"]));
    assert_eq!(source.raw(), &original);
    assert_eq!(evaluate(&request, &source), result);
}

#[test]
fn timed_recipe_studies_preserve_joint_scores_search_status_and_selected_plan_metrics() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut search: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-sewing-timed-selection.json"
    ))
    .unwrap();
    // Synthetic source timing makes both fast passes cost 4 s feed + 3 s setup, versus
    // the unchanged template's 8 s feed. The study's feed metric must still report 4 s.
    search["options"]["ordering"]["setup_times"]["transitions"][0]["milliseconds"] = json!(3000);
    for (limit, objective_seconds, feed_seconds, complete) in
        [(8, 7.0, 4.0, true), (1, 8.0, 8.0, false)]
    {
        search["max_plan_evaluations"] = json!(limit);
        let request: Request = serde_json::from_value(json!({
            "schema":"ftx-material-study/1",
            "variants":[variant("timed", source.raw()["fabric"]["material"].clone())],
            "sewing_selection":search,
            "comparison":{"basis":"nominal","required_consumers":["sewing"],
                "objectives":[
                    {"metric":"feed_seconds","direction":"minimize"},
                    {"metric":"sewing_setup_seconds","direction":"minimize"},
                    {"metric":"sewing_feed_and_setup_seconds","direction":"minimize"}
                ]}
        }))
        .unwrap();
        let result = evaluate(&request, &source);
        let alternative = row(&result, "timed");
        let bound = Pattern::new(alternative["binding"]["result"]["pattern"].clone());
        let direct = request
            .sewing_selection
            .as_ref()
            .unwrap()
            .select(&bound)
            .unwrap();
        let direct = serde_json::to_value(direct).unwrap();
        assert_eq!(direct["schema"], "ftx-sewing-selection-report/2");
        assert_eq!(alternative["sewing_selection"]["status"], "available");
        assert_eq!(alternative["sewing"]["status"], "available");
        assert_eq!(alternative["sewing"]["result"], direct["selected_plan"]);
        let receipt = &alternative["sewing_selection"]["result"];
        for field in [
            "request",
            "pattern_sha256",
            "candidate_combinations",
            "trials",
            "selected_choices",
            "selected_objective_seconds",
            "unresolved_trials",
            "search_complete",
            "budget_exhausted",
            "optimality_proven",
            "no_feasible_listed_recipe",
            "tie_break",
        ] {
            assert_eq!(receipt[field], direct[field], "limit {limit}: {field}");
        }
        assert_eq!(receipt["request"]["schema"], "ftx-sewing-selection/2");
        assert_eq!(receipt["candidate_combinations"], 4);
        assert_eq!(receipt["selected_objective_seconds"], objective_seconds);
        assert_eq!(receipt["search_complete"], complete);
        assert_eq!(receipt["budget_exhausted"], !complete);
        assert_eq!(receipt["optimality_proven"], complete);
        assert_eq!(receipt["unresolved_trials"], 0);
        assert!(receipt.get("selected_plan").is_none());
        assert_eq!(alternative["metrics"]["feed_seconds"], feed_seconds);
        assert_eq!(
            alternative["metrics"]["sewing_setup_seconds"],
            objective_seconds - feed_seconds
        );
        assert_eq!(
            alternative["metrics"]["sewing_feed_and_setup_seconds"],
            objective_seconds
        );
        let compared = row(&result["comparison"], "timed");
        assert_eq!(compared["eligible"], true);
        assert_eq!(compared["readings"]["feed_seconds"]["value"], feed_seconds);
        assert_eq!(
            compared["readings"]["sewing_setup_seconds"]["value"],
            objective_seconds - feed_seconds
        );
        assert_eq!(
            compared["readings"]["sewing_feed_and_setup_seconds"]["value"],
            objective_seconds
        );
        assert_eq!(result["comparison"]["frontier"], json!(["timed"]));
        let mut fixed = request.clone();
        fixed.sewing_selection = None;
        fixed.sewing =
            Some(serde_json::from_value(direct["selected_plan"]["options"].clone()).unwrap());
        let fixed_report = evaluate(&fixed, &source);
        assert_eq!(
            row(&fixed_report, "timed")["metrics"],
            alternative["metrics"]
        );
        assert_eq!(
            row(&fixed_report["comparison"], "timed")["readings"],
            compared["readings"]
        );
        assert_eq!(result["comparison"]["physical_validation_claim"], false);
        assert_eq!(result["hardware_execution_authorized"], false);
        assert!(
            result["comparison"]["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|note| {
                    note.as_str().is_some_and(|text| {
                        text.contains("No empirical") && text.contains("global optimum is claimed")
                    })
                })
        );
    }
}

#[test]
fn joint_sewing_time_changes_the_material_frontier_and_preserves_unknown_outcomes() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut raw = serde_json::to_value(recipe_study()).unwrap();
    let timed: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-sewing-timed-selection.json"
    ))
    .unwrap();
    let mut ordering = timed["options"]["ordering"].clone();
    let light = json!({"needle":"light-needle","thread":"light-thread"});
    let heavy = json!({"needle":"heavy-needle","thread":"heavy-thread"});
    ordering["initial_setup"] = heavy.clone();
    ordering["setup_times"]["transitions"] = json!([
        {"from":heavy,"to":light,"milliseconds":10000},
        {"from":light,"to":heavy,"milliseconds":7000}
    ]);
    raw["sewing_selection"]["schema"] = json!("ftx-sewing-selection/2");
    raw["sewing_selection"]["objective"] = json!("minimize_feed_and_setup_seconds");
    raw["sewing_selection"]["options"]["ordering"] = ordering;
    let mut request: Request = serde_json::from_value(raw).unwrap();
    let feed_report = evaluate(&request, &source);
    assert_eq!(feed_report["comparison"]["frontier"], json!(["light"]));
    for (key, feed, setup, total) in [("light", 2.0, 10.0, 12.0), ("heavy", 5.0, 0.0, 5.0)] {
        let alternative = row(&feed_report, key);
        assert_eq!(alternative["metrics"]["feed_seconds"], feed);
        assert_eq!(alternative["metrics"]["sewing_setup_seconds"], setup);
        assert_eq!(
            alternative["metrics"]["sewing_feed_and_setup_seconds"],
            total
        );
        assert_eq!(
            alternative["sewing_selection"]["result"]["selected_objective_seconds"],
            total
        );
        assert_eq!(
            alternative["sewing"]["result"]["ordering"]["timing"]["feed_and_setup_seconds"],
            total
        );
    }
    request.comparison = Some(
        serde_json::from_value(json!({
            "basis":"nominal", "required_consumers":["sewing"],
            "objectives":[{"metric":"sewing_feed_and_setup_seconds","direction":"minimize"}],
            "constraints":[{"metric":"sewing_setup_seconds","maximum":10.0}]
        }))
        .unwrap(),
    );
    let report = evaluate(&request, &source);
    assert_eq!(report["alternatives"], feed_report["alternatives"]);
    assert_eq!(report["comparison"]["frontier"], json!(["heavy"]));
    assert_eq!(
        row(&report["comparison"], "light")["dominated_by"],
        json!(["heavy"])
    );
    for key in ["unqualified", "unknown"] {
        let alternative = row(&report, key);
        assert_eq!(alternative["sewing"]["status"], "refused");
        assert!(alternative["metrics"].get("sewing_setup_seconds").is_none());
        assert!(
            alternative["metrics"]
                .get("sewing_feed_and_setup_seconds")
                .is_none()
        );
        assert_eq!(row(&report["comparison"], key)["eligible"], false);
    }
    assert_eq!(
        row(&report, "unqualified")["cutting"]["status"],
        "available"
    );
    request.comparison.as_mut().unwrap().constraints[0].maximum = Some(0.0);
    let constrained = evaluate(&request, &source);
    assert_eq!(row(&constrained["comparison"], "light")["eligible"], false);
    assert_eq!(row(&constrained["comparison"], "heavy")["eligible"], true);
    assert_eq!(constrained["comparison"]["frontier"], json!(["heavy"]));
}

#[test]
fn untimed_sewing_cannot_supply_setup_durations_or_win_a_timed_objective() {
    let source = Pattern::from_json(PATTERN).unwrap();
    for ordering in [
        None,
        Some(json!({"objective":"minimize_setup_changes","max_search_nodes":100})),
    ] {
        let mut request = recipe_study();
        request.sewing_selection.as_mut().unwrap().options.ordering =
            ordering.map(|o| serde_json::from_value(o).unwrap());
        request.comparison = Some(
            serde_json::from_value(json!({
                "basis":"nominal", "required_consumers":["sewing"],
                "objectives":[{"metric":"sewing_feed_and_setup_seconds","direction":"minimize"}]
            }))
            .unwrap(),
        );
        let report = evaluate(&request, &source);
        for key in ["light", "heavy"] {
            let alternative = row(&report, key);
            assert_eq!(alternative["sewing"]["status"], "available");
            assert!(alternative["metrics"]["feed_seconds"].as_f64().unwrap() > 0.0);
            assert!(alternative["metrics"].get("sewing_setup_seconds").is_none());
            assert!(
                alternative["metrics"]
                    .get("sewing_feed_and_setup_seconds")
                    .is_none()
            );
            let compared = row(&report["comparison"], key);
            assert_eq!(compared["eligible"], false);
            assert!(compared["readings"]["sewing_feed_and_setup_seconds"]["value"].is_null());
        }
        assert_eq!(report["comparison"]["frontier"], json!([]));
    }
}

#[test]
fn truncated_recipe_search_retains_real_incumbents_and_keeps_missing_plans_unknown() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = recipe_study();
    request
        .sewing_selection
        .as_mut()
        .unwrap()
        .max_plan_evaluations = 1;
    let report = evaluate(&request, &source);
    let light = row(&report, "light");
    assert_eq!(light["sewing"]["status"], "available");
    assert_eq!(light["metrics"]["feed_seconds"], 4.0);
    assert_eq!(
        light["sewing_selection"]["result"]["selected_choices"]["side"],
        "template"
    );
    assert_eq!(
        light["sewing_selection"]["result"]["budget_exhausted"],
        true
    );
    assert_eq!(
        light["sewing_selection"]["result"]["optimality_proven"],
        false
    );
    let heavy = row(&report, "heavy");
    assert_eq!(heavy["cutting"]["status"], "available");
    assert_eq!(heavy["sewing"]["status"], "refused");
    assert_eq!(heavy["sewing"]["refusal"]["code"], "budget_exceeded");
    assert_eq!(
        heavy["sewing_selection"]["result"]["no_feasible_listed_recipe"],
        false
    );
    assert!(heavy["metrics"]["feed_seconds"].is_null());
    assert_eq!(report["comparison"]["frontier"], json!(["light"]));
}

#[test]
fn recipe_studies_preserve_source_locks_and_independent_consumer_failures() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = recipe_study();
    let original = evaluate(&request, &source);
    request.variants[0]
        .changes
        .default
        .as_mut()
        .unwrap()
        .record
        .as_mut()
        .unwrap()
        .name = "different lot with identical physical observations".into();
    let report = evaluate(&request, &source);
    let light = row(&report, "light");
    assert_eq!(light["cutting"]["status"], "available");
    assert_eq!(light["sewing"]["status"], "refused");
    assert_eq!(
        light["sewing_selection"]["result"]["no_feasible_listed_recipe"],
        true
    );
    assert_ne!(light["binding"], row(&original, "light")["binding"]);
    assert_eq!(row(&report, "heavy"), row(&original, "heavy"));

    request
        .sewing_selection
        .as_mut()
        .unwrap()
        .options
        .require_qualification = false;
    let report = evaluate(&request, &source);
    assert_eq!(row(&report, "heavy")["cutting"]["status"], "available");
    assert_eq!(
        row(&report, "heavy")["sewing_selection"]["status"],
        "refused"
    );
    assert!(
        report["comparison"]["frontier"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn recipe_study_admission_bounds_combined_work_and_rejects_ambiguous_policy() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let mut request = recipe_study();
    request.sewing = Some(serde_json::from_str(SEW).unwrap());
    assert!(
        request
            .evaluate(&source)
            .unwrap_err()
            .message
            .contains("at most one")
    );
    request.sewing = None;
    request
        .sewing_selection
        .as_mut()
        .unwrap()
        .max_plan_evaluations = 64;
    let mut extra = request.variants[0].clone();
    extra.key = "fifth".into();
    request.variants.push(extra);
    assert_eq!(
        request.evaluate(&source).unwrap_err().code,
        ftx_core::RefusalCode::BudgetExceeded
    );
    request.variants.pop();
    let options = &mut request.sewing_selection.as_mut().unwrap().options;
    options.passes = (0..17)
        .map(|i| {
            let mut pass = options.passes[0].clone();
            pass.id = Some(format!("pass-{i}"));
            pass
        })
        .collect();
    assert_eq!(
        request.evaluate(&source).unwrap_err().code,
        ftx_core::RefusalCode::BudgetExceeded
    );

    let mut request = recipe_study();
    request.sewing_selection.as_mut().unwrap().options.ordering = Some(
        serde_json::from_value(json!({
            "objective":"minimize_setup_changes","max_search_nodes":7000
        }))
        .unwrap(),
    );
    assert_eq!(
        request.evaluate(&source).unwrap_err().code,
        ftx_core::RefusalCode::BudgetExceeded
    );
}

#[test]
fn qualified_recipe_selection_composes_with_scenarios_and_preserves_legacy_shape() {
    let source = Pattern::from_json(PATTERN).unwrap();
    let request = recipe_study();
    let expected = evaluate(&request, &source);
    let scenario = request
        .evaluate_with(
            &source,
            &json!({"scenario":"synthetic unavailable drape"}),
            |_, _| {
                Err::<Value, _>(ftx_core::Refusal::new(
                    ftx_core::RefusalCode::NotConverged,
                    "independent test refusal",
                ))
            },
        )
        .unwrap();
    let scenario = serde_json::to_value(scenario).unwrap();
    assert_eq!(
        scenario["manufacturing"]["alternatives"],
        expected["alternatives"]
    );
    assert_eq!(
        scenario["comparison"]["frontier"],
        expected["comparison"]["frontier"]
    );
    let legacy = self::request();
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("sewing_selection")
            .is_none()
    );
    assert!(
        row(&evaluate(&legacy, &source), "wide")
            .get("sewing_selection")
            .is_none()
    );
}
