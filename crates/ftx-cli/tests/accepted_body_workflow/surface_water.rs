//! Actual selected-model cooling and decision replay; all materials and liquid inputs are synthetic.
use super::*;
use ftx_pattern::{material_catalog::Selection, materials::Catalog};

fn inputs() -> (String, Value, Value) {
    let pattern =
        include_str!("../../../../tests/fixtures/materials/synthetic-scenario-pattern.json");
    let mut pattern_value: Value = serde_json::from_str(pattern).unwrap();
    // Match the existing selected-model scenario fixture's explicit cylindrical placement.
    let width = std::f64::consts::TAU * 180.0;
    pattern_value["pieces"][0]["vertices"]["b"][0] = json!(width);
    pattern_value["pieces"][0]["vertices"]["c"][0] = json!(width);
    pattern_value["pieces"][0]["placement"]["radius_mm"] = json!(180.0);
    pattern_value["pieces"][0]["placement"]["x0"] = json!(width / 2.0);
    let pattern = pattern_value.to_string();
    let mut material = pattern_value["fabric"]["material"].clone();
    for (key, value, unit) in [
        ("specific_heat", 1000., "J/(kg*K)"),
        ("vapor_resistance", 8., "m2*Pa/W"),
    ] {
        material["record"]["properties"][key] = json!({"value":value, "unit":unit,
            "source":"test", "evidence":"estimate", "method":"Synthetic coupled liquid decision replay"});
    }
    let selected: Selection = serde_json::from_value(material.clone()).unwrap();
    let lock = Catalog::builtin()
        .unwrap()
        .resolve(&selected)
        .unwrap()
        .sha256()
        .to_owned();
    let mut missing = material.clone();
    missing["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("vapor_resistance");
    let study = json!({"schema":"ftx-material-study/1", "variants":[
        {"key":"qualified", "changes":{"schema":"ftx-material-bindings/1","default":material}},
        {"key":"missing-ret", "changes":{"schema":"ftx-material-bindings/1","default":missing}}],
        "cutting":{"copies":1,"gap_mm":1.,"edge_margin_mm":0.,"end_margin_mm":0.,"seam_allowance_mm":0.},
        "comparison":{"basis":"nominal", "required_consumers":["transient_surface"],
            "objectives":[{"metric":"transient_surface_final_min_temperature_c","direction":"minimize"}],
            "constraints":[{"metric":"textile_water_remaining_mass_kg","maximum":0.},
                {"metric":"textile_water_evaporated_mass_kg","minimum":0.},
                {"metric":"textile_water_latent_energy_j","minimum":0.}]}});
    let mut single: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/materials/synthetic-scenario.json"
    ))
    .unwrap();
    // Explicit sewing-only geometry, not a gravity-equilibrium or measured wearer-fit claim.
    single["options"]["sew_steps"] = json!(120);
    single["options"]["drape_steps"] = json!(0);
    single["motion"] = json!({"schema":"ftx-drape-motion/1",
        "keyframes":[{"time_s":0.001,"arm_abduction_deg":35.}],
        "max_step_s":0.0005,"max_trials":8,"max_pairs":100000,"max_sample_vertices":100000,
        "transient_surface":{"schema":"ftx-motion-surface-heat/1", "initial_temperature_c":20.,
            "cells_per_layer":1,"max_step_s":0.00025,"max_cell_steps":1000000,
            "boundaries":[{"inside_c":20.,"outside_c":20.,"inside_resistance_m2_k_w":1.,"outside_resistance_m2_k_w":1.}],
            "surface_water":{"schema":"ftx-textile-surface-water/1",
                "model":"inner_cell_equilibrium_free_film_frozen_properties/1",
                "bindings":{"band":{"material_sha256":lock,"initial_liquid_kg_m2":5e-8}},
                "maximum_liquid_loading_kg_m2":1e-5,"liquid_specific_heat_j_kg_k":4200.,
                "latent_heat_j_kg":2500000.,"enthalpy_reference_c":0.,
                "wet_vapor_pressure_pa":[[-20.,0.],[80.,10000.]],"outside_vapor_pressure_pa":[1000.],
                "inside_film_resistance_m2_pa_w":1.,"outside_film_resistance_m2_pa_w":1.,
                "replenishment_kg_m2_s":0.,"source":{"reference":"test:selected-body-coupled-liquid",
                    "accessed_on":"2026-10-23","note":"Synthetic fluid and fixed-property evidence only"},
                "evidence":"estimate","allow_estimates":true,"method":"Synthetic decision replay",
                "qualification":"Synthetic fixed dry thermal and vapor properties across [-20,80] C and [0,1e-5] kg/m2"}}});
    (pattern, study, single)
}

fn coupled_knit_inputs() -> (String, Value, Value) {
    let (pattern, mut study, mut single) = inputs();
    let mut material: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap();
    // Isolate water exchange on the same sewn cylinder. The nonlinear membrane, asymmetric
    // directional bending and complete frictional history remain active source-bound knit laws.
    material["record"]["knit_response"]["bending"]["parameters"]["kappa0"] = json!([0.0, 0.0, 0.0]);
    let original = &study["variants"][0]["changes"]["default"]["record"];
    material["record"]["sources"]["test"] = original["sources"]["test"].clone();
    for key in [
        "thermal_conductivity",
        "specific_heat",
        "vapor_resistance",
        "width",
    ] {
        material["record"]["properties"][key] = original["properties"][key].clone();
    }
    let selected: Selection = serde_json::from_value(material.clone()).unwrap();
    let lock = Catalog::builtin()
        .unwrap()
        .resolve(&selected)
        .unwrap()
        .sha256()
        .to_owned();
    let mut missing = material.clone();
    missing["record"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("vapor_resistance");
    study["variants"][0]["changes"]["default"] = material;
    study["variants"][1]["changes"]["default"] = missing;
    single["motion"]["transient_surface"]["surface_water"]["bindings"]["band"]["material_sha256"] =
        json!(lock);
    // The directional bending law needs a resolved quadratic patch across the 20 mm panel.
    single["options"]["spacing"] = json!(10.0);
    single["options"]["sew_steps"] = json!(6);
    single["options"]["step"] = json!(0.0001);
    (pattern, study, single)
}

#[test]
fn prescribed_compression_heat_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(false, false, false, false);
}

#[test]
fn cyclic_compression_heat_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(true, false, false, false);
}

#[test]
fn compressed_convection_heat_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(true, false, true, false);
}

#[test]
fn clearance_controlled_convection_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(false, true, true, false);
}

#[test]
fn prescribed_coverage_compression_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(false, false, false, true);
}

#[test]
fn cyclic_coverage_compression_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(true, false, false, true);
}

#[test]
fn clearance_controlled_coverage_compression_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(false, true, false, true);
}

#[test]
fn cyclic_coverage_convection_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(true, false, true, true);
}

#[test]
fn clearance_controlled_coverage_convection_replays_native_portable_and_named_case_decisions() {
    prescribed_compression_workflow(false, true, true, true);
}

#[test]
fn compressed_radiation_heat_replays_native_portable_and_named_case_decisions() {
    compression_exterior_workflow(true, false, true, false, true);
}

#[test]
fn compressed_coverage_radiation_replays_native_portable_and_named_case_decisions() {
    compression_exterior_workflow(false, true, true, true, true);
}

#[test]
fn regional_compression_replays_native_portable_and_named_case_decisions() {
    for coverage in [false, true] {
        regional_compression_workflow(coverage);
    }
}

fn regional_compression_workflow(coverage: bool) {
    let (mut pattern, mut study, mut single) = inputs();
    let consumer = if coverage {
        "transient_coverage"
    } else {
        "transient_surface"
    };
    let metric = if coverage {
        "transient_coverage_final_min_temperature_c"
    } else {
        "transient_surface_final_min_temperature_c"
    };
    let width = std::f64::consts::TAU * 180.0;
    if coverage {
        let mut source: Value = serde_json::from_str(&pattern).unwrap();
        let mut outer = source["pieces"][0].clone();
        let outer_width = std::f64::consts::TAU * 210.0;
        outer["id"] = json!("outer");
        outer["vertices"]["b"][0] = json!(outer_width);
        outer["vertices"]["c"][0] = json!(outer_width);
        outer["placement"]["radius_mm"] = json!(210.0);
        outer["placement"]["x0"] = json!(outer_width / 2.0);
        source["pieces"].as_array_mut().unwrap().push(outer);
        source["seams"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"outer-join","a":"outer/right","b":"outer/left"}));
        pattern = source.to_string();
    }
    // The original source independently supplies unloaded resistance and storage. The
    // unselected remainder must retain that exact material, not a zero-pressure derivative.
    let mut preparation: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/materials/synthetic-compression.json"
    ))
    .unwrap();
    preparation["pressure_pa"] = json!(0.0);
    let material = json!({"id":preparation["material"]["id"],"allow_estimates":true,
        "record":preparation["material"]});
    let selected: Selection = serde_json::from_value(material.clone()).unwrap();
    let original = Catalog::builtin().unwrap().resolve(&selected).unwrap();
    let lock = original.sha256().to_owned();
    let original = serde_json::to_value(original).unwrap();
    let mut changed_source = material.clone();
    changed_source["record"]["sources"]["synthetic"]["note"] =
        json!("Different synthetic acquisition; regional pressure evidence cannot qualify it");
    study["variants"] = json!([
        {"key":"qualified","changes":{"schema":"ftx-material-bindings/1","default":material}},
        {"key":"unmatched-source","changes":{"schema":"ftx-material-bindings/1","default":changed_source}}]);
    study["comparison"] = json!({"basis":"nominal","required_consumers":[consumer],
        "objectives":[{"metric":metric,"direction":"minimize"}]});
    let rectangle = |left: f64, right: f64| {
        json!({"kind":"whole_triangle_centroid",
            "polygon_mm":[[left,0.0],[right,0.0],[right,20.0],[left,20.0]]})
    };
    let binding = json!({"material_sha256":lock,"preparation":preparation,
        "direction":"loading"});
    let mut pressure = binding.clone();
    pressure["controls"] = json!([
        {"kind":"pressure","pressure_pa":250.0},
        {"kind":"pressure","pressure_pa":500.0}
    ]);
    let mut clearance = binding;
    clearance["controls"] = json!([
        {"kind":"gap","gap_m":0.018},
        {"kind":"gap","gap_m":0.015}
    ]);
    single["motion"]["keyframes"] = json!([
        {"time_s":0.0005,"arm_abduction_deg":35.0},
        {"time_s":0.001,"arm_abduction_deg":35.0}
    ]);
    single["motion"]["source_pose_sampling"] = json!({"max_step_s":0.00025,"max_segments":4});
    let heat = &mut single["motion"]["transient_surface"];
    heat.as_object_mut().unwrap().remove("surface_water");
    heat["cells_per_layer"] = json!(2);
    heat["initial_instance_temperature_profiles_c"] = json!({"band":[20.0,20.0]});
    heat["boundaries"] = json!(vec![
        json!({"inside_c":20.0,"outside_c":5.0,
        "inside_resistance_m2_k_w":1.0,"outside_resistance_m2_k_w":1.0});
        2
    ]);
    heat["prescribed_compression"] = json!({"schema":"ftx-motion-surface-compression/4",
    "thermal_evidence":"Synthetic constant dry coefficients over 0–40 C and 0–500 Pa for 0.001 s; explicit films, independently prescribed regional controls and no normal-work conversion to heat.",
    "regions":{
        "pressure-zone":{"instance":"band","selector":rectangle(0.0,0.3*width),"binding":pressure},
        "clearance-zone":{"instance":"band","selector":rectangle(0.6*width,0.9*width),"binding":clearance}
    }});
    if coverage {
        use ftx_drape::study::fitted::{BodyRequest, FittedBody};

        let bytes = model_bytes_with_rig(true);
        let digest = sha256_hex(&bytes);
        let model = ftx_wasm::fold::load_body(&bytes).unwrap();
        let body_input = json!({"schema":"ftx-scenario-body/1",
            "accepted_body_fit":receipt(&digest),"arm_abduction_deg":35.0});
        let selected =
            FittedBody::prepare(&model, &digest, &BodyRequest::read(&body_input).unwrap()).unwrap();
        let body = selected.body();
        let body_ids: Vec<_> = body
            .collision
            .1
            .iter()
            .enumerate()
            .filter(|(_, face)| {
                face.iter()
                    .map(|&index| body.collision.0[index].x)
                    .sum::<f64>()
                    > 0.0
            })
            .map(|(index, _)| index)
            .collect();
        assert!(!body_ids.is_empty());
        let sheet = single["motion"]
            .as_object_mut()
            .unwrap()
            .remove("transient_surface")
            .unwrap();
        let settings = json!({"max_distance_m":0.15,"min_normal_cosine":0.9,
            "separation_tolerance_m":0.00001,"cells_per_layer":2,
            "interfaces":[{"inner":"lining","outer":"shell","resistance_m2_k_w":0.1,
                "basis":"Explicit synthetic interlayer film; no inferred air-gap law"}]});
        single["coverage"]["body_triangle_ids"] = json!(body_ids);
        single["coverage"]["instance_layers"] = json!({"band":"lining","outer":"shell"});
        single["coverage"]["settings"] = settings.clone();
        single["motion"]["transient_coverage"] = json!({
            "schema":"ftx-motion-coverage-heat/1","body_triangle_ids":body_ids,
            "instance_layers":{"band":"lining","outer":"shell"},"settings":settings,
            "initial_temperature_c":20.0,
            "initial_instance_temperature_profiles_c":{"band":[20.0,20.0],"outer":[20.0,20.0]},
            "boundaries":sheet["boundaries"],"exposed_boundaries":[null,null],
            "max_step_s":0.00025,"max_cell_steps":1000000,"max_geometry_operations":2000000,
            "prescribed_compression":sheet["prescribed_compression"]});
    }
    let request: ftx_export::material_study::Request =
        serde_json::from_value(study.clone()).unwrap();
    let source_pattern = ftx_pattern::Pattern::from_json(&pattern).unwrap();
    let shared_manufacturing = std::cell::RefCell::new(None::<Value>);
    replay(
        &pattern,
        &study,
        single.clone(),
        if coverage {
            "FTX_REGIONAL_COMPRESSION_COVERAGE_REPLAY"
        } else {
            "FTX_REGIONAL_COMPRESSION_MOTION_REPLAY"
        },
        |report| {
            let motion =
                &keyed(&report["simulations"], "qualified")["evaluation"]["result"]["motion"];
            assert_eq!(motion["status"], "available", "{motion}");
            let outcome = &motion["result"][consumer];
            assert_eq!(outcome["status"], "available", "{outcome}");
            let heat = &outcome["result"];
            let compression = &heat["prescribed_compression"];
            assert_eq!(
                compression["schema"],
                "ftx-motion-surface-compression-result/4"
            );
            let source = &compression["source_model"];
            assert_eq!(source["schema"], "ftx-motion-compression-source/2");
            let patches = source["patches"].as_array().unwrap();
            assert_eq!(
                source["rest_triangles_mm"].as_array().unwrap().len(),
                patches.len()
            );
            assert_eq!(
                source["columns"].as_array().unwrap().len(),
                if coverage { 4 } else { 3 }
            );
            assert_eq!(
                heat["initial_condition"]["model_sha256"],
                compression["initial_model"]["sha256"]
            );
            assert_eq!(compression["final_model_sha256"], heat["model"]["sha256"]);
            assert_eq!(compression["normal_work_to_heat_j"], 0.0);
            assert_eq!(compression["updates"].as_array().unwrap().len(), 2);

            // Reconstruct the selection from retained flat coordinates, independently of the
            // producer's region lists. Every patch belongs to exactly one region or remainder.
            let mut assigned = std::collections::BTreeSet::new();
            for (name, region) in compression["final_regions"].as_object().unwrap() {
                assert_eq!(region["instance"], "band");
                let initial = &compression["initial_regions"][name];
                assert_eq!(initial["pressure_pa"], 0.0);
                assert_eq!(initial["material_sha256"], lock);
                assert_eq!(region["material_sha256"], lock);
                assert_eq!(initial["reference_mass_kg"], region["reference_mass_kg"]);
                assert_eq!(initial["source_triangles"], region["source_triangles"]);
                let column = region["column"].as_u64().unwrap() as usize;
                assert_eq!(source["column_instances"][column], "band");
                assert_eq!(source["column_regions"][column], *name);
                let (left, right, pressure, thickness, resistance) = if name == "pressure-zone" {
                    (0.0, 0.3 * width, 500.0, 0.01, 0.25)
                } else {
                    assert_eq!(name, "clearance-zone");
                    (0.6 * width, 0.9 * width, 250.0, 0.015, 0.375)
                };
                let expected: Vec<_> = patches
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| {
                        let owner = source["triangle_instance"][*index].as_u64().unwrap() as usize;
                        let triangle = source["rest_triangles_mm"][*index].as_array().unwrap();
                        let x = triangle.iter().map(|p| p[0].as_f64().unwrap()).sum::<f64>() / 3.0;
                        source["instances"][owner] == "band" && x >= left && x <= right
                    })
                    .map(|(index, _)| index)
                    .collect();
                assert!(expected.len() > 1);
                assert_eq!(region["source_triangles"], json!(expected));
                let area: f64 = expected
                    .iter()
                    .map(|&i| {
                        assert!(assigned.insert(i));
                        assert_eq!(patches[i]["column"], column);
                        patches[i]["reference_area_m2"].as_f64().unwrap()
                    })
                    .sum();
                assert!((region["reference_area_m2"].as_f64().unwrap() - area).abs() < 1e-14);
                assert!((region["reference_mass_kg"].as_f64().unwrap() - 0.1 * area).abs() < 1e-14);
                assert!((region["pressure_pa"].as_f64().unwrap() - pressure).abs() < 1e-8);
                assert!((region["thickness_m"].as_f64().unwrap() - thickness).abs() < 1e-12);
                let final_layer = &heat["model"]["columns"][column]["layers"][0];
                assert_eq!(final_layer["sha256"], region["conditioned_material_sha256"]);
                assert!(
                    (final_layer["normalized"]["properties"]["thermal_resistance"]["value"]
                        .as_f64()
                        .unwrap()
                        - resistance)
                        .abs()
                        < 1e-12
                );
            }
            assert_eq!(compression["final_regions"].as_object().unwrap().len(), 2);
            for remainder in compression["remainders"].as_object().unwrap().values() {
                let column = remainder["column"].as_u64().unwrap() as usize;
                assert_eq!(remainder["material_sha256"], lock);
                assert!(source["column_regions"][column].is_null());
                assert_eq!(source["columns"][column], original);
                assert_eq!(heat["model"]["columns"][column]["layers"][0], original);
                let mut area = 0.0;
                for index in remainder["source_triangles"].as_array().unwrap() {
                    let index = index.as_u64().unwrap() as usize;
                    assert!(assigned.insert(index));
                    assert_eq!(patches[index]["column"], column);
                    area += patches[index]["reference_area_m2"].as_f64().unwrap();
                }
                assert!((remainder["reference_area_m2"].as_f64().unwrap() - area).abs() < 1e-14);
                assert!(
                    (remainder["reference_mass_kg"].as_f64().unwrap() - 0.1 * area).abs() < 1e-14
                );
            }
            assert_eq!(assigned.len(), patches.len());
            let remainder = &compression["remainders"]["band"];
            let band_area = width * 20.0e-6;
            assert!(remainder["reference_area_m2"].as_f64().unwrap() > 0.3 * band_area);
            let band_mass = compression["final_regions"]
                .as_object()
                .unwrap()
                .values()
                .map(|region| region["reference_mass_kg"].as_f64().unwrap())
                .sum::<f64>()
                + remainder["reference_mass_kg"].as_f64().unwrap();
            assert!((band_mass - 0.1 * band_area).abs() < 1e-12);

            // Integrate the known straight branch independently: work per area is
            // average pressure × lost thickness. Only selected CURRENT triangle area counts.
            let mut total_work = 0.0;
            for (interval, update) in compression["updates"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                let sample = update["sample_index"].as_u64().unwrap() as usize;
                let positions: Vec<ftx_core::Vec3> = serde_json::from_value(
                    motion["result"]["samples"][sample]["positions_m"].clone(),
                )
                .unwrap();
                for (name, work_per_area) in [
                    ("pressure-zone", [0.625, 1.875][interval]),
                    ("clearance-zone", [0.1, 0.525][interval]),
                ] {
                    let state = &update["regions"][name];
                    let initial = &compression["initial_regions"][name];
                    assert_eq!(state["reference_mass_kg"], initial["reference_mass_kg"]);
                    assert_eq!(
                        state["control"],
                        heat["request"]["prescribed_compression"]["regions"][name]["binding"]["controls"]
                            [interval]
                    );
                    let area: f64 = initial["source_triangles"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|index| {
                            let index = index.as_u64().unwrap() as usize;
                            let vertices: [usize; 3] =
                                serde_json::from_value(patches[index]["vertices"].clone()).unwrap();
                            let [a, b, c] = vertices.map(|i| positions[i]);
                            0.5 * (b - a).cross(c - a).norm()
                        })
                        .sum();
                    assert!((state["work_area_m2"].as_f64().unwrap() - area).abs() < 1e-14);
                    let expected_work = work_per_area * area;
                    assert!(
                        (state["normal_work_j"].as_f64().unwrap() - expected_work).abs() < 1e-11
                    );
                    total_work += expected_work;
                }
            }
            assert!(
                (compression["cumulative_normal_work_j"].as_f64().unwrap() - total_work).abs()
                    < 1e-11
            );
            assert!(total_work > 0.0);
            assert!(heat["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
            let fields = if coverage {
                assert!(heat["final_field"]["covered_area_m2"].as_f64().unwrap() > 0.0);
                assert!(
                    heat["checkpoint"]["frame"]["projection"]["layout"]["regions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|region| region["layers"].as_array().unwrap().len() == 2)
                );
                assert!(
                    (heat["physical_stored_change_j"].as_f64().unwrap()
                        - heat["net_boundary_energy_j"].as_f64().unwrap())
                    .abs()
                        < 1e-8
                );
                vec![
                    &heat["checkpoint"]["temperature_c"],
                    &heat["checkpoint"]["exposed_temperature_c"],
                ]
            } else {
                let outer_mean = |state: &Value| {
                    let values = state["source_triangles"].as_array().unwrap();
                    values
                        .iter()
                        .map(|index| {
                            let i = index.as_u64().unwrap() as usize;
                            heat["final"]["temperature_c"][i][1].as_f64().unwrap()
                        })
                        .sum::<f64>()
                        / values.len() as f64
                };
                let pressure_temperature =
                    outer_mean(&compression["final_regions"]["pressure-zone"]);
                let clearance_temperature =
                    outer_mean(&compression["final_regions"]["clearance-zone"]);
                let original_temperature = outer_mean(remainder);
                assert!((pressure_temperature - clearance_temperature).abs() > 1e-9);
                assert!((clearance_temperature - original_temperature).abs() > 1e-9);
                vec![&heat["final"]["temperature_c"]]
            };
            let minimum = fields
                .into_iter()
                .flat_map(|field| field.as_array().unwrap())
                .flat_map(|row| row.as_array().unwrap())
                .map(|value| value.as_f64().unwrap())
                .min_by(f64::total_cmp)
                .unwrap();
            assert!(minimum < 20.0);
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "qualified")["readings"][metric]["value"],
                minimum
            );
            let unmatched =
                &keyed(&report["simulations"], "unmatched-source")["evaluation"]["result"];
            assert_eq!(unmatched["motion"]["status"], "available");
            assert_eq!(unmatched["motion"]["result"][consumer]["status"], "refused");
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "unmatched-source")["eligible"],
                false
            );

            // Rehashing a forged region/source assignment cannot qualify the thermal decision.
            let forged = request.evaluate_with(&source_pattern, &report["scenario"], |key, _| {
                let mut result = keyed(&report["simulations"], key)["evaluation"]["result"].clone();
                if key == "qualified" {
                    let compression = &mut result["motion"]["result"][consumer]["result"]["prescribed_compression"];
                    let column = compression["final_regions"]["pressure-zone"]["column"].as_u64().unwrap() as usize;
                    let source = &mut compression["source_model"];
                    source["column_regions"][column] = json!("clearance-zone");
                    source.as_object_mut().unwrap().remove("sha256");
                    source["sha256"] = json!(sha256_hex(&serde_json::to_vec(source).unwrap()));
                }
                Ok(result)
            }).unwrap();
            let forged = serde_json::to_value(forged).unwrap();
            assert_eq!(forged["comparison"]["frontier"], json!([]));
            // Matrix cases omit the shared manufacturing report. Retain the single
            // report's exact result so every case still checks unchanged manufacturing.
            let mut shared = shared_manufacturing.borrow_mut();
            if let Some(manufacturing) = report.get("manufacturing") {
                let expected = shared.get_or_insert_with(|| manufacturing.clone());
                assert_eq!(&*expected, manufacturing);
            }
            assert_eq!(
                &forged["manufacturing"],
                shared.as_ref().expect("single report precedes named cases")
            );
        },
    );
    if !coverage {
        let bytes = model_bytes_with_rig(true);
        let digest = sha256_hex(&bytes);
        let model = ftx_wasm::fold::load_body(&bytes).unwrap();
        let body = json!({"schema":"ftx-scenario-body/1",
            "accepted_body_fit":receipt(&digest),"arm_abduction_deg":35.0});
        for (fault, selector) in [
            ("overlap", rectangle(0.0, 0.3 * width)),
            ("empty", rectangle(width + 10.0, width + 20.0)),
        ] {
            let mut invalid = single.clone();
            invalid["motion"][consumer]["prescribed_compression"]["regions"]["clearance-zone"]["selector"] =
                selector;
            let report: Value = serde_json::from_str(
                &ftx_wasm::materials::scenario::on_model(
                    &model,
                    &digest,
                    &pattern,
                    &study.to_string(),
                    &invalid.to_string(),
                    &body.to_string(),
                    |_| {},
                )
                .unwrap(),
            )
            .unwrap();
            let outcome = &keyed(&report["simulations"], "qualified")["evaluation"]["result"]["motion"]
                ["result"][consumer];
            assert_eq!(outcome["status"], "refused", "{fault}: {outcome}");
            assert_eq!(
                report["comparison"]["frontier"],
                json!([]),
                "{fault}: {report}"
            );
            for row in report["manufacturing"]["alternatives"].as_array().unwrap() {
                assert_eq!(row["cutting"]["status"], "available", "{fault}: {row}");
            }
        }
    }
}

fn prescribed_compression_workflow(
    cyclic: bool,
    controlled: bool,
    convection: bool,
    coverage: bool,
) {
    compression_exterior_workflow(cyclic, controlled, convection, coverage, false);
}

fn compression_exterior_workflow(
    cyclic: bool,
    controlled: bool,
    convection: bool,
    coverage: bool,
    radiation: bool,
) {
    let (mut pattern, mut study, mut single) = inputs();
    let consumer = if coverage {
        "transient_coverage"
    } else {
        "transient_surface"
    };
    let metric = if coverage {
        "transient_coverage_final_min_temperature_c"
    } else {
        "transient_surface_final_min_temperature_c"
    };
    if coverage {
        // Two separate sewn rings share one material, but only the inner ring is compressed.
        // Their physical layer identities and temperatures remain independent throughout motion.
        let mut source: Value = serde_json::from_str(&pattern).unwrap();
        let mut outer = source["pieces"][0].clone();
        let width = std::f64::consts::TAU * 210.0;
        outer["id"] = json!("outer");
        outer["vertices"]["b"][0] = json!(width);
        outer["vertices"]["c"][0] = json!(width);
        outer["placement"]["radius_mm"] = json!(210.0);
        outer["placement"]["x0"] = json!(width / 2.0);
        source["pieces"].as_array_mut().unwrap().push(outer);
        source["seams"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"outer-join","a":"outer/right","b":"outer/left"}));
        pattern = source.to_string();
    }
    let mut preparation: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/materials/synthetic-compression.json"
    ))
    .unwrap();
    preparation["pressure_pa"] = json!(0.0);
    if radiation {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/materials/synthetic-exterior-exchange.json"
        ))
        .unwrap();
        let mut optical = fixture["layers"][0]["record"]["properties"]["emissivity"].clone();
        optical["conditions"]["specimen"] = preparation["specimen"].clone();
        optical["conditions"]["conditioning"] = preparation["conditioning"].clone();
        preparation["material"]["properties"]["emissivity"] = optical;
        let mut invariant = preparation["invariants"]["specific_heat"].clone();
        invariant["conditions"] =
            preparation["material"]["properties"]["emissivity"]["conditions"].clone();
        invariant["conditions"]["loading_branch"] = preparation["loading_branch"].clone();
        invariant["method"] = json!(
            "Independent synthetic pressure-invariant total hemispherical emissivity; no measured textile claim"
        );
        preparation["invariants"]["emissivity"] = invariant;
    }
    if cyclic {
        // These synthetic reference observations explicitly apply to both acquired branches.
        // Branch-specific source observations cannot be transferred by renaming the branch.
        for property in preparation["material"]["properties"]
            .as_object_mut()
            .unwrap()
            .values_mut()
        {
            property["conditions"]
                .as_object_mut()
                .unwrap()
                .remove("loading_branch");
        }
    }
    let material = json!({"id":preparation["material"]["id"],"allow_estimates":true,
        "record":preparation["material"]});
    let selection: Selection = serde_json::from_value(material.clone()).unwrap();
    let lock = Catalog::builtin()
        .unwrap()
        .resolve(&selection)
        .unwrap()
        .sha256()
        .to_owned();
    let mut changed_source = material.clone();
    changed_source["record"]["sources"]["synthetic"]["note"] = json!(
        "Different synthetic acquisition; the first source's pressure table cannot qualify it"
    );
    study["variants"] = json!([
        {"key":"qualified","changes":{"schema":"ftx-material-bindings/1","default":material}},
        {"key":"unmatched-source","changes":{"schema":"ftx-material-bindings/1","default":changed_source}}]);
    study["comparison"] = json!({"basis":"nominal","required_consumers":[consumer],
        "objectives":[{"metric":metric,"direction":"minimize"}]});
    let pressures = if cyclic {
        vec![500.0, 250.0, 0.0, 250.0]
    } else {
        vec![250.0, 500.0]
    };
    let intervals = pressures.len();
    // Binary-exact interval boundaries keep the four-leg sampling budget independent of
    // decimal subtraction rounding; this does not relax the mechanical or thermal solve.
    let interval_s = if cyclic { 1.0 / 2048.0 } else { 0.0005 };
    single["motion"]["keyframes"] = json!(
        (1..=intervals)
            .map(|index| json!({"time_s":index as f64 * interval_s,"arm_abduction_deg":35.0}))
            .collect::<Vec<_>>()
    );
    single["motion"]["source_pose_sampling"] =
        json!({"max_step_s":interval_s / 2.0,"max_segments":2 * intervals});
    let heat = &mut single["motion"]["transient_surface"];
    heat.as_object_mut().unwrap().remove("surface_water");
    heat["cells_per_layer"] = json!(2);
    heat["initial_instance_temperature_profiles_c"] = json!({"band":[20.0,20.0]});
    heat["boundaries"] = json!(vec![
        json!({"inside_c":20.0,"outside_c":20.0,"inside_resistance_m2_k_w":1.0,"outside_resistance_m2_k_w":1.0});
        intervals
    ]);
    heat["prescribed_compression"] = json!({"schema":"ftx-motion-surface-compression/1",
        "thermal_evidence":"Synthetic dry sheet at 20–25 C over 0.002 s, fixed reservoir films and acquired pressures 0–500 Pa; normal work remains separate from heat.",
        "bindings":{"band":{"material_sha256":lock,"preparation":preparation,
            "direction":"loading","pressure_pa":pressures}}});
    if cyclic {
        let compression = &mut heat["prescribed_compression"];
        compression["schema"] = json!("ftx-motion-surface-compression/2");
        compression["bindings"]["band"]["branch_changes"] = json!([
            null,
            compression_branch_change(&preparation, true),
            null,
            compression_branch_change(&preparation, false)
        ]);
    }
    if controlled {
        let compression = &mut heat["prescribed_compression"];
        compression["schema"] = json!("ftx-motion-surface-compression/3");
        let binding = &mut compression["bindings"]["band"];
        binding.as_object_mut().unwrap().remove("pressure_pa");
        binding["controls"] = json!([
            {"kind":"gap","gap_m":0.015},
            {"kind":"pressure","pressure_pa":500.0}
        ]);
    }
    if convection {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/materials/synthetic-exterior-exchange.json"
        ))
        .unwrap();
        let mut exterior = fixture["exterior_exchange"].clone();
        if !radiation {
            exterior.as_object_mut().unwrap().remove("radiation");
        }
        exterior["air_c"] = json!(5.0);
        exterior["convection_conditions"] = json!(
            "Synthetic prescribed coefficient over the entire declared motion and pressure domain; no wind correlation or empirical claim"
        );
        heat["exterior_exchange"] = json!(vec![exterior; intervals]);
        for film in heat["boundaries"].as_array_mut().unwrap() {
            film["outside_c"] = json!(5.0);
            film["outside_resistance_m2_k_w"] = json!(0.0);
        }
        heat["prescribed_compression"]["thermal_evidence"] = json!(
            "Synthetic constant dry coefficients over 0–40 C and 0–500 Pa; independently prescribed convection, reference storage retained and normal work excluded from heat"
        );
    }
    if coverage {
        use ftx_drape::study::fitted::{BodyRequest, FittedBody};

        let bytes = model_bytes_with_rig(true);
        let digest = sha256_hex(&bytes);
        let model =
            ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
                .unwrap();
        let body_input = json!({"schema":"ftx-scenario-body/1",
            "accepted_body_fit":receipt(&digest),"arm_abduction_deg":35.0});
        let selected =
            FittedBody::prepare(&model, &digest, &BodyRequest::read(&body_input).unwrap()).unwrap();
        let body = selected.body();
        // Keep a real partial body domain so the checkpoint must retain both covered and
        // exposed material. Selecting half by coordinates is independent of mesh index ordering.
        let body_ids: Vec<_> = body
            .collision
            .1
            .iter()
            .enumerate()
            .filter(|(_, face)| {
                face.iter()
                    .map(|&index| body.collision.0[index].x)
                    .sum::<f64>()
                    > 0.0
            })
            .map(|(index, _)| index)
            .collect();
        assert!(!body_ids.is_empty());
        let sheet = single["motion"]
            .as_object_mut()
            .unwrap()
            .remove("transient_surface")
            .unwrap();
        let mut settings = json!({"max_distance_m":0.15,"min_normal_cosine":0.9,
            "separation_tolerance_m":0.00001,"cells_per_layer":2,
            "interfaces":[{"inner":"lining","outer":"shell","resistance_m2_k_w":0.1,
                "basis":"Explicit synthetic interlayer film; no inferred air-gap law"}]});
        if !cyclic {
            // Exercise the optional face-gap source receipt as well as the fixed interface.
            // This deliberately broad synthetic domain is not a convection-onset estimate.
            settings["interfaces"][0]["stagnant_gap"] = json!({
                "conductivity_w_m_k":0.025,
                "source":{"reference":"test:synthetic-coverage-gas","accessed_on":"2026-11-13",
                    "note":"Invented arithmetic fixture; no measured atmosphere or garment claim"},
                "conditions":"Synthetic constant gas; conduction-only software replay",
                "gap_range_m":[0.001,0.15],"relative_tolerance":1e-4,
                "allow_conduction_only_approximation":true});
        }
        single["coverage"]["body_triangle_ids"] = json!(body_ids);
        single["coverage"]["instance_layers"] = json!({"band":"lining","outer":"shell"});
        single["coverage"]["settings"] = settings.clone();
        // This is a whole-trajectory budget. The four-interval cyclic path performs twice
        // the accepted geometry/remap steps of the two-interval pressure/clearance paths.
        // Keep the same explicit allowance per interval without changing production limits.
        single["motion"]["transient_coverage"] = json!({
            "schema":"ftx-motion-coverage-heat/1","body_triangle_ids":body_ids,
            "instance_layers":{"band":"lining","outer":"shell"},"settings":settings,
            "initial_temperature_c":20.0,
            "initial_instance_temperature_profiles_c":{"band":[20.0,20.0],"outer":[20.0,20.0]},
            "boundaries":sheet["boundaries"],"exposed_boundaries":vec![Value::Null;intervals],
            "max_step_s":0.00025,"max_cell_steps":1000000,"max_geometry_operations":1_000_000 * intervals,
            "prescribed_compression":sheet["prescribed_compression"]});
        if convection {
            let coverage = &mut single["motion"]["transient_coverage"];
            let mut covered = Vec::new();
            let mut exposed = Vec::new();
            let mut bare = Vec::new();
            let mut exposed_films = Vec::new();
            for index in 0..intervals {
                let environment = &sheet["exterior_exchange"][index];
                if index % 2 == 0 {
                    covered.push(environment.clone());
                    exposed.push(Value::Null);
                    bare.push(json!({"inside_c":20.0,"outside_c":15.0,
                        "inside_resistance_m2_k_w":0.5,"outside_resistance_m2_k_w":1.0}));
                    exposed_films.push(json!({"inside_c":20.0,"outside_c":15.0,
                        "inside_resistance_m2_k_w":1.0,"outside_resistance_m2_k_w":1.0}));
                } else {
                    // Covered convection stops while independent exposed convection starts.
                    // Both film paths, bare body and the retained earlier exterior energy
                    // must survive; no final-interval subtotal can represent the full run.
                    covered.push(Value::Null);
                    exposed.push(environment.clone());
                    bare.push(Value::Null);
                    coverage["boundaries"][index]["outside_c"] = json!(8.0);
                    coverage["boundaries"][index]["outside_resistance_m2_k_w"] = json!(0.5);
                    exposed_films.push(json!({"inside_c":20.0,"outside_c":5.0,
                        "inside_resistance_m2_k_w":1.0,"outside_resistance_m2_k_w":0.0}));
                }
            }
            coverage["exterior_exchange"] = json!(covered);
            coverage["bare_boundaries"] = json!(bare);
            coverage["exposed_exterior_exchange"] = json!(exposed);
            coverage["exposed_boundaries"] = json!(exposed_films);
        }
    }
    let request: ftx_export::material_study::Request =
        serde_json::from_value(study.clone()).unwrap();
    let source_pattern = ftx_pattern::Pattern::from_json(&pattern).unwrap();
    replay(
        &pattern,
        &study,
        single,
        if radiation && coverage {
            "FTX_COMPRESSION_RADIATION_COVERAGE_REPLAY"
        } else if radiation {
            "FTX_COMPRESSION_RADIATION_MOTION_REPLAY"
        } else if coverage {
            if convection && controlled {
                "FTX_CLEARANCE_CONVECTION_COVERAGE_REPLAY"
            } else if convection {
                "FTX_CYCLIC_CONVECTION_COVERAGE_REPLAY"
            } else if controlled {
                "FTX_CLEARANCE_COVERAGE_REPLAY"
            } else if cyclic {
                "FTX_CYCLIC_COMPRESSION_COVERAGE_REPLAY"
            } else {
                "FTX_COMPRESSION_COVERAGE_REPLAY"
            }
        } else if controlled {
            "FTX_CLEARANCE_CONVECTION_MOTION_REPLAY"
        } else if convection {
            "FTX_COMPRESSION_CONVECTION_MOTION_REPLAY"
        } else if cyclic {
            "FTX_CYCLIC_COMPRESSION_MOTION_REPLAY"
        } else {
            "FTX_COMPRESSION_MOTION_REPLAY"
        },
        |report| {
            let result = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let motion = &result["motion"];
            assert_eq!(motion["status"], "available", "{motion}");
            assert_eq!(
                motion["result"]["source_pose_sampling"]["generated_segments"],
                2 * intervals
            );
            let outcome = &motion["result"][consumer];
            assert_eq!(outcome["status"], "available", "{outcome}");
            let heat = &outcome["result"];
            let compression = &heat["prescribed_compression"];
            assert_eq!(
                compression["schema"],
                if controlled {
                    "ftx-motion-surface-compression-result/3"
                } else if cyclic {
                    "ftx-motion-surface-compression-result/2"
                } else {
                    "ftx-motion-surface-compression-result/1"
                }
            );
            assert_eq!(compression["updates"].as_array().unwrap().len(), intervals);
            assert_eq!(
                heat["initial_condition"]["schema"],
                if coverage {
                    "ftx-motion-coverage-initial-condition/2"
                } else {
                    "ftx-motion-surface-initial-condition/2"
                }
            );
            assert_eq!(
                heat["initial_condition"]["model_sha256"],
                compression["initial_model"]["sha256"]
            );
            let initial = &compression["initial_instances"]["band"];
            let final_state = &compression["final_instances"]["band"];
            assert_eq!(initial["material_sha256"], lock);
            assert_eq!(final_state["material_sha256"], lock);
            assert_eq!(initial["pressure_pa"], 0.0);
            assert_eq!(
                final_state["pressure_pa"],
                if cyclic { 250.0 } else { 500.0 }
            );
            assert_eq!(initial["thickness_m"], 0.02);
            assert_eq!(
                final_state["thickness_m"],
                if cyclic { 0.015 } else { 0.01 }
            );
            assert_eq!(
                initial["reference_mass_kg"],
                final_state["reference_mass_kg"]
            );
            assert!(initial["reference_mass_kg"].as_f64().unwrap() > 0.0);
            assert_ne!(
                initial["conditioned_material_sha256"],
                final_state["conditioned_material_sha256"]
            );
            assert_eq!(compression["final_model_sha256"], heat["model"]["sha256"]);
            assert!(compression["cumulative_normal_work_j"].as_f64().unwrap() > 0.0);
            assert_eq!(compression["normal_work_to_heat_j"], 0.0);
            if cyclic {
                let updates = compression["updates"].as_array().unwrap();
                for (index, sign) in [1.0, -1.0, -1.0, 1.0].into_iter().enumerate() {
                    let state = &updates[index]["instances"]["band"];
                    assert!(sign * state["normal_work_j"].as_f64().unwrap() > 0.0);
                    assert_eq!(state["reference_mass_kg"], initial["reference_mass_kg"]);
                    if index == 1 || index == 3 {
                        let join = &state["branch_change"];
                        assert_eq!(join["entry_compression"]["external_work_j"], 0.0);
                        assert_eq!(
                            join["entry_compression"]["pressure_pa"],
                            updates[index - 1]["instances"]["band"]["pressure_pa"]
                        );
                        assert_eq!(
                            join["change"],
                            heat["request"]["prescribed_compression"]["bindings"]["band"]["branch_changes"]
                                [index]
                        );
                    } else {
                        assert!(state.get("branch_change").is_none());
                    }
                }
                assert_eq!(updates[1]["instances"]["band"]["thickness_m"], 0.012);
                assert_eq!(updates[2]["instances"]["band"]["thickness_m"], 0.02);
            }
            if convection {
                let radiative = heat["exterior_exchange"]["radiative_energy_j"]
                    .as_f64()
                    .unwrap();
                if radiation {
                    assert!(radiative > 0.0);
                } else {
                    assert_eq!(radiative, 0.0);
                }
                let convective = heat["exterior_exchange"]["convective_energy_j"]
                    .as_f64()
                    .unwrap();
                if coverage {
                    let paths = heat["outside_energy_paths"].as_object().unwrap();
                    let total: f64 = paths.values().map(|value| value.as_f64().unwrap()).sum();
                    assert!((heat["outside_energy_j"].as_f64().unwrap() - total).abs() < 1e-10);
                    assert!((heat["outside_energy_j"].as_f64().unwrap() - convective).abs() > 1e-8);
                    for field in [
                        "covered_film_j",
                        "exposed_film_j",
                        "bare_j",
                        "exposed_convection_j",
                    ] {
                        assert!(paths[field].as_f64().unwrap() > 0.0, "{field}: {paths:?}");
                    }
                    assert_eq!(
                        heat["outside_energy_paths"]["covered_convection_j"],
                        convective
                    );
                    assert_eq!(
                        heat["outside_energy_paths"]["bare_j"],
                        heat["bare_energy_j"]
                    );
                    if radiation {
                        assert_eq!(paths["covered_radiative_j"], radiative);
                        assert_eq!(
                            paths["exposed_radiative_j"],
                            heat["exposed_exterior_exchange"]["radiative_energy_j"]
                        );
                        assert!(paths["exposed_radiative_j"].as_f64().unwrap() > 0.0);
                        assert_eq!(
                            heat["final_field"]["outside_power_paths"]["covered_radiative_w"],
                            0.0
                        );
                    } else {
                        assert_eq!(heat["exposed_exterior_exchange"]["radiative_energy_j"], 0.0);
                        assert!(!paths.contains_key("covered_radiative_j"));
                        assert!(!paths.contains_key("exposed_radiative_j"));
                    }
                    assert!(heat["final_field"]["exterior_exchange"].is_null());
                    assert_eq!(
                        heat["final_field"]["outside_power_paths"]["covered_convection_w"],
                        0.0
                    );
                } else {
                    assert!(
                        (heat["outside_energy_j"].as_f64().unwrap() - convective - radiative).abs()
                            < 1e-10
                    );
                }
                assert!(convective.abs() > 1e-10);
                for sample in heat["trace"].as_array().unwrap() {
                    let interval = sample["interval_index"].as_u64().unwrap();
                    let exterior = if !coverage || interval % 2 == 0 {
                        &sample["exterior_exchange"]
                    } else {
                        assert!(sample["exterior_exchange"].is_null());
                        &sample["exposed_exterior_exchange"]
                    };
                    if radiation {
                        assert!(exterior["radiative_heat_w"].as_f64().unwrap() > 0.0);
                    } else {
                        assert_eq!(exterior["radiative_heat_w"], 0.0);
                    }
                    assert!(sample["prescribed_compression"].is_object());
                }
            }
            assert!(heat["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
            let state_fields = if coverage {
                let frame = &heat["checkpoint"]["frame"];
                assert_eq!(heat["model"], frame["source"]);
                assert_eq!(
                    frame["projection"]["gap_interfaces"]
                        .as_array()
                        .is_some_and(|gaps| !gaps.is_empty()),
                    !cyclic
                );
                assert!(heat["final_field"]["covered_area_m2"].as_f64().unwrap() > 0.0);
                assert!(
                    frame["projection"]["layout"]["regions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|region| region["layers"].as_array().unwrap().len() == 2)
                );
                assert!(
                    heat["checkpoint"]["exposed_temperature_c"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|row| !row.as_array().unwrap().is_empty())
                );
                assert!(
                    (heat["physical_stored_change_j"].as_f64().unwrap()
                        - heat["net_boundary_energy_j"].as_f64().unwrap())
                    .abs()
                        < 1e-8
                );
                vec![
                    &heat["checkpoint"]["temperature_c"],
                    &heat["checkpoint"]["exposed_temperature_c"],
                ]
            } else {
                vec![&heat["final"]["temperature_c"]]
            };
            let temperatures: Vec<_> = state_fields
                .into_iter()
                .flat_map(|field| field.as_array().unwrap())
                .flat_map(|row| row.as_array().unwrap())
                .map(|value| value.as_f64().unwrap())
                .collect();
            let minimum = temperatures.iter().copied().min_by(f64::total_cmp).unwrap();
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "qualified")["readings"][metric]["value"],
                minimum
            );
            if heat["request"]["boundaries"][0]["outside_c"] == 20.0 {
                assert!(
                    temperatures
                        .iter()
                        .all(|value| (*value - 20.0).abs() < 1e-10),
                    "prescribed normal work must not become unexplained heat"
                );
            }
            let unmatched =
                &keyed(&report["simulations"], "unmatched-source")["evaluation"]["result"];
            assert_eq!(unmatched["motion"]["status"], "available");
            assert_eq!(unmatched["motion"]["result"][consumer]["status"], "refused");
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "unmatched-source")["eligible"],
                false
            );
            // Replay the producer's retained outcomes through the decision boundary. A
            // corrupted pressure/source/storage receipt cannot qualify the thermal objective,
            // while the same independently useful manufacturing result stays available.
            let mut original_manufacturing = None;
            let mut faults = vec![
                "unchanged",
                "missing",
                "pressure",
                "mass",
                "source",
                "work-heat",
            ];
            if cyclic {
                faults.extend(["branch-source", "branch-entry", "missing-branch", "schema"]);
            }
            if convection {
                faults.extend(["environment", "convection-ledger"]);
                if coverage {
                    faults.extend([
                        "missing-path-ledger",
                        "bare-as-convection",
                        "inactive-path",
                        "path-total",
                        "final-covered-power",
                        "final-exposed-power",
                        "exposed-radiation",
                    ]);
                }
            }
            if controlled {
                faults.push("control");
            }
            if radiation {
                faults.extend(["radiation-ledger", "radiation-face", "radiation-consent"]);
                if coverage {
                    faults.push("missing-radiation-path");
                }
            }
            if coverage {
                faults.extend([
                    "stale-checkpoint-source",
                    "stale-projection-source",
                    "covered-temperature",
                    "exposed-temperature",
                    "initial-source",
                ]);
            }
            for fault in faults {
                let replayed = request
                    .evaluate_with(&source_pattern, &report["scenario"], |key, _| {
                        let mut simulated =
                            keyed(&report["simulations"], key)["evaluation"]["result"].clone();
                        if key == "qualified" {
                            let heat =
                                &mut simulated["motion"]["result"][consumer]["result"];
                            let receipt = &mut heat["prescribed_compression"];
                            match fault {
                                "unchanged" => {}
                                "missing" => *receipt = Value::Null,
                                "pressure" => {
                                    receipt["updates"][0]["instances"]["band"]["pressure_pa"] =
                                        json!(249.0);
                                }
                                "mass" => {
                                    receipt["final_instances"]["band"]["reference_mass_kg"] =
                                        json!(initial["reference_mass_kg"].as_f64().unwrap() + 1.0);
                                }
                                "source" => {
                                    receipt["initial_instances"]["band"]["material_sha256"] =
                                        json!("0".repeat(64));
                                }
                                "work-heat" => receipt["normal_work_to_heat_j"] = json!(1.0),
                                "environment" => {
                                    heat["request"]["exterior_exchange"][0]["convection_w_m2_k"] = json!(30.0);
                                }
                                "convection-ledger" => {
                                    heat["exterior_exchange"]["convective_energy_j"] = json!(1000.0);
                                }
                                "radiation-ledger" => {
                                    heat["exterior_exchange"]["radiative_energy_j"] = json!(1000.0);
                                }
                                "radiation-face" => {
                                    heat["request"]["exterior_exchange"][0]["radiation"]["exposed_face"] = json!("unqualified-face");
                                }
                                "radiation-consent" => {
                                    heat["request"]["exterior_exchange"][0]["radiation"]["allow_opaque_gray_approximation"] = json!(false);
                                }
                                "missing-radiation-path" => {
                                    heat["trace"][0]["outside_energy_paths"].as_object_mut().unwrap()
                                        .remove("covered_radiative_j");
                                }
                                "missing-path-ledger" => {
                                    heat["trace"][0].as_object_mut().unwrap().remove("outside_energy_paths");
                                }
                                "bare-as-convection" => {
                                    let first = &mut heat["trace"][0];
                                    let bare = first["outside_energy_paths"]["bare_j"].as_f64().unwrap();
                                    let covered = first["outside_energy_paths"]["covered_convection_j"].as_f64().unwrap();
                                    first["outside_energy_paths"]["bare_j"] = json!(bare - 1.0);
                                    first["outside_energy_paths"]["covered_convection_j"] = json!(covered + 1.0);
                                    first["exterior_exchange"]["convective_energy_j"] = json!(covered + 1.0);
                                }
                                "inactive-path" => {
                                    let row = heat["trace"].as_array_mut().unwrap().iter_mut()
                                        .find(|row| row["interval_index"] == 1).unwrap();
                                    let paths = &mut row["outside_energy_paths"];
                                    paths["covered_film_j"] = json!(paths["covered_film_j"].as_f64().unwrap() - 1.0);
                                    paths["covered_convection_j"] = json!(paths["covered_convection_j"].as_f64().unwrap() + 1.0);
                                }
                                "path-total" => {
                                    heat["outside_energy_paths"]["bare_j"] = json!(1.0);
                                }
                                "final-covered-power" => {
                                    heat["final_field"]["outside_power_paths"]["covered_film_w"] = json!(1000.0);
                                }
                                "final-exposed-power" => {
                                    heat["final_field"]["outside_power_paths"]["exposed_convection_w"] = json!(1000.0);
                                }
                                "exposed-radiation" => {
                                    heat["final_field"]["exposed_exterior_exchange"]["radiative_heat_w"] = json!(1.0);
                                }
                                "control" => {
                                    heat["request"]["prescribed_compression"]["bindings"]["band"]["controls"][0]["gap_m"] = json!(0.014);
                                }
                                "branch-source" => {
                                    receipt["updates"][1]["instances"]["band"]["branch_change"]
                                        ["change"]["transitions"]["band"]["source"] = json!("absent");
                                }
                                "branch-entry" => {
                                    receipt["updates"][1]["instances"]["band"]["branch_change"]
                                        ["entry_compression"]["external_work_j"] = json!(1.0);
                                }
                                "missing-branch" => {
                                    receipt["updates"][1]["instances"]["band"]
                                        .as_object_mut().unwrap().remove("branch_change");
                                }
                                "schema" => {
                                    receipt["schema"] = json!("ftx-motion-surface-compression-result/1");
                                }
                                "stale-checkpoint-source" => {
                                    heat["checkpoint"]["frame"]["source"] =
                                        heat["prescribed_compression"]["initial_model"].clone();
                                }
                                "stale-projection-source" => {
                                    heat["checkpoint"]["frame"]["projection"]["input_sha256"] =
                                        json!("0".repeat(64));
                                }
                                "covered-temperature" | "exposed-temperature" => {
                                    let field = if fault == "covered-temperature" {
                                        "temperature_c"
                                    } else {
                                        "exposed_temperature_c"
                                    };
                                    for row in heat["checkpoint"][field].as_array_mut().unwrap() {
                                        for cell in row.as_array_mut().unwrap() {
                                            *cell = json!(cell.as_f64().unwrap() + 1.0);
                                        }
                                    }
                                    // Keep the range and checkpoint digest internally consistent:
                                    // admission must detect the changed material enthalpy itself.
                                    let range = ["temperature_c", "exposed_temperature_c"]
                                        .into_iter()
                                        .flat_map(|field| heat["checkpoint"][field].as_array().unwrap())
                                        .flat_map(|row| row.as_array().unwrap())
                                        .map(|cell| cell.as_f64().unwrap())
                                        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], value| {
                                            [lo.min(value), hi.max(value)]
                                        });
                                    heat["trace"].as_array_mut().unwrap().last_mut().unwrap()
                                        ["temperature_range_c"] = json!(range);
                                }
                                "initial-source" => {
                                    heat["initial_condition"]["model_sha256"] =
                                        heat["model"]["sha256"].clone();
                                }
                                _ => unreachable!(),
                            }
                            if coverage && fault != "unchanged" {
                                // A recomputed wrapper digest cannot bless stale source geometry
                                // or forged covered/exposed enthalpy.
                                let checkpoint = &mut heat["checkpoint"];
                                checkpoint.as_object_mut().unwrap().remove("sha256");
                                checkpoint["sha256"] =
                                    json!(sha256_hex(&serde_json::to_vec(checkpoint).unwrap()));
                            }
                        }
                        Ok(simulated)
                    })
                    .unwrap();
                let replayed = serde_json::to_value(replayed).unwrap();
                let decision = keyed(&replayed["comparison"]["alternatives"], "qualified");
                assert_eq!(
                    decision["eligible"],
                    fault == "unchanged",
                    "{fault}: {decision}"
                );
                assert_eq!(
                    decision["readings"][metric].is_object(),
                    fault == "unchanged",
                    "{fault}: {decision}"
                );
                assert_eq!(
                    replayed["comparison"]["frontier"],
                    if fault == "unchanged" {
                        json!(["qualified"])
                    } else {
                        json!([])
                    }
                );
                for row in replayed["manufacturing"]["alternatives"]
                    .as_array()
                    .unwrap()
                {
                    assert_eq!(row["cutting"]["status"], "available", "{fault}: {row}");
                }
                let original =
                    original_manufacturing.get_or_insert_with(|| replayed["manufacturing"].clone());
                assert_eq!(&replayed["manufacturing"], original, "{fault}");
            }
        },
    );
}

fn compression_branch_change(original: &Value, unloading: bool) -> Value {
    let mut preparation = original.clone();
    let (from, to, direction, pressure, thickness) = if unloading {
        ("loading", "unloading-after-500", "unloading", 500.0, 0.01)
    } else {
        ("unloading-after-500", "loading", "loading", 0.0, 0.02)
    };
    preparation["pressure_pa"] = json!(pressure);
    preparation["loading_branch"] = json!(to);
    if unloading {
        // An independently declared synthetic unloading path retains 12 mm at 250 Pa,
        // whereas the original loading branch has 15 mm there. Its closed loop is 0.75 J/m².
        let mut middle = preparation["samples"][0].clone();
        middle["pressure_pa"] = json!(250.0);
        middle["properties"]["thickness"]["value"] = json!(12.0);
        middle["properties"]["thickness"]
            .as_object_mut()
            .unwrap()
            .remove("bounds");
        middle["properties"]["thermal_resistance"]["value"] = json!(0.3);
        for property in middle["properties"].as_object_mut().unwrap().values_mut() {
            property["conditions"]["pressure_pa"] = json!("250");
        }
        preparation["samples"]
            .as_array_mut()
            .unwrap()
            .insert(1, middle);
    }
    for sample in preparation["samples"].as_array_mut().unwrap() {
        for property in sample["properties"].as_object_mut().unwrap().values_mut() {
            property["conditions"]["loading_branch"] = json!(to);
        }
    }
    for invariant in preparation["invariants"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        invariant["conditions"]["loading_branch"] = json!(to);
    }
    json!({"entry":{"schema":"ftx-compression-stack/1","gap_m":thickness,
        "reference_area_m2":1.0,"direction":direction,"allow_estimates":true,
        "layers":[{"id":"band","preparation":preparation}]},
        "transitions":{"band":{"source":"synthetic","evidence":"estimate",
            "method":"Explicit invented loading/unloading/reloading links; no measured textile recovery",
            "conditions":{"specimen":original["specimen"],"conditioning":original["conditioning"],
                "from_loading_branch":from,"to_loading_branch":to,"pressure_pa":pressure.to_string()}}}})
}

fn keyed<'a>(rows: &'a Value, key: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing selected-body study row {key}"))
}

fn replay(
    pattern: &str,
    study: &Value,
    single: Value,
    capture_variable: &str,
    inspect: impl Fn(&Value),
) {
    use ftx_wasm::materials::scenario::on_model;

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
            .unwrap();
    let body = json!({"schema":"ftx-scenario-body/1", "accepted_body_fit":receipt(&digest),
        "arm_abduction_deg":35.0});
    let consumer = if single["motion"]["transient_coverage"].is_object()
        && !single["motion"]["transient_surface"].is_object()
    {
        "transient_coverage"
    } else {
        "transient_surface"
    };
    let mut warm = single.clone();
    warm["motion"][consumer]["boundaries"][0]["outside_c"] = json!(25.);
    if let Some(exteriors) = warm["motion"][consumer]["exterior_exchange"].as_array_mut() {
        exteriors[0]["air_c"] = json!(25.);
    }
    let matrix = json!({"schema":"ftx-drape-scenario-matrix/1", "max_evaluations":2 * study["variants"].as_array().unwrap().len(),
        "cases":[{"key":"equal-reservoirs","scenario":single},{"key":"warm-outside","scenario":warm}]});
    let dir = setup();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    std::fs::write(dir.join("pattern.json"), pattern).unwrap();
    save(&dir.join("study.json"), study);
    save(&dir.join("body-input.json"), &body);
    let capture = std::env::var_os(capture_variable).map(PathBuf::from);
    if let Some(capture) = &capture {
        std::fs::create_dir_all(capture).unwrap();
        std::fs::write(capture.join("model.ftxbody"), &bytes).unwrap();
        std::fs::write(capture.join("pattern.json"), pattern).unwrap();
        save(&capture.join("study.json"), study);
        save(&capture.join("body-input.json"), &body);
    }
    for (name, scenario) in [("single", single), ("matrix", matrix)] {
        let report: Value = serde_json::from_str(
            &on_model(
                &model,
                &digest,
                pattern,
                &study.to_string(),
                &scenario.to_string(),
                &body.to_string(),
                |_| {},
            )
            .unwrap(),
        )
        .unwrap();
        if let Some(capture) = &capture {
            save(&capture.join(format!("{name}-scenario.json")), &scenario);
            save(&capture.join(format!("{name}-report.json")), &report);
        }
        assert_eq!(
            report["comparison"]["frontier"],
            json!(["qualified"]),
            "{}; thermal outcomes: {:?}",
            report["comparison"],
            report["simulations"].as_array().map(|rows| rows
                .iter()
                .map(|row| {
                    let motion = &row["evaluation"]["result"]["motion"];
                    let thermal = &motion["result"][consumer];
                    json!({"key":row["key"],"evaluation_status":row["evaluation"]["status"],
                    "motion_status":motion["status"],"motion_refusal":motion["refusal"],
                    "thermal_status":thermal["status"],"thermal_refusal":thermal["refusal"]})
                })
                .collect::<Vec<_>>())
        );
        for row in report["manufacturing"]["alternatives"].as_array().unwrap() {
            assert_eq!(row["cutting"]["status"], "available");
        }
        if name == "single" {
            inspect(&report);
        } else {
            assert_eq!(
                report["comparison"]["case_order"],
                json!(["equal-reservoirs", "warm-outside"])
            );
            for case in report["cases"].as_array().unwrap() {
                assert_eq!(case["comparison"]["frontier"], json!(["qualified"]));
                inspect(case);
            }
        }
        save(&dir.join("scenario.json"), &scenario);
        for (binary, prefix) in [
            (
                env!("CARGO_BIN_EXE_ftx"),
                &["--json", "materials", "scenario-study"][..],
            ),
            (env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"][..]),
        ] {
            let output = Command::new(binary)
                .current_dir(&dir)
                .args(prefix)
                .args([
                    "pattern.json",
                    "study.json",
                    "scenario.json",
                    "body-input.json",
                    "model.ftxbody",
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let native: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(native.get("result").unwrap_or(&native), &report);
        }
    }
}

#[test]
fn source_selected_water_replays_native_portable_and_named_material_comparisons() {
    let (pattern, mut study, mut single) = inputs();
    let template = study["variants"][0].clone();
    let mut variants = Vec::new();
    let mut qualifications = Vec::new();
    for (key, resistance) in [("qualified", 8.), ("slower", 32.), ("unqualified", 16.)] {
        let mut variant = template.clone();
        variant["key"] = json!(key);
        let material = &mut variant["changes"]["default"];
        let id = format!(
            "synthetic-native-water-{}",
            if key == "unqualified" {
                "qualified"
            } else {
                key
            }
        );
        material["id"] = json!(id);
        material["record"]["id"] = json!(id);
        material["record"]["properties"]["vapor_resistance"]["value"] = json!(resistance);
        let selection: Selection = serde_json::from_value(material.clone()).unwrap();
        let selected = Catalog::builtin().unwrap().resolve(&selection).unwrap();
        if key != "unqualified" {
            let mut water = single["motion"]["transient_surface"]["surface_water"].clone();
            water["bindings"]["band"]["material_sha256"] = json!(selected.sha256());
            water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(1e-6);
            water["source"]["reference"] = json!(format!("test:native-water-qualification/{key}"));
            qualifications.push(water);
        }
        variants.push(variant);
    }
    study["variants"] = json!(variants);
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_evaporated_mass_kg","direction":"maximize"},
        {"metric":"transient_surface_final_min_temperature_c","direction":"minimize"}]);
    study["comparison"]["constraints"][0] =
        json!({"metric":"textile_water_remaining_mass_kg","minimum":0.});
    let heat = &mut single["motion"]["transient_surface"];
    heat.as_object_mut().unwrap().remove("surface_water");
    heat["surface_water_alternatives"] = json!(qualifications);
    replay(
        &pattern,
        &study,
        single,
        "FTX_WATER_ALTERNATIVES_REPLAY",
        |report| {
            assert_eq!(
                report["scenario"]["scenario"]["motion"]["transient_surface"]["surface_water_alternatives"],
                json!(qualifications)
            );
            let mut evaporation = Vec::new();
            let mut temperature = Vec::new();
            let mut trajectory = Vec::new();
            for (index, key) in ["qualified", "slower"].into_iter().enumerate() {
                let simulated = &keyed(&report["simulations"], key)["evaluation"]["result"];
                assert_eq!(simulated["motion"]["status"], "available");
                let motion = &simulated["motion"]["result"];
                let outcome = &motion["transient_surface"];
                assert_eq!(outcome["status"], "available", "{outcome}");
                let heat = &outcome["result"];
                let water = &heat["surface_water"];
                assert_eq!(water["request"], qualifications[index]);
                assert_eq!(
                    heat["request"]["surface_water_alternatives"],
                    json!(qualifications)
                );
                assert_eq!(heat["surface_water_selection"]["index"], index);
                assert_eq!(
                    heat["surface_water_selection"]["request_sha256"],
                    sha256_hex(&serde_json::to_vec(&qualifications[index]).unwrap())
                );
                assert_eq!(
                    simulated["drape"]["material"]["record_sha256"],
                    qualifications[index]["bindings"]["band"]["material_sha256"]
                );
                assert!(water["remaining_liquid_kg"].as_f64().unwrap() > 0.);
                evaporation.push(water["evaporated_liquid_kg"].as_f64().unwrap());
                temperature.push(heat["final"]["temperature_c"][0][0].as_f64().unwrap());
                trajectory.push(&motion["final_positions_sha256"]);
                let decision = keyed(&report["comparison"]["alternatives"], key);
                assert_eq!(decision["eligible"], true, "{decision}");
                assert_eq!(
                    decision["readings"]["textile_water_evaporated_mass_kg"]["value"],
                    water["evaporated_liquid_kg"]
                );
            }
            assert!(evaporation[0] > evaporation[1] && evaporation[1] > 0.);
            assert!(temperature[0] < temperature[1] && temperature[1] < 20.);
            assert_eq!(trajectory[0], trajectory[1]);
            let unmatched = &keyed(&report["simulations"], "unqualified")["evaluation"]["result"];
            assert_eq!(unmatched["surface"]["status"], "available");
            assert_eq!(unmatched["motion"]["status"], "available");
            assert_eq!(
                unmatched["motion"]["result"]["transient_surface"]["status"],
                "refused"
            );
            assert_eq!(
                &unmatched["motion"]["result"]["final_positions_sha256"],
                trajectory[0]
            );
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "unqualified")["eligible"],
                false
            );
        },
    );
}

#[test]
fn source_selected_coupled_water_replays_native_portable_and_named_material_comparisons() {
    use ftx_wasm::materials::scenario::on_model;

    let (pattern, mut study, mut single) = inputs();
    single["motion"]["keyframes"] = json!([
        {"time_s":0.0005,"arm_abduction_deg":35.},
        {"time_s":0.001,"arm_abduction_deg":35.}]);
    let heat = &mut single["motion"]["transient_surface"];
    heat["boundaries"] = json!([heat["boundaries"][0], heat["boundaries"][0]]);
    let mut water = heat
        .as_object_mut()
        .unwrap()
        .remove("surface_water")
        .unwrap();
    // Keep the existing outgoing-recoil fixture's physical histories and velocity schedules.
    // Only the material's Ret changes; this introduces no new large-impulse numerical regime.
    water["schema"] = json!("ftx-textile-surface-water/4");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.);
    water["maximum_liquid_loading_kg_m2"] = json!(0.2);
    water["outside_vapor_pressure_pa"] = json!([1000., 1000.]);
    water["qualification"] =
        json!("Synthetic invariant thermal/vapor laws over [-20,80] C and [0,0.2] kg/m2");
    water["supply"] = json!({"schema":"ftx-textile-liquid-supply/1",
        "bindings":{"band":{"rate_kg_m2_s":[100.,100.],"temperature_c":[20.,20.]}},
        "source":{"reference":"test:paired-native-supply","accessed_on":"2026-11-04",
            "note":"Artificial delivery shared by every material, no empirical claim"},
        "evidence":"estimate","allow_estimates":true,"method":"Synthetic prescribed supply"});
    water["drainage"] = json!({"schema":"ftx-textile-liquid-drainage/1",
        "bindings":{"band":{"rate_kg_m2_s":[1.,2.]}},
        "source":{"reference":"test:paired-native-drainage","accessed_on":"2026-11-04",
            "note":"Artificial removal shared by every material, no inferred runoff"},
        "evidence":"estimate","allow_estimates":true,"method":"Synthetic prescribed drainage",
        "qualification":"Stock-limited removal at the retained liquid temperature"});
    let template = study["variants"][0].clone();
    let mut variants = Vec::new();
    let mut waters = Vec::new();
    for (key, resistance) in [("qualified", 8.), ("slower", 32.), ("stale", 16.)] {
        let mut variant = template.clone();
        variant["key"] = json!(key);
        let material = &mut variant["changes"]["default"];
        let id = format!(
            "synthetic-native-paired-{}",
            if key == "stale" { "qualified" } else { key }
        );
        material["id"] = json!(id);
        material["record"]["id"] = json!(id);
        material["record"]["properties"]["vapor_resistance"]["value"] = json!(resistance);
        if key != "stale" {
            let selected: Selection = serde_json::from_value(material.clone()).unwrap();
            let selected = Catalog::builtin().unwrap().resolve(&selected).unwrap();
            let mut water = water.clone();
            water["bindings"]["band"]["material_sha256"] = json!(selected.sha256());
            water["source"]["reference"] = json!(format!("test:paired-native-thermal/{key}"));
            waters.push(water);
        }
        variants.push(variant);
    }
    study["variants"] = json!(variants);
    study["comparison"]["required_consumers"] = json!(["motion", "transient_surface"]);
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_evaporated_mass_kg","direction":"maximize"},
        {"metric":"transient_surface_final_min_temperature_c","direction":"minimize"}]);
    study["comparison"]["constraints"][0] =
        json!({"metric":"textile_water_remaining_mass_kg","minimum":0.});

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
            .unwrap();
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":receipt(&digest),
        "arm_abduction_deg":35.});
    let mut dry_study = study.clone();
    dry_study.as_object_mut().unwrap().remove("comparison");
    let baseline: Value = serde_json::from_str(
        &on_model(
            &model,
            &digest,
            &pattern,
            &dry_study.to_string(),
            &single.to_string(),
            &body.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    let dry_motion =
        &keyed(&baseline["simulations"], "qualified")["evaluation"]["result"]["motion"]["result"];
    let mut pairs = Vec::new();
    for (index, key) in ["qualified", "slower"].into_iter().enumerate() {
        let dry = &keyed(&baseline["simulations"], key)["evaluation"]["result"];
        assert_eq!(dry["motion"]["status"], "available");
        assert_eq!(
            dry["motion"]["result"]["final_positions_sha256"],
            dry_motion["final_positions_sha256"]
        );
        let mechanics = json!({"schema":"ftx-coupled-liquid-mechanics/6",
            "model":"scheduled_phase_specific_incoming_and_outgoing_velocity_mass_exchange_frozen_mechanics/1",
            "material_report_sha256":sha256_hex(&serde_json::to_vec(&dry["drape"]["material"]).unwrap()),
            "bindings":{"band":{"material_sha256":waters[index]["bindings"]["band"]["material_sha256"],
                "maximum_liquid_loading_kg_m2":0.2,"temperature_range_c":[-20.,80.],
                "incoming_stream_velocities_world_m_s_by_interval":[
                    {"supply":[0.2,0.1,-0.5],"condensation":[-0.1,0.3,0.4]},
                    {"supply":[-0.3,0.4,0.2],"condensation":[0.5,-0.2,0.1]}],
                "outgoing_stream_velocities_relative_to_cloth_m_s_by_interval":[
                    {"evaporation":[0.,0.,0.4],"drainage":[0.2,0.,-0.1]},
                    {"evaporation":[0.,0.,0.2],"drainage":[-0.1,0.1,-0.2]}]}},
            "source":{"reference":format!("test:paired-native-mechanics/{key}"),"accessed_on":"2026-11-04",
                "note":"Independent artificial mechanical qualification, no measured wet laws"},
            "evidence":"estimate","allow_estimates":true,"method":"Synthetic scheduled phase recoil",
            "qualification":"Exact artificial material and interface laws over the complete thermal domain; prescribed phase velocities and separate mechanical boundary work"});
        pairs.push(json!({"surface_water":waters[index],"mechanical_coupling":mechanics}));
    }
    single["motion"]["transient_surface"]["coupled_water_alternatives"] = json!(pairs);
    replay(
        &pattern,
        &study,
        single,
        "FTX_COUPLED_WATER_ALTERNATIVES_REPLAY",
        |report| {
            assert_eq!(
                report["scenario"]["scenario"]["motion"]["transient_surface"]["coupled_water_alternatives"],
                json!(pairs)
            );
            let shared_simulated =
                &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let shared_motion = &shared_simulated["motion"]["result"];
            let mut evaporation = Vec::new();
            let mut temperature = Vec::new();
            let mut trajectories = Vec::new();
            let mut outgoing_momenta = Vec::new();
            for (index, key) in ["qualified", "slower"].into_iter().enumerate() {
                let simulated = &keyed(&report["simulations"], key)["evaluation"]["result"];
                assert_eq!(
                    simulated["motion"]["status"], "available",
                    "{}",
                    simulated["motion"]
                );
                let motion = &simulated["motion"]["result"];
                let outcome = &motion["transient_surface"];
                assert_eq!(outcome["status"], "available", "{outcome}");
                let heat = &outcome["result"];
                let water = &heat["surface_water"];
                let mechanics = &motion["liquid_mechanics"];
                assert_eq!(mechanics, &heat["mechanical_coupling"]);
                assert_eq!(mechanics["schema"], "ftx-coupled-liquid-mechanics-result/6");
                assert_eq!(
                    mechanics["qualification"],
                    pairs[index]["mechanical_coupling"]
                );
                assert_eq!(water["request"], pairs[index]["surface_water"]);
                assert_eq!(heat["request"]["coupled_water_alternatives"], json!(pairs));
                assert_eq!(heat["coupled_water_selection"]["index"], index);
                assert_eq!(
                    heat["coupled_water_selection"]["pair_sha256"],
                    sha256_hex(&serde_json::to_vec(&pairs[index]).unwrap())
                );
                assert_eq!(
                    mechanics["qualification"]["material_report_sha256"],
                    sha256_hex(&serde_json::to_vec(&simulated["drape"]["material"]).unwrap())
                );
                assert_eq!(
                    simulated["drape"]["material"]["record_sha256"],
                    water["request"]["bindings"]["band"]["material_sha256"]
                );
                for (mechanical, thermal) in [
                    ("remaining_liquid_mass_kg", "remaining_liquid_kg"),
                    ("evaporated_liquid_mass_kg", "evaporated_liquid_kg"),
                    ("drained_liquid_mass_kg", "drained_liquid_kg"),
                ] {
                    let mass = water[thermal].as_f64().unwrap();
                    assert!(mass > 0.);
                    assert!((mechanics[mechanical].as_f64().unwrap() - mass).abs() < 1e-14);
                }
                assert!(
                    (mechanics["exchange"]["incoming_mass_kg"].as_f64().unwrap()
                        - water["supplied_liquid_kg"].as_f64().unwrap())
                    .abs()
                        < 1e-14
                );
                assert!(
                    mechanics["exchange"]["outgoing_separation_work_j"]
                        .as_f64()
                        .unwrap()
                        > 0.
                );
                assert!(heat["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
                for field in [
                    "initial_positions_sha256",
                    "initial_body_collision_sha256",
                    "final_body_collision_sha256",
                ] {
                    assert_eq!(motion[field], dry_motion[field]);
                }
                assert_eq!(motion["path_sha256"], shared_motion["path_sha256"]);
                assert_ne!(
                    motion["final_positions_sha256"],
                    dry_motion["final_positions_sha256"]
                );
                evaporation.push(water["evaporated_liquid_kg"].as_f64().unwrap());
                temperature.push(heat["final"]["temperature_c"][0][0].as_f64().unwrap());
                trajectories.push(&motion["final_positions_sha256"]);
                outgoing_momenta.push(&mechanics["exported_momentum_kg_m_s"]);
                let decision = keyed(&report["comparison"]["alternatives"], key);
                assert_eq!(decision["eligible"], true, "{decision}");
                assert_eq!(
                    decision["readings"]["textile_water_evaporated_mass_kg"]["value"],
                    water["evaporated_liquid_kg"]
                );
            }
            assert!(evaporation[0] > evaporation[1]);
            assert!(temperature[0] < temperature[1]);
            assert_ne!(trajectories[0], trajectories[1]);
            assert_ne!(outgoing_momenta[0], outgoing_momenta[1]);
            let stale = &keyed(&report["simulations"], "stale")["evaluation"]["result"];
            assert_eq!(stale["surface"]["status"], "available");
            assert_eq!(stale["motion"]["status"], "refused");
            assert!(stale["motion"]["result"].is_null());
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "stale")["eligible"],
                false
            );
        },
    );
}

fn qualify_mechanics(pattern: &str, study: &Value, single: &mut Value, exchange: bool) {
    use ftx_wasm::materials::scenario::on_model;
    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model =
        ftx_body::AnnyModel::from_data(ftx_body::AnnyData::from_bytes(&bytes, true).unwrap())
            .unwrap();
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":receipt(&digest),
        "arm_abduction_deg":35.});
    let baseline: Value = serde_json::from_str(
        &on_model(
            &model,
            &digest,
            pattern,
            &study.to_string(),
            &single.to_string(),
            &body.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    let selected = &keyed(&baseline["simulations"], "qualified")["evaluation"]["result"];
    let material = &selected["drape"]["material"];
    assert!(
        material.is_object(),
        "selected-body drape refused: {selected}"
    );
    let heat = &mut single["motion"]["transient_surface"];
    heat["mechanical_coupling"] = json!({
        "schema":if exchange { "ftx-coupled-liquid-mechanics/1" } else { "ftx-evaporating-liquid-mechanics/1" },
        "model":if exchange { "co_moving_mass_exchange_frozen_mechanics/1" } else { "co_moving_evaporation_frozen_mechanics/1" },
        "material_report_sha256":sha256_hex(&serde_json::to_vec(material).unwrap()),
        "bindings":{"band":{"material_sha256":heat["surface_water"]["bindings"]["band"]["material_sha256"],
            "maximum_liquid_loading_kg_m2":heat["surface_water"]["maximum_liquid_loading_kg_m2"],"temperature_range_c":[-20.,80.]}},
        "source":{"reference":"test:selected-body-wet-mechanics","accessed_on":"2026-10-28",
            "note":"Synthetic invariant material and interface behavior, no empirical claim"},
        "evidence":"estimate","allow_estimates":true,"method":"Native/portable coupled replay",
        "qualification":if exchange { "Exact artificial mechanical laws retained over the complete declared wet thermal domain with co-moving incoming and outgoing mass" } else { "Exact artificial mechanical laws retained over the complete declared wet thermal domain with co-moving vapor loss" }
    });
}

#[test]
fn evaporating_mechanical_water_replays_in_native_portable_and_named_case_decisions() {
    replay_evaporating_mechanical_water(false);
}

#[test]
fn coupled_knit_evaporation_replays_native_portable_and_named_case_decisions() {
    replay_evaporating_mechanical_water(true);
}

fn replay_evaporating_mechanical_water(coupled_knit: bool) {
    let (pattern, study, mut single) = if coupled_knit {
        coupled_knit_inputs()
    } else {
        inputs()
    };
    qualify_mechanics(&pattern, &study, &mut single, false);
    replay(
        &pattern,
        &study,
        single,
        if coupled_knit {
            "FTX_KNIT_EVAPORATING_MECHANICS_REPLAY"
        } else {
            "FTX_EVAPORATING_MECHANICS_REPLAY"
        },
        |report| {
            let simulated = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            if coupled_knit {
                assert!(simulated["drape"]["material"]["knit_response"].is_object());
                assert!(simulated["drape"]["knit_shell"]["hysteresis"].is_object());
            }
            let motion = &simulated["motion"]["result"];
            let heat = &motion["transient_surface"]["result"];
            let mechanics = &motion["liquid_mechanics"];
            assert_eq!(mechanics, &heat["mechanical_coupling"]);
            assert_eq!(mechanics["remaining_liquid_mass_kg"], 0.);
            assert!(mechanics["initial_liquid_mass_kg"].as_f64().unwrap() > 0.);
            assert!(mechanics["exported_kinetic_energy_j"].as_f64().unwrap() > 0.);
            assert!(
                mechanics["mass_balance_residual_kg"]
                    .as_f64()
                    .unwrap()
                    .abs()
                    < 1e-14
            );
            assert_eq!(
                mechanics["qualification"],
                heat["request"]["mechanical_coupling"]
            );
            assert_eq!(
                motion["initial_sample"]["liquid_mechanics"]["remaining_liquid_mass_kg"],
                mechanics["initial_liquid_mass_kg"]
            );
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["status"],
                "refused"
            );
        },
    );
}

#[test]
fn incoming_mechanical_water_replays_actual_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water(1);
}

#[test]
fn incoming_water_impulse_replays_actual_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water(2);
}

#[test]
fn separate_water_phase_impulses_replay_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water(4);
}

#[test]
fn scheduled_incoming_water_replays_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water(3);
}

#[test]
fn scheduled_phase_water_impulses_replay_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water(5);
}

#[test]
fn outgoing_water_recoil_replays_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water(6);
}

#[test]
fn coupled_knit_phase_exchange_replays_native_portable_and_named_case_decisions() {
    replay_incoming_mechanical_water_with_material(6, true);
}

fn replay_incoming_mechanical_water(version: u8) {
    replay_incoming_mechanical_water_with_material(version, false);
}

fn replay_incoming_mechanical_water_with_material(version: u8, coupled_knit: bool) {
    let prescribed_velocity = version >= 2;
    let phase_specific = version >= 4;
    let scheduled = matches!(version, 3 | 5 | 6);
    let recoil = version == 6;
    for condensation in [false, true] {
        let (pattern, mut study, mut single) = if coupled_knit {
            coupled_knit_inputs()
        } else {
            inputs()
        };
        single["motion"]["keyframes"] = json!([
            {"time_s":0.0005,"arm_abduction_deg":35.},
            {"time_s":0.001,"arm_abduction_deg":35.}]);
        let heat = &mut single["motion"]["transient_surface"];
        heat["boundaries"] = json!([heat["boundaries"][0], heat["boundaries"][0]]);
        let water = &mut heat["surface_water"];
        water["schema"] = json!(if condensation {
            "ftx-textile-surface-water/3"
        } else {
            "ftx-textile-surface-water/2"
        });
        water
            .as_object_mut()
            .unwrap()
            .remove("replenishment_kg_m2_s");
        water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.);
        water["maximum_liquid_loading_kg_m2"] = json!(0.2);
        water["qualification"] =
            json!("Synthetic invariant thermal/vapor laws over [-20,80] C and [0,0.2] kg/m2");
        water["outside_vapor_pressure_pa"] =
            json!(if condensation && phase_specific && scheduled {
                [6000., 6500.]
            } else if condensation {
                [6000., 1000.]
            } else {
                [1000., 1000.]
            });
        water["supply"] = json!({"schema":"ftx-textile-liquid-supply/1",
            "bindings":{"band":{"rate_kg_m2_s":if phase_specific && condensation { [0.1,0.1] } else if condensation { [0.,0.] } else { [100.,100.] },
                "temperature_c":[20.,20.]}},
            "source":{"reference":"test:mechanical-water-delivery","accessed_on":"2026-10-28",
                "note":"Artificial feed for numerical feedback; not measured weather or wearer data"},
            "evidence":"estimate","allow_estimates":true,"method":"Prescribed co-moving supply"});
        if condensation {
            water["latent_heat_j_kg"] = json!(10.);
            water["condensation"] = json!({"schema":"ftx-textile-condensation/1","vapor_temperature_c":[40.,10.],
                "source":{"reference":"test:mechanical-condensation","accessed_on":"2026-10-28",
                    "note":"Artificial reverse Ret and low latent heat; no empirical textile claim"},
                "evidence":"estimate","allow_estimates":true,"method":"Two-interval phase transfer",
                "qualification":"Synthetic reverse Ret and wet/dry phase closure with constant latent plus cp_liquid effective sensible enthalpy over the full declared domain"});
        }
        if recoil {
            water["schema"] = json!("ftx-textile-surface-water/4");
            water["drainage"] = json!({"schema":"ftx-textile-liquid-drainage/1",
                "bindings":{"band":{"rate_kg_m2_s":[1.,2.]}},
                "source":{"reference":"test:scheduled-recoil-drainage","accessed_on":"2026-11-01",
                    "note":"Artificial nonzero outflow for conservation; no measured runoff claim"},
                "evidence":"estimate","allow_estimates":true,"method":"Prescribed reference-area drainage",
                "qualification":"Stock-limited removal with sensible enthalpy at the retained liquid temperature; velocities independently qualified by the mechanical request"});
        }
        let mass_metric = if condensation {
            "textile_water_condensed_mass_kg"
        } else {
            "textile_water_supplied_mass_kg"
        };
        study["comparison"]["objectives"] = json!([
            {"metric":mass_metric,"direction":"minimize"},
            {"metric":"transient_surface_final_min_temperature_c","direction":"minimize"}]);
        let objectives = study["comparison"]["objectives"].as_array_mut().unwrap();
        if prescribed_velocity {
            objectives.push(json!({
                "metric":"textile_water_mixing_dissipation_j","direction":"minimize"}));
        }
        if recoil {
            objectives.push(json!({
                "metric":"textile_water_outgoing_separation_work_j","direction":"minimize"}));
        }
        study["comparison"]["constraints"][0] =
            json!({"metric":"textile_water_remaining_mass_kg","minimum":0.});
        qualify_mechanics(&pattern, &study, &mut single, true);
        let velocity = [0.2, 0.1, -0.5];
        let vapor_velocity = [-0.1, 0.3, 0.4];
        let next_velocity = [-0.3, 0.4, 0.2];
        let next_vapor_velocity = [0.5, -0.2, 0.1];
        let evaporation_velocity = [0., 0., 0.4];
        let next_evaporation_velocity = [0., 0., 0.2];
        let drainage_velocity = [0.2, 0., -0.1];
        let next_drainage_velocity = [-0.1, 0.1, -0.2];
        if prescribed_velocity {
            let qualification = &mut single["motion"]["transient_surface"]["mechanical_coupling"];
            qualification["schema"] = json!("ftx-coupled-liquid-mechanics/2");
            qualification["model"] =
                json!("prescribed_incoming_velocity_mass_exchange_frozen_mechanics/1");
            qualification["bindings"]["band"]["incoming_velocity_world_m_s"] = json!(velocity);
            if phase_specific {
                qualification["schema"] = json!("ftx-coupled-liquid-mechanics/4");
                qualification["model"] =
                    json!("phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1");
                let binding = &mut qualification["bindings"]["band"];
                binding
                    .as_object_mut()
                    .unwrap()
                    .remove("incoming_velocity_world_m_s");
                binding["incoming_stream_velocities_world_m_s"] =
                    json!({"supply":velocity,"condensation":vapor_velocity});
            }
            qualification["method"] =
                json!("Synthetic prescribed incoming world velocity with inelastic capture");
            qualification["qualification"] = json!(
                "Exact artificial wet mechanical laws and prescribed incoming momentum over the complete declared thermal domain; numerical test, not measured rain or condensation"
            );
            if scheduled && phase_specific {
                qualification["schema"] = json!(if recoil {
                    "ftx-coupled-liquid-mechanics/6"
                } else {
                    "ftx-coupled-liquid-mechanics/5"
                });
                qualification["model"] = json!(if recoil {
                    "scheduled_phase_specific_incoming_and_outgoing_velocity_mass_exchange_frozen_mechanics/1"
                } else {
                    "scheduled_phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1"
                });
                let binding = &mut qualification["bindings"]["band"];
                binding
                    .as_object_mut()
                    .unwrap()
                    .remove("incoming_stream_velocities_world_m_s");
                binding["incoming_stream_velocities_world_m_s_by_interval"] = json!([
                    {"supply":velocity,"condensation":vapor_velocity},
                    {"supply":next_velocity,"condensation":next_vapor_velocity}]);
                if recoil {
                    binding["outgoing_stream_velocities_relative_to_cloth_m_s_by_interval"] = json!([
                        {"evaporation":evaporation_velocity,"drainage":drainage_velocity},
                        {"evaporation":next_evaporation_velocity,"drainage":next_drainage_velocity}]);
                }
                qualification["qualification"] = json!(
                    "Exact artificial wet mechanical laws with independently prescribed phase velocities in both intervals; outgoing relative velocities, when declared, are separately qualified synthetic boundary work, not inferred runoff"
                );
            } else if scheduled {
                qualification["schema"] = json!("ftx-coupled-liquid-mechanics/3");
                qualification["model"] =
                    json!("scheduled_incoming_velocity_mass_exchange_frozen_mechanics/1");
                qualification["bindings"]["band"]
                    .as_object_mut()
                    .unwrap()
                    .remove("incoming_velocity_world_m_s");
                qualification["bindings"]["band"]["incoming_velocity_world_m_s_by_interval"] =
                    json!([velocity, next_velocity]);
            }
        }
        let expected_qualification =
            single["motion"]["transient_surface"]["mechanical_coupling"].clone();
        replay(
            &pattern,
            &study,
            single,
            if coupled_knit && condensation {
                "FTX_KNIT_CONDENSING_EXCHANGE_REPLAY"
            } else if coupled_knit {
                "FTX_KNIT_SUPPLIED_EXCHANGE_REPLAY"
            } else if recoil && condensation {
                "FTX_CONDENSING_OUTGOING_RECOIL_REPLAY"
            } else if recoil {
                "FTX_OUTGOING_RECOIL_REPLAY"
            } else if phase_specific && scheduled && condensation {
                "FTX_SCHEDULED_PHASE_CONDENSING_REPLAY"
            } else if phase_specific && scheduled {
                "FTX_SCHEDULED_PHASE_SUPPLY_REPLAY"
            } else if phase_specific && condensation {
                "FTX_PHASE_SPECIFIC_CONDENSING_REPLAY"
            } else if phase_specific {
                "FTX_PHASE_SPECIFIC_SUPPLY_REPLAY"
            } else if scheduled && condensation {
                "FTX_SCHEDULED_CONDENSING_IMPULSE_REPLAY"
            } else if scheduled {
                "FTX_SCHEDULED_WATER_IMPULSE_REPLAY"
            } else if prescribed_velocity && condensation {
                "FTX_CONDENSING_IMPULSE_REPLAY"
            } else if prescribed_velocity {
                "FTX_INCOMING_WATER_IMPULSE_REPLAY"
            } else if condensation {
                "FTX_CONDENSING_MECHANICS_REPLAY"
            } else {
                "FTX_MECHANICAL_WATER_REPLAY"
            },
            |report| {
                let simulation =
                    &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
                if coupled_knit {
                    assert!(simulation["drape"]["material"]["knit_response"].is_object());
                    assert!(simulation["drape"]["knit_shell"]["hysteresis"].is_object());
                }
                let motion = &simulation["motion"]["result"];
                let heat = &motion["transient_surface"]["result"];
                let mechanics = &motion["liquid_mechanics"];
                assert_eq!(
                    mechanics["schema"],
                    if recoil {
                        "ftx-coupled-liquid-mechanics-result/6"
                    } else if phase_specific && scheduled {
                        "ftx-coupled-liquid-mechanics-result/5"
                    } else if phase_specific {
                        "ftx-coupled-liquid-mechanics-result/4"
                    } else if scheduled {
                        "ftx-coupled-liquid-mechanics-result/3"
                    } else if prescribed_velocity {
                        "ftx-coupled-liquid-mechanics-result/2"
                    } else {
                        "ftx-coupled-liquid-mechanics-result/1"
                    }
                );
                assert_eq!(mechanics, &heat["mechanical_coupling"]);
                assert_eq!(mechanics["qualification"], expected_qualification);
                assert_eq!(
                    heat["request"]["mechanical_coupling"],
                    expected_qualification
                );
                let water = &heat["surface_water"];
                let supplied = water["supplied_liquid_kg"].as_f64().unwrap();
                let condensed = if condensation {
                    water["condensed_liquid_kg"].as_f64().unwrap()
                } else {
                    0.
                };
                let incoming = mechanics["exchange"]["incoming_mass_kg"].as_f64().unwrap();
                assert!(incoming > 0.);
                if phase_specific && condensation {
                    assert!(supplied > 0. && condensed > 0.);
                }
                assert!((incoming - supplied - condensed).abs() < 1e-14);
                assert!(
                    (mechanics["remaining_liquid_mass_kg"].as_f64().unwrap()
                        - water["remaining_liquid_kg"].as_f64().unwrap())
                    .abs()
                        < 1e-14
                );
                assert!(
                    mechanics["exchange"]["incoming_kinetic_energy_j"]
                        .as_f64()
                        .unwrap()
                        > 0.
                );
                if prescribed_velocity {
                    let flow = &mechanics["exchange"];
                    assert!(flow["mixing_dissipation_j"].as_f64().unwrap() > 0.);
                    let first = if scheduled {
                        heat["trace"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .rev()
                            .find(|row| row["interval_index"] == 0)
                            .unwrap()
                    } else {
                        heat
                    };
                    let first_incoming =
                        first["mechanical_coupling"]["exchange"]["incoming_mass_kg"]
                            .as_f64()
                            .unwrap();
                    let later_incoming = incoming - first_incoming;
                    let first_supplied = first["surface_water"]["supplied_liquid_kg"]
                        .as_f64()
                        .unwrap();
                    let first_condensed = if condensation {
                        first["surface_water"]["condensed_liquid_kg"]
                            .as_f64()
                            .unwrap()
                    } else {
                        0.
                    };
                    if scheduled && phase_specific {
                        assert!(first_supplied > 0. && supplied > first_supplied);
                        if condensation {
                            assert!(first_condensed > 0. && condensed > first_condensed);
                        }
                    }
                    if scheduled && !condensation {
                        assert!(first_incoming > 0. && later_incoming > 0.);
                    }
                    for (axis, speed) in velocity.iter().enumerate() {
                        let momentum = if phase_specific && scheduled {
                            first_supplied * speed
                                + (supplied - first_supplied) * next_velocity[axis]
                                + first_condensed * vapor_velocity[axis]
                                + (condensed - first_condensed) * next_vapor_velocity[axis]
                        } else if phase_specific {
                            supplied * speed + condensed * vapor_velocity[axis]
                        } else {
                            first_incoming * speed + later_incoming * next_velocity[axis]
                        };
                        assert!(
                            (flow["incoming_momentum_kg_m_s"][axis].as_f64().unwrap() - momentum)
                                .abs()
                                < 1e-12
                        );
                    }
                    let kinetic = if phase_specific && scheduled {
                        0.5 * first_supplied * velocity.iter().map(|v| v * v).sum::<f64>()
                            + 0.5
                                * (supplied - first_supplied)
                                * next_velocity.iter().map(|v| v * v).sum::<f64>()
                            + 0.5
                                * first_condensed
                                * vapor_velocity.iter().map(|v| v * v).sum::<f64>()
                            + 0.5
                                * (condensed - first_condensed)
                                * next_vapor_velocity.iter().map(|v| v * v).sum::<f64>()
                    } else if phase_specific {
                        0.5 * supplied * velocity.iter().map(|v| v * v).sum::<f64>()
                            + 0.5 * condensed * vapor_velocity.iter().map(|v| v * v).sum::<f64>()
                    } else {
                        0.5 * first_incoming * velocity.iter().map(|v| v * v).sum::<f64>()
                            + 0.5
                                * later_incoming
                                * next_velocity.iter().map(|v| v * v).sum::<f64>()
                    };
                    assert!(
                        (flow["incoming_kinetic_energy_j"].as_f64().unwrap() - kinetic).abs()
                            < 1e-12
                    );
                    assert!(
                        mechanics["transfer_kinetic_residual_j"]
                            .as_f64()
                            .unwrap()
                            .abs()
                            < 1e-12
                    );
                    assert_eq!(
                        motion["initial_sample"]["liquid_mechanics"]["exchange"]["mixing_dissipation_j"],
                        0.
                    );
                    if recoil {
                        assert!(
                            mechanics["scope"]
                                .as_str()
                                .unwrap()
                                .contains("separation work")
                        );
                        assert!(
                            motion["thermal_basis"]
                                .as_str()
                                .unwrap()
                                .contains("separation work")
                        );
                        let evaporated = water["evaporated_liquid_kg"].as_f64().unwrap();
                        let drained = water["drained_liquid_kg"].as_f64().unwrap();
                        let first_evaporated = first["surface_water"]["evaporated_liquid_kg"]
                            .as_f64()
                            .unwrap();
                        let first_drained = first["surface_water"]["drained_liquid_kg"]
                            .as_f64()
                            .unwrap();
                        assert!(first_drained > 0. && drained > first_drained);
                        if !condensation {
                            assert!(first_evaporated > 0. && evaporated > first_evaporated);
                        }
                        assert!(
                            (flow["outgoing_mass_kg"].as_f64().unwrap() - evaporated - drained)
                                .abs()
                                < 1e-14
                        );
                        // Independent lower bound: separating the two outgoing phases carries
                        // this relative kinetic energy, in addition to retained-mass recoil.
                        let separation_minimum = 0.5
                            * (first_evaporated
                                * evaporation_velocity.iter().map(|v| v * v).sum::<f64>()
                                + (evaporated - first_evaporated)
                                    * next_evaporation_velocity.iter().map(|v| v * v).sum::<f64>()
                                + first_drained
                                    * drainage_velocity.iter().map(|v| v * v).sum::<f64>()
                                + (drained - first_drained)
                                    * next_drainage_velocity.iter().map(|v| v * v).sum::<f64>());
                        let separation = flow["outgoing_separation_work_j"].as_f64().unwrap();
                        assert!(separation_minimum > 0.);
                        assert!(separation >= separation_minimum * (1. - 1e-12));
                        assert_eq!(
                            motion["initial_sample"]["liquid_mechanics"]["exchange"]["outgoing_separation_work_j"],
                            0.
                        );
                        for residual in mechanics["transfer_momentum_residual_kg_m_s"]
                            .as_array()
                            .unwrap()
                        {
                            assert!(residual.as_f64().unwrap().abs() < 1e-12);
                        }
                        assert!(heat["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
                    } else {
                        assert!(flow.get("outgoing_separation_work_j").is_none());
                    }
                } else {
                    assert!(mechanics["exchange"].get("mixing_dissipation_j").is_none());
                }
                let alternative = keyed(&report["comparison"]["alternatives"], "qualified");
                assert_eq!(alternative["eligible"], true, "{alternative}");
                let readings = &alternative["readings"];
                assert!(readings[mass_metric]["value"].as_f64().unwrap() > 0.);
                for (term, enabled) in [
                    ("mixing_dissipation_j", prescribed_velocity),
                    ("outgoing_separation_work_j", recoil),
                ] {
                    let key = format!("textile_water_{term}");
                    if enabled {
                        assert_eq!(readings[&key]["unit"], "J");
                        assert_eq!(readings[&key]["value"], mechanics["exchange"][term]);
                    }
                }
                assert_eq!(
                    keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]
                        ["status"],
                    "refused"
                );
            },
        );
    }
}

#[test]
fn variable_textile_water_replays_native_portable_and_named_case_enthalpy_decisions() {
    replay_variable_textile_water(false);
}

#[test]
fn depth_profile_water_replays_native_portable_and_coupled_enthalpy_decisions() {
    replay_variable_textile_water(true);
}

fn replay_variable_textile_water(profiles: bool) {
    let (pattern, mut study, mut single) = inputs();
    for variant in study["variants"].as_array_mut().unwrap() {
        let record = &mut variant["changes"]["default"]["record"];
        let properties = record["properties"].as_object_mut().unwrap();
        properties.remove("specific_heat");
        properties.remove("thermal_conductivity");
        for key in ["areal_density", "thickness"] {
            properties.get_mut(key).unwrap()["conditions"] = json!({
                "specimen":"synthetic-scenario-sheet","conditioning":"synthetic-dry"});
        }
        record["thermal_response"] = json!({
            "specimen":"synthetic-scenario-sheet","conditioning":"synthetic-dry",
            "conductivity":{"unit":"W/(m*K)","evidence":"estimate","source":"test",
                "method":"Synthetic k(T)=.04+.0005*T, no measured textile claim",
                "points":[{"temperature_c":0.,"mean":0.04},{"temperature_c":60.,"mean":0.07}]},
            "specific_heat":{"unit":"J/(kg*K)","evidence":"estimate","source":"test",
                "method":"Synthetic Cp(T)=1000+20*T, no measured textile claim",
                "points":[{"temperature_c":0.,"mean":1000.},{"temperature_c":60.,"mean":2200.}]}});
    }
    let selection: Selection =
        serde_json::from_value(study["variants"][0]["changes"]["default"].clone()).unwrap();
    let material = Catalog::builtin().unwrap().resolve(&selection).unwrap();
    let triangles = ftx_drape::garment::build_garment(
        &ftx_pattern::Pattern::from_json(&pattern).unwrap(),
        single["options"]["spacing"].as_f64().unwrap(),
    )
    .unwrap()
    .faces
    .len();
    let duration = single["motion"]["keyframes"][0]["time_s"].as_f64().unwrap();
    let thermal_step = single["motion"]["transient_surface"]["max_step_s"]
        .as_f64()
        .unwrap();
    let regular_steps = (duration / thermal_step).ceil() as usize
        + single["motion"]["max_trials"].as_u64().unwrap() as usize;
    // Two cells per retained triangle, 129 operations per variable enthalpy inverse, at most
    // one dryout per initially wet triangle, plus regular steps split by accepted motion samples.
    // Four named-case/variant histories must still fit the existing 20-million session allowance.
    let work = 2 * triangles * 129 * (triangles + regular_steps);
    assert!(
        work <= 5_000_000,
        "variable fixture exceeds the scenario reservation: {work}"
    );
    let heat = &mut single["motion"]["transient_surface"];
    heat["cells_per_layer"] = json!(2);
    let initial_cells = if profiles { [10., 30.] } else { [20., 20.] };
    if profiles {
        heat["initial_temperature_c"] = json!(999.);
        heat["initial_instance_temperature_profiles_c"] = json!({"band":initial_cells});
    }
    heat["max_cell_steps"] = json!(work);
    heat["surface_water"]["bindings"]["band"]["material_sha256"] = json!(material.sha256());
    heat["surface_water"]["qualification"] = json!(
        "Synthetic exact dry k(T)/Cp(T) profiles and fixed Ret retained over the declared water-loading domain; both dry laws restricted to [0,60] C"
    );
    if profiles {
        qualify_mechanics(&pattern, &study, &mut single, false);
    }
    replay(
        &pattern,
        &study,
        single,
        if profiles {
            "FTX_DEPTH_PROFILE_WATER_REPLAY"
        } else {
            "FTX_VARIABLE_WATER_REPLAY"
        },
        |report| {
            let result = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let outcome = &result["motion"]["result"]["transient_surface"];
            assert_eq!(outcome["status"], "available", "{outcome}");
            let heat = &outcome["result"];
            let water = &heat["surface_water"];
            let temperatures = heat["final"]["temperature_c"].as_array().unwrap();
            let mut dry_enthalpy = 0.;
            for (patch, ts) in heat["model"]["patches"]
                .as_array()
                .unwrap()
                .iter()
                .zip(temperatures)
            {
                let area = patch["reference_area_m2"].as_f64().unwrap();
                for (t, initial) in ts.as_array().unwrap().iter().zip(initial_cells) {
                    let t = t.as_f64().unwrap();
                    // Independent integral of .2 kg/m² * Cp(T), divided between two cells.
                    dry_enthalpy += area * 0.1 * (1000. + 10. * (t + initial)) * (t - initial);
                }
            }
            assert!((dry_enthalpy - heat["stored_change_j"].as_f64().unwrap()).abs() < 1e-8);
            for column in heat["model"]["columns"].as_array().unwrap() {
                assert_eq!(column["schema"], "ftx-dry-thermal-model/2");
                assert_eq!(column["temperature_domain_c"], json!([0., 60.]));
                assert_eq!(column["layers"][0]["sha256"], material.sha256());
                assert!(column.get("cell_capacity_j_m2_k").is_none());
            }
            assert_eq!(water["remaining_liquid_kg"], 0.);
            let initial = water["initial_liquid_kg"].as_f64().unwrap();
            assert!(
                (water["liquid_stored_change_j"].as_f64().unwrap()
                    + initial * 4200. * initial_cells[0])
                    .abs()
                    < 1e-8
            );
            if profiles {
                assert_eq!(
                    heat["initial_condition"]["schema"],
                    "ftx-motion-surface-initial-condition/2"
                );
                assert_eq!(heat["initial_condition"]["cell_order"], "inside_to_outside");
                assert_eq!(
                    heat["initial_condition"]["instance_temperature_profiles_c"],
                    json!({"band":initial_cells})
                );
                assert_eq!(
                    heat["initial_condition"]["temperature_range_c"],
                    json!([10., 30.])
                );
                assert_eq!(
                    result["motion"]["result"]["liquid_mechanics"],
                    heat["mechanical_coupling"]
                );
            }
            assert!(
                (initial - water["evaporated_liquid_kg"].as_f64().unwrap()).abs()
                    <= 1e-12 * initial
            );
            for sample in heat["trace"]
                .as_array()
                .unwrap()
                .iter()
                .chain(std::iter::once(heat))
            {
                let w = &sample["surface_water"];
                let energy = sample["stored_change_j"].as_f64().unwrap()
                    + w["liquid_stored_change_j"].as_f64().unwrap()
                    + w["exported_vapor_sensible_energy_j"].as_f64().unwrap()
                    + w["latent_energy_j"].as_f64().unwrap()
                    - sample["net_boundary_energy_j"].as_f64().unwrap();
                assert!(
                    energy.abs() < 1e-8,
                    "variable-film energy residual {energy}"
                );
            }
            let readings = &keyed(&report["comparison"]["alternatives"], "qualified")["readings"];
            assert_eq!(
                readings["textile_water_evaporated_mass_kg"]["value"],
                water["evaporated_liquid_kg"]
            );
            assert!(
                readings["transient_surface_final_min_temperature_c"]["value"]
                    .as_f64()
                    .unwrap()
                    < 20.
            );
            let missing =
                &keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"];
            assert_eq!(
                if profiles {
                    &missing["status"]
                } else {
                    &missing["result"]["transient_surface"]["status"]
                },
                "refused"
            );
        },
    );
}

#[test]
fn coupled_textile_water_objectives_replay_in_both_native_commands_and_portable_scenarios() {
    let (pattern, study, single) = inputs();
    replay(
        &pattern,
        &study,
        single,
        "FTX_COUPLED_WATER_REPLAY",
        |report| {
            let readings = &keyed(&report["comparison"]["alternatives"], "qualified")["readings"];
            assert!(
                readings["transient_surface_final_min_temperature_c"]["value"]
                    .as_f64()
                    .unwrap()
                    < 20.
            );
            assert_eq!(readings["textile_water_remaining_mass_kg"]["value"], 0.);
            for metric in [
                "textile_water_evaporated_mass_kg",
                "textile_water_latent_energy_j",
            ] {
                assert!(readings[metric]["value"].as_f64().unwrap() > 0.);
            }
        },
    );
}

#[test]
fn condensation_and_reevaporation_replay_through_actual_selected_body_decisions() {
    let (pattern, mut study, mut single) = inputs();
    let heat = &mut single["motion"]["transient_surface"];
    heat["boundaries"] = json!([heat["boundaries"][0], heat["boundaries"][0]]);
    let water = &mut heat["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/3");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.);
    water["outside_vapor_pressure_pa"] = json!([6000., 1000.]);
    water["supply"] = json!({"schema":"ftx-textile-liquid-supply/1",
        "bindings":{"band":{"rate_kg_m2_s":[0.,0.],"temperature_c":[20.,20.]}},
        "source":{"reference":"test:no-delivered-liquid","accessed_on":"2026-10-27",
            "note":"Synthetic zero liquid delivery; ambient vapor is the only mass source"},
        "evidence":"estimate","allow_estimates":true,"method":"Declared zero liquid feed"});
    let condensation = json!({"schema":"ftx-textile-condensation/1", "vapor_temperature_c":[40.,10.],
        "source":{"reference":"test:selected-body-condensation","accessed_on":"2026-10-27",
            "note":"Synthetic reversible Ret and wet/dry nucleation; no empirical garment claim"},
        "evidence":"estimate","allow_estimates":true,"method":"Prescribed two-interval vapor reservoir",
        "qualification":"Synthetic source closure for reverse locked Ret, wet/dry phase transfer and constant latent plus cp_liquid effective sensible enthalpy over the declared domains"});
    water["condensation"] = condensation.clone();
    single["motion"]["keyframes"] = json!([
        {"time_s":0.0005,"arm_abduction_deg":35.},
        {"time_s":0.001,"arm_abduction_deg":35.}]);
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_condensed_mass_kg","direction":"minimize"},
        {"metric":"textile_water_condensation_latent_energy_j","direction":"minimize"},
        {"metric":"transient_surface_final_min_temperature_c","direction":"minimize"}]);
    replay(
        &pattern,
        &study,
        single,
        "FTX_CONDENSED_WATER_REPLAY",
        |report| {
            let result = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let outcome = &result["motion"]["result"]["transient_surface"];
            assert_eq!(outcome["status"], "available", "{outcome}");
            let heat = &outcome["result"];
            let water = &heat["surface_water"];
            assert_eq!(water["schema"], "ftx-textile-surface-water-result/3");
            assert_eq!(water["request"]["condensation"], condensation);
            assert_eq!(water["initial_liquid_kg"], 0.);
            assert_eq!(water["supplied_liquid_kg"], 0.);
            assert_eq!(water["remaining_liquid_kg"], 0.);
            let condensed = water["condensed_liquid_kg"].as_f64().unwrap();
            assert!(condensed > 0.);
            assert!(
                (water["evaporated_liquid_kg"].as_f64().unwrap() - condensed).abs()
                    < 1e-12 * condensed
            );
            let first = &heat["trace"][0]["surface_water"];
            assert!(first["remaining_liquid_kg"].as_f64().unwrap() > 0.);
            assert_eq!(first["evaporated_liquid_kg"], 0.);
            for sample in heat["trace"]
                .as_array()
                .unwrap()
                .iter()
                .chain(std::iter::once(heat))
            {
                let w = &sample["surface_water"];
                let mass = w["remaining_liquid_kg"].as_f64().unwrap()
                    + w["evaporated_liquid_kg"].as_f64().unwrap()
                    - w["condensed_liquid_kg"].as_f64().unwrap();
                assert!(mass.abs() <= 1e-12 * condensed);
                let energy = sample["stored_change_j"].as_f64().unwrap()
                    + w["liquid_stored_change_j"].as_f64().unwrap()
                    + w["exported_vapor_sensible_energy_j"].as_f64().unwrap()
                    + w["latent_energy_j"].as_f64().unwrap()
                    - w["incoming_vapor_sensible_energy_j"].as_f64().unwrap()
                    - w["condensation_latent_energy_j"].as_f64().unwrap()
                    - sample["net_boundary_energy_j"].as_f64().unwrap();
                assert!(
                    energy.abs() < 1e-10,
                    "phase-change energy residual {energy}"
                );
                assert!(
                    (w["incoming_vapor_sensible_energy_j"].as_f64().unwrap()
                        - w["condensed_liquid_kg"].as_f64().unwrap() * 4200. * 40.)
                        .abs()
                        < 1e-12
                );
            }
            let readings = &keyed(&report["comparison"]["alternatives"], "qualified")["readings"];
            assert_eq!(
                readings["textile_water_condensed_mass_kg"]["value"],
                water["condensed_liquid_kg"]
            );
            assert_eq!(
                readings["textile_water_condensation_latent_energy_j"]["value"],
                water["condensation_latent_energy_j"]
            );
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["result"]
                    ["transient_surface"]["status"],
                "refused"
            );
        },
    );
}

#[test]
fn drained_textile_water_replays_in_native_portable_and_named_case_decisions() {
    let (pattern, mut study, mut single) = inputs();
    let water = &mut single["motion"]["transient_surface"]["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/4");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.02);
    water["maximum_liquid_loading_kg_m2"] = json!(0.1);
    water["qualification"] =
        json!("Synthetic fixed dry thermal and vapor laws across [-20,80] C and [0,0.1] kg/m2");
    water["supply"] = json!({"schema":"ftx-textile-liquid-supply/1",
        "bindings":{"band":{"rate_kg_m2_s":[0.02],"temperature_c":[30.]}},
        "source":{"reference":"test:drained-selected-body-feed","accessed_on":"2026-10-30",
            "note":"Synthetic liquid delivery for replay, not measured wearer transfer"},
        "evidence":"estimate","allow_estimates":true,"method":"Prescribed reference-area feed"});
    water["drainage"] = json!({"schema":"ftx-textile-liquid-drainage/1",
        "bindings":{"band":{"rate_kg_m2_s":[0.01]}},
        "source":{"reference":"test:drained-selected-body-outflow","accessed_on":"2026-10-30",
            "note":"Synthetic prescribed outflow, not measured textile runoff"},
        "evidence":"estimate","allow_estimates":true,"method":"Independent reference-area removal",
        "qualification":"Co-moving stock-limited drainage at old inner-cell temperature; proportional evaporation and drainage at empty stock"});
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_drained_mass_kg","direction":"minimize"}]);
    study["comparison"]["constraints"][0] =
        json!({"metric":"textile_water_remaining_mass_kg","minimum":0.});
    qualify_mechanics(&pattern, &study, &mut single, true);
    replay(
        &pattern,
        &study,
        single,
        "FTX_DRAINED_WATER_MECHANICS_REPLAY",
        |report| {
            let simulated = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let motion = &simulated["motion"]["result"];
            let heat = &motion["transient_surface"]["result"];
            let water = &heat["surface_water"];
            let mechanics = &motion["liquid_mechanics"];
            assert_eq!(water["schema"], "ftx-textile-surface-water-result/4");
            assert_eq!(heat["mechanical_coupling"], *mechanics);
            let evaporated = water["evaporated_liquid_kg"].as_f64().unwrap();
            let drained = water["drained_liquid_kg"].as_f64().unwrap();
            assert!(evaporated > 0. && drained > 0.);
            assert!(
                (mechanics["evaporated_liquid_mass_kg"].as_f64().unwrap() - evaporated).abs()
                    < 1e-14
            );
            assert!(
                (mechanics["drained_liquid_mass_kg"].as_f64().unwrap() - drained).abs() < 1e-14
            );
            assert!(
                (mechanics["exchange"]["outgoing_mass_kg"].as_f64().unwrap()
                    - evaporated
                    - drained)
                    .abs()
                    < 1e-14
            );
            for sample in heat["trace"].as_array().unwrap() {
                let w = &sample["surface_water"];
                let e = w["evaporated_liquid_kg"].as_f64().unwrap();
                let d = w["drained_liquid_kg"].as_f64().unwrap();
                let balance = w["remaining_liquid_kg"].as_f64().unwrap() + e + d
                    - w["initial_liquid_kg"].as_f64().unwrap()
                    - w["supplied_liquid_kg"].as_f64().unwrap();
                assert!(balance.abs() < 1e-14);
                assert!(
                    (sample["mechanical_coupling"]["drained_liquid_kg"]
                        .as_f64()
                        .unwrap()
                        - d)
                        .abs()
                        < 1e-14
                );
                assert!(sample["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
            }
            assert!(heat["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "qualified")["readings"]["textile_water_drained_mass_kg"]
                    ["value"],
                water["drained_liquid_kg"]
            );
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["status"],
                "refused"
            );
        },
    );
}

#[test]
fn finite_vapor_inventory_replays_humidity_feedback_and_coupled_ledgers_in_native_and_portable_decisions()
 {
    use ftx_wasm::materials::scenario::on_model;

    let (pattern, mut study, mut single) = inputs();
    let capacitance = 1e-15;
    let initial_pressure = 1000.0;
    let initial_vapor = capacitance * initial_pressure;
    let reservoir = json!({"schema":"ftx-textile-vapor-reservoir/1",
        "model":"isothermal_constant_vapor_capacitance/1",
        "vapor_capacitance_kg_pa":capacitance,"initial_vapor_mass_kg":initial_vapor,
        "temperature_c":20.,"pressure_domain_pa":[0.,10000.],
        "max_iterations":128,"mass_tolerance_kg":1e-18,
        "source":{"reference":"test:selected-body-finite-vapor","accessed_on":"2026-11-01",
            "note":"Synthetic tiny isothermal inventory for an exhaustion control; no measured atmosphere or textile claim"},
        "evidence":"estimate","allow_estimates":true,"method":"Explicit finite mass per pressure and fixed effective enthalpy",
        "qualification":"Artificial well-mixed constant capacitance over [0,10000] Pa at 20 C, with constant latent plus cp_liquid effective sensible enthalpy; no gas heat capacity or inferred ideal-gas law"});
    let water = &mut single["motion"]["transient_surface"]["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/5");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water
        .as_object_mut()
        .unwrap()
        .remove("outside_vapor_pressure_pa");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.);
    // The constant zero curve isolates the inventory feedback from temperature-dependent vapor
    // pressure. It is an artificial constitutive control, not a physical saturation-pressure law.
    water["wet_vapor_pressure_pa"] = json!([[-20., 0.], [80., 0.]]);
    water["qualification"] = json!(
        "Synthetic fixed dry laws and artificial zero wet pressure over [-20,80] C and [0,1e-5] kg/m2; not measured condensation"
    );
    water["supply"] = json!({"schema":"ftx-textile-liquid-supply/1",
        "bindings":{"band":{"rate_kg_m2_s":[0.],"temperature_c":[20.]}},
        "source":{"reference":"test:finite-vapor-zero-feed","accessed_on":"2026-11-01",
            "note":"Explicit zero liquid delivery isolates the shared finite vapor stock"},
        "evidence":"estimate","allow_estimates":true,"method":"Declared zero co-moving liquid feed"});
    water["condensation"] = json!({"schema":"ftx-textile-condensation/1","vapor_temperature_c":[20.],
        "source":{"reference":"test:finite-vapor-condensation","accessed_on":"2026-11-01",
            "note":"Synthetic reverse Ret, wet/dry nucleation and effective vapor enthalpy only"},
        "evidence":"estimate","allow_estimates":true,"method":"Artificial bidirectional free-film transfer",
        "qualification":"Exact artificial Ret in both directions across the declared pressure, temperature and loading domains; constant latent plus cp_liquid sensible convention"});
    water["vapor_reservoir"] = reservoir.clone();
    let material_lock = water["bindings"]["band"]["material_sha256"].clone();
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_condensed_mass_kg","direction":"minimize"}]);
    study["comparison"]["constraints"][0] =
        json!({"metric":"textile_water_remaining_mass_kg","minimum":0.});
    qualify_mechanics(&pattern, &study, &mut single, true);

    // The same real sewn geometry and source-qualified Ret against a fixed-pressure atmosphere
    // would draw far more than the finite initial stock. This is a production numerical control.
    let mut infinite = single.clone();
    let water = &mut infinite["motion"]["transient_surface"]["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/3");
    water.as_object_mut().unwrap().remove("vapor_reservoir");
    water["outside_vapor_pressure_pa"] = json!([initial_pressure]);
    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":receipt(&digest),
        "arm_abduction_deg":35.0});
    let baseline: Value = serde_json::from_str(
        &on_model(
            &model,
            &digest,
            &pattern,
            &study.to_string(),
            &infinite.to_string(),
            &body.to_string(),
            |_| {},
        )
        .unwrap(),
    )
    .unwrap();
    let original = &keyed(&baseline["simulations"], "qualified")["evaluation"]["result"];
    let baseline_motion = &original["motion"];
    assert_eq!(baseline_motion["status"], "available", "{baseline_motion}");
    let baseline_water = &baseline_motion["result"]["transient_surface"]["result"]["surface_water"];
    assert!(baseline_water["condensed_liquid_kg"].as_f64().unwrap() > 100. * initial_vapor);

    replay(
        &pattern,
        &study,
        single,
        "FTX_FINITE_VAPOR_RESERVOIR_REPLAY",
        |report| {
            let simulated = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let motion = &simulated["motion"]["result"];
            let heat = &motion["transient_surface"]["result"];
            let water = &heat["surface_water"];
            let gas = &water["vapor_reservoir"];
            let mechanics = &motion["liquid_mechanics"];
            assert_eq!(water["schema"], "ftx-textile-surface-water-result/5");
            assert_eq!(water["request"]["vapor_reservoir"], reservoir);
            assert!(water["request"].get("outside_vapor_pressure_pa").is_none());
            assert_eq!(
                water["request"]["bindings"]["band"]["material_sha256"],
                material_lock
            );
            assert_eq!(heat["mechanical_coupling"], *mechanics);
            assert_eq!(
                mechanics["qualification"],
                heat["request"]["mechanical_coupling"]
            );
            assert_eq!(
                simulated["drape"]["material"],
                original["drape"]["material"]
            );
            assert_eq!(simulated["positions_sha256"], original["positions_sha256"]);
            assert_eq!(
                report["scenario"]["body_fit"],
                baseline["scenario"]["body_fit"]
            );
            assert_eq!(
                report["scenario"]["body_geometry_sha256"],
                baseline["scenario"]["body_geometry_sha256"]
            );
            assert_eq!(
                motion["initial_sample"]["body_positions_m"],
                baseline_motion["result"]["initial_sample"]["body_positions_m"]
            );

            let condensed = water["condensed_liquid_kg"].as_f64().unwrap();
            assert!(condensed > 0.99 * initial_vapor && condensed <= initial_vapor);
            assert!(gas["remaining_vapor_mass_kg"].as_f64().unwrap() < initial_vapor * 1e-6);
            assert!(gas["vapor_pressure_pa"].as_f64().unwrap() < 0.001);
            assert_eq!(gas["elapsed_seconds"], motion["duration_s"]);
            assert_eq!(water["initial_liquid_kg"], 0.);
            assert_eq!(water["supplied_liquid_kg"], 0.);
            assert_eq!(water["evaporated_liquid_kg"], 0.);
            assert!(
                (mechanics["remaining_liquid_mass_kg"].as_f64().unwrap() - condensed).abs() < 1e-23
            );
            assert!(
                (mechanics["exchange"]["incoming_mass_kg"].as_f64().unwrap() - condensed).abs()
                    < 1e-23
            );
            assert_eq!(mechanics["exchange"]["outgoing_mass_kg"], 0.);

            let trace = heat["trace"].as_array().unwrap();
            assert!(trace.len() >= 2);
            let first_condensed = trace[0]["surface_water"]["condensed_liquid_kg"]
                .as_f64()
                .unwrap();
            assert!(first_condensed > 0.);
            assert!(
                condensed - first_condensed < first_condensed * 0.01,
                "depleted humidity must throttle subsequent condensation"
            );
            let mut previous_pressure = initial_pressure;
            for sample in trace.iter().chain(std::iter::once(heat)) {
                let w = &sample["surface_water"];
                let gas = &w["vapor_reservoir"];
                let remaining_vapor = gas["remaining_vapor_mass_kg"].as_f64().unwrap();
                let pressure = gas["vapor_pressure_pa"].as_f64().unwrap();
                assert!(pressure >= 0. && pressure <= previous_pressure);
                previous_pressure = pressure;
                assert!((remaining_vapor - capacitance * pressure).abs() < 1e-25);
                let mass_error =
                    remaining_vapor + w["remaining_liquid_kg"].as_f64().unwrap() - initial_vapor;
                assert!(
                    mass_error.abs() < 1e-23,
                    "combined vapor/liquid inventory {mass_error}"
                );
                assert!(gas["mass_balance_error_kg"].as_f64().unwrap().abs() < 1e-23);
                let vapor_storage = gas["vapor_enthalpy_change_j"].as_f64().unwrap();
                let thermostat = gas["isothermal_heat_removed_j"].as_f64().unwrap();
                let incoming = gas["net_vapor_enthalpy_received_j"].as_f64().unwrap();
                assert!((vapor_storage + thermostat - incoming).abs() < 1e-15);
                let energy_error = sample["stored_change_j"].as_f64().unwrap()
                    + w["liquid_stored_change_j"].as_f64().unwrap()
                    + vapor_storage
                    + thermostat
                    - sample["net_boundary_energy_j"].as_f64().unwrap();
                assert!(
                    energy_error.abs() < 1e-8,
                    "combined cloth/liquid/vapor energy {energy_error}"
                );
                assert!(sample["balance_error_j"].as_f64().unwrap().abs() < 1e-8);
            }
            assert_eq!(
                keyed(&report["comparison"]["alternatives"], "qualified")["readings"]["textile_water_condensed_mass_kg"]
                    ["value"],
                water["condensed_liquid_kg"]
            );
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["status"],
                "refused"
            );
            assert_eq!(heat["physical_validation_claim"], false);
        },
    );
}

#[test]
fn finite_vapor_ambient_exchange_replays_in_native_and_portable_decisions() {
    ambient_vapor_exchange_workflow(false);
}

#[test]
fn finite_vapor_scheduled_ambient_replays_in_native_portable_and_named_case_decisions() {
    ambient_vapor_exchange_workflow(true);
}

fn ambient_vapor_exchange_workflow(scheduled: bool) {
    let (pattern, mut study, mut single) = inputs();
    // For the three-interval scheduled case (humid -> dry outflow -> renewed humid inflow),
    // scale the synthetic reservoir capacitance and exchange conductances so the dry second
    // interval does not drain vapor pressure 11 orders of magnitude below welded cloth inertia
    // precision (`m_dry * f64::EPSILON`). Initial pressure remains 1000 Pa.
    let initial_vapor = if scheduled { 1e-10 } else { 1e-12 };
    let capacitance = if scheduled { 1e-13 } else { 1e-15 };
    let ambient = json!({"schema":"ftx-textile-vapor-exchange/1",
        "model":"linear_pressure_vapor_exchange/1","conductance_kg_pa_s":if scheduled { 2e-10 } else { 1e-11 },
        "ambient_vapor_pressure_pa":1000.,"ambient_temperature_c":40.,
        "reservoir_pressure_domain_pa":[0.,10000.],
        "source":{"reference":"test:selected-body-ambient-vapor","accessed_on":"2026-11-01",
            "note":"Synthetic conductance and incoming temperature; no empirical ventilation claim"},
        "evidence":"estimate","allow_estimates":true,"method":"Explicit pressure-driven mass transfer",
        "qualification":"Artificial constant conductance over the complete pressure domain and motion history"});
    let mut ambient_schedule = vec![ambient.clone(); 3];
    ambient_schedule[1]["conductance_kg_pa_s"] = json!(4e-10);
    ambient_schedule[1]["ambient_vapor_pressure_pa"] = json!(0.);
    ambient_schedule[1]["ambient_temperature_c"] = json!(10.);
    ambient_schedule[1]["source"]["reference"] = json!("test:selected-body-dry-ambient");
    ambient_schedule[2]["conductance_kg_pa_s"] = json!(6e-10);
    ambient_schedule[2]["ambient_temperature_c"] = json!(30.);
    ambient_schedule[2]["source"]["reference"] = json!("test:selected-body-renewed-ambient");
    if scheduled {
        single["motion"]["keyframes"] = json!([
            {"time_s":0.001,"arm_abduction_deg":35.},
            {"time_s":0.002,"arm_abduction_deg":35.},
            {"time_s":0.003,"arm_abduction_deg":35.}
        ]);
        let boundary = single["motion"]["transient_surface"]["boundaries"][0].clone();
        single["motion"]["transient_surface"]["boundaries"] = json!(vec![boundary; 3]);
    }
    let water = &mut single["motion"]["transient_surface"]["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/5");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water
        .as_object_mut()
        .unwrap()
        .remove("outside_vapor_pressure_pa");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.);
    water["wet_vapor_pressure_pa"] = json!([[-20., 0.], [80., 0.]]);
    water["qualification"] = json!(
        "Artificial zero wet pressure over [-20,80] C and [0,1e-5] kg/m2; not measured condensation"
    );
    water["supply"] = json!({"schema":"ftx-textile-liquid-supply/1",
        "bindings":{"band":{"rate_kg_m2_s":[0.],"temperature_c":[20.]}},
        "source":{"reference":"test:ambient-vapor-zero-feed","accessed_on":"2026-11-01",
            "note":"Zero liquid delivery isolates the independently sourced vapor exchange"},
        "evidence":"estimate","allow_estimates":true,"method":"Declared zero liquid feed"});
    water["condensation"] = json!({"schema":"ftx-textile-condensation/1","vapor_temperature_c":[20.],
        "source":{"reference":"test:ambient-vapor-condensation","accessed_on":"2026-11-01",
            "note":"Synthetic reverse Ret and effective vapor enthalpy only"},
        "evidence":"estimate","allow_estimates":true,"method":"Artificial bidirectional free-film transfer",
        "qualification":"Exact artificial Ret in both directions over the declared pressure, temperature and loading domains"});
    water["vapor_reservoir"] = json!({"schema":"ftx-textile-vapor-reservoir/1",
        "model":"isothermal_constant_vapor_capacitance/1","vapor_capacitance_kg_pa":capacitance,
        "initial_vapor_mass_kg":initial_vapor,"temperature_c":20.,"pressure_domain_pa":[0.,10000.],
        "max_iterations":128,"mass_tolerance_kg":1e-18,"ambient_exchange":ambient,
        "source":{"reference":"test:ambient-vapor-storage","accessed_on":"2026-11-01",
            "note":"Synthetic finite isothermal storage; no gas equation inferred"},
        "evidence":"estimate","allow_estimates":true,"method":"Explicit mass per pressure",
        "qualification":"Artificial constant capacitance at 20 C over the complete pressure domain"});
    if scheduled {
        water["supply"]["bindings"]["band"]["rate_kg_m2_s"] = json!([0., 0., 0.]);
        water["supply"]["bindings"]["band"]["temperature_c"] = json!([20., 20., 20.]);
        water["condensation"]["vapor_temperature_c"] = json!([20., 20., 20.]);
        let reservoir = &mut water["vapor_reservoir"];
        reservoir["schema"] = json!("ftx-textile-vapor-reservoir/2");
        reservoir
            .as_object_mut()
            .unwrap()
            .remove("ambient_exchange");
        reservoir["ambient_exchange_by_interval"] = json!(ambient_schedule);
    }
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_final_vapor_pressure_pa","direction":"minimize"},
        {"metric":"textile_water_condensed_mass_kg","direction":"minimize"},
        {"metric":"textile_water_ambient_vapor_inflow_mass_kg","direction":"minimize"},
        {"metric":"textile_water_ambient_vapor_outflow_mass_kg","direction":"minimize"}]);
    study["comparison"]["constraints"] = json!([
        {"metric":"textile_water_remaining_mass_kg","minimum":0.},
        {"metric":"textile_water_ambient_vapor_inflow_mass_kg","minimum":0.},
        {"metric":"textile_water_ambient_vapor_outflow_mass_kg","minimum":0.}]);
    qualify_mechanics(&pattern, &study, &mut single, true);
    replay(
        &pattern,
        &study,
        single,
        if scheduled {
            "FTX_SCHEDULED_AMBIENT_VAPOR_REPLAY"
        } else {
            "FTX_AMBIENT_VAPOR_EXCHANGE_REPLAY"
        },
        |report| {
            let result = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let motion = &result["motion"]["result"];
            let heat = &motion["transient_surface"]["result"];
            let water = &heat["surface_water"];
            let gas = &water["vapor_reservoir"];
            let mechanics = &motion["liquid_mechanics"];
            if scheduled {
                assert_eq!(gas["schema"], "ftx-textile-vapor-reservoir-result/2");
                assert_eq!(
                    water["request"]["vapor_reservoir"]["ambient_exchange_by_interval"],
                    json!(ambient_schedule)
                );
                assert!(
                    water["request"]["vapor_reservoir"]
                        .get("ambient_exchange")
                        .is_none()
                );
            } else {
                assert_eq!(
                    water["request"]["vapor_reservoir"]["ambient_exchange"],
                    ambient
                );
            }
            assert!(water["condensed_liquid_kg"].as_f64().unwrap() > initial_vapor);
            assert_eq!(water["supplied_liquid_kg"], 0.);
            assert_eq!(water["evaporated_liquid_kg"], 0.);
            assert_eq!(heat["mechanical_coupling"], *mechanics);
            assert!(
                (mechanics["remaining_liquid_mass_kg"].as_f64().unwrap()
                    - water["remaining_liquid_kg"].as_f64().unwrap())
                .abs()
                    < 1e-23
            );
            for sample in heat["trace"]
                .as_array()
                .unwrap()
                .iter()
                .chain(std::iter::once(heat))
            {
                let w = &sample["surface_water"];
                let gas = &w["vapor_reservoir"];
                let exchange = &gas["ambient_exchange"];
                let incoming = exchange["incoming_vapor_mass_kg"].as_f64().unwrap();
                let outgoing = exchange["outgoing_vapor_mass_kg"].as_f64().unwrap();
                let ambient_j = exchange["net_vapor_enthalpy_received_j"].as_f64().unwrap();
                let storage = gas["vapor_enthalpy_change_j"].as_f64().unwrap();
                let thermostat = gas["isothermal_heat_removed_j"].as_f64().unwrap();
                let textile_j = gas["net_vapor_enthalpy_received_j"].as_f64().unwrap();
                assert!(incoming > 0.);
                if scheduled {
                    assert_eq!(exchange["schema"], "ftx-textile-vapor-exchange-result/2");
                    let intervals = exchange["intervals"].as_array().unwrap();
                    assert_eq!(intervals.len(), 3);
                    let elapsed = gas["elapsed_seconds"].as_f64().unwrap();
                    for (index, row) in intervals.iter().enumerate() {
                        assert_eq!(row["schema"], "ftx-textile-vapor-exchange-result/1");
                        assert_eq!(row["interval"], index);
                        let seconds = (elapsed - index as f64 * 0.001).clamp(0., 0.001);
                        assert!((row["elapsed_seconds"].as_f64().unwrap() - seconds).abs() < 1e-17);
                        let source = &ambient_schedule[index];
                        let conductance = source["conductance_kg_pa_s"].as_f64().unwrap();
                        let incoming_temperature =
                            source["ambient_temperature_c"].as_f64().unwrap();
                        let in_mass = row["incoming_vapor_mass_kg"].as_f64().unwrap();
                        let out_mass = row["outgoing_vapor_mass_kg"].as_f64().unwrap();
                        assert!(
                            (in_mass
                                - conductance * row["inward_pressure_time_pa_s"].as_f64().unwrap())
                            .abs()
                                < 1e-23
                        );
                        assert!(
                            (out_mass
                                - conductance
                                    * row["outward_pressure_time_pa_s"].as_f64().unwrap())
                            .abs()
                                < 1e-23
                        );
                        assert!(
                            (row["incoming_vapor_enthalpy_j"].as_f64().unwrap()
                                - in_mass * (2500000. + 4200. * incoming_temperature))
                                .abs()
                                < 1e-15
                        );
                        assert!(
                            (row["outgoing_vapor_enthalpy_j"].as_f64().unwrap()
                                - out_mass * (2500000. + 4200. * 20.))
                                .abs()
                                < 1e-15
                        );
                        if seconds == 0. {
                            assert_eq!(in_mass, 0.);
                            assert_eq!(out_mass, 0.);
                        } else if index == 1 {
                            assert_eq!(in_mass, 0.);
                            assert!(out_mass > 0.);
                        } else {
                            assert!(in_mass > 0.);
                            assert_eq!(out_mass, 0.);
                        }
                    }
                    for field in [
                        "incoming_vapor_mass_kg",
                        "outgoing_vapor_mass_kg",
                        "net_vapor_received_kg",
                        "incoming_vapor_enthalpy_j",
                        "outgoing_vapor_enthalpy_j",
                        "net_vapor_enthalpy_received_j",
                        "reservoir_pressure_time_pa_s",
                        "inward_pressure_time_pa_s",
                        "outward_pressure_time_pa_s",
                    ] {
                        let sum: f64 = intervals
                            .iter()
                            .map(|row| row[field].as_f64().unwrap())
                            .sum();
                        let actual = exchange[field].as_f64().unwrap();
                        assert!(
                            (actual - sum).abs() <= 1e-13 * actual.abs().max(sum.abs()),
                            "{field}: {actual} != {sum}"
                        );
                    }
                } else {
                    assert_eq!(outgoing, 0.);
                    assert!(
                        (incoming
                            - 1e-11 * exchange["inward_pressure_time_pa_s"].as_f64().unwrap())
                        .abs()
                            < 1e-23
                    );
                }
                assert!(
                    (gas["remaining_vapor_mass_kg"].as_f64().unwrap()
                        + w["remaining_liquid_kg"].as_f64().unwrap()
                        - initial_vapor
                        - incoming
                        + outgoing)
                        .abs()
                        < 1e-23
                );
                assert!((storage + thermostat - textile_j - ambient_j).abs() < 1e-15);
                let energy = sample["stored_change_j"].as_f64().unwrap()
                    + w["liquid_stored_change_j"].as_f64().unwrap()
                    + storage
                    + thermostat
                    - ambient_j
                    - sample["net_boundary_energy_j"].as_f64().unwrap();
                assert!(
                    energy.abs() < 1e-8,
                    "combined open-reservoir energy {energy}"
                );
            }
            let readings = &keyed(&report["comparison"]["alternatives"], "qualified")["readings"];
            assert_eq!(
                readings["textile_water_final_vapor_pressure_pa"]["value"],
                gas["vapor_pressure_pa"]
            );
            assert_eq!(
                readings["textile_water_ambient_vapor_inflow_mass_kg"]["value"],
                gas["ambient_exchange"]["incoming_vapor_mass_kg"]
            );
            assert_eq!(
                readings["textile_water_ambient_vapor_inflow_mass_kg"]["unit"],
                "kg"
            );
            assert_eq!(
                readings["textile_water_ambient_vapor_outflow_mass_kg"]["value"],
                gas["ambient_exchange"]["outgoing_vapor_mass_kg"]
            );
            assert_eq!(
                readings["textile_water_ambient_vapor_outflow_mass_kg"]["unit"],
                "kg"
            );
            if scheduled {
                assert!(
                    readings["textile_water_ambient_vapor_outflow_mass_kg"]["value"]
                        .as_f64()
                        .unwrap()
                        > 0.
                );
            } else {
                assert_eq!(
                    readings["textile_water_ambient_vapor_outflow_mass_kg"]["value"],
                    0.
                );
            }
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["status"],
                "refused"
            );
            assert_eq!(heat["physical_validation_claim"], false);
        },
    );
}

#[test]
fn finite_liquid_supply_replays_shared_depletion_native_portable_and_named_cases() {
    let (pattern, mut study, mut single) = inputs();
    let mut source: Value = serde_json::from_str(&pattern).unwrap();
    let mut outer = source["pieces"][0].clone();
    let outer_width = std::f64::consts::TAU * 210.0;
    outer["id"] = json!("outer");
    outer["vertices"]["b"][0] = json!(outer_width);
    outer["vertices"]["c"][0] = json!(outer_width);
    outer["placement"]["radius_mm"] = json!(210.0);
    outer["placement"]["x0"] = json!(outer_width / 2.0);
    source["pieces"].as_array_mut().unwrap().push(outer);
    source["seams"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"outer-join","a":"outer/right","b":"outer/left"}));
    let pattern = source.to_string();
    let band_area = std::f64::consts::TAU * 180.0 * 20.0 * 1e-6;
    let outer_area = outer_width * 20.0 * 1e-6;
    let depletion_time = 0.00075;
    let first_demand_rate = band_area * 0.001 + outer_area * 0.003;
    let initial_donor = depletion_time * first_demand_rate;
    single["motion"]["keyframes"] = json!([
        {"time_s":0.001,"arm_abduction_deg":35.0},
        {"time_s":0.002,"arm_abduction_deg":35.0}
    ]);
    let heat = &mut single["motion"]["transient_surface"];
    let boundary = heat["boundaries"][0].clone();
    heat["boundaries"] = json!([boundary, boundary]);
    let water = &mut heat["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/2");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.0);
    water["bindings"]["outer"] = water["bindings"]["band"].clone();
    water["outside_vapor_pressure_pa"] = json!([1000.0, 1000.0]);
    let supply = json!({"schema":"ftx-textile-liquid-supply/2",
        "bindings":{
            "band":{"rate_kg_m2_s":[0.001,0.005],"temperature_c":[40.0,40.0]},
            "outer":{"rate_kg_m2_s":[0.003,0.007],"temperature_c":[40.0,40.0]}},
        "source":{"reference":"test:two-piece-delivery-demand","accessed_on":"2026-11-20",
            "note":"Different synthetic reference-area demands, no measured pump or wearer claim"},
        "evidence":"estimate","allow_estimates":true,"method":"Prescribed reference-area delivery demand",
        "finite_reservoir":{"schema":"ftx-textile-liquid-reservoir/1",
            "model":"well_mixed_constant_temperature_liquid_inventory/1",
            "initial_liquid_mass_kg":initial_donor,"temperature_c":40.0,
            "source":{"reference":"test:one-shared-liquid-donor","accessed_on":"2026-11-20",
                "note":"One artificial stock shared by both pieces, not a stock per patch"},
            "evidence":"estimate","allow_estimates":true,"method":"Synthetic fixed-temperature liquid inventory",
            "qualification":"Artificial well-mixed liquid at 40 C with the declared constant specific heat and enthalpy reference throughout the 0.002 s history"}});
    water["supply"] = supply.clone();
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_supplied_mass_kg","direction":"minimize"},
        {"metric":"textile_water_requested_supply_mass_kg","direction":"minimize"},
        {"metric":"textile_water_unmet_supply_mass_kg","direction":"minimize"},
        {"metric":"textile_water_remaining_supply_mass_kg","direction":"maximize"},
        {"metric":"transient_surface_final_min_temperature_c","direction":"minimize"}]);
    study["comparison"]["constraints"] = json!([
        {"metric":"textile_water_remaining_mass_kg","minimum":0.0},
        {"metric":"textile_water_requested_supply_mass_kg","minimum":0.0},
        {"metric":"textile_water_unmet_supply_mass_kg","minimum":0.0},
        {"metric":"textile_water_remaining_supply_mass_kg","minimum":0.0,"maximum":0.0}]);
    qualify_mechanics(&pattern, &study, &mut single, true);
    let mechanics = &mut single["motion"]["transient_surface"]["mechanical_coupling"];
    mechanics["bindings"]["outer"] = mechanics["bindings"]["band"].clone();
    replay(
        &pattern,
        &study,
        single,
        "FTX_FINITE_LIQUID_SUPPLY_REPLAY",
        |report| {
            let result = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let motion = &result["motion"]["result"];
            let heat = &motion["transient_surface"]["result"];
            let water = &heat["surface_water"];
            let donor = &water["supply_reservoir"];
            let near = |actual: f64, expected: f64| {
                assert!(
                    (actual - expected).abs() <= 1e-11 * actual.abs().max(expected.abs()),
                    "{actual} != {expected}"
                );
            };
            assert_eq!(water["request"]["supply"], supply);
            assert_eq!(donor["schema"], "ftx-textile-liquid-reservoir-result/1");
            assert_eq!(donor["remaining_liquid_mass_kg"], 0.0);
            assert_eq!(donor["exhaustion_events"], 1);
            near(water["supplied_liquid_kg"].as_f64().unwrap(), initial_donor);
            let mut areas = std::collections::BTreeMap::<String, f64>::new();
            for (i, patch) in water["patches"].as_array().unwrap().iter().enumerate() {
                let instance = patch["instance"].as_str().unwrap();
                let rate = match instance {
                    "band" => 0.001,
                    "outer" => 0.003,
                    other => panic!("unexpected liquid owner {other}"),
                };
                let area = heat["model"]["patches"][i]["reference_area_m2"]
                    .as_f64()
                    .unwrap();
                *areas.entry(instance.into()).or_default() += area;
                // The common stop time is determined by both panels' original flat areas,
                // not their deformed area, traversal order or separate copies of the stock.
                let delivered = area * rate * depletion_time;
                near(patch["supplied_liquid_kg"].as_f64().unwrap(), delivered);
                near(
                    patch["supplied_liquid_sensible_energy_j"].as_f64().unwrap(),
                    delivered * 4200.0 * 40.0,
                );
            }
            assert_eq!(areas.len(), 2);
            near(areas["band"], band_area);
            near(areas["outer"], outer_area);
            for sample in heat["trace"].as_array().unwrap() {
                let time = sample["time_s"].as_f64().unwrap();
                let water = &sample["surface_water"];
                let donor = &water["supply_reservoir"];
                let delivered = first_demand_rate * time.min(depletion_time);
                near(water["supplied_liquid_kg"].as_f64().unwrap(), delivered);
                near(
                    donor["supplied_liquid_mass_kg"].as_f64().unwrap(),
                    delivered,
                );
                near(donor["elapsed_seconds"].as_f64().unwrap(), time);
                assert!(
                    (donor["remaining_liquid_mass_kg"].as_f64().unwrap() + delivered
                        - initial_donor)
                        .abs()
                        < 1e-18
                );
                let enthalpy = delivered * 4200.0 * 40.0;
                near(
                    donor["exported_liquid_enthalpy_j"].as_f64().unwrap(),
                    enthalpy,
                );
                near(
                    donor["liquid_enthalpy_change_j"].as_f64().unwrap(),
                    -enthalpy,
                );
                near(
                    water["supplied_liquid_sensible_energy_j"].as_f64().unwrap(),
                    enthalpy,
                );
                let total_water = donor["remaining_liquid_mass_kg"].as_f64().unwrap()
                    + water["remaining_liquid_kg"].as_f64().unwrap()
                    + water["evaporated_liquid_kg"].as_f64().unwrap();
                assert!((total_water - initial_donor).abs() < 1e-18);
                let energy = sample["stored_change_j"].as_f64().unwrap()
                    + water["liquid_stored_change_j"].as_f64().unwrap()
                    + water["exported_vapor_sensible_energy_j"].as_f64().unwrap()
                    + water["latent_energy_j"].as_f64().unwrap()
                    + donor["liquid_enthalpy_change_j"].as_f64().unwrap()
                    - sample["net_boundary_energy_j"].as_f64().unwrap();
                assert!(energy.abs() < 1e-8, "closed donor/textile energy {energy}");
                let second_demand_rate = band_area * 0.005 + outer_area * 0.007;
                let expected_requested = first_demand_rate * time.min(0.001)
                    + second_demand_rate * (time - 0.001).max(0.0);
                let expected_unmet = first_demand_rate
                    * (time.min(0.001) - depletion_time).max(0.0)
                    + second_demand_rate * (time - 0.001).max(0.0);
                near(
                    donor["requested_liquid_mass_kg"].as_f64().unwrap(),
                    expected_requested,
                );
                near(
                    donor["unmet_liquid_mass_kg"].as_f64().unwrap(),
                    expected_unmet,
                );
                assert!(donor["demand_balance_error_kg"].as_f64().unwrap().abs() < 1e-18);
                if time >= 0.001 {
                    assert_eq!(donor["remaining_liquid_mass_kg"], 0.0);
                    assert_eq!(donor["exhaustion_events"], 1);
                }
            }
            let mechanics = &motion["liquid_mechanics"];
            assert_eq!(heat["mechanical_coupling"], *mechanics);
            near(
                mechanics["exchange"]["incoming_mass_kg"].as_f64().unwrap(),
                initial_donor,
            );
            near(
                mechanics["remaining_liquid_mass_kg"].as_f64().unwrap(),
                water["remaining_liquid_kg"].as_f64().unwrap(),
            );
            let readings = &keyed(&report["comparison"]["alternatives"], "qualified")["readings"];
            assert_eq!(
                readings["textile_water_supplied_mass_kg"]["value"],
                water["supplied_liquid_kg"]
            );
            assert_eq!(
                readings["textile_water_requested_supply_mass_kg"]["value"],
                donor["requested_liquid_mass_kg"]
            );
            assert_eq!(
                readings["textile_water_unmet_supply_mass_kg"]["value"],
                donor["unmet_liquid_mass_kg"]
            );
            assert_eq!(
                readings["textile_water_remaining_supply_mass_kg"]["value"],
                donor["remaining_liquid_mass_kg"]
            );
            for metric in [
                "textile_water_requested_supply_mass_kg",
                "textile_water_unmet_supply_mass_kg",
                "textile_water_remaining_supply_mass_kg",
            ] {
                assert_eq!(readings[metric]["unit"], "kg");
            }
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["status"],
                "refused"
            );
            assert_eq!(heat["physical_validation_claim"], false);
        },
    );
}

#[test]
fn supplied_textile_water_replays_in_native_commands_and_portable_scenario_matrices() {
    let (pattern, mut study, mut single) = inputs();
    single["material_strain"] = json!({"schema":"ftx-material-strain/1",
        "instances":["band"],"max_triangle_samples":100000});
    single["contact_loads"] = json!({"schema":"ftx-contact-loads/1",
        "instances":["band"],"max_vertex_samples":100000,"max_pair_evaluations":1000000});
    // Exercise retained per-piece sources in the same native/portable comparisons.
    for variant in study["variants"].as_array_mut().unwrap() {
        let selection = variant["changes"]["default"].clone();
        variant["changes"]["pieces"] = json!({"band":selection});
    }
    let water = &mut single["motion"]["transient_surface"]["surface_water"];
    water["schema"] = json!("ftx-textile-surface-water/2");
    water
        .as_object_mut()
        .unwrap()
        .remove("replenishment_kg_m2_s");
    water["bindings"]["band"]["initial_liquid_kg_m2"] = json!(0.);
    let supply = json!({"schema":"ftx-textile-liquid-supply/1",
        "bindings":{"band":{"rate_kg_m2_s":[0.001],"temperature_c":[40.]}},
        "source":{"reference":"test:selected-body-liquid-feed","accessed_on":"2026-10-23",
            "note":"Synthetic delivery and temperature evidence; no wearer or garment validation"},
        "evidence":"estimate","allow_estimates":true,"method":"Prescribed reference-area delivery"});
    water["supply"] = supply.clone();
    study["comparison"]["objectives"] = json!([
        {"metric":"textile_water_supplied_mass_kg","direction":"minimize"},
        {"metric":"transient_surface_final_min_temperature_c","direction":"minimize"},
        {"metric":"motion_max_warp_green_strain","direction":"minimize"},
        {"metric":"motion_peak_body_contact_resultant_n","direction":"minimize"},
        {"metric":"motion_max_body_contact_vertex_force_n","direction":"minimize"},
        {"metric":"body_contact_resultant_n","direction":"minimize"},
        {"metric":"max_body_contact_vertex_force_n","direction":"minimize"}]);
    study["comparison"]["constraints"][0] =
        json!({"metric":"textile_water_remaining_mass_kg","minimum":0.});
    study["comparison"]["constraints"]
        .as_array_mut()
        .unwrap()
        .push(json!({"metric":"max_engineering_shear_green_strain","maximum":1.}));
    replay(
        &pattern,
        &study,
        single,
        "FTX_SUPPLIED_WATER_REPLAY",
        |report| {
            let result = &keyed(&report["simulations"], "qualified")["evaluation"]["result"];
            let outcome = &result["motion"]["result"]["transient_surface"];
            assert_eq!(outcome["status"], "available");
            let heat = &outcome["result"];
            let water = &heat["surface_water"];
            assert_eq!(water["schema"], "ftx-textile-surface-water-result/2");
            assert_eq!(water["request"]["supply"], supply);
            assert_eq!(water["initial_liquid_kg"], 0.);
            assert!(water["remaining_liquid_kg"].as_f64().unwrap() > 0.);
            assert!(water["evaporated_liquid_kg"].as_f64().unwrap() > 0.);
            let near = |actual: f64, expected: f64| {
                assert!(
                    (actual - expected).abs() <= 1e-11 * actual.abs().max(expected.abs()),
                    "{actual} != {expected}"
                );
            };
            let mut area = 0.;
            for (i, patch) in water["patches"].as_array().unwrap().iter().enumerate() {
                let reference_area = heat["model"]["patches"][i]["reference_area_m2"]
                    .as_f64()
                    .unwrap();
                area += reference_area;
                near(
                    patch["supplied_liquid_kg"].as_f64().unwrap(),
                    reference_area * 0.001 * 0.001,
                );
                near(
                    patch["supplied_liquid_sensible_energy_j"].as_f64().unwrap(),
                    reference_area * 0.001 * 0.001 * 4200. * 40.,
                );
            }
            for sample in heat["trace"].as_array().unwrap() {
                let w = &sample["surface_water"];
                let supplied = area * 0.001 * sample["time_s"].as_f64().unwrap();
                near(w["supplied_liquid_kg"].as_f64().unwrap(), supplied);
                near(
                    w["supplied_liquid_sensible_energy_j"].as_f64().unwrap(),
                    supplied * 4200. * 40.,
                );
                near(
                    w["remaining_liquid_kg"].as_f64().unwrap()
                        + w["evaporated_liquid_kg"].as_f64().unwrap(),
                    supplied,
                );
                let energy = sample["stored_change_j"].as_f64().unwrap()
                    + w["liquid_stored_change_j"].as_f64().unwrap()
                    + w["exported_vapor_sensible_energy_j"].as_f64().unwrap()
                    + w["latent_energy_j"].as_f64().unwrap()
                    - w["supplied_liquid_sensible_energy_j"].as_f64().unwrap()
                    - sample["net_boundary_energy_j"].as_f64().unwrap();
                assert!(
                    energy.abs() < 1e-10,
                    "supplied-film energy residual {energy}"
                );
            }
            let readings = &keyed(&report["comparison"]["alternatives"], "qualified")["readings"];
            assert!(
                readings["textile_water_supplied_mass_kg"]["value"]
                    .as_f64()
                    .unwrap()
                    > 0.
            );
            assert_eq!(
                readings["textile_water_supplied_mass_kg"]["value"],
                water["supplied_liquid_kg"]
            );
            assert_eq!(result["material_strain"]["status"], "available");
            assert_eq!(result["contact_loads"]["status"], "available");
            let material = &result["drape"]["material"];
            assert_eq!(material["basis"], "per_piece_characterization");
            let material_hash =
                ftx_core::receipt::sha256_hex(&serde_json::to_vec(material).unwrap());
            assert_eq!(
                result["drape"]["contact_diagnostics"]["final_reactions"]["result"]["material_report_sha256"],
                material_hash
            );
            assert_eq!(
                result["contact_loads"]["result"]["source"]["material_report_sha256"],
                material_hash
            );
            assert_eq!(
                result["contact_loads"]["result"]["source"]["instances"]["band"],
                material["instances"][0]["record_sha256"]
            );
            let contact = &result["motion"]["result"]["contact_loads"];
            assert_eq!(contact["status"], "available", "{contact}");
            for (metric, field) in [
                (
                    "motion_peak_body_contact_resultant_n",
                    "peak_body_resultant_n",
                ),
                (
                    "motion_max_body_contact_vertex_force_n",
                    "max_body_vertex_force_n",
                ),
            ] {
                assert_eq!(readings[metric]["value"], contact["result"][field]);
                assert_eq!(readings[metric]["unit"], "N");
            }
            assert_eq!(
                readings["body_contact_resultant_n"]["value"],
                result["contact_loads"]["result"]["peak_body_resultant_n"]
            );
            assert_eq!(
                readings["max_body_contact_vertex_force_n"]["value"],
                result["contact_loads"]["result"]["max_body_vertex_force_n"]
            );
            let strain = &result["motion"]["result"]["material_strain"];
            assert_eq!(strain["status"], "available");
            assert_eq!(
                readings["motion_max_warp_green_strain"]["value"],
                strain["result"]["green_strain_range"][0][1]
            );
            assert_eq!(
                readings["max_engineering_shear_green_strain"]["value"],
                result["material_strain"]["result"]["green_strain_range"][2][1]
            );
            assert_eq!(
                keyed(&report["simulations"], "missing-ret")["evaluation"]["result"]["motion"]["result"]
                    ["transient_surface"]["status"],
                "refused"
            );
        },
    );
}

#[test]
fn regional_strain_and_contact_limits_replay_native_portable_and_named_cases() {
    use ftx_wasm::materials::scenario::on_model;

    let (pattern, mut study, mut single) = inputs();
    study["variants"].as_array_mut().unwrap().truncate(1);
    // This case needs only the actual cloth and contact producers; thermal qualifications
    // cannot supply or prevent a regional mechanical decision.
    single.as_object_mut().unwrap().remove("surface");
    single.as_object_mut().unwrap().remove("coverage");
    single["motion"]
        .as_object_mut()
        .unwrap()
        .remove("transient_surface");
    let width = std::f64::consts::TAU * 180.0;
    let region = |id: &str, left: f64, right: f64| {
        json!({"id":id,"instance":"band","selector":{
            "kind":"whole_triangle_centroid",
            "polygon_mm":[[left,0.0],[right,0.0],[right,20.0],[left,20.0]]}})
    };
    let regions = json!([
        region("short-zone", 0.0, 0.2 * width),
        region("long-zone", 0.4 * width, 0.9 * width)
    ]);
    single["material_strain"] = json!({"schema":"ftx-material-strain/2",
        "regions":regions,"max_triangle_samples":100000});
    single["contact_loads"] = json!({"schema":"ftx-contact-loads/2",
        "regions":regions,"max_vertex_samples":100000,"max_pair_evaluations":1000000});
    let metrics = [
        "max_warp_green_strain",
        "motion_max_warp_green_strain",
        "body_contact_sum_vertex_force_n",
        "motion_peak_body_contact_sum_vertex_force_n",
    ];
    study["comparison"] = json!({"basis":"nominal","objectives":metrics.map(|metric|
        json!({"metric":metric,"direction":"minimize"}))});

    let bytes = model_bytes_with_rig(true);
    let digest = sha256_hex(&bytes);
    let model = ftx_wasm::fold::load_body(&bytes).unwrap();
    let body = json!({"schema":"ftx-scenario-body/1","accepted_body_fit":receipt(&digest),
        "arm_abduction_deg":35.0});
    let run_portable = |request: &Value, scenario: &Value| -> Value {
        serde_json::from_str(
            &on_model(
                &model,
                &digest,
                &pattern,
                &request.to_string(),
                &scenario.to_string(),
                &body.to_string(),
                |_| {},
            )
            .unwrap(),
        )
        .unwrap()
    };
    let baseline = run_portable(&study, &single);
    let baseline_decision = keyed(&baseline["comparison"]["alternatives"], "qualified");
    assert_eq!(baseline_decision["eligible"], true, "{baseline_decision}");
    assert!(baseline_decision.get("regional_readings").is_none());
    let simulated = &keyed(&baseline["simulations"], "qualified")["evaluation"]["result"];
    let source_reports = [
        &simulated["material_strain"]["result"],
        &simulated["motion"]["result"]["material_strain"]["result"],
        &simulated["contact_loads"]["result"],
        &simulated["motion"]["result"]["contact_loads"]["result"],
    ];
    let mut expected = json!({});
    let mut constraints = Vec::new();
    for (zone, margin) in [("short-zone", 0.1), ("long-zone", 0.2)] {
        for (index, (metric, report)) in metrics.iter().zip(source_reports).enumerate() {
            let value = if index < 2 {
                report["regions"][zone]["green_strain_range"][0][1]
                    .as_f64()
                    .unwrap()
            } else {
                report["regions"][zone]["peak_body_sum_vertex_force_n"]
                    .as_f64()
                    .unwrap()
            };
            expected[zone][metric] = json!(value);
            constraints.push(json!({"metric":metric,"region":zone,"basis":"nominal",
                "minimum":value,"maximum":value + margin}));
        }
    }
    study["comparison"]["constraints"] = json!(constraints);
    let accepted_policy = study["comparison"].clone();
    let mut too_tight = accepted_policy.clone();
    too_tight["constraints"][0] = json!({"metric":metrics[0],"region":"short-zone",
        "basis":"nominal","maximum":expected["short-zone"][metrics[0]].as_f64().unwrap() - 0.01});
    let mut missing = accepted_policy.clone();
    missing["constraints"][0]["region"] = json!("absent-zone");
    let matrix = json!({"schema":"ftx-drape-scenario-matrix/1","max_evaluations":3,
    "cases":[
        {"key":"accepted-regions","scenario":single},
        {"key":"tight-region","scenario":single,"comparison":too_tight},
        {"key":"missing-region","scenario":single,"comparison":missing}
    ]});
    let dir = setup();
    std::fs::write(dir.join("model.ftxbody"), &bytes).unwrap();
    std::fs::write(dir.join("pattern.json"), &pattern).unwrap();
    save(&dir.join("study.json"), &study);
    save(&dir.join("body-input.json"), &body);
    for (name, scenario) in [("single", &single), ("matrix", &matrix)] {
        let report = run_portable(&study, scenario);
        let cases: Vec<_> = if name == "single" {
            vec![&report]
        } else {
            assert!(
                report["comparison"]["frontier"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            report["cases"].as_array().unwrap().iter().collect()
        };
        for (index, case) in cases.into_iter().enumerate() {
            let actual = &keyed(&case["simulations"], "qualified")["evaluation"]["result"];
            assert_eq!(
                actual, simulated,
                "constraints must not change production state"
            );
            let decision = keyed(&case["comparison"]["alternatives"], "qualified");
            assert_eq!(decision["eligible"], index == 0, "{decision}");
            // Union objectives remain available in every case, including a missing region.
            assert_eq!(decision["readings"], baseline_decision["readings"]);
            for zone in ["short-zone", "long-zone"] {
                for metric in metrics {
                    if index == 2 && zone == "short-zone" && metric == metrics[0] {
                        continue;
                    }
                    assert_eq!(
                        decision["regional_readings"][zone][metric]["value"],
                        expected[zone][metric],
                        "{zone} {metric}: {decision}"
                    );
                }
            }
            if index == 1 {
                let exclusions = decision["exclusions"].as_array().unwrap();
                assert_eq!(exclusions.len(), 1, "{decision}");
                let reason = exclusions[0]["message"].as_str().unwrap();
                assert!(reason.contains("short-zone") && reason.contains("violates"));
                assert!(!reason.contains("long-zone"));
            }
            if index == 2 {
                assert!(decision["regional_readings"]["absent-zone"].is_null());
                assert!(decision["constraint_violations"].is_null());
                assert!(!decision["exclusions"].as_array().unwrap().is_empty());
            }
        }
        save(&dir.join("scenario.json"), scenario);
        for (binary, prefix) in [
            (
                env!("CARGO_BIN_EXE_ftx"),
                &["--json", "materials", "scenario-study"][..],
            ),
            (env!("CARGO_BIN_EXE_ftx-materials"), &["scenario-study"][..]),
        ] {
            let output = Command::new(binary)
                .current_dir(&dir)
                .args(prefix)
                .args([
                    "pattern.json",
                    "study.json",
                    "scenario.json",
                    "body-input.json",
                    "model.ftxbody",
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let native: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(native.get("result").unwrap_or(&native), &report);
        }
    }
}
