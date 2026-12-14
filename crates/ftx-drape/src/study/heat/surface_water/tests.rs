use super::*;
use crate::{
    study::heat::{SurfaceHistory, SurfaceRequest},
    thermal::{DryThermalModel, surface::Patch},
};
use ftx_pattern::material_catalog::Selection;

fn fixture(loading: f64, step: f64) -> SurfaceHistory {
    let selected: Selection = serde_json::from_value(json!({"id":"surface-liquid-test","allow_estimates":true,
        "record":{"id":"surface-liquid-test","name":"Synthetic analytic film", "form":"woven",
            "sources":{"test":{"reference":"test:surface-water","accessed_on":"2026-10-23",
                "note":"Artificial conservation case, no measured textile or fluid values"}},
            "properties":{
                "areal_density":{"value":0.2,"unit":"kg/m2","evidence":"estimate","source":"test","method":"synthetic"},
                "specific_heat":{"value":1000.,"unit":"J/(kg*K)","evidence":"estimate","source":"test","method":"synthetic"},
                "thermal_resistance":{"value":0.4,"unit":"m2*K/W","evidence":"estimate","source":"test","method":"synthetic"},
                "vapor_resistance":{"value":8.,"unit":"m2*Pa/W","evidence":"estimate","source":"test","method":"synthetic"}
            }}})).unwrap();
    let record = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: vec![],
    }
    .resolve(&selected)
    .unwrap();
    let model = Surface::new(
        vec![DryThermalModel::new(vec![record.clone()], vec![], 1).unwrap()],
        3,
        vec![Patch {
            vertices: [0, 1, 2],
            reference_area_m2: 0.5,
            column: 0,
        }],
    )
    .unwrap();
    let water: Request = serde_json::from_value(json!({"schema":"ftx-textile-surface-water/1",
        "model":"inner_cell_equilibrium_free_film_frozen_properties/1",
        "bindings":{"sheet":{"material_sha256":record.sha256(),"initial_liquid_kg_m2":loading}},
        "maximum_liquid_loading_kg_m2":0.1,"liquid_specific_heat_j_kg_k":1000.,
        "latent_heat_j_kg":10000.,"enthalpy_reference_c":0.,
        "wet_vapor_pressure_pa":[[-20.,0.],[80.,10000.]],"outside_vapor_pressure_pa":[1000.],
        "inside_film_resistance_m2_pa_w":1.,"outside_film_resistance_m2_pa_w":1.,
        "replenishment_kg_m2_s":0.,"source":{"reference":"test:synthetic-free-liquid",
            "accessed_on":"2026-10-23","note":"Artificial fluid and applicability values only"},
        "evidence":"estimate","allow_estimates":true,"method":"Synthetic explicit rate and sensible outflow",
        "qualification":"Synthetic fixed material properties over [-20,80] degrees and [0,0.1] kg per reference square metre"})).unwrap();
    let policy: SurfaceRequest =
        serde_json::from_value(json!({"schema":"ftx-motion-surface-heat/1",
        "initial_temperature_c":20.,"cells_per_layer":1,"max_step_s":step,"max_cell_steps":100000,
        "surface_water":water,"boundaries":[{"inside_c":20.,"outside_c":20.,
            "inside_resistance_m2_k_w":1.,"outside_resistance_m2_k_w":1.}]}))
        .unwrap();
    let bound =
        Water::from_materials(water, &model, &[record], &["sheet".into()], &[0], &[20.]).unwrap();
    let mut history = SurfaceHistory::new(policy, model).unwrap();
    history.water = Some(bound);
    history
}

fn water_material(history: &SurfaceHistory) -> ResolvedMaterial {
    let source = history.model.snapshot()["columns"][0]["layers"][0].clone();
    let selection: Selection = serde_json::from_value(json!({
        "id":source["authored"]["id"], "record":source["authored"],
        "allow_estimates":source["allow_estimates"], "expected_sha256":source["sha256"]
    }))
    .unwrap();
    Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: vec![],
    }
    .resolve(&selection)
    .unwrap()
}

fn conditioned_fixture(base: SurfaceHistory) -> (SurfaceHistory, [Vec3; 6]) {
    let record = water_material(&base);
    let model = Surface::new(
        vec![
            DryThermalModel::new(vec![record.clone()], vec![], base.request.cells_per_layer)
                .unwrap(),
        ],
        6,
        vec![
            Patch {
                vertices: [0, 1, 2],
                reference_area_m2: 0.5,
                column: 0,
            },
            Patch {
                vertices: [3, 4, 5],
                reference_area_m2: 1.,
                column: 0,
            },
        ],
    )
    .unwrap();
    let instances = ["warm:0".to_owned(), "cold:0".to_owned()];
    let owners = [1, 0];
    let mut request = base.request;
    request.initial_temperature_c = 999.; // Unused, outside both water and variable dry domains.
    request.initial_instance_temperatures_c = Some(BTreeMap::from([
        (instances[0].clone(), 35.),
        (instances[1].clone(), 10.),
    ]));
    let water = request.surface_water.as_mut().unwrap();
    let binding = water.bindings.remove("sheet").unwrap();
    water.bindings = instances
        .iter()
        .map(|id| (id.clone(), binding.clone()))
        .collect();
    if let Some(supply) = &mut water.supply {
        let binding = supply.bindings.remove("sheet").unwrap();
        supply.bindings = instances
            .iter()
            .map(|id| (id.clone(), binding.clone()))
            .collect();
    }
    if let Some(drainage) = &mut water.drainage {
        let binding = drainage.bindings.remove("sheet").unwrap();
        drainage.bindings = instances
            .iter()
            .map(|id| (id.clone(), binding.clone()))
            .collect();
    }
    request.validate(1).unwrap();
    let water = request.surface_water.clone().unwrap();
    let mut history = SurfaceHistory::with_instances(request, model, &instances, &owners).unwrap();
    let initial: Vec<_> = history
        .state
        .temperature_c()
        .iter()
        .map(|cells| cells[0])
        .collect();
    history.water = Some(
        Water::from_materials(
            water,
            &history.model,
            &[record],
            &instances,
            &owners,
            &initial,
        )
        .unwrap(),
    );
    let positions = [
        Vec3::ZERO,
        Vec3::new(1., 0., 0.),
        Vec3::new(0., 1., 0.),
        Vec3::new(2., 0., 0.),
        Vec3::new(4., 0., 0.),
        Vec3::new(2., 1., 0.),
    ];
    (history, positions)
}

#[test]
fn instance_temperatures_preserve_liquid_enthalpy_in_every_uncoupled_phase_model() {
    for base in [
        fixture(0.01, 0.05),
        supplied_fixture(0.01, 0.05, vec![0.01], vec![25.]),
        condensing_fixture(0.01, 0.05, vec![4000.], vec![25.]),
        with_drainage(
            supplied_fixture(0.01, 0.05, vec![0.01], vec![25.]),
            vec![0.02],
        ),
        finite_fixture(0.01, 0.05, 1e-5, 4010.),
    ] {
        let (mut history, positions) = conditioned_fixture(base);
        assert_eq!(history.state.temperature_c(), &[vec![10.], vec![35.]]);
        near(
            finite_snapshot(&history)["liquid_stored_change_j"]
                .as_f64()
                .unwrap(),
            0.,
        );
        history
            .advance(&positions, 0.2, 0, 0, None, None, None)
            .unwrap();
        let report = finite_snapshot(&history);
        let water = history.water.as_ref().unwrap();
        let expected: f64 = [0.5, 1.]
            .iter()
            .zip([10., 35.])
            .enumerate()
            .map(|(i, (&area, initial))| {
                1000.
                    * (water.remaining[i] * history.state.temperature_c()[i][0]
                        - area * 0.01 * initial)
            })
            .sum();
        near(report["liquid_stored_change_j"].as_f64().unwrap(), expected);
        near(history.balance_error_j(), 0.);
        near(report["mass_balance_error_kg"].as_f64().unwrap(), 0.);
        if water.request.condensation.is_some() {
            assert!(water.condensed[0] > 0.);
            assert!(water.evaporated[1] > 0.);
        } else {
            assert!(water.evaporated[1] > 2. * water.evaporated[0]);
        }
        if water.vapor_reservoir.is_some() {
            finite_energy_balance(&history);
        }
    }
}

#[test]
fn mapped_wet_starts_retain_variable_dry_enthalpy_and_source_order() {
    let base = variable_fixture(fixture(0.05, 0.05), 2, [0.0025; 2], [0., 60.]);
    let (mut history, positions) = conditioned_fixture(base);
    assert_eq!(history.state.temperature_c(), &[vec![10.; 2], vec![35.; 2]]);
    history
        .advance(&positions, 0.2, 0, 0, None, None, None)
        .unwrap();
    // Independently integrate the authored Cp(T)=1000+20*T, with reference dry mass .2*A.
    let expected: f64 = history
        .state
        .temperature_c()
        .iter()
        .zip([10., 35.])
        .zip([0.5, 1.])
        .map(|((cells, initial), area)| {
            0.2 * area / 2.
                * cells
                    .iter()
                    .map(|&t| 1000. * (t - initial) + 10. * (t * t - initial * initial))
                    .sum::<f64>()
        })
        .sum();
    near(history.stored_j, expected);
    let result = history.finish("path", "initial", 0.2).unwrap();
    assert_eq!(result["initial_temperature_c"], 999.);
    assert_eq!(
        result["initial_condition"]["instance_temperature_c"],
        json!([35., 10.])
    );
    assert_eq!(
        result["initial_condition"]["triangle_instance"],
        json!([1, 0])
    );
    assert_eq!(
        result["initial_condition"]["temperature_range_c"],
        json!([10., 35.])
    );
    near(
        result["surface_water"]["mass_balance_error_kg"]
            .as_f64()
            .unwrap(),
        0.,
    );
}

#[test]
fn water_initial_temperatures_require_every_patch_and_the_qualified_domain() {
    let history = fixture(0., 0.1);
    let record = water_material(&history);
    let request = history.request.surface_water.as_ref().unwrap();
    for temperatures in [
        vec![],
        vec![20., 20.],
        vec![-20.01],
        vec![80.01],
        vec![f64::NAN],
    ] {
        assert!(
            Water::from_materials(
                request.clone(),
                &history.model,
                std::slice::from_ref(&record),
                &["sheet".into()],
                &[0],
                &temperatures,
            )
            .is_err()
        );
    }
    for temperature in [-20., 80.] {
        Water::from_materials(
            request.clone(),
            &history.model,
            std::slice::from_ref(&record),
            &["sheet".into()],
            &[0],
            &[temperature],
        )
        .unwrap();
    }
}

#[test]
fn mapped_water_starts_admit_direct_and_paired_mechanical_qualifications() {
    let mut request = fixture(0.01, 0.1).request;
    request.initial_instance_temperatures_c = Some(BTreeMap::from([("sheet".into(), 35.)]));
    request.validate(1).unwrap();
    let water = request.surface_water.take().unwrap();
    request.surface_water_alternatives = Some(vec![water.clone()]);
    request.validate(1).unwrap();
    request.surface_water_alternatives = None;
    request.surface_water = Some(water);
    let paired = coupled_alternatives_fixture(request);
    paired.validate(1).unwrap();
    let mut direct = paired.clone();
    let pair = direct
        .coupled_water_alternatives
        .take()
        .unwrap()
        .pop()
        .unwrap();
    direct.surface_water = Some(pair.surface_water);
    direct.mechanical_coupling = Some(pair.mechanical_coupling);
    direct.validate(1).unwrap();
    for mut policy in [direct, paired] {
        policy.initial_instance_temperatures_c = Some(BTreeMap::from([("sheet".into(), -274.)]));
        assert!(policy.validate(1).is_err());
    }
}

#[test]
fn mapped_coverage_still_refuses_every_liquid_policy_family() {
    let dry = json!({"schema":"ftx-motion-coverage-heat/1",
        "body_triangle_ids":[0],"instance_layers":{"sheet":"shell"},
        "settings":{"max_distance_m":0.1,"min_normal_cosine":0.9,
            "separation_tolerance_m":1e-9,"cells_per_layer":1,"interfaces":[]},
        "initial_temperature_c":20.,"initial_instance_temperatures_c":{"sheet":35.},
        "boundaries":[{"inside_c":35.,"outside_c":5.,
            "inside_resistance_m2_k_w":0.1,"outside_resistance_m2_k_w":0.2}],
        "exposed_boundaries":[null],"max_step_s":0.1,
        "max_cell_steps":100000,"max_geometry_operations":100000});
    serde_json::from_value::<crate::study::heat::coverage::Request>(dry.clone()).unwrap();
    for field in [
        "surface_water",
        "surface_water_alternatives",
        "coupled_water_alternatives",
        "mechanical_coupling",
    ] {
        let mut wet = dry.clone();
        wet[field] = json!({});
        assert!(serde_json::from_value::<crate::study::heat::coverage::Request>(wet).is_err());
    }
}

fn coupled_alternatives_fixture(mut surface: SurfaceRequest) -> SurfaceRequest {
    let water = surface.surface_water.take().unwrap();
    let qualification = json!({
        "schema":"ftx-evaporating-liquid-mechanics/1",
        "model":"co_moving_evaporation_frozen_mechanics/1",
        "material_report_sha256":"b".repeat(64),
        "bindings":{"sheet":{"material_sha256":water.bindings["sheet"].material_sha256,
            "maximum_liquid_loading_kg_m2":0.1,"temperature_range_c":[-20.,80.]}},
        "source":water.source,"evidence":"estimate","allow_estimates":true,
        "method":"Synthetic paired-domain regression",
        "qualification":"Artificial invariant mechanics; no measured wet-material claim"
    });
    let pair: crate::study::heat::CoupledWaterAlternative =
        serde_json::from_value(json!({"surface_water":water,
            "mechanical_coupling":qualification}))
        .unwrap();
    let mut replacement = pair.clone();
    replacement
        .surface_water
        .bindings
        .get_mut("sheet")
        .unwrap()
        .material_sha256 = "a".repeat(64);
    replacement.surface_water.source.reference = "test:separate-thermal-permission".into();
    replacement.surface_water.maximum_liquid_loading_kg_m2 = 0.2;
    let mechanical = &mut replacement.mechanical_coupling;
    mechanical.material_report_sha256 = "c".repeat(64);
    mechanical.source.reference = "test:separate-mechanical-permission".into();
    let domain = mechanical.bindings.get_mut("sheet").unwrap();
    domain.material_sha256 = "a".repeat(64);
    domain.maximum_liquid_loading_kg_m2 = 0.3;
    domain.temperature_range_c = [-30., 90.];
    surface.coupled_water_alternatives = Some(vec![replacement, pair]);
    surface
}

#[test]
fn coupled_water_alternatives_require_complete_independent_source_domains() {
    let surface = coupled_alternatives_fixture(fixture(0.01, 0.1).request);
    surface.validate(1).unwrap();
    assert!(surface.has_mechanical_coupling());
    let original = serde_json::to_value(&surface).unwrap();
    assert!(original.get("surface_water").is_none());
    assert!(original.get("mechanical_coupling").is_none());
    for field in [
        "material_sha256",
        "material_report_sha256",
        "maximum_liquid_loading_kg_m2",
        "temperature_range_c",
        "source",
        "allow_estimates",
        "extra_instance",
        "missing_instance",
        "phase_model",
    ] {
        let mut invalid = surface.clone();
        let choices = invalid.coupled_water_alternatives.as_mut().unwrap();
        let qualification = &mut choices[0].mechanical_coupling;
        match field {
            "material_sha256" => {
                qualification
                    .bindings
                    .get_mut("sheet")
                    .unwrap()
                    .material_sha256 = "d".repeat(64);
            }
            "material_report_sha256" => qualification.material_report_sha256 = "old".into(),
            "maximum_liquid_loading_kg_m2" => {
                qualification
                    .bindings
                    .get_mut("sheet")
                    .unwrap()
                    .maximum_liquid_loading_kg_m2 = 0.1;
            }
            "temperature_range_c" => {
                qualification
                    .bindings
                    .get_mut("sheet")
                    .unwrap()
                    .temperature_range_c = [-19., 80.];
            }
            "source" => qualification.source.reference.clear(),
            "allow_estimates" => qualification.allow_estimates = false,
            "extra_instance" => {
                qualification
                    .bindings
                    .insert("other".into(), qualification.bindings["sheet"].clone());
            }
            "missing_instance" => {
                qualification.bindings.remove("sheet");
            }
            "phase_model" => {
                qualification.schema = "ftx-coupled-liquid-mechanics/1".into();
                qualification.model = "co_moving_mass_exchange_frozen_mechanics/1".into();
            }
            _ => unreachable!(),
        }
        assert!(invalid.validate(1).is_err(), "{field}");
    }
    let pairs = surface.coupled_water_alternatives.as_ref().unwrap();
    for conflict in [
        "surface_water",
        "mechanical_coupling",
        "surface_water_alternatives",
    ] {
        let mut invalid = original.clone();
        invalid[conflict] = match conflict {
            "surface_water" => serde_json::to_value(&pairs[1].surface_water).unwrap(),
            "mechanical_coupling" => serde_json::to_value(&pairs[1].mechanical_coupling).unwrap(),
            _ => json!([pairs[1].surface_water]),
        };
        let invalid: SurfaceRequest = serde_json::from_value(invalid).unwrap();
        assert!(invalid.validate(1).is_err());
    }
    let mut duplicate = surface.clone();
    duplicate.coupled_water_alternatives = Some(vec![pairs[1].clone(), pairs[1].clone()]);
    duplicate.coupled_water_alternatives.as_mut().unwrap()[0]
        .mechanical_coupling
        .material_report_sha256 = "d".repeat(64);
    assert!(duplicate.validate(1).is_err());
    for choices in [vec![], vec![pairs[1].clone(); 65]] {
        let mut invalid = surface.clone();
        invalid.coupled_water_alternatives = Some(choices);
        assert!(invalid.has_mechanical_coupling());
        assert!(invalid.validate(1).is_err());
    }
    for malformed in [
        json!({"surface_water":pairs[1].surface_water}),
        json!({"mechanical_coupling":pairs[1].mechanical_coupling}),
        json!({"surface_water":pairs[1].surface_water,
            "mechanical_coupling":pairs[1].mechanical_coupling,"inferred":true}),
    ] {
        let mut invalid = original.clone();
        invalid["coupled_water_alternatives"] = json!([malformed]);
        assert!(serde_json::from_value::<SurfaceRequest>(invalid).is_err());
    }
    let legacy = fixture(0.01, 0.1).request;
    assert!(!legacy.has_mechanical_coupling());
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("coupled_water_alternatives")
            .is_none()
    );
}

#[test]
fn coupled_water_alternatives_preserve_every_prescribed_velocity_model() {
    let base =
        serde_json::to_value(coupled_alternatives_fixture(fixture(0.01, 0.1).request)).unwrap();
    for (version, model, velocities) in [
        (1, "co_moving_mass_exchange_frozen_mechanics/1", json!({})),
        (
            2,
            "prescribed_incoming_velocity_mass_exchange_frozen_mechanics/1",
            json!({"incoming_velocity_world_m_s":[0.1,-0.2,0.3]}),
        ),
        (
            3,
            "scheduled_incoming_velocity_mass_exchange_frozen_mechanics/1",
            json!({"incoming_velocity_world_m_s_by_interval":[[0.1,-0.2,0.3]]}),
        ),
        (
            4,
            "phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1",
            json!({"incoming_stream_velocities_world_m_s":
                {"supply":[0.1,-0.2,0.3],"condensation":[-0.3,0.2,0.1]}}),
        ),
        (
            5,
            "scheduled_phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1",
            json!({"incoming_stream_velocities_world_m_s_by_interval":[
                {"supply":[0.1,-0.2,0.3],"condensation":[-0.3,0.2,0.1]}]}),
        ),
        (
            6,
            "scheduled_phase_specific_incoming_and_outgoing_velocity_mass_exchange_frozen_mechanics/1",
            json!({"incoming_stream_velocities_world_m_s_by_interval":[
                {"supply":[0.1,-0.2,0.3],"condensation":[-0.3,0.2,0.1]}],
                "outgoing_stream_velocities_relative_to_cloth_m_s_by_interval":[
                    {"evaporation":[0.1,0.2,0.3],"drainage":[-0.1,0.2,-0.3]}]}),
        ),
    ] {
        let mut valid = base.clone();
        for pair in valid["coupled_water_alternatives"].as_array_mut().unwrap() {
            let qualification = &mut pair["mechanical_coupling"];
            qualification["schema"] = json!(format!("ftx-coupled-liquid-mechanics/{version}"));
            qualification["model"] = json!(model);
            qualification["bindings"]["sheet"]
                .as_object_mut()
                .unwrap()
                .extend(velocities.as_object().unwrap().clone());
        }
        serde_json::from_value::<SurfaceRequest>(valid.clone())
            .unwrap()
            .validate(1)
            .unwrap();
        // Both candidates remain individually valid when a schedule changes. Their common
        // operating case must still refuse: changing material cannot change imposed momentum.
        for field in velocities.as_object().unwrap().keys() {
            let mut changed = valid.clone();
            let domain = &mut changed["coupled_water_alternatives"][0]["mechanical_coupling"]["bindings"]
                ["sheet"];
            match field.as_str() {
                "incoming_velocity_world_m_s" => domain[field][0] = json!(0.15),
                "incoming_velocity_world_m_s_by_interval" => domain[field][0][0] = json!(0.15),
                "incoming_stream_velocities_world_m_s" => {
                    domain[field]["condensation"][0] = json!(0.15);
                }
                "incoming_stream_velocities_world_m_s_by_interval" => {
                    domain[field][0]["supply"][0] = json!(0.15);
                }
                "outgoing_stream_velocities_relative_to_cloth_m_s_by_interval" => {
                    domain[field][0]["evaporation"][0] = json!(0.15);
                }
                _ => unreachable!(),
            }
            let changed: SurfaceRequest = serde_json::from_value(changed).unwrap();
            let qualification =
                &changed.coupled_water_alternatives.as_ref().unwrap()[0].mechanical_coupling;
            qualification.validate_exchange_intervals(1).unwrap();
            assert!(changed.validate(1).is_err(), "{version}: {field}");
        }
    }
}

#[test]
fn coupled_water_alternatives_admit_existing_supply_condensation_drainage_and_reservoirs() {
    for history in [
        supplied_fixture(0.01, 0.1, vec![0.01], vec![25.]),
        condensing_fixture(0.01, 0.1, vec![3000.], vec![25.]),
        with_drainage(
            supplied_fixture(0.01, 0.1, vec![0.01], vec![25.]),
            vec![0.02],
        ),
        finite_fixture(0.01, 0.1, 1e-5, 1000.),
    ] {
        let mut request = coupled_alternatives_fixture(history.request);
        // The original evaporation-only qualification cannot silently admit new phases.
        assert!(request.validate(1).is_err());
        for pair in request.coupled_water_alternatives.as_mut().unwrap() {
            pair.mechanical_coupling.schema = "ftx-coupled-liquid-mechanics/1".into();
            pair.mechanical_coupling.model = "co_moving_mass_exchange_frozen_mechanics/1".into();
        }
        request.validate(1).unwrap();
    }
}

#[test]
fn alternative_water_qualifications_match_complete_instance_assignments() {
    let mut original = fixture(0.01, 0.1).request.surface_water.unwrap();
    let mut lining = original.bindings["sheet"].clone();
    lining.material_sha256 = "c".repeat(64);
    original.bindings.insert("lining".into(), lining);
    let mut replacement = original.clone();
    replacement
        .bindings
        .get_mut("sheet")
        .unwrap()
        .material_sha256 = "a".repeat(64);
    replacement
        .bindings
        .get_mut("lining")
        .unwrap()
        .material_sha256 = "b".repeat(64);
    replacement.source.reference = "test:independently-qualified-replacement".into();
    replacement.qualification =
        "Synthetic separate qualification of the replacement sources".into();
    replacement.maximum_liquid_loading_kg_m2 = 0.2;
    let choices = vec![replacement, original];
    validate_alternatives(&choices, 1).unwrap();
    let assigned: BTreeMap<_, _> = choices[1]
        .bindings
        .iter()
        .map(|(instance, binding)| (instance.clone(), binding.material_sha256.clone()))
        .collect();
    assert_eq!(select_alternative(&choices, &assigned).unwrap(), 1);
    let mut partial = assigned.clone();
    partial.remove("lining");
    assert!(select_alternative(&choices, &partial).is_err());
    // Every material appears somewhere in the collection, but no complete source qualifies
    // this mixed assignment. Selecting one binding from each source would fabricate evidence.
    partial.insert("lining".into(), "b".repeat(64));
    assert!(select_alternative(&choices, &partial).is_err());
    assert!(select_alternative(&[choices[1].clone(), choices[1].clone()], &assigned).is_err());
}

#[test]
fn alternative_water_qualifications_keep_one_case_and_admit_each_source() {
    let mut surface = fixture(0.01, 0.1).request;
    let original = surface.surface_water.take().unwrap();
    let mut replacement = original.clone();
    replacement
        .bindings
        .get_mut("sheet")
        .unwrap()
        .material_sha256 = "a".repeat(64);
    let choices = vec![original.clone(), replacement];
    surface.surface_water_alternatives = Some(choices.clone());
    surface.validate(1).unwrap();
    for field in [
        "outside_vapor_pressure_pa",
        "liquid_specific_heat_j_kg_k",
        "initial_liquid_kg_m2",
        "allow_estimates",
        "source",
    ] {
        let mut changed = choices.clone();
        match field {
            "outside_vapor_pressure_pa" => changed[1].outside_vapor_pressure_pa[0] += 1.,
            "liquid_specific_heat_j_kg_k" => changed[1].liquid_specific_heat_j_kg_k += 1.,
            "initial_liquid_kg_m2" => {
                changed[1]
                    .bindings
                    .get_mut("sheet")
                    .unwrap()
                    .initial_liquid_kg_m2 *= 2.
            }
            "allow_estimates" => changed[1].allow_estimates = false,
            "source" => changed[1].source.reference.clear(),
            _ => unreachable!(),
        }
        assert!(validate_alternatives(&changed, 1).is_err(), "{field}");
    }
    let mut duplicate = original.clone();
    duplicate.source.reference = "test:another-source-for-the-same-assignment".into();
    assert!(validate_alternatives(&[original.clone(), duplicate], 1).is_err());
    surface.surface_water = Some(original.clone());
    assert!(surface.validate(1).is_err());
    surface.surface_water = None;
    let mut raw = serde_json::to_value(&surface).unwrap();
    raw["mechanical_coupling"] = json!({"schema":"ftx-evaporating-liquid-mechanics/1",
        "model":"co_moving_evaporation_frozen_mechanics/1","material_report_sha256":"a".repeat(64),
        "bindings":{},"source":original.source,"evidence":"estimate","allow_estimates":true,
        "method":"Synthetic coupling","qualification":"Independent coupling remains outside this collection"});
    let coupled: SurfaceRequest = serde_json::from_value(raw).unwrap();
    assert!(
        coupled
            .validate(1)
            .unwrap_err()
            .message
            .contains("mechanical liquid coupling")
    );
    assert!(validate_alternatives(&[], 1).is_err());
    assert!(validate_alternatives(&vec![original; 65], 1).is_err());
}

#[test]
fn alternative_water_qualifications_bound_the_total_binding_inventory() {
    let mut original = fixture(0.01, 0.1).request.surface_water.unwrap();
    let binding = original.bindings["sheet"].clone();
    original.bindings = (0..1025)
        .map(|i| (format!("sheet-{i}"), binding.clone()))
        .collect();
    assert!(
        validate_alternatives(&vec![original; 64], 1)
            .unwrap_err()
            .message
            .contains("65536")
    );
}

#[test]
fn alternative_phase_qualifications_preserve_supply_condensation_drainage_and_reservoir_inputs() {
    let fixtures = [
        supplied_fixture(0.01, 0.1, vec![0.01], vec![25.]),
        condensing_fixture(0.01, 0.1, vec![3000.], vec![25.]),
        with_drainage(
            supplied_fixture(0.01, 0.1, vec![0.01], vec![25.]),
            vec![0.02],
        ),
        finite_fixture(0.01, 0.1, 1e-5, 1000.),
    ];
    for fixture in fixtures {
        let original = fixture.request.surface_water.unwrap();
        let mut replacement = original.clone();
        replacement
            .bindings
            .get_mut("sheet")
            .unwrap()
            .material_sha256 = "a".repeat(64);
        replacement.source.reference = "test:separate-material-domain".into();
        replacement.maximum_liquid_loading_kg_m2 *= 2.;
        replacement.supply.as_mut().unwrap().source.reference =
            "test:separate-supply-observation".into();
        if let Some(phase) = &mut replacement.condensation {
            phase.qualification =
                "Synthetic reverse transfer on the separately locked textile".into();
        }
        let choices = [original, replacement];
        validate_alternatives(&choices, 1).unwrap();
        let mut changed = choices.clone();
        changed[1]
            .supply
            .as_mut()
            .unwrap()
            .bindings
            .get_mut("sheet")
            .unwrap()
            .rate_kg_m2_s[0] += 0.01;
        assert!(validate_alternatives(&changed, 1).is_err());
        let mut changed = choices.clone();
        changed[1].supply.as_mut().unwrap().allow_estimates = false;
        assert!(validate_alternatives(&changed, 1).is_err());
        let mut changed = choices.clone();
        if let Some(phase) = &mut changed[1].vapor_reservoir {
            phase.temperature_c += 1.;
            assert!(validate_alternatives(&changed, 1).is_err());
        }
    }
}

fn variable_fixture(
    history: SurfaceHistory,
    cells: usize,
    conductivity: [f64; 2],
    domain: [f64; 2],
) -> SurfaceHistory {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/materials/synthetic-variable-thermal.json"
    ))
    .unwrap();
    let mut selected = fixture["layers"][0].clone();
    selected["record"]["properties"]["vapor_resistance"] = json!({
        "value":8.,"unit":"m2*Pa/W","evidence":"estimate","source":"test",
        "method":"Synthetic fixed Ret for independent enthalpy checks"});
    selected["record"]["thermal_response"]["conductivity"]["points"] = json!([
        {"temperature_c":domain[0],"mean":conductivity[0]},
        {"temperature_c":domain[1],"mean":conductivity[1]}]);
    selected["record"]["thermal_response"]["specific_heat"]["points"] = json!([
        {"temperature_c":domain[0],"mean":1000. + 20. * domain[0]},
        {"temperature_c":domain[1],"mean":1000. + 20. * domain[1]}]);
    let record = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: vec![],
    }
    .resolve(&serde_json::from_value(selected).unwrap())
    .unwrap();
    let model = Surface::new(
        vec![DryThermalModel::new(vec![record.clone()], vec![], cells).unwrap()],
        3,
        vec![Patch {
            vertices: [0, 1, 2],
            reference_area_m2: 0.5,
            column: 0,
        }],
    )
    .unwrap();
    let mut policy = history.request;
    policy.cells_per_layer = cells;
    let water = policy.surface_water.as_mut().unwrap();
    water.bindings.get_mut("sheet").unwrap().material_sha256 = record.sha256().into();
    water.qualification = "Synthetic dry conductivity/Cp profiles and fixed Ret retained throughout the declared loading domain; no measured wet-property evidence".into();
    let bound = Water::from_materials(
        water.clone(),
        &model,
        &[record],
        &["sheet".into()],
        &[0],
        &[policy.initial_temperature_c],
    )
    .unwrap();
    let mut history = SurfaceHistory::new(policy, model).unwrap();
    history.water = Some(bound);
    history
}

#[test]
fn variable_dry_enthalpy_and_evaporating_liquid_match_an_independent_quadratic() {
    for area in [0.5, 1.0] {
        let mut history = variable_fixture(fixture(0.1, 1.), 1, [0.0025; 2], [0., 60.]);
        let before = history.model.snapshot();
        // Cp=1000+20*T, reference mass=.1 kg. With d=T-20 the dry change is 140*d+d².
        // At old T=20, p=4000 Pa and R=10 gives evaporation .03*current_area kg/s.
        let evaporated = 0.03 * area;
        let remaining = 0.05 - evaporated;
        let latent = 10000. * evaporated;
        let linear: f64 = 140. + remaining * 1000. + area * 2. / 1.2;
        let delta = -2. * latent / (linear + (linear * linear - 4. * latent).sqrt());
        advance(&mut history, area, 1.).unwrap();
        let temperature = history.state.temperature_c()[0][0];
        near(temperature, 20. + delta);
        near(history.stored_j, 140. * delta + delta * delta);
        near(history.water.as_ref().unwrap().evaporated[0], evaporated);
        near(history.water.as_ref().unwrap().remaining[0], remaining);
        variable_energy_balance(&history);
        assert_eq!(history.model.snapshot(), before);
        // Endpoint Cp*delta would double-count the quadratic term and does not pass this answer.
        assert!((history.stored_j - 0.1 * (1000. + 20. * temperature) * delta).abs() > 0.1);
    }
}

#[test]
fn depth_profiles_keep_nonlinear_dry_enthalpy_and_inner_cell_liquid_storage() {
    let base = variable_fixture(fixture(0.05, 0.01), 2, [0.0025; 2], [0., 60.]);
    let record = water_material(&base);
    let mut request = base.request;
    request.initial_temperature_c = 999.;
    request.initial_instance_temperature_profiles_c =
        Some(BTreeMap::from([("sheet".into(), vec![10., 40.])]));
    request.validate(1).unwrap();
    let water = request.surface_water.clone().unwrap();
    let mut history =
        SurfaceHistory::with_instances(request, base.model, &["sheet".into()], &[0]).unwrap();
    history.water = Some(
        Water::from_materials(
            water,
            &history.model,
            &[record],
            &["sheet".into()],
            &[0],
            &[10.],
        )
        .unwrap(),
    );
    history
        .water
        .as_ref()
        .unwrap()
        .check_initial_profiles(history.state.temperature_c())
        .unwrap();
    assert!(
        history
            .water
            .as_ref()
            .unwrap()
            .check_initial_profiles(&[vec![10., 81.]])
            .is_err()
    );
    advance(&mut history, 0.5, 0.01).unwrap();
    let temperatures = &history.state.temperature_c()[0];
    let dry: f64 = temperatures
        .iter()
        .zip([10_f64, 40.])
        .map(|(&t, initial)| 0.05 * (1000. * (t - initial) + 10. * (t.powi(2) - initial.powi(2))))
        .sum();
    let water = history.water.as_ref().unwrap();
    let liquid = 1000. * (water.remaining[0] * temperatures[0] - 0.025 * 10.);
    near(history.stored_j, dry);
    near(water.liquid_stored_j, liquid);
    near(history.balance_error_j(), 0.);
    assert!(water.evaporated[0] > 0.);
    assert!(water.remaining[0] > 0.);
    let state = history.state.temperature_c().to_vec();
    let inventory = water.remaining.clone();
    let mut invalid = history.request.boundaries[0];
    invalid.outside_c = 1e6;
    history.request.boundaries[0] = invalid;
    assert!(advance(&mut history, 0.5, 1.).is_err());
    assert_eq!(history.state.temperature_c(), state);
    assert_eq!(history.water.as_ref().unwrap().remaining, inventory);
}

#[test]
fn variable_enthalpy_condensation_and_hot_supply_share_the_same_conserved_state() {
    let mut base = condensing_fixture(0., 1., vec![6000.], vec![40.]);
    let supply = base
        .request
        .surface_water
        .as_mut()
        .unwrap()
        .supply
        .as_mut()
        .unwrap();
    supply.bindings.get_mut("sheet").unwrap().rate_kg_m2_s[0] = 0.01;
    supply.bindings.get_mut("sheet").unwrap().temperature_c[0] = 30.;
    let mut history = variable_fixture(base, 1, [0.0025; 2], [0., 60.]);
    // .01 kg condenses and .005 kg of liquid is delivered. Latent+mixing is 100+200+50 J.
    // Remaining liquid has 15 J/K; the exact dry enthalpy change stays 140*d+d².
    let linear: f64 = 140. + 15. + 1. / 1.2;
    let delta = 700. / (linear + (linear * linear + 1400.).sqrt());
    advance(&mut history, 0.5, 1.).unwrap();
    near(history.state.temperature_c()[0][0], 20. + delta);
    near(history.stored_j, 140. * delta + delta * delta);
    let water = history.water.as_ref().unwrap();
    near(water.condensed[0], 0.01);
    near(water.supplied[0], 0.005);
    near(water.remaining[0], 0.015);
    near(water.condensation_latent_j, 100.);
    near(water.incoming_vapor_sensible_j[0], 400.);
    near(water.supplied_sensible_j[0], 150.);
    variable_energy_balance(&history);
}

#[test]
fn variable_liquid_dryout_reuses_the_source_law_and_charges_bounded_inversion_work() {
    let mut history = variable_fixture(fixture(0.015, 1.), 1, [0.0025; 2], [0., 60.]);
    // .0075 kg dries exactly at .5 s. Solve that quadratic independently, then ask the ordinary
    // dry authority for the remaining .5 s; no liquid capacity survives the event.
    let linear: f64 = 140. + 0.5 / 1.2;
    let delta = -150. / (linear + (linear * linear - 300.).sqrt());
    let dry_state = history.model.initial(20. + delta).unwrap();
    let expected = history
        .model
        .advance(
            &dry_state,
            &geometry(0.5),
            0.5,
            &[super::super::boundary(history.request.boundaries[0]).unwrap()],
        )
        .unwrap();
    history.request.max_cell_steps = 258;
    advance(&mut history, 0.5, 1.).unwrap();
    near(
        history.state.temperature_c()[0][0],
        expected.state.temperature_c()[0][0],
    );
    assert_eq!(history.water.as_ref().unwrap().remaining, vec![0.]);
    assert_eq!(history.water.as_ref().unwrap().dryout_events, 1);
    assert_eq!(history.cell_steps, 258);
    assert_eq!(history.thermal_steps, 2);
    variable_energy_balance(&history);

    let mut refused = variable_fixture(fixture(0.015, 1.), 1, [0.0025; 2], [0., 60.]);
    refused.request.max_cell_steps = 257;
    assert!(advance(&mut refused, 0.5, 1.).is_err());
    assert_eq!(refused.state.temperature_c(), &[vec![20.]]);
    assert_eq!(refused.water.as_ref().unwrap().remaining, vec![0.0075]);
    assert_eq!(refused.cell_steps, 0);
    assert_eq!(refused.time_s, 0.);
}

#[test]
fn variable_liquid_source_domains_refuse_cooling_and_heating_transactionally() {
    for (base, domain) in [
        (fixture(0.1, 0.1), [19.5, 60.]),
        (
            condensing_fixture(0., 0.1, vec![6000.], vec![40.]),
            [0., 20.5],
        ),
    ] {
        let mut history = variable_fixture(base, 1, [0.0025; 2], domain);
        let before = history
            .water
            .as_ref()
            .unwrap()
            .snapshot(history.state.temperature_c(), true, 0.)
            .unwrap();
        // Several source-admitted subdivisions precede the boundary crossing. The complete
        // accepted mechanical interval must retain its original temperature and water inventory.
        assert!(advance(&mut history, 0.5, 1.).is_err());
        assert_eq!(history.state.temperature_c(), &[vec![20.]]);
        assert_eq!(history.thermal_steps, 0);
        assert_eq!(history.cell_steps, 0);
        assert_eq!(history.time_s, 0.);
        assert_eq!(
            history
                .water
                .as_ref()
                .unwrap()
                .snapshot(history.state.temperature_c(), true, 0.)
                .unwrap(),
            before
        );
    }
}

#[test]
fn temperature_dependent_transport_and_storage_remain_active_across_wet_cells() {
    let run = |conductivity, step| {
        let mut history = variable_fixture(fixture(0.1, step), 3, conductivity, [0., 60.]);
        history.request.max_cell_steps = 1_000_000;
        advance(&mut history, 0.5, 1.).unwrap();
        variable_energy_balance(&history);
        let dry = history.state.temperature_c()[0]
            .iter()
            .map(|&t| (140. * (t - 20.) + (t - 20.).powi(2)) / 3.)
            .sum::<f64>();
        near(history.stored_j, dry);
        history
    };
    let constant = run([0.0025; 2], 0.125);
    let variable = run([0.00125, 0.005], 0.125);
    assert!(
        (constant.state.temperature_c()[0][0] - variable.state.temperature_c()[0][0]).abs() > 1e-5
    );
    let reference = run([0.00125, 0.005], 1. / 256.).state.temperature_c()[0][0];
    let coarse = run([0.00125, 0.005], 0.25).state.temperature_c()[0][0];
    let fine = variable.state.temperature_c()[0][0];
    assert!((fine - reference).abs() < 0.7 * (coarse - reference).abs());
}

fn variable_energy_balance(history: &SurfaceHistory) {
    let water = history.water.as_ref().unwrap();
    // The enthalpy inverse retains its numerical residual. The coupled solver's declared bound
    // is 1e-8 times the step's absolute energy terms, accumulated over the accepted substeps.
    // These monotone synthetic source paths have no hidden cancellation in phase/supply totals.
    // Temperature, independent integrated storage and mass keep their separate tight checks.
    let scale = 1.0
        + [
            history.stored_j,
            history.inside_j,
            history.outside_j,
            water.liquid_stored_j,
            water.exported_sensible_j,
            water.latent_j,
            water.condensation_latent_j,
        ]
        .iter()
        .chain(&water.supplied_sensible_j)
        .chain(&water.incoming_vapor_sensible_j)
        .map(|value| value.abs())
        .sum::<f64>();
    let tolerance = 1e-8 * history.thermal_steps as f64 * scale;
    assert!(
        history.balance_error_j().abs() <= tolerance,
        "variable enthalpy residual {} exceeds energy/work bound {tolerance}",
        history.balance_error_j()
    );
}

fn geometry(area: f64) -> [Vec3; 3] {
    [
        Vec3::ZERO,
        Vec3::new(2. * area, 0., 0.),
        Vec3::new(0., 1., 0.),
    ]
}
fn advance(history: &mut SurfaceHistory, area: f64, seconds: f64) -> Result<(), Refusal> {
    history.advance(&geometry(area), seconds, 0, 0, None, None, None)
}
fn near(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 1e-10 * (1. + a.abs() + b.abs()),
        "{a} != {b}"
    );
}

fn supplied_fixture(
    loading: f64,
    step: f64,
    rates: Vec<f64>,
    temperatures: Vec<f64>,
) -> SurfaceHistory {
    let mut history = fixture(loading, step);
    let intervals = rates.len();
    let mut request = history.water.as_ref().unwrap().request.clone();
    request.schema = "ftx-textile-surface-water/2".into();
    request.replenishment_kg_m2_s = None;
    request.outside_vapor_pressure_pa = vec![1000.; intervals];
    request.supply = Some(serde_json::from_value(json!({
        "schema":"ftx-textile-liquid-supply/1", "bindings":{"sheet":{
            "rate_kg_m2_s":rates,"temperature_c":temperatures}},
        "source":{"reference":"test:prescribed-textile-delivery","accessed_on":"2026-10-23",
            "note":"Synthetic reference-area delivery of the declared liquid, no body transfer"},
        "evidence":"estimate","allow_estimates":true,"method":"Artificial piecewise constant feed"
    })).unwrap());
    request.validate(intervals).unwrap();
    history.water.as_mut().unwrap().request = request.clone();
    history.request.surface_water = Some(request);
    history.request.boundaries = vec![history.request.boundaries[0]; intervals];
    history
}

fn condensing_fixture(
    loading: f64,
    step: f64,
    ambient: Vec<f64>,
    vapor: Vec<f64>,
) -> SurfaceHistory {
    let intervals = ambient.len();
    let mut history = supplied_fixture(loading, step, vec![0.; intervals], vec![20.; intervals]);
    let mut request = history.water.as_ref().unwrap().request.clone();
    request.schema = "ftx-textile-surface-water/3".into();
    request.outside_vapor_pressure_pa = ambient;
    request.condensation = Some(serde_json::from_value(json!({
        "schema":"ftx-textile-condensation/1", "vapor_temperature_c":vapor,
        "source":{"reference":"test:reversible-free-film","accessed_on":"2026-10-27",
            "note":"Synthetic reverse Ret, wet/dry nucleation and effective enthalpy closure"},
        "evidence":"estimate", "allow_estimates":true,
        "method":"Prescribed vapor reservoir; artificial fixed sensible coefficient and latent heat",
        "qualification":"Synthetic exact Ret in both directions; wet/dry phase transfer and cp_liquid sensible plus constant latent convention over the full declared domains"
    })).unwrap());
    request.validate(intervals).unwrap();
    history.water.as_mut().unwrap().request = request.clone();
    history.request.surface_water = Some(request);
    history
}

fn finite_fixture(loading: f64, step: f64, capacitance: f64, pressure: f64) -> SurfaceHistory {
    let mut history = condensing_fixture(loading, step, vec![pressure], vec![20.]);
    let mut request = history.water.as_ref().unwrap().request.clone();
    request.schema = "ftx-textile-surface-water/5".into();
    request.outside_vapor_pressure_pa.clear();
    request.vapor_reservoir = Some(serde_json::from_value(json!({
        "schema":"ftx-textile-vapor-reservoir/1", "model":"isothermal_constant_vapor_capacitance/1",
        "vapor_capacitance_kg_pa":capacitance, "initial_vapor_mass_kg":capacitance*pressure,
        "temperature_c":20., "pressure_domain_pa":[0.,10000.],
        "max_iterations":128, "mass_tolerance_kg":1e-12,
        "source":{"reference":"test:finite-vapor-inventory","accessed_on":"2026-10-31",
            "note":"Synthetic well-mixed isothermal vapor capacitance; no measured atmosphere or textile claim"},
        "evidence":"estimate", "allow_estimates":true,
        "method":"Artificial constant pressure capacitance and retained effective vapor enthalpy",
        "qualification":"Synthetic storage over the complete pressure domain, with the existing constant-latent plus cp_liquid effective sensible convention; no fog or inferred ideal-gas law"
    })).unwrap());
    request.validate(1).unwrap();
    let water = history.water.as_mut().unwrap();
    water.vapor_reservoir =
        Some(reservoir::State::new(request.vapor_reservoir.as_ref().unwrap(), 1).unwrap());
    water.request = request.clone();
    history.request.surface_water = Some(request);
    history
}

fn ambient_request(conductance: f64, pressure: f64, temperature: f64) -> AmbientExchange {
    serde_json::from_value(json!({
        "schema":"ftx-textile-vapor-exchange/1", "model":"linear_pressure_vapor_exchange/1",
        "conductance_kg_pa_s":conductance,"ambient_vapor_pressure_pa":pressure,
        "ambient_temperature_c":temperature,"reservoir_pressure_domain_pa":[0.,10000.],
        "source":{"reference":"test:ambient-vapor-boundary","accessed_on":"2026-11-15",
            "note":"Synthetic conductance and boundary; not measured airflow or textile data"},
        "evidence":"estimate","allow_estimates":true,"method":"Artificial linear pressure exchange",
        "qualification":"Constant ambient boundary, complete pressure domain and effective latent plus cp_liquid enthalpy; no inferred gas law"
    })).unwrap()
}

fn ambient_fixture(
    mut history: SurfaceHistory,
    conductance: f64,
    pressure: f64,
    temperature: f64,
) -> SurfaceHistory {
    let mut request = history.water.as_ref().unwrap().request.clone();
    request.vapor_reservoir.as_mut().unwrap().ambient_exchange =
        Some(ambient_request(conductance, pressure, temperature));
    request.validate(1).unwrap();
    let water = history.water.as_mut().unwrap();
    water.vapor_reservoir =
        Some(reservoir::State::new(request.vapor_reservoir.as_ref().unwrap(), 1).unwrap());
    water.request = request.clone();
    history.request.surface_water = Some(request);
    history
}

fn ambient_schedule_fixture(
    mut history: SurfaceHistory,
    exchanges: Vec<AmbientExchange>,
) -> SurfaceHistory {
    let intervals = exchanges.len();
    let mut request = history.water.as_ref().unwrap().request.clone();
    let reservoir = request.vapor_reservoir.as_mut().unwrap();
    reservoir.schema = "ftx-textile-vapor-reservoir/2".into();
    reservoir.ambient_exchange = None;
    reservoir.ambient_exchange_by_interval = Some(exchanges);
    for supply in request.supply.as_mut().unwrap().bindings.values_mut() {
        supply.rate_kg_m2_s = vec![supply.rate_kg_m2_s[0]; intervals];
        supply.temperature_c = vec![supply.temperature_c[0]; intervals];
    }
    request.condensation.as_mut().unwrap().vapor_temperature_c =
        vec![request.vapor_reservoir.as_ref().unwrap().temperature_c; intervals];
    request.validate(intervals).unwrap();
    let water = history.water.as_mut().unwrap();
    water.vapor_reservoir =
        Some(reservoir::State::new(request.vapor_reservoir.as_ref().unwrap(), intervals).unwrap());
    water.request = request.clone();
    history.request.surface_water = Some(request);
    history.request.boundaries = vec![history.request.boundaries[0]; intervals];
    history
}

fn constant_wet_pressure(history: &mut SurfaceHistory, pressure: f64) {
    let mut request = history.water.as_ref().unwrap().request.clone();
    request.wet_vapor_pressure_pa = vec![[-20., pressure], [80., pressure]];
    request.validate(history.request.boundaries.len()).unwrap();
    history.water.as_mut().unwrap().request = request.clone();
    history.request.surface_water = Some(request);
}

fn finite_snapshot(history: &SurfaceHistory) -> Value {
    history
        .water
        .as_ref()
        .unwrap()
        .snapshot(history.state.temperature_c(), true, 0.)
        .unwrap()
}

fn finite_energy_balance(history: &SurfaceHistory) {
    let water = history.water.as_ref().unwrap();
    let report = finite_snapshot(history);
    let gas = &report["vapor_reservoir"];
    let energy = |key: &str| gas[key].as_f64().unwrap();
    let ambient = gas["ambient_exchange"]["net_vapor_enthalpy_received_j"]
        .as_f64()
        .unwrap_or(0.);
    near(
        energy("vapor_enthalpy_change_j") + energy("isothermal_heat_removed_j"),
        water.latent_j + water.exported_sensible_j
            - water.condensation_latent_j
            - water.incoming_vapor_sensible_j.iter().sum::<f64>()
            + ambient,
    );
    near(
        history.stored_j
            + water.liquid_stored_j
            + energy("vapor_enthalpy_change_j")
            + energy("isothermal_heat_removed_j")
            + water.drained_sensible_j.iter().sum::<f64>()
            - water.supplied_sensible_j.iter().sum::<f64>()
            - ambient,
        history.inside_j - history.outside_j,
    );
    assert!(energy("mass_balance_error_kg").abs() < 1e-12);
    assert!(energy("enthalpy_balance_error_j").abs() < 1e-10);
}

#[test]
fn finite_vapor_ambient_exchange_matches_independent_pressure_and_enthalpy_equations() {
    for (initial, ambient, temperature, reference) in [
        (1000., 3000., 50., 0.),
        (4000., 500., 10., 0.),
        (1000., 3000., 10., 100.),
    ] {
        let mut history = ambient_fixture(
            finite_fixture(0., 1., 1e-5, initial),
            2e-6,
            ambient,
            temperature,
        );
        for request in [
            history.request.surface_water.as_mut().unwrap(),
            &mut history.water.as_mut().unwrap().request,
        ] {
            request.enthalpy_reference_c = reference;
        }
        constant_wet_pressure(&mut history, 10000.); // Dry textile: no phase transfer.
        let expected = (1e-5 * initial + 2e-6 * ambient) / (1e-5 + 2e-6);
        advance(&mut history, 0.5, 1.).unwrap();
        let result = finite_snapshot(&history);
        let gas = &result["vapor_reservoir"];
        let exchange = &gas["ambient_exchange"];
        let incoming = 2e-6 * (ambient - expected).max(0.);
        let outgoing = 2e-6 * (expected - ambient).max(0.);
        near(gas["vapor_pressure_pa"].as_f64().unwrap(), expected);
        near(
            exchange["incoming_vapor_mass_kg"].as_f64().unwrap(),
            incoming,
        );
        near(
            exchange["outgoing_vapor_mass_kg"].as_f64().unwrap(),
            outgoing,
        );
        near(
            exchange["incoming_vapor_enthalpy_j"].as_f64().unwrap(),
            incoming * (10000. + 1000. * (temperature - reference)),
        );
        near(
            exchange["outgoing_vapor_enthalpy_j"].as_f64().unwrap(),
            outgoing * (10000. + 1000. * (20. - reference)),
        );
        near(
            exchange["reservoir_pressure_time_pa_s"].as_f64().unwrap(),
            expected,
        );
        near(
            gas["isothermal_heat_removed_j"].as_f64().unwrap(),
            incoming * 1000. * (temperature - 20.),
        );
        assert_eq!(result["evaporated_liquid_kg"], 0.);
        assert_eq!(result["condensed_liquid_kg"], 0.);
        near(history.state.temperature_c()[0][0], 20.);
        finite_energy_balance(&history);
    }

    // Wet cloth and ambient inflow use ONE endpoint pressure, not a post-step correction.
    let mut wet = ambient_fixture(finite_fixture(0.1, 1., 1e-5, 1000.), 2e-6, 6000., 50.);
    constant_wet_pressure(&mut wet, 4000.);
    let pressure = (1e-5 * 1000. + 5e-6 * 4000. + 2e-6 * 6000.) / (1e-5 + 5e-6 + 2e-6);
    let evaporated = 5e-6 * (4000. - pressure);
    let remaining = 0.05 - evaporated;
    let temperature = 20. - evaporated * 10000. / (100. + remaining * 1000. + 1. / 1.2);
    advance(&mut wet, 0.5, 1.).unwrap();
    let result = finite_snapshot(&wet);
    near(
        result["vapor_reservoir"]["vapor_pressure_pa"]
            .as_f64()
            .unwrap(),
        pressure,
    );
    near(result["evaporated_liquid_kg"].as_f64().unwrap(), evaporated);
    near(wet.state.temperature_c()[0][0], temperature);
    finite_energy_balance(&wet);
}

#[test]
fn finite_vapor_zero_ambient_conductance_preserves_the_sealed_solution() {
    let mut sealed = finite_fixture(0.015, 0.2, 1e-5, 1000.);
    constant_wet_pressure(&mut sealed, 4000.);
    let mut closed = ambient_fixture(sealed.clone(), 0., 500., 50.);
    advance(&mut sealed, 0.5, 1.).unwrap();
    advance(&mut closed, 0.5, 1.).unwrap();
    assert_eq!(closed.state.temperature_c(), sealed.state.temperature_c());
    let mut a = finite_snapshot(&sealed);
    let mut b = finite_snapshot(&closed);
    for result in [&mut a, &mut b] {
        result.as_object_mut().unwrap().remove("request");
        result.as_object_mut().unwrap().remove("scope");
        result["vapor_reservoir"]
            .as_object_mut()
            .unwrap()
            .remove("ambient_exchange");
    }
    assert_eq!(a, b);
    finite_energy_balance(&closed);
}

#[test]
fn finite_vapor_ambient_exchange_shares_the_analytic_dryout_clock() {
    let mut history = ambient_fixture(finite_fixture(0.001, 1., 1e-5, 1000.), 2e-6, 0., 20.);
    constant_wet_pressure(&mut history, 4000.);
    // Eliminate t from C(p-p0)=M-k_ambient*p*t and M=k_cloth*(pw-p)*t.
    let b = 1e-5 * (1000. + 4000.) + 0.0005 * (1. + 2e-6 / 5e-6);
    let c = 1e-5 * 1000. * 4000. + 0.0005 * 4000.;
    let pressure = (b - (b * b - 4.0_f64 * 1e-5 * c).sqrt()) / (2. * 1e-5);
    let seconds = 0.0005 / (5e-6 * (4000. - pressure));
    let plan = history
        .water
        .as_ref()
        .unwrap()
        .plan(&history.model, &history.state, &geometry(0.5), 0, 1.)
        .unwrap();
    near(plan.seconds, seconds);
    near(plan.evaporated[0], 0.0005);
    assert_eq!(plan.remaining[0], 0.);
    advance(&mut history, 0.5, 1.).unwrap();
    assert_eq!(history.water.as_ref().unwrap().dryout_events, 1);
    finite_energy_balance(&history);
}

#[test]
fn finite_vapor_ambient_sources_domains_and_failed_heat_are_transactional() {
    let base = ambient_fixture(finite_fixture(0.1, 1., 1e-5, 1000.), 2e-6, 6000., 50.);
    let original = serde_json::to_value(base.request.surface_water.as_ref().unwrap()).unwrap();
    for case in 0..8 {
        let mut invalid = original.clone();
        let exchange = &mut invalid["vapor_reservoir"]["ambient_exchange"];
        match case {
            0 => exchange["source"]["note"] = json!(""),
            1 => exchange["allow_estimates"] = json!(false),
            2 => exchange["conductance_kg_pa_s"] = json!(-1.),
            3 => exchange["ambient_vapor_pressure_pa"] = json!(-1.),
            4 => exchange["ambient_temperature_c"] = json!(90.),
            5 => exchange["reservoir_pressure_domain_pa"] = json!([1., 10000.]),
            6 => exchange["reservoir_pressure_domain_pa"] = json!([0., 9999.]),
            _ => exchange["model"] = json!("invented_airflow"),
        }
        let request: Request = serde_json::from_value(invalid).unwrap();
        assert!(request.validate(1).is_err(), "ambient refusal {case}");
    }
    // The unconstrained independent energy equation cools to about 19.58 C.
    let mut history = variable_fixture(base, 1, [0.0025; 2], [19.8, 60.]);
    constant_wet_pressure(&mut history, 4000.);
    let before = finite_snapshot(&history);
    assert!(advance(&mut history, 0.5, 1.).is_err());
    assert_eq!(history.state.temperature_c(), &[vec![20.]]);
    let mut after = finite_snapshot(&history);
    assert!(
        after["vapor_reservoir"]["pressure_trials"]
            .as_u64()
            .unwrap()
            > 0
    );
    after["vapor_reservoir"]["pressure_trials"] =
        before["vapor_reservoir"]["pressure_trials"].clone();
    assert_eq!(before, after);
}

#[test]
fn finite_vapor_ambient_schedule_matches_independent_pressure_and_enthalpy_histories() {
    // A dry textile and a wet-vapor pressure above the entire gas domain isolate the
    // finite chamber. Each interval has the independent backward-Euler solution below.
    let boundaries = [
        (2e-6, 3000., 50., 0.5),
        (4e-6, 0., 10., 0.75),
        (0., 7777., 60., 0.25),
        (3e-6, 5000., 5., 0.5),
    ];
    let mut thermostat = Vec::new();
    for reference in [0., 100.] {
        let mut history = ambient_schedule_fixture(
            finite_fixture(0., 1., 1e-5, 1000.),
            boundaries
                .iter()
                .map(|&(k, p, t, _)| ambient_request(k, p, t))
                .collect(),
        );
        for request in [
            history.request.surface_water.as_mut().unwrap(),
            &mut history.water.as_mut().unwrap().request,
        ] {
            request.enthalpy_reference_c = reference;
        }
        constant_wet_pressure(&mut history, 10000.);
        let initial = finite_snapshot(&history);
        assert_eq!(
            initial["vapor_reservoir"]["schema"],
            "ftx-textile-vapor-reservoir-result/2"
        );
        let initial_intervals = initial["vapor_reservoir"]["ambient_exchange"]["intervals"]
            .as_array()
            .unwrap();
        assert_eq!(initial_intervals.len(), boundaries.len());
        assert!(
            initial_intervals
                .iter()
                .all(|entry| entry["elapsed_seconds"] == 0.)
        );
        let (mut pressure, mut time, mut incoming_j, mut outgoing_j, mut removed_j) =
            (1000., 0., 0., 0., 0.);
        for (interval, &(conductance, ambient, temperature, duration)) in
            boundaries.iter().enumerate()
        {
            pressure = (1e-5 * pressure + duration * conductance * ambient)
                / (1e-5 + duration * conductance);
            let incoming = duration * conductance * (ambient - pressure).max(0.);
            let outgoing = duration * conductance * (pressure - ambient).max(0.);
            let interval_in_j = incoming * (10000. + 1000. * (temperature - reference));
            let interval_out_j = outgoing * (10000. + 1000. * (20. - reference));
            incoming_j += interval_in_j;
            outgoing_j += interval_out_j;
            removed_j += incoming * 1000. * (temperature - 20.);
            time += duration;
            history
                .advance(&geometry(0.5), time, interval, interval, None, None, None)
                .unwrap();
            let snapshot = finite_snapshot(&history);
            let gas = &snapshot["vapor_reservoir"];
            let exchange = &gas["ambient_exchange"];
            assert_eq!(exchange["schema"], "ftx-textile-vapor-exchange-result/2");
            near(gas["vapor_pressure_pa"].as_f64().unwrap(), pressure);
            near(
                gas["remaining_vapor_mass_kg"].as_f64().unwrap(),
                pressure * 1e-5,
            );
            near(gas["elapsed_seconds"].as_f64().unwrap(), time);
            near(
                exchange["incoming_vapor_enthalpy_j"].as_f64().unwrap(),
                incoming_j,
            );
            near(
                exchange["outgoing_vapor_enthalpy_j"].as_f64().unwrap(),
                outgoing_j,
            );
            near(
                gas["isothermal_heat_removed_j"].as_f64().unwrap(),
                removed_j,
            );
            let entries = exchange["intervals"].as_array().unwrap();
            let receipt = &entries[interval];
            assert_eq!(receipt["interval"], interval);
            assert_eq!(receipt["schema"], "ftx-textile-vapor-exchange-result/1");
            near(receipt["elapsed_seconds"].as_f64().unwrap(), duration);
            near(
                receipt["incoming_vapor_mass_kg"].as_f64().unwrap(),
                incoming,
            );
            near(
                receipt["outgoing_vapor_mass_kg"].as_f64().unwrap(),
                outgoing,
            );
            near(
                receipt["incoming_vapor_enthalpy_j"].as_f64().unwrap(),
                interval_in_j,
            );
            near(
                receipt["outgoing_vapor_enthalpy_j"].as_f64().unwrap(),
                interval_out_j,
            );
            near(
                receipt["reservoir_pressure_time_pa_s"].as_f64().unwrap(),
                pressure * duration,
            );
            near(
                receipt["inward_pressure_time_pa_s"].as_f64().unwrap(),
                (ambient - pressure).max(0.) * duration,
            );
            near(
                receipt["outward_pressure_time_pa_s"].as_f64().unwrap(),
                (pressure - ambient).max(0.) * duration,
            );
            assert!(entries[interval + 1..].iter().all(|entry| {
                entry["elapsed_seconds"] == 0.
                    && entry["incoming_vapor_mass_kg"] == 0.
                    && entry["outgoing_vapor_mass_kg"] == 0.
                    && entry["reservoir_pressure_time_pa_s"] == 0.
            }));
            assert_eq!(snapshot["evaporated_liquid_kg"], 0.);
            assert_eq!(snapshot["condensed_liquid_kg"], 0.);
            assert_eq!(history.state.temperature_c(), &[vec![20.]]);
            finite_energy_balance(&history);
        }
        let result = finite_snapshot(&history);
        let exchange = &result["vapor_reservoir"]["ambient_exchange"];
        assert!(
            (exchange["incoming_vapor_mass_kg"].as_f64().unwrap()
                * (10000. + 1000. * (5. - reference))
                - incoming_j)
                .abs()
                > 1.,
            "the last temperature must not reprice earlier incoming enthalpy"
        );
        thermostat.push(
            result["vapor_reservoir"]["isothermal_heat_removed_j"]
                .as_f64()
                .unwrap(),
        );
    }
    near(thermostat[0], thermostat[1]);
}

#[test]
fn finite_vapor_constant_ambient_schedule_keeps_the_original_physical_trajectory() {
    let exchange = ambient_request(2e-6, 6000., 50.);
    let mut scheduled = ambient_schedule_fixture(
        finite_fixture(0.1, 0.125, 1e-5, 1000.),
        vec![exchange.clone(); 3],
    );
    let mut constant = scheduled.clone();
    for request in [
        constant.request.surface_water.as_mut().unwrap(),
        &mut constant.water.as_mut().unwrap().request,
    ] {
        let reservoir = request.vapor_reservoir.as_mut().unwrap();
        reservoir.schema = "ftx-textile-vapor-reservoir/1".into();
        reservoir.ambient_exchange_by_interval = None;
        reservoir.ambient_exchange = Some(exchange.clone());
        request.validate(3).unwrap();
    }
    constant.water.as_mut().unwrap().vapor_reservoir = Some(
        reservoir::State::new(
            constant
                .request
                .surface_water
                .as_ref()
                .unwrap()
                .vapor_reservoir
                .as_ref()
                .unwrap(),
            3,
        )
        .unwrap(),
    );
    for interval in 0..3 {
        let time = (interval + 1) as f64 * 0.25;
        for history in [&mut constant, &mut scheduled] {
            history
                .advance(&geometry(0.5), time, interval, interval, None, None, None)
                .unwrap();
        }
        assert_eq!(
            constant.state.temperature_c(),
            scheduled.state.temperature_c()
        );
        assert_eq!(
            constant.water.as_ref().unwrap().remaining,
            scheduled.water.as_ref().unwrap().remaining
        );
        assert_eq!(
            constant.water.as_ref().unwrap().evaporated,
            scheduled.water.as_ref().unwrap().evaporated
        );
        assert_eq!(
            constant.water.as_ref().unwrap().condensed,
            scheduled.water.as_ref().unwrap().condensed
        );
        let a = finite_snapshot(&constant);
        let b = finite_snapshot(&scheduled);
        for key in [
            "remaining_vapor_mass_kg",
            "vapor_pressure_pa",
            "pressure_trials",
            "maximum_step_mass_residual_kg",
        ] {
            assert_eq!(
                a["vapor_reservoir"][key], b["vapor_reservoir"][key],
                "{key}"
            );
        }
        for key in [
            "incoming_vapor_mass_kg",
            "outgoing_vapor_mass_kg",
            "reservoir_pressure_time_pa_s",
            "inward_pressure_time_pa_s",
            "outward_pressure_time_pa_s",
        ] {
            assert_eq!(
                a["vapor_reservoir"]["ambient_exchange"][key],
                b["vapor_reservoir"]["ambient_exchange"][key],
                "{key}"
            );
        }
        near(
            a["vapor_reservoir"]["ambient_exchange"]["incoming_vapor_enthalpy_j"]
                .as_f64()
                .unwrap(),
            b["vapor_reservoir"]["ambient_exchange"]["incoming_vapor_enthalpy_j"]
                .as_f64()
                .unwrap(),
        );
        finite_energy_balance(&constant);
        finite_energy_balance(&scheduled);
    }
}

#[test]
fn finite_vapor_ambient_schedule_keeps_the_analytic_dryout_and_closed_interval() {
    let mut history = ambient_schedule_fixture(
        finite_fixture(0.001, 1., 1e-5, 1000.),
        vec![
            ambient_request(2e-6, 0., 20.),
            ambient_request(0., 9000., 40.),
        ],
    );
    constant_wet_pressure(&mut history, 4000.);
    let b = 1e-5 * (1000. + 4000.) + 0.0005 * (1. + 2e-6 / 5e-6);
    let c = 1e-5 * 1000. * 4000. + 0.0005 * 4000.;
    let pressure = (b - (b * b - 4.0_f64 * 1e-5 * c).sqrt()) / (2. * 1e-5);
    let seconds = 0.0005 / (5e-6 * (4000. - pressure));
    let plan = history
        .water
        .as_ref()
        .unwrap()
        .plan(&history.model, &history.state, &geometry(0.5), 0, 1.)
        .unwrap();
    near(plan.seconds, seconds);
    near(plan.evaporated[0], 0.0005);
    assert_eq!(plan.remaining[0], 0.);
    advance(&mut history, 0.5, 1.).unwrap();
    let before = finite_snapshot(&history);
    assert_eq!(history.water.as_ref().unwrap().dryout_events, 1);
    near(
        before["vapor_reservoir"]["ambient_exchange"]["intervals"][0]["elapsed_seconds"]
            .as_f64()
            .unwrap(),
        1.,
    );
    history
        .advance(&geometry(0.5), 2., 1, 1, None, None, None)
        .unwrap();
    let after = finite_snapshot(&history);
    assert_eq!(
        before["vapor_reservoir"]["remaining_vapor_mass_kg"],
        after["vapor_reservoir"]["remaining_vapor_mass_kg"]
    );
    let second = &after["vapor_reservoir"]["ambient_exchange"]["intervals"][1];
    assert_eq!(second["elapsed_seconds"], 1.);
    assert_eq!(second["incoming_vapor_mass_kg"], 0.);
    assert_eq!(second["outgoing_vapor_mass_kg"], 0.);
    finite_energy_balance(&history);
}

#[test]
fn finite_vapor_ambient_schedule_refuses_incomplete_mixed_and_unqualified_inputs() {
    let history = ambient_schedule_fixture(
        finite_fixture(0.1, 1., 1e-5, 1000.),
        vec![ambient_request(2e-6, 3000., 30.); 2],
    );
    let original = serde_json::to_value(history.request.surface_water.as_ref().unwrap()).unwrap();
    for case in 0..14 {
        let mut value = original.clone();
        let gas = &mut value["vapor_reservoir"];
        match case {
            0 => gas["schema"] = json!("ftx-textile-vapor-reservoir/1"),
            1 => {
                gas.as_object_mut()
                    .unwrap()
                    .remove("ambient_exchange_by_interval");
            }
            2 => {
                gas["ambient_exchange"] =
                    serde_json::to_value(ambient_request(2e-6, 3000., 30.)).unwrap()
            }
            3 => gas["ambient_exchange_by_interval"] = json!([]),
            4 => {
                gas["ambient_exchange_by_interval"]
                    .as_array_mut()
                    .unwrap()
                    .pop();
            }
            5 => gas["ambient_exchange_by_interval"] = Value::Null,
            6 => gas["ambient_exchange"] = Value::Null,
            7 => gas["ambient_exchange_by_interval"][1]["source"]["note"] = json!(""),
            8 => gas["ambient_exchange_by_interval"][1]["allow_estimates"] = json!(false),
            9 => {
                gas["ambient_exchange_by_interval"][1]["reservoir_pressure_domain_pa"] =
                    json!([0., 9999.])
            }
            10 => gas["ambient_exchange_by_interval"][1]["ambient_temperature_c"] = json!(90.),
            11 => gas["ambient_exchange_by_interval"][1]["conductance_kg_pa_s"] = json!(-1.),
            12 => {
                gas["ambient_exchange_by_interval"][1]["schema"] =
                    json!("ftx-textile-vapor-exchange/2")
            }
            _ => {
                gas["schema"] = json!("ftx-textile-vapor-reservoir/1");
                gas["ambient_exchange_by_interval"] = Value::Null;
            }
        }
        let refused = match serde_json::from_value::<Request>(value) {
            Err(_) => true,
            Ok(request) => request.validate(2).is_err(),
        };
        assert!(refused, "schedule refusal {case}");
    }
    let before = finite_snapshot(&history);
    assert!(
        history
            .water
            .as_ref()
            .unwrap()
            .plan(&history.model, &history.state, &geometry(0.5), 2, 1.)
            .is_err()
    );
    assert_eq!(before, finite_snapshot(&history));
}

#[test]
fn finite_vapor_ambient_schedule_rolls_back_late_heat_failure_after_an_accepted_interval() {
    // Binary-exact capacitance keeps the first interval at exactly 4000 Pa. A rounded
    // initial pressure would instead demand a tiny, unrepresentable phase transfer.
    let base = variable_fixture(
        finite_fixture(0.1, 0.1, 1. / 65536., 4000.),
        1,
        [0.0025; 2],
        [19.95, 60.],
    );
    let mut history = ambient_schedule_fixture(
        base,
        vec![
            ambient_request(2e-6, 4000., 20.),
            ambient_request(2e-6, 0., 10.),
        ],
    );
    constant_wet_pressure(&mut history, 4000.);
    assert_eq!(
        finite_snapshot(&history)["vapor_reservoir"]["vapor_pressure_pa"],
        4000.
    );
    advance(&mut history, 0.5, 1.).unwrap();
    let before = finite_snapshot(&history);
    let temperatures = history.state.temperature_c().to_vec();
    let steps = history.thermal_steps;
    let refusal = history
        .advance(&geometry(0.5), 2., 1, 1, None, None, None)
        .expect_err("the second interval must cool outside the qualified thermal domain");
    assert!(
        refusal
            .message
            .contains("adiabatic enthalpy available inside the characterized temperature domain"),
        "{refusal:?}"
    );
    assert_eq!(history.state.temperature_c(), temperatures);
    assert_eq!(history.thermal_steps, steps);
    assert_eq!(history.time_s, 1.);
    assert_eq!(history.trace.len(), 1);
    let mut after = finite_snapshot(&history);
    assert!(
        after["vapor_reservoir"]["pressure_trials"]
            .as_u64()
            .unwrap()
            > before["vapor_reservoir"]["pressure_trials"]
                .as_u64()
                .unwrap()
    );
    after["vapor_reservoir"]["pressure_trials"] =
        before["vapor_reservoir"]["pressure_trials"].clone();
    assert_eq!(before, after);
}

#[test]
fn finite_vapor_ambient_schedule_source_alternatives_preserve_every_boundary() {
    let history = ambient_schedule_fixture(
        finite_fixture(0.1, 1., 1e-5, 1000.),
        vec![ambient_request(2e-6, 3000., 30.); 2],
    );
    let original = history.request.surface_water.unwrap();
    let mut alternate = original.clone();
    alternate.bindings.get_mut("sheet").unwrap().material_sha256 = "a".repeat(64);
    for exchange in alternate
        .vapor_reservoir
        .as_mut()
        .unwrap()
        .ambient_exchange_by_interval
        .as_mut()
        .unwrap()
    {
        exchange.source.reference = "test:independent-schedule-evidence".into();
        exchange.qualification =
            "Separate artificial qualification of the same imposed boundaries".into();
    }
    validate_alternatives(&[original.clone(), alternate.clone()], 2).unwrap();
    for field in 0..3 {
        let mut changed = alternate.clone();
        let later = &mut changed
            .vapor_reservoir
            .as_mut()
            .unwrap()
            .ambient_exchange_by_interval
            .as_mut()
            .unwrap()[1];
        match field {
            0 => later.ambient_vapor_pressure_pa += 1.,
            1 => later.ambient_temperature_c += 1.,
            _ => later.conductance_kg_pa_s *= 2.,
        }
        assert!(validate_alternatives(&[original.clone(), changed], 2).is_err());
    }
}

#[test]
fn finite_vapor_pressure_and_original_thermal_step_match_independent_one_cell_equations() {
    let mut history = finite_fixture(0.1, 1., 1e-5, 1000.);
    constant_wet_pressure(&mut history, 4000.);
    // k=A/(Ret*L)=.5/(10*10000). Eliminate the shared reservoir equation independently.
    let k = 5e-6;
    let expected_pressure = (1e-5 * 1000. + k * 4000.) / (1e-5 + k);
    let evaporated = 1e-5 * (expected_pressure - 1000.);
    let remaining = 0.05 - evaporated;
    let expected_temperature = 20. - evaporated * 10000. / (100. + remaining * 1000. + 1. / 1.2);
    advance(&mut history, 0.5, 1.).unwrap();
    let result = finite_snapshot(&history);
    assert_eq!(result["schema"], "ftx-textile-surface-water-result/5");
    near(
        result["vapor_reservoir"]["vapor_pressure_pa"]
            .as_f64()
            .unwrap(),
        expected_pressure,
    );
    near(result["remaining_liquid_kg"].as_f64().unwrap(), remaining);
    near(history.state.temperature_c()[0][0], expected_temperature);
    near(
        result["vapor_reservoir"]["elapsed_seconds"]
            .as_f64()
            .unwrap(),
        1.,
    );
    assert!(
        result["vapor_reservoir"]["pressure_trials"]
            .as_u64()
            .unwrap()
            > 3
    );
    assert!(result["request"].get("outside_vapor_pressure_pa").is_none());
    finite_energy_balance(&history);
}

#[test]
fn finite_vapor_condensation_cannot_overdraw_even_under_a_loose_mass_tolerance() {
    for initial_pressure in [0., 1000.] {
        let mut history = finite_fixture(0., 1., 1e-9, initial_pressure);
        constant_wet_pressure(&mut history, 0.);
        for request in [
            history.request.surface_water.as_mut().unwrap(),
            &mut history.water.as_mut().unwrap().request,
        ] {
            request.vapor_reservoir.as_mut().unwrap().mass_tolerance_kg = 1.;
        }
        advance(&mut history, 0.5, 1.).unwrap();
        let result = finite_snapshot(&history);
        let gas = &result["vapor_reservoir"];
        let expected_pressure = 1e-9 * initial_pressure / (1e-9 + 5e-6);
        near(
            gas["vapor_pressure_pa"].as_f64().unwrap(),
            expected_pressure,
        );
        let initial = 1e-9 * initial_pressure;
        let condensed = result["condensed_liquid_kg"].as_f64().unwrap();
        assert!(condensed <= initial);
        assert!(
            (gas["remaining_vapor_mass_kg"].as_f64().unwrap() + condensed - initial).abs() < 1e-18
        );
        if initial_pressure == 0. {
            assert_eq!(condensed, 0.);
            assert_eq!(gas["remaining_vapor_mass_kg"], 0.);
        } else {
            assert!(condensed > 0.999 * initial);
            assert!(gas["vapor_pressure_pa"].as_f64().unwrap() < 1.);
        }
        finite_energy_balance(&history);
    }
}

#[test]
fn finite_vapor_dryout_uses_one_implicit_event_clock_and_refines_to_the_continuous_limit() {
    let mut coarse = finite_fixture(0.015, 1., 1e-5, 1000.);
    constant_wet_pressure(&mut coarse, 4000.);
    let plan = coarse
        .water
        .as_ref()
        .unwrap()
        .plan(&coarse.model, &coarse.state, &geometry(0.5), 0, 1.)
        .unwrap();
    // At depletion: p=p0+M/C=1750, hence dt=M/[k*(pw-p)]=2/3 s.
    near(plan.seconds, 2. / 3.);
    assert_eq!(plan.remaining, vec![0.]);
    near(plan.evaporated[0], 0.0075);
    advance(&mut coarse, 0.5, 1.).unwrap();
    assert_eq!(coarse.water.as_ref().unwrap().dryout_events, 1);
    near(
        finite_snapshot(&coarse)["vapor_reservoir"]["elapsed_seconds"]
            .as_f64()
            .unwrap(),
        1.,
    );
    finite_energy_balance(&coarse);

    // det-ok: independent continuous dryout oracle in this cfg(test)-only module.
    let continuous = -2.0_f64 * 0.75_f64.ln();
    let mut errors = Vec::new();
    for subdivisions in [4, 16, 64, 256] {
        let mut history = finite_fixture(0.015, 1., 1e-5, 1000.);
        constant_wet_pressure(&mut history, 4000.);
        let mut elapsed = 0.;
        let boundary = super::super::boundary(history.request.boundaries[0]).unwrap();
        while history.water.as_ref().unwrap().remaining[0] > 0. {
            assert!(elapsed < 1.);
            let plan = history
                .water
                .as_ref()
                .unwrap()
                .plan(
                    &history.model,
                    &history.state,
                    &geometry(0.5),
                    0,
                    1. / f64::from(subdivisions),
                )
                .unwrap();
            let dt = plan.seconds;
            let heat: Vec<_> = plan.liquid_heat_j.iter().map(|&q| vec![q]).collect();
            let mut next = history
                .model
                .advance_with_liquid(
                    &history.state,
                    &geometry(0.5),
                    dt,
                    &[boundary],
                    None,
                    &heat,
                    &plan.capacity_j_k,
                )
                .unwrap();
            history
                .water
                .as_mut()
                .unwrap()
                .accept(&history.state, &mut next, plan, 0)
                .unwrap();
            history.state = next.state;
            elapsed += dt;
        }
        near(
            finite_snapshot(&history)["vapor_reservoir"]["elapsed_seconds"]
                .as_f64()
                .unwrap(),
            elapsed,
        );
        errors.push((elapsed - continuous).abs());
    }
    assert!(
        errors.windows(2).all(|pair| pair[1] < 0.4 * pair[0]),
        "{errors:?}"
    );
    assert!(errors[3] < 0.001, "{errors:?}");

    // More liquid than the chamber can receive at equilibrium cannot all evaporate. A bracket
    // probe above the balanced pressure may exceed liquid loading; only its balanced endpoint
    // enters the original source-qualified thermal solve.
    let mut equilibrium = finite_fixture(0.1, 20., 1e-5, 1000.);
    constant_wet_pressure(&mut equilibrium, 4000.);
    advance(&mut equilibrium, 0.5, 20.).unwrap();
    assert!(equilibrium.water.as_ref().unwrap().remaining[0] > 0.02);
    assert_eq!(equilibrium.water.as_ref().unwrap().dryout_events, 0);
    finite_energy_balance(&equilibrium);
}

#[test]
fn finite_vapor_joins_hot_and_cold_textile_patches_through_one_inventory() {
    let base = finite_fixture(0.04, 0.25, 1e-5, 4010.);
    let source = base.model.snapshot()["columns"][0]["layers"][0].clone();
    let selection: Selection = serde_json::from_value(json!({
        "id":source["authored"]["id"], "record":source["authored"],
        "allow_estimates":true,"expected_sha256":source["sha256"]
    }))
    .unwrap();
    let record = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: vec![],
    }
    .resolve(&selection)
    .unwrap();
    let model = Surface::new(
        vec![DryThermalModel::new(vec![record.clone()], vec![], 1).unwrap()],
        6,
        vec![
            Patch {
                vertices: [0, 1, 2],
                reference_area_m2: 0.5,
                column: 0,
            },
            Patch {
                vertices: [3, 4, 5],
                reference_area_m2: 0.5,
                column: 0,
            },
        ],
    )
    .unwrap();
    let positions = [
        Vec3::ZERO,
        Vec3::new(1., 0., 0.),
        Vec3::new(0., 1., 0.),
        Vec3::new(2., 0., 0.),
        Vec3::new(3., 0., 0.),
        Vec3::new(2., 1., 0.),
    ];
    let request = base.request.surface_water.as_ref().unwrap().clone();
    let water = Water::from_materials(
        request,
        &model,
        &[record],
        &["sheet".into()],
        &[0, 0],
        &[20.; 2],
    )
    .unwrap();
    let mut history = SurfaceHistory::new(base.request, model).unwrap();
    history.water = Some(water);
    let boundary = super::super::boundary(history.request.boundaries[0]).unwrap();
    // Create an actual source-admitted unequal thermal field with equal/opposite energy, so its
    // total initial dry/liquid enthalpy is still the uniform-20 reference used by the history.
    history.state = history
        .model
        .advance_with_liquid(
            &history.state,
            &positions,
            0.1,
            &[boundary],
            None,
            &[vec![100.], vec![-100.]],
            &[LiquidCapacity::default(); 2],
        )
        .unwrap()
        .state;
    near(
        history.state.temperature_c()[0][0] + history.state.temperature_c()[1][0],
        40.,
    );
    let pressures: Vec<_> = history
        .state
        .temperature_c()
        .iter()
        .map(|t| {
            history
                .water
                .as_ref()
                .unwrap()
                .request
                .pressure(t[0])
                .unwrap()
        })
        .collect();
    let expected =
        (1e-5 * 4010. + 0.25 * 5e-6 * (pressures[0] + pressures[1])) / (1e-5 + 0.25 * 1e-5);
    history
        .advance(&positions, 0.25, 0, 0, None, None, None)
        .unwrap();
    let water = history.water.as_ref().unwrap();
    assert!(water.evaporated[0] > 0. && water.condensed[1] > 0.);
    assert_eq!(water.condensed[0], 0.);
    assert_eq!(water.evaporated[1], 0.);
    near(
        finite_snapshot(&history)["vapor_reservoir"]["vapor_pressure_pa"]
            .as_f64()
            .unwrap(),
        expected,
    );
    near(water.evaporated[0], 0.25 * 5e-6 * (pressures[0] - expected));
    near(water.condensed[1], 0.25 * 5e-6 * (expected - pressures[1]));
    finite_energy_balance(&history);
}

#[test]
fn finite_vapor_selects_early_cold_patch_dryout_before_a_later_rewetting_root() {
    let base = finite_fixture(0.04, 10., 5e-6, 0.);
    let source = base.model.snapshot()["columns"][0]["layers"][0].clone();
    let selection: Selection = serde_json::from_value(json!({
        "id":source["authored"]["id"], "record":source["authored"],
        "allow_estimates":true,"expected_sha256":source["sha256"]
    }))
    .unwrap();
    let record = Catalog {
        schema: CATALOG_SCHEMA.into(),
        materials: vec![],
    }
    .resolve(&selection)
    .unwrap();
    let model = Surface::new(
        vec![DryThermalModel::new(vec![record.clone()], vec![], 1).unwrap()],
        6,
        vec![
            Patch {
                vertices: [0, 1, 2],
                reference_area_m2: 0.5,
                column: 0,
            },
            Patch {
                vertices: [3, 4, 5],
                reference_area_m2: 0.5,
                column: 0,
            },
        ],
    )
    .unwrap();
    let positions = [
        Vec3::ZERO,
        Vec3::new(1., 0., 0.),
        Vec3::new(0., 1., 0.),
        Vec3::new(2., 0., 0.),
        Vec3::new(3., 0., 0.),
        Vec3::new(2., 1., 0.),
    ];
    let boundary = super::super::boundary(base.request.boundaries[0]).unwrap();
    let initial = model.initial(20.).unwrap();
    let old = model
        .advance_with_liquid(
            &initial,
            &positions,
            0.1,
            &[boundary],
            None,
            &[vec![100.], vec![-100.]],
            &[LiquidCapacity::default(); 2],
        )
        .unwrap()
        .state;
    let mut request = base.request.surface_water.as_ref().unwrap().clone();
    let mut hot = request.bindings["sheet"].clone();
    hot.initial_liquid_kg_m2 = 1.;
    let mut cold = hot.clone();
    cold.initial_liquid_kg_m2 = 0.0001;
    request.bindings = BTreeMap::from([("hot".into(), hot), ("cold".into(), cold)]);
    let supply = request.supply.as_mut().unwrap();
    let zero = supply.bindings["sheet"].clone();
    supply.bindings = BTreeMap::from([("hot".into(), zero.clone()), ("cold".into(), zero)]);
    request.maximum_liquid_loading_kg_m2 = 2.;
    request.qualification = "Synthetic fixed Ret and dry thermal laws over the explicit pressure table and [0,2] kg per reference square metre; no physical textile assertion".into();
    request.wet_vapor_pressure_pa = vec![
        [-20., 0.],
        [old.temperature_c()[1][0], 1000.],
        [old.temperature_c()[0][0], 10000.],
        [80., 10000.],
    ];
    let water = Water::from_materials(
        request,
        &model,
        &[record],
        &["hot".into(), "cold".into()],
        &[0, 1],
        &[20.; 2],
    )
    .unwrap();

    // In units of 1000 Pa and .005 kg: C=k_hot=k_cold=1, wet pressures 10 and 1,
    // cold mass .01. The first event solves p²-1.02p+.11=0. A later full-duration
    // root 110/21 also balances vapor, but has incorrectly skipped cold depletion and rewetting.
    let expected_pressure = 1000. * (1.02_f64 - (1.02_f64 * 1.02 - 0.44).sqrt()) / 2.;
    let expected_time = 0.01 / (1. - expected_pressure / 1000.);
    let later = water
        .plan_at_pressure(
            &model,
            &old,
            &positions,
            0,
            0.,
            10.,
            110000. / 21.,
            false,
            None,
        )
        .unwrap();
    near(later.seconds, 10.);
    assert!(later.condensed[1] > 0.);
    near(
        later.evaporated.iter().sum::<f64>() - later.condensed.iter().sum::<f64>(),
        5e-6 * (110000. / 21.),
    );

    let first = water.plan(&model, &old, &positions, 0, 10.).unwrap();
    near(first.seconds, expected_time);
    assert!(first.seconds < 0.02);
    assert_eq!(first.remaining[1], 0.);
    assert!(first.remaining[0] > 0.);
    assert_eq!(first.condensed, vec![0., 0.]);
    near(first.evaporated[1], 0.00005);
    near(
        first.evaporated.iter().sum::<f64>() / 5e-6,
        expected_pressure,
    );

    // External drying changes g(p), but cannot skip the cold patch's first event.
    // In the same units k_ambient=1, p_ambient=0: p=(11-3p)*.01/(1-p).
    let mut exchanging = water.clone();
    exchanging
        .request
        .vapor_reservoir
        .as_mut()
        .unwrap()
        .ambient_exchange = Some(ambient_request(5e-6, 0., 20.));
    exchanging.request.validate(1).unwrap();
    let pressure = 1000. * (1.03_f64 - (1.03_f64 * 1.03 - 0.44).sqrt()) / 2.;
    let seconds = 0.01 / (1. - pressure / 1000.);
    let first = exchanging.plan(&model, &old, &positions, 0, 10.).unwrap();
    near(first.seconds, seconds);
    assert_eq!(first.remaining[1], 0.);
    assert_eq!(first.condensed, vec![0., 0.]);
    near(
        first.evaporated.iter().sum::<f64>() - 5e-6 * pressure * seconds,
        5e-6 * pressure,
    );
}

#[test]
fn finite_vapor_requires_independent_source_and_preserves_existing_reservoir_modes() {
    let finite = finite_fixture(0.1, 1., 1e-5, 1000.);
    let input = serde_json::to_value(finite.request.surface_water.as_ref().unwrap()).unwrap();
    for case in 0..12 {
        let mut invalid = input.clone();
        match case {
            0 => invalid["vapor_reservoir"]["source"]["note"] = json!(""),
            1 => invalid["vapor_reservoir"]["allow_estimates"] = json!(false),
            2 => invalid["vapor_reservoir"]["vapor_capacitance_kg_pa"] = json!(0.),
            3 => invalid["vapor_reservoir"]["initial_vapor_mass_kg"] = json!(-1.),
            4 => invalid["vapor_reservoir"]["pressure_domain_pa"] = json!([2000., 3000.]),
            5 => invalid["vapor_reservoir"]["max_iterations"] = json!(0),
            6 => invalid["vapor_reservoir"]["mass_tolerance_kg"] = json!(0.),
            7 => invalid["vapor_reservoir"]["temperature_c"] = json!(21.),
            8 => invalid["outside_vapor_pressure_pa"] = json!([1000.]),
            9 => invalid["vapor_reservoir"] = Value::Null,
            10 => invalid["supply"] = Value::Null,
            _ => invalid["condensation"] = Value::Null,
        }
        let request: Request = serde_json::from_value(invalid).unwrap();
        assert!(
            request.validate(1).is_err(),
            "invalid reservoir case {case}"
        );
    }
    for mut history in [
        fixture(0.05, 0.1),
        supplied_fixture(0.05, 0.1, vec![0.], vec![20.]),
        condensing_fixture(0.05, 0.1, vec![1000.], vec![20.]),
        with_drainage(
            condensing_fixture(0.05, 0.1, vec![1000.], vec![20.]),
            vec![0.],
        ),
    ] {
        let mut with_reservoir = history.request.surface_water.as_ref().unwrap().clone();
        with_reservoir.vapor_reservoir = finite
            .request
            .surface_water
            .as_ref()
            .unwrap()
            .vapor_reservoir
            .clone();
        assert!(with_reservoir.validate(1).is_err());
        advance(&mut history, 0.5, 0.1).unwrap();
        let result = finite_snapshot(&history);
        assert!(result.get("vapor_reservoir").is_none());
        assert!(result["request"].get("vapor_reservoir").is_none());
    }
}

#[test]
fn finite_vapor_iteration_domain_and_late_thermal_failures_roll_back_all_owners() {
    for case in 0..5 {
        let mut history = finite_fixture(0.1, 0.1, 1e-5, 1000.);
        constant_wet_pressure(&mut history, 4000.);
        match case {
            0 => {
                for request in [
                    history.request.surface_water.as_mut().unwrap(),
                    &mut history.water.as_mut().unwrap().request,
                ] {
                    request.vapor_reservoir.as_mut().unwrap().max_iterations = 1;
                }
            }
            1 => {
                for request in [
                    history.request.surface_water.as_mut().unwrap(),
                    &mut history.water.as_mut().unwrap().request,
                ] {
                    request.vapor_reservoir.as_mut().unwrap().pressure_domain_pa = [0., 1050.];
                }
            }
            2 => history = variable_fixture(history, 1, [0.0025; 2], [19.5, 60.]),
            3 => history.request.max_cell_steps = 1,
            _ => {
                history = finite_fixture(0., 1., 1e-5, 6000.);
                constant_wet_pressure(&mut history, 4000.);
                for request in [
                    history.request.surface_water.as_mut().unwrap(),
                    &mut history.water.as_mut().unwrap().request,
                ] {
                    request.maximum_liquid_loading_kg_m2 = 0.001;
                }
            }
        }
        let before = finite_snapshot(&history);
        assert!(
            advance(&mut history, 0.5, 1.).is_err(),
            "finite refusal case {case}"
        );
        assert_eq!(history.state.temperature_c(), &[vec![20.]]);
        assert_eq!(history.time_s, 0.);
        assert_eq!(history.thermal_steps, 0);
        let mut after = finite_snapshot(&history);
        let probes = after["vapor_reservoir"]["pressure_trials"]
            .as_u64()
            .unwrap() as usize;
        assert_eq!(history.cell_steps, probes * history.model.cells());
        assert_eq!(probes == 0, case == 3);
        // Physical inventories, enthalpy and time roll back; work already performed does not.
        after["vapor_reservoir"]["pressure_trials"] =
            before["vapor_reservoir"]["pressure_trials"].clone();
        assert_eq!(after, before);
    }
}

#[test]
fn finite_vapor_pressure_probes_share_heat_budget_and_failed_retries_do_not_refund_them() {
    let mut history = finite_fixture(0.1, 1., 1e-5, 1000.);
    constant_wet_pressure(&mut history, 4000.);
    history.request.max_cell_steps = 4;
    for _ in 0..2 {
        assert!(advance(&mut history, 0.5, 1.).is_err());
        assert_eq!(history.cell_steps, 3);
        assert_eq!(history.pressure_cell_steps, 3);
        assert_eq!(history.time_s, 0.);
        assert_eq!(history.state.temperature_c(), &[vec![20.]]);
        let report = finite_snapshot(&history);
        assert_eq!(report["vapor_reservoir"]["pressure_trials"], 3);
        assert_eq!(report["vapor_reservoir"]["remaining_vapor_mass_kg"], 0.01);
        assert_eq!(report["remaining_liquid_kg"], 0.05);
    }
    history.request.max_cell_steps = 1000;
    advance(&mut history, 0.5, 1.).unwrap();
    let probes = finite_snapshot(&history)["vapor_reservoir"]["pressure_trials"]
        .as_u64()
        .unwrap() as usize;
    assert!(probes > 3);
    assert_eq!(history.thermal_steps, 1);
    assert_eq!(history.cell_steps, probes + 1);
    finite_energy_balance(&history);
}

#[test]
fn finite_vapor_enthalpy_reference_changes_no_temperature_or_thermostat_heat() {
    let mut base = finite_fixture(0.1, 0.25, 1e-5, 1000.);
    constant_wet_pressure(&mut base, 4000.);
    let mut shifted = base.clone();
    shifted
        .request
        .surface_water
        .as_mut()
        .unwrap()
        .enthalpy_reference_c = 50.;
    shifted.water.as_mut().unwrap().request.enthalpy_reference_c = 50.;
    advance(&mut base, 0.5, 1.).unwrap();
    advance(&mut shifted, 0.5, 1.).unwrap();
    assert_eq!(base.state.temperature_c(), shifted.state.temperature_c());
    let a = finite_snapshot(&base);
    let b = finite_snapshot(&shifted);
    assert_eq!(
        a["vapor_reservoir"]["remaining_vapor_mass_kg"],
        b["vapor_reservoir"]["remaining_vapor_mass_kg"]
    );
    near(
        a["vapor_reservoir"]["isothermal_heat_removed_j"]
            .as_f64()
            .unwrap(),
        b["vapor_reservoir"]["isothermal_heat_removed_j"]
            .as_f64()
            .unwrap(),
    );
    assert!(
        a["vapor_reservoir"]["isothermal_heat_removed_j"]
            .as_f64()
            .unwrap()
            < 0.
    );
    finite_energy_balance(&base);
    finite_energy_balance(&shifted);
}

#[test]
fn drainage_exports_only_liquid_sensible_heat_and_uses_reference_area() {
    for area in [0.5, 1.] {
        let mut h = with_drainage(supplied_fixture(0.1, 0.5, vec![0.], vec![20.]), vec![0.02]);
        fixed_pressure(&mut h, 4000.);
        advance(&mut h, area, 2.).unwrap();
        let w = h.water.as_ref().unwrap();
        near(h.state.temperature_c()[0][0], 20.);
        near(w.remaining[0], 0.03);
        near(w.drained[0], 0.02); // .02 kg/(reference m² s) * .5 m² * 2 s.
        assert_eq!(w.evaporated, vec![0.]);
        assert_eq!(w.latent_j, 0.);
        near(w.drained_sensible_j[0], 400.);
        near(w.liquid_stored_j, -400.);
        near(h.balance_error_j(), 0.);
        let report = w.snapshot(h.state.temperature_c(), true, 0.).unwrap();
        assert_eq!(report["schema"], "ftx-textile-surface-water-result/4");
        near(
            report["patches"][0]["exported_liquid_sensible_energy_j"]
                .as_f64()
                .unwrap(),
            400.,
        );
        assert!(report.get("condensed_liquid_kg").is_none());
    }
}

fn with_drainage(mut history: SurfaceHistory, rates: Vec<f64>) -> SurfaceHistory {
    let mut request = history.water.as_ref().unwrap().request.clone();
    request.schema = "ftx-textile-surface-water/4".into();
    request.drainage = Some(serde_json::from_value(json!({
        "schema":"ftx-textile-liquid-drainage/1", "bindings":{"sheet":{"rate_kg_m2_s":rates}},
        "source":{"reference":"test:prescribed-drainage","accessed_on":"2026-10-30",
            "note":"Synthetic outflow; not measured runoff"},
        "evidence":"estimate","allow_estimates":true,"method":"Independent reference-area removal",
        "qualification":"Stock-limited co-moving liquid at old inner-cell temperature; evaporation and drainage proportionally share incoming flow at empty stock"
    })).unwrap());
    request
        .validate(request.outside_vapor_pressure_pa.len())
        .unwrap();
    history.water.as_mut().unwrap().request = request.clone();
    history.request.surface_water = Some(request);
    history
}

fn fixed_pressure(history: &mut SurfaceHistory, ambient: f64) {
    for request in [
        &mut history.water.as_mut().unwrap().request,
        history.request.surface_water.as_mut().unwrap(),
    ] {
        request.wet_vapor_pressure_pa = vec![[-20., 4000.], [80., 4000.]];
        request.outside_vapor_pressure_pa.fill(ambient);
    }
}

#[test]
fn evaporation_and_drainage_share_empty_stock_and_split_exact_dryout() {
    for (loading, expected_e, expected_d, dryouts) in
        [(0.05, 0.021, 0.014, 1), (0., 0.006, 0.004, 0)]
    {
        for step in [2., 0.125] {
            let mut h = with_drainage(
                supplied_fixture(loading, step, vec![0.01], vec![20.]),
                vec![0.02],
            );
            fixed_pressure(&mut h, 1000.);
            h.water.as_mut().unwrap().begin_mechanical_interval();
            // E=.015, D=.01 and I=.005 kg/s. Wet .025 kg dries at1.25s; empty input splits3:2.
            advance(&mut h, 0.5, 2.)
                .unwrap_or_else(|error| panic!("loading={loading}, step={step}: {error:?}"));
            let w = h.water.as_ref().unwrap();
            assert_eq!(w.remaining, vec![0.]);
            near(w.evaporated[0], expected_e);
            near(w.drained[0], expected_d);
            near(w.latent_j, expected_e * 10000.);
            assert_eq!(w.dryout_events, dryouts);
            let flow = w.mechanical_flow.as_ref().unwrap();
            near(flow.incoming[0], 0.01);
            near(flow.outgoing[0], 0.5 * loading + 0.01);
            near(flow.evaporated[0], expected_e);
            near(flow.drained[0], expected_d);
            near(h.balance_error_j(), 0.);
        }
    }
}

#[test]
fn drainage_dryout_roundoff_does_not_erase_genuinely_retained_liquid() {
    let mut h = with_drainage(
        supplied_fixture(0.05 + 1e-8, 0.125, vec![0.01], vec![20.]),
        vec![0.02],
    );
    fixed_pressure(&mut h, 1000.);
    advance(&mut h, 0.5, 1.25).unwrap();
    let water = h.water.as_ref().unwrap();
    assert!((water.remaining[0] - 5e-9).abs() < 1e-16);
    assert_eq!(water.dryout_events, 0);
    assert!(water.remaining[0] > 0.);
    near(water.evaporated[0], 0.01875);
    near(water.drained[0], 0.0125);
    near(h.balance_error_j(), 0.);
}

#[test]
fn condensation_and_drainage_keep_phase_heat_and_sensible_reference_independent() {
    let mut h = with_drainage(
        condensing_fixture(0., 1., vec![6000.], vec![40.]),
        vec![0.01],
    );
    fixed_pressure(&mut h, 6000.);
    let mut shifted = h.clone();
    shifted.water.as_mut().unwrap().request.enthalpy_reference_c = 100.;
    shifted
        .request
        .surface_water
        .as_mut()
        .unwrap()
        .enthalpy_reference_c = 100.;
    for current in [&mut h, &mut shifted] {
        advance(current, 0.5, 1.).unwrap();
        let w = current.water.as_ref().unwrap();
        // .01 kg vapor enters, .005 kg drains at20 C. Latent100J + mixing200J heat105J/K.
        near(
            current.state.temperature_c()[0][0],
            20. + 300. / (100. + 5. + 1. / 1.2),
        );
        near(w.condensed[0], 0.01);
        near(w.drained[0], 0.005);
        near(w.remaining[0], 0.005);
        near(w.condensation_latent_j, 100.);
        assert_eq!(w.latent_j, 0.);
        near(current.balance_error_j(), 0.);
    }
    assert_eq!(h.state.temperature_c(), shifted.state.temperature_c());
    near(
        shifted.water.as_ref().unwrap().drained_sensible_j[0]
            - h.water.as_ref().unwrap().drained_sensible_j[0],
        -500.,
    );
}

#[test]
fn insufficient_drainage_refuses_overflow_and_rolls_back_all_thermal_state() {
    let mut h = with_drainage(supplied_fixture(0., 0.5, vec![0.15], vec![20.]), vec![0.01]);
    fixed_pressure(&mut h, 1000.);
    let initial = h
        .water
        .as_ref()
        .unwrap()
        .snapshot(h.state.temperature_c(), true, 0.)
        .unwrap();
    assert!(advance(&mut h, 0.5, 1.).is_err());
    assert_eq!(h.time_s, 0.);
    assert_eq!(h.state.temperature_c(), &[vec![20.]]);
    assert_eq!(
        h.water
            .as_ref()
            .unwrap()
            .snapshot(h.state.temperature_c(), true, 0.)
            .unwrap(),
        initial
    );
    assert_eq!(h.thermal_steps, 0);
}

#[test]
fn drainage_requires_complete_source_and_zero_demand_preserves_legacy_history() {
    let mut old = condensing_fixture(0.03, 0.25, vec![6000.], vec![40.]);
    let mut new = with_drainage(old.clone(), vec![0.]);
    let valid = new.water.as_ref().unwrap().request.clone();
    for case in 0..8 {
        let mut q = valid.clone();
        match case {
            0 => q.drainage = None,
            1 => q.schema = "ftx-textile-surface-water/3".into(),
            2 => q.drainage.as_mut().unwrap().bindings.clear(),
            3 => q
                .drainage
                .as_mut()
                .unwrap()
                .bindings
                .get_mut("sheet")
                .unwrap()
                .rate_kg_m2_s
                .clear(),
            4 => {
                q.drainage
                    .as_mut()
                    .unwrap()
                    .bindings
                    .get_mut("sheet")
                    .unwrap()
                    .rate_kg_m2_s[0] = -1.
            }
            5 => {
                q.drainage
                    .as_mut()
                    .unwrap()
                    .bindings
                    .get_mut("sheet")
                    .unwrap()
                    .rate_kg_m2_s[0] = f64::NAN
            }
            6 => q.drainage.as_mut().unwrap().allow_estimates = false,
            _ => q.drainage.as_mut().unwrap().qualification.clear(),
        }
        assert!(q.validate(1).is_err(), "invalid drainage case {case}");
    }
    for current in [&mut old, &mut new] {
        advance(current, 0.5, 1.).unwrap();
    }
    assert_eq!(old.state.temperature_c(), new.state.temperature_c());
    assert_eq!(old.stored_j, new.stored_j);
    assert_eq!(old.thermal_steps, new.thermal_steps);
    let (a, b) = (old.water.unwrap(), new.water.unwrap());
    assert_eq!(a.remaining, b.remaining);
    assert_eq!(a.evaporated, b.evaporated);
    assert_eq!(a.condensed, b.condensed);
    assert_eq!(a.latent_j, b.latent_j);
    assert_eq!(a.liquid_stored_j, b.liquid_stored_j);
    assert_eq!(b.drained, vec![0.]);
}

#[test]
fn condensation_warms_a_dry_textile_and_conserves_incoming_vapor_enthalpy() {
    let mut history = condensing_fixture(0., 1., vec![6000.], vec![40.]);
    // T_old=20 gives p_wet=4000 Pa. R=10, area=.5 and L=10000 => .01 kg enters.
    // The new film adds 10 J/K; latent release is 100 J and vapor mixing is 200 J.
    let capacity = 100. + 0.01 * 1000.;
    let conductance = 0.5 / 1.2;
    let expected = (capacity * 20. + 2. * conductance * 20. + 300.) / (capacity + 2. * conductance);
    advance(&mut history, 0.5, 1.).unwrap();
    near(history.state.temperature_c()[0][0], expected);
    let report = history.finish("path", "initial", 1.).unwrap();
    let water = &report["surface_water"];
    assert_eq!(water["schema"], "ftx-textile-surface-water-result/3");
    near(water["initial_liquid_kg"].as_f64().unwrap(), 0.);
    near(water["condensed_liquid_kg"].as_f64().unwrap(), 0.01);
    near(water["remaining_liquid_kg"].as_f64().unwrap(), 0.01);
    near(water["evaporated_liquid_kg"].as_f64().unwrap(), 0.);
    near(
        water["condensation_latent_energy_j"].as_f64().unwrap(),
        100.,
    );
    near(
        water["incoming_vapor_sensible_energy_j"].as_f64().unwrap(),
        400.,
    );
    near(water["mass_balance_error_kg"].as_f64().unwrap(), 0.);
    let independent = report["stored_change_j"].as_f64().unwrap()
        + water["liquid_stored_change_j"].as_f64().unwrap()
        - 400.
        - 100.
        - report["net_boundary_energy_j"].as_f64().unwrap();
    near(independent, 0.);
    near(report["balance_error_j"].as_f64().unwrap(), independent);
    near(
        water["patches"][0]["condensed_liquid_kg"].as_f64().unwrap(),
        0.01,
    );
    near(
        water["patches"][0]["incoming_vapor_sensible_energy_j"]
            .as_f64()
            .unwrap(),
        400.,
    );
}

#[test]
fn condensed_water_can_reevaporate_after_a_boundary_reversal() {
    let mut history = condensing_fixture(0., 0.1, vec![6000., 1000.], vec![30., 10.]);
    history
        .advance(&geometry(0.5), 0.5, 0, 0, None, None, None)
        .unwrap();
    let condensed = history.water.as_ref().unwrap().condensed[0];
    let warm = history.state.temperature_c()[0][0];
    assert!(condensed > 0. && warm > 20.);
    history
        .advance(&geometry(0.5), 1., 1, 1, None, None, None)
        .unwrap();
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.condensed[0], condensed);
    near(water.evaporated[0], condensed);
    assert_eq!(water.remaining[0], 0.);
    assert_eq!(water.dryout_events, 1);
    assert!(history.state.temperature_c()[0][0] < warm);
    near(history.balance_error_j(), 0.);
}

#[test]
fn condensation_uses_current_transfer_area_and_reference_inventory_domain() {
    let mut small = condensing_fixture(0., 1., vec![6000.], vec![20.]);
    let mut large = condensing_fixture(0., 1., vec![6000.], vec![20.]);
    advance(&mut small, 0.5, 1.).unwrap();
    advance(&mut large, 1., 1.).unwrap();
    near(small.water.as_ref().unwrap().condensed[0], 0.01);
    near(large.water.as_ref().unwrap().condensed[0], 0.02);
    // Domain capacity remains .1 kg/reference m² * .5 reference m², not stretched area.
    let mut overflow = condensing_fixture(0.08, 1., vec![6000.], vec![20.]);
    let initial_temperature = overflow.state.temperature_c().to_vec();
    assert!(advance(&mut overflow, 1., 1.).is_err());
    assert_eq!(overflow.state.temperature_c(), initial_temperature);
    assert_eq!(overflow.water.as_ref().unwrap().remaining[0], 0.04);
    assert_eq!(overflow.water.as_ref().unwrap().condensed[0], 0.);
    assert_eq!(overflow.water.as_ref().unwrap().condensation_latent_j, 0.);
    assert_eq!(overflow.thermal_steps, 0);

    // Several accepted thermal subdivisions precede this overflow; the containing mechanical
    // interval still publishes none of their liquid, heat, temperatures or source counters.
    let mut late = condensing_fixture(0., 0.1, vec![6000.], vec![20.]);
    late.water
        .as_mut()
        .unwrap()
        .request
        .maximum_liquid_loading_kg_m2 = 0.005;
    let before = late.state.temperature_c().to_vec();
    assert!(advance(&mut late, 0.5, 1.).is_err());
    assert_eq!(late.state.temperature_c(), before);
    assert_eq!(late.water.as_ref().unwrap().remaining, vec![0.]);
    assert_eq!(late.water.as_ref().unwrap().condensed, vec![0.]);
    assert_eq!(late.water.as_ref().unwrap().condensation_latent_j, 0.);
    assert_eq!(late.thermal_steps, 0);
}

#[test]
fn condensation_effective_enthalpy_reference_only_relabels_the_complete_energy_ledger() {
    let mut zero = condensing_fixture(0.01, 0.1, vec![6000.], vec![40.]);
    let mut shifted = condensing_fixture(0.01, 0.1, vec![6000.], vec![40.]);
    shifted.water.as_mut().unwrap().request.enthalpy_reference_c = 100.;
    shifted
        .request
        .surface_water
        .as_mut()
        .unwrap()
        .enthalpy_reference_c = 100.;
    advance(&mut zero, 0.5, 1.).unwrap();
    advance(&mut shifted, 0.5, 1.).unwrap();
    assert_eq!(zero.state.temperature_c(), shifted.state.temperature_c());
    assert_eq!(
        zero.water.as_ref().unwrap().remaining,
        shifted.water.as_ref().unwrap().remaining
    );
    assert_eq!(
        zero.water.as_ref().unwrap().condensed,
        shifted.water.as_ref().unwrap().condensed
    );
    near(zero.balance_error_j(), 0.);
    near(shifted.balance_error_j(), 0.);
    let a = zero.water.as_ref().unwrap();
    let b = shifted.water.as_ref().unwrap();
    near(
        b.incoming_vapor_sensible_j[0] - a.incoming_vapor_sensible_j[0],
        -a.condensed[0] * 1000. * 100.,
    );
}

#[test]
fn condensation_requires_its_independent_source_and_cannot_leak_into_older_versions() {
    let history = condensing_fixture(0., 1., vec![6000.], vec![20.]);
    let valid = history.request.surface_water.unwrap();
    for version in ["ftx-textile-surface-water/1", "ftx-textile-surface-water/2"] {
        let mut wrong = valid.clone();
        wrong.schema = version.into();
        assert!(wrong.validate(1).is_err());
    }
    for mutation in 0..5 {
        let mut wrong = valid.clone();
        let condensation = wrong.condensation.as_mut().unwrap();
        match mutation {
            0 => condensation.allow_estimates = false,
            1 => condensation.qualification.clear(),
            2 => condensation.source.reference.clear(),
            3 => condensation.vapor_temperature_c = vec![81.],
            _ => condensation.vapor_temperature_c.clear(),
        }
        assert!(wrong.validate(1).is_err());
    }
    let mut old = supplied_fixture(0.01, 1., vec![0.], vec![20.]);
    old.water
        .as_mut()
        .unwrap()
        .request
        .outside_vapor_pressure_pa[0] = 6000.;
    assert!(advance(&mut old, 0.5, 1.).is_err());
}

#[test]
fn condensation_refines_toward_the_same_coupled_temperature_and_mass() {
    let run = |step| {
        let mut history = condensing_fixture(0., step, vec![6000.], vec![40.]);
        advance(&mut history, 0.5, 1.).unwrap();
        near(history.balance_error_j(), 0.);
        (
            history.state.temperature_c()[0][0],
            history.water.as_ref().unwrap().condensed[0],
        )
    };
    let coarse = run(0.1);
    let medium = run(0.05);
    let fine = run(0.025);
    let reference = run(0.001);
    assert!((fine.0 - reference.0).abs() < (medium.0 - reference.0).abs());
    assert!((medium.0 - reference.0).abs() < (coarse.0 - reference.0).abs());
    assert!((fine.1 - reference.1).abs() < (medium.1 - reference.1).abs());
    assert!((medium.1 - reference.1).abs() < (coarse.1 - reference.1).abs());
}

#[test]
fn supplied_liquid_enthalpy_enters_the_actual_heat_solve_and_balances_independently() {
    let mut warm = supplied_fixture(0.05, 1., vec![0.01], vec![40.]);
    let mut cold = supplied_fixture(0.05, 1., vec![0.01], vec![0.]);
    // Reference area .5: .025 kg initially, .005 kg delivered, .015 kg evaporated.
    // Warm incoming liquid adds 100 J of mixing heat; latent removal is 150 J.
    let remaining = 0.025 + (0.005 - 0.015);
    let capacity = 100. + remaining * 1000.;
    let conductance = 0.5 / 1.2;
    let expected =
        (capacity * 20. + 2. * conductance * 20. + 100. - 150.) / (capacity + 2. * conductance);
    advance(&mut warm, 0.5, 1.).unwrap();
    advance(&mut cold, 0.5, 1.).unwrap();
    near(warm.state.temperature_c()[0][0], expected);
    assert!(cold.state.temperature_c()[0][0] < warm.state.temperature_c()[0][0]);
    let result = warm.finish("path", "initial", 1.).unwrap();
    let water = &result["surface_water"];
    assert_eq!(water["schema"], "ftx-textile-surface-water-result/2");
    near(water["supplied_liquid_kg"].as_f64().unwrap(), 0.005);
    near(
        water["supplied_liquid_sensible_energy_j"].as_f64().unwrap(),
        200.,
    );
    near(
        water["patches"][0]["supplied_liquid_sensible_energy_j"]
            .as_f64()
            .unwrap(),
        200.,
    );
    near(water["remaining_liquid_kg"].as_f64().unwrap(), remaining);
    near(water["evaporated_liquid_kg"].as_f64().unwrap(), 0.015);
    near(water["mass_balance_error_kg"].as_f64().unwrap(), 0.);
    let balance = result["stored_change_j"].as_f64().unwrap()
        + water["liquid_stored_change_j"].as_f64().unwrap()
        + water["exported_vapor_sensible_energy_j"].as_f64().unwrap()
        + water["latent_energy_j"].as_f64().unwrap()
        - water["supplied_liquid_sensible_energy_j"].as_f64().unwrap()
        - result["net_boundary_energy_j"].as_f64().unwrap();
    near(balance, 0.);
    near(result["balance_error_j"].as_f64().unwrap(), balance);
    near(
        result["trace"][0]["surface_water"]["supplied_liquid_kg"]
            .as_f64()
            .unwrap(),
        0.005,
    );
}

#[test]
fn continuous_supply_survives_exact_dryout_and_rewets_an_empty_patch() {
    let mut history = supplied_fixture(0.015, 1., vec![0.01], vec![20.]);
    // Initial .0075 kg / (.015 evaporation - .005 supply) kg/s = .75 s to dryout.
    // The remaining .25 s is supply limited, not an omitted dry interval.
    advance(&mut history, 0.5, 1.).unwrap();
    assert_eq!(history.thermal_steps, 2);
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.dryout_events, 1);
    assert_eq!(water.remaining, vec![0.]);
    near(water.supplied[0], 0.005);
    near(water.evaporated[0], 0.0125);
    near(water.latent_j, 125.);
    near(history.balance_error_j(), 0.);

    let mut dry = supplied_fixture(0., 1., vec![0.01, 0.08], vec![20., 20.]);
    dry.advance(&geometry(0.5), 0.5, 0, 0, None, None, None)
        .unwrap();
    assert_eq!(dry.water.as_ref().unwrap().remaining, vec![0.]);
    near(dry.water.as_ref().unwrap().evaporated[0], 0.0025);
    dry.advance(&geometry(0.5), 1., 1, 1, None, None, None)
        .unwrap();
    assert!(dry.water.as_ref().unwrap().remaining[0] > 0.);
    near(dry.water.as_ref().unwrap().supplied[0], 0.0025 + 0.02);
    near(dry.balance_error_j(), 0.);
}

#[test]
fn mechanical_interval_flows_come_from_accepted_plans_after_prior_dryout() {
    let mut history = supplied_fixture(0.015, 1., vec![0.01], vec![20.]);
    history.water.as_mut().unwrap().begin_mechanical_interval();
    advance(&mut history, 0.5, 1.).unwrap();
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.remaining, vec![0.]);
    let prior_evaporation = water.evaporated[0];
    assert!(prior_evaporation > 0.);
    let flow = water.mechanical_flow.as_ref().unwrap();
    near(flow.incoming[0], 0.005);
    near(flow.outgoing[0], 0.0125);

    history.water.as_mut().unwrap().begin_mechanical_interval();
    history
        .advance(&geometry(0.5), 2., 0, 1, None, None, None)
        .unwrap();
    let water = history.water.as_ref().unwrap();
    let flow = water.mechanical_flow.as_ref().unwrap();
    assert_eq!(water.remaining, vec![0.]);
    assert_eq!(flow.incoming, vec![0.005]);
    assert_eq!(flow.outgoing, flow.incoming);
    // Cumulative subtraction rounds differently; it must not invent a dry-mass loss.
    assert_ne!(water.evaporated[0] - prior_evaporation, flow.outgoing[0]);
    near(history.balance_error_j(), 0.);
}

#[test]
fn interval_supply_uses_reference_area_and_preserves_sensible_reference_and_refinement() {
    let mut reference = supplied_fixture(0.05, 0.1, vec![0.01, 0.02], vec![40., 5.]);
    let mut shifted = reference.clone();
    shifted.water.as_mut().unwrap().request.enthalpy_reference_c = 15.;
    for history in [&mut reference, &mut shifted] {
        history
            .advance(&geometry(0.5), 0.5, 0, 0, None, None, None)
            .unwrap();
        history
            .advance(&geometry(1.), 1., 1, 1, None, None, None)
            .unwrap();
        near(
            history.water.as_ref().unwrap().supplied[0],
            0.5 * (0.01 * 0.5 + 0.02 * 0.5),
        );
        near(history.balance_error_j(), 0.);
    }
    assert_eq!(
        reference.state.temperature_c(),
        shifted.state.temperature_c()
    );
    near(
        reference.water.as_ref().unwrap().energy_correction_j(),
        shifted.water.as_ref().unwrap().energy_correction_j(),
    );
    near(
        reference.water.as_ref().unwrap().supplied_sensible_j[0],
        1000. * 0.5 * (0.01 * 0.5 * 40. + 0.02 * 0.5 * 5.),
    );
    let temperature = |step| {
        let mut history = supplied_fixture(0.05, step, vec![0.01], vec![40.]);
        advance(&mut history, 0.5, 1.).unwrap();
        history.state.temperature_c()[0][0]
    };
    let refined = temperature(1. / 512.);
    assert!((temperature(0.125) - refined).abs() < 0.6 * (temperature(0.25) - refined).abs());
}

#[test]
fn supply_requires_independent_complete_sources_and_overflow_rolls_back_the_interval() {
    let mut history = supplied_fixture(0., 0.5, vec![0.15], vec![20.]);
    let mut request = history.water.as_ref().unwrap().request.clone();
    let supply = request.supply.as_mut().unwrap();
    supply.allow_estimates = false;
    assert!(request.validate(1).is_err());
    request.supply.as_mut().unwrap().allow_estimates = true;
    request
        .supply
        .as_mut()
        .unwrap()
        .bindings
        .get_mut("sheet")
        .unwrap()
        .temperature_c[0] = 81.;
    assert!(request.validate(1).is_err());
    request
        .supply
        .as_mut()
        .unwrap()
        .bindings
        .get_mut("sheet")
        .unwrap()
        .temperature_c[0] = 20.;
    request
        .supply
        .as_mut()
        .unwrap()
        .bindings
        .get_mut("sheet")
        .unwrap()
        .rate_kg_m2_s
        .push(0.);
    assert!(request.validate(1).is_err());
    request
        .supply
        .as_mut()
        .unwrap()
        .bindings
        .get_mut("sheet")
        .unwrap()
        .rate_kg_m2_s
        .pop();
    request.replenishment_kg_m2_s = Some(0.);
    assert!(request.validate(1).is_err());
    request.replenishment_kg_m2_s = None;
    request.schema = "ftx-textile-surface-water/1".into();
    assert!(request.validate(1).is_err());
    // The first half second wets the patch within its .05 kg limit. The second overfills it,
    // so neither successful prefix state nor delivered mass/enthalpy may survive.
    let before = history
        .water
        .as_ref()
        .unwrap()
        .snapshot(history.state.temperature_c(), true, 0.)
        .unwrap();
    assert!(advance(&mut history, 0.5, 1.).is_err());
    assert_eq!(history.state.temperature_c(), &[vec![20.]]);
    assert_eq!(history.time_s, 0.);
    assert_eq!(history.cell_steps, 0);
    assert!(history.trace.is_empty());
    assert_eq!(
        history
            .water
            .as_ref()
            .unwrap()
            .snapshot(history.state.temperature_c(), true, 0.)
            .unwrap(),
        before
    );
}

#[test]
fn explicit_temperature_evaporation_balances_dry_and_liquid_sensible_plus_vapor_export() {
    let mut history = fixture(0.1, 1.);
    // 0.5 m² reference/current area: Cd=100 J/K, liquid starts at 0.05 kg.
    // Pressure(20)=4000 Pa, ambient=1000, Ret=10, L=10000 => 0.015 kg/s.
    let remaining = 0.05 - 0.015;
    let capacity = 100. + remaining * 1000.;
    let conductance = 0.5 / 1.2;
    let expected = (capacity * 20. + 2. * conductance * 20. - 150.) / (capacity + 2. * conductance);
    advance(&mut history, 0.5, 1.).unwrap();
    near(history.state.temperature_c()[0][0], expected);
    let result = history.finish("path", "initial", 1.).unwrap();
    let water = &result["surface_water"];
    near(water["remaining_liquid_kg"].as_f64().unwrap(), remaining);
    near(water["evaporated_liquid_kg"].as_f64().unwrap(), 0.015);
    near(water["latent_energy_j"].as_f64().unwrap(), 150.);
    // Outflow is at OLD 20 °C, never silently at the backward-Euler endpoint.
    near(
        water["exported_vapor_sensible_energy_j"].as_f64().unwrap(),
        300.,
    );
    near(
        water["liquid_stored_change_j"].as_f64().unwrap(),
        1000. * (remaining * expected - 0.05 * 20.),
    );
    near(
        result["stored_change_j"].as_f64().unwrap(),
        100. * (expected - 20.),
    );
    near(result["balance_error_j"].as_f64().unwrap(), 0.);
    near(water["mass_balance_error_kg"].as_f64().unwrap(), 0.);
    assert_eq!(
        water["unit_pressure_networks"][0]["layers"][0]["observation"]["value"],
        8.
    );
}

fn coincident_dryout_fixture() -> (SurfaceHistory, [Vec3; 6]) {
    let base = fixture(5e-8, 1e-4);
    let record = water_material(&base);
    let model = Surface::new(
        vec![DryThermalModel::new(vec![record.clone()], vec![], 1).unwrap()],
        6,
        vec![
            Patch {
                vertices: [0, 1, 2],
                reference_area_m2: 0.5,
                column: 0,
            },
            Patch {
                vertices: [3, 4, 5],
                reference_area_m2: 0.5,
                column: 0,
            },
        ],
    )
    .unwrap();
    let water = Water::from_materials(
        base.request.surface_water.clone().unwrap(),
        &model,
        &[record],
        &["sheet".into()],
        &[0, 0],
        &[20., 20.],
    )
    .unwrap();
    let mut history = SurfaceHistory::new(base.request, model).unwrap();
    history.water = Some(water);
    fixed_pressure(&mut history, 1000.);
    let positions = [
        Vec3::ZERO,
        Vec3::new(1., 0., 0.),
        Vec3::new(0., 1., 0.),
        Vec3::new(0., 0., 1.),
        Vec3::new(1. - f64::EPSILON, 0., 1.),
        Vec3::new(0., 1., 1.),
    ];
    (history, positions)
}

#[test]
fn coincident_evaporation_dryouts_conserve_complete_inventory_and_heat() {
    let (mut history, positions) = coincident_dryout_fixture();
    // Each reference patch owns 2.5e-8 kg. Constant pressure gives .015 kg/s on the
    // first patch; the second's area differs by one epsilon, separating dryout by
    // two time ulps. Subtracting rate*seconds leaves ~6.6e-24 kg whose positive Cp
    // vanishes next to the dry 200 J/(m² K). The event must export it, never drop it.
    let water = history.water.as_ref().unwrap();
    let plan = water
        .plan(&history.model, &history.state, &positions, 0, 1e-4)
        .unwrap();
    assert_eq!(plan.seconds, water.initial[0] / 0.015);
    assert_eq!(plan.remaining, vec![0., 0.]);
    assert_eq!(plan.evaporated, water.initial);
    assert!(plan.capacity_j_k.iter().all(|c| c.remaining_j_k == 0.));
    assert_eq!(plan.dryout_events, 2);
    history.water.as_mut().unwrap().begin_mechanical_interval();
    history
        .advance(&positions, 1e-4, 0, 0, None, None, None)
        .unwrap();
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.remaining, vec![0., 0.]);
    assert_eq!(water.evaporated, water.initial);
    assert_eq!(
        water.mechanical_flow.as_ref().unwrap().outgoing,
        water.initial
    );
    assert_eq!(water.dryout_events, 2);
    assert_eq!(history.thermal_steps, 2);
    near(water.latent_j, 5e-4);
    near(water.exported_sensible_j, 1e-3);
    near(history.balance_error_j(), 0.);
    let report = history.finish("path", "initial", 1e-4).unwrap();
    assert_eq!(report["surface_water"]["mass_balance_error_kg"], 0.);
}

#[test]
fn evaporation_dryout_keeps_the_event_clock_across_thermal_substeps() {
    // At constant pressure the same inventory dries 48 epsilons after the endpoint,
    // inside its 64-epsilon window. Halving the step must not halve that window.
    let duration = 5e-8 / 0.03;
    let loading = 5e-8 * (1. + 48. * f64::EPSILON);
    for divisions in [1, 2, 4] {
        let mut history = fixture(loading, duration / f64::from(divisions));
        fixed_pressure(&mut history, 1000.);
        advance(&mut history, 0.5, duration).unwrap();
        let water = history.water.as_ref().unwrap();
        assert_eq!(water.dryout_events, 1);
        assert_eq!(water.remaining, [0.]);
        assert!((water.evaporated[0] - water.initial[0]).abs() <= f64::EPSILON * loading);
        near(water.latent_j, loading * 0.5 * 10000.);
        near(history.balance_error_j(), 0.);
    }
}

#[test]
fn dryout_rounding_to_the_scheduled_endpoint_needs_no_zero_length_step() {
    // At 0.03 kg/(m² s), three substeps consume the entire 0.003 kg/m² film.
    // The last computed dry time is slightly shorter than the scheduled time
    // left, but both end at the same representable instant on the interval clock.
    let mut history = fixture(0.003, 0.1 / 3.);
    fixed_pressure(&mut history, 1000.);
    advance(&mut history, 0.5, 0.1).unwrap();
    assert_eq!(history.thermal_steps, 3);
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.dryout_events, 1);
    assert_eq!(water.remaining, [0.]);
    near(water.latent_j, 15.);
    near(history.balance_error_j(), 0.);
}

#[test]
fn unresolved_evaporation_tail_stays_wet_until_its_own_dryout() {
    let duration = 5e-8 / 0.03;
    let mut history = fixture(5e-8 * (1. + 1e-11), duration);
    fixed_pressure(&mut history, 1000.);
    advance(&mut history, 0.5, duration).unwrap();
    let water = history.water.as_ref().unwrap();
    let tail = water.remaining[0];
    assert!(tail > 0.);
    assert_eq!(200. + tail * 1000. / 0.5, 200.);
    assert_eq!(water.dryout_events, 0);
    assert_eq!(water.evaporated[0] + tail, water.initial[0]);
    assert_eq!(water.latent_j, water.evaporated[0] * 10000.);
    near(history.balance_error_j(), 0.);

    advance(&mut history, 0.5, duration * 1.5).unwrap();
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.dryout_events, 1);
    assert_eq!(water.remaining, [0.]);
    assert_eq!(water.evaporated, water.initial);
    near(water.latent_j, water.initial[0] * 10000.);
    near(history.balance_error_j(), 0.);
}

#[test]
fn unresolved_evaporation_tail_must_preserve_the_preload() {
    let history = fixture(5e-8, 1.);
    // Heat entering from the boundaries warms a column starting at exactly zero.
    // Even a tiny sensible energy would then change its zero source preload.
    let error = history
        .model
        .advance_with_liquid(
            &history.model.initial(0.).unwrap(),
            &geometry(0.5),
            1.,
            &[super::super::boundary(history.request.boundaries[0]).unwrap()],
            None,
            &[vec![0.]],
            &[LiquidCapacity {
                remaining_j_k: 1e-15,
                evaporating_from_j_k: Some(0.01),
            }],
        )
        .unwrap_err();
    assert!(error.message.contains("dry thermal preload"), "{error:?}");
}

#[test]
fn a_positive_film_below_the_capacity_resolution_still_refuses() {
    // Even partial evaporation cannot qualify an initially unresolved film.
    for (ambient, seconds) in [(4000., 1.), (1000., 1e-19)] {
        let mut history = fixture(1e-20, 1.);
        fixed_pressure(&mut history, ambient);
        let error = advance(&mut history, 0.5, seconds).unwrap_err();
        assert!(error.message.contains("liquid heat capacity"), "{error:?}");
        assert_eq!(history.time_s, 0.);
        let water = history.water.as_ref().unwrap();
        assert_eq!(water.remaining, water.initial);
        assert_eq!(water.evaporated, [0.]);
    }
}

#[test]
fn coincident_evaporation_dryouts_survive_earlier_thermal_subdivision() {
    let (mut history, positions) = coincident_dryout_fixture();
    // With 99% of the lifetime already spent, the final durations differ by ~120 eps
    // relative to that last 1%, but the two dryout times are within 2 eps. A comparison
    // against the final durations alone strands ~6.7e-24 kg on the second patch.
    let step = 0.99 * (2.5e-8 / 0.015);
    history.request.max_step_s = step;
    history.water.as_mut().unwrap().begin_mechanical_interval();
    history
        .advance(&positions, 2. * step, 0, 0, None, None, None)
        .unwrap();
    let water = history.water.as_ref().unwrap();
    assert_eq!(history.thermal_steps, 3);
    assert_eq!(water.dryout_events, 2);
    assert_eq!(water.remaining, vec![0., 0.]);
    assert_eq!(water.evaporated, water.initial);
    assert_eq!(
        water.mechanical_flow.as_ref().unwrap().outgoing,
        water.initial
    );
    near(water.latent_j, 5e-4);
    near(water.liquid_stored_j + water.exported_sensible_j, 0.);
    near(history.balance_error_j(), 0.);
}

#[test]
fn unrepresentable_positive_liquid_capacity_without_depletion_still_refuses() {
    let mut history = fixture(1e-20, 1.);
    fixed_pressure(&mut history, 4000.);
    let err = advance(&mut history, 0.5, 1.).unwrap_err();
    assert!(err.message.contains("liquid heat capacity is lost"));
    let water = history.water.as_ref().unwrap();
    assert_eq!(water.remaining, water.initial);
    assert_eq!(water.evaporated, vec![0.]);
    assert_eq!(water.dryout_events, 0);
    assert_eq!(history.thermal_steps, 0);
}

#[test]
fn evaporation_dryout_roundoff_keeps_a_genuinely_later_event_wet() {
    // The second case lies just outside the 64-epsilon event window after four steps.
    for excess in [1e-8, 0.015 * 128. * f64::EPSILON] {
        let mut history = fixture(0.015 + excess, 0.125);
        fixed_pressure(&mut history, 1000.);
        advance(&mut history, 0.5, 0.5).unwrap();
        let water = history.water.as_ref().unwrap();
        assert!((water.remaining[0] - 0.5 * excess).abs() < 1e-17);
        assert_eq!(water.dryout_events, 0);
        assert!(water.remaining[0] > 0.);
        near(water.evaporated[0], 0.0075);
        near(history.balance_error_j(), 0.);
    }
}

#[test]
fn dryout_splits_exact_time_then_uses_the_unchanged_dry_heat_authority() {
    let mut history = fixture(0.015, 1.);
    // 0.0075 kg / 0.015 kg/s = exactly 0.5 s, leaving 0.5 s dry.
    let conductance = 0.5 / 1.2;
    let dryout_temperature =
        (100. * 20. + 0.5 * 2. * conductance * 20. - 75.) / (100. + 0.5 * 2. * conductance);
    let dry_initial = history.model.initial(dryout_temperature).unwrap();
    let dry_next = history
        .model
        .advance(
            &dry_initial,
            &geometry(0.5),
            0.5,
            &[super::super::boundary(history.request.boundaries[0]).unwrap()],
        )
        .unwrap();
    advance(&mut history, 0.5, 1.).unwrap();
    near(
        history.state.temperature_c()[0][0],
        dry_next.state.temperature_c()[0][0],
    );
    assert_eq!(history.thermal_steps, 2);
    let result = history.finish("path", "initial", 1.).unwrap();
    assert_eq!(result["surface_water"]["remaining_liquid_kg"], 0.);
    assert_eq!(result["surface_water"]["dryout_events"], 1);
    near(
        result["surface_water"]["latent_energy_j"].as_f64().unwrap(),
        75.,
    );
    near(result["balance_error_j"].as_f64().unwrap(), 0.);
}

#[test]
fn reference_water_mass_is_fixed_while_current_area_controls_evaporation_and_refinement() {
    let mut small = fixture(0.1, 0.1);
    let mut stretched = fixture(0.1, 0.1);
    advance(&mut small, 0.5, 0.1).unwrap();
    advance(&mut stretched, 1., 0.1).unwrap();
    let a = small.water.as_ref().unwrap();
    let b = stretched.water.as_ref().unwrap();
    assert_eq!(a.initial, b.initial);
    near(b.evaporated[0], 2. * a.evaporated[0]);
    assert!(stretched.state.temperature_c()[0][0] < small.state.temperature_c()[0][0]);
    let temperature = |step| {
        let mut history = fixture(0.1, step);
        advance(&mut history, 0.5, 1.).unwrap();
        assert!(history.balance_error_j().abs() < 1e-8);
        history.state.temperature_c()[0][0]
    };
    let reference = temperature(1. / 512.);
    let coarse_error = (temperature(0.25) - reference).abs();
    let fine_error = (temperature(0.125) - reference).abs();
    assert!(
        fine_error < 0.6 * coarse_error,
        "{fine_error} !< {coarse_error}"
    );
    let mut feedback = fixture(0.1, 0.5);
    advance(&mut feedback, 0.5, 0.5).unwrap();
    let first = feedback.water.as_ref().unwrap().evaporated[0];
    advance(&mut feedback, 0.5, 1.).unwrap();
    let second = feedback.water.as_ref().unwrap().evaporated[0] - first;
    assert!(
        second > 0. && second < first,
        "cooling must reduce the next sampled vapor demand"
    );
}

#[test]
fn a_sensible_enthalpy_reference_change_preserves_temperatures_and_full_energy() {
    let mut reference = fixture(0.1, 0.25);
    let mut shifted = reference.clone();
    shifted.water.as_mut().unwrap().request.enthalpy_reference_c = 15.;
    advance(&mut reference, 0.5, 1.).unwrap();
    advance(&mut shifted, 0.5, 1.).unwrap();
    assert_eq!(
        reference.state.temperature_c(),
        shifted.state.temperature_c()
    );
    let a = reference.water.as_ref().unwrap();
    let b = shifted.water.as_ref().unwrap();
    assert_ne!(a.exported_sensible_j, b.exported_sensible_j);
    near(a.energy_correction_j(), b.energy_correction_j());
    near(reference.balance_error_j(), 0.);
    near(shifted.balance_error_j(), 0.);
}

#[test]
fn invalid_source_condensation_and_late_domain_or_event_budget_failure_are_transactional() {
    let mut history = fixture(0.015, 1.);
    let mut request = history.request.surface_water.clone().unwrap();
    request.allow_estimates = false;
    assert!(request.validate(1).is_err());
    request.allow_estimates = true;
    request.replenishment_kg_m2_s = Some(1e-9);
    assert!(request.validate(1).is_err());
    request.replenishment_kg_m2_s = Some(0.);
    request.wet_vapor_pressure_pa[1][0] = request.wet_vapor_pressure_pa[0][0];
    assert!(request.validate(1).is_err());
    // Initial minimum work fits, but dryout creates a second necessary step. Roll back its first
    // successful wet solve as well as time/counters/trace when that additional step is refused.
    history.request.max_cell_steps = 1;
    let before = history
        .water
        .as_ref()
        .unwrap()
        .snapshot(history.state.temperature_c(), true, 0.)
        .unwrap();
    assert!(advance(&mut history, 0.5, 1.).is_err());
    assert_eq!(history.state.temperature_c(), &[vec![20.]]);
    assert_eq!(history.cell_steps, 0);
    assert_eq!(history.time_s, 0.);
    assert!(history.trace.is_empty());
    assert_eq!(
        history
            .water
            .as_ref()
            .unwrap()
            .snapshot(history.state.temperature_c(), true, 0.)
            .unwrap(),
        before
    );
    let mut history = fixture(0.1, 1.);
    history
        .water
        .as_mut()
        .unwrap()
        .request
        .wet_vapor_pressure_pa = vec![[19.9, 3990.], [20.1, 4010.]];
    assert!(advance(&mut history, 0.5, 1.).is_err());
    assert_eq!(history.state.temperature_c(), &[vec![20.]]);
    assert_eq!(history.water.as_ref().unwrap().remaining, vec![0.05]);
    history
        .water
        .as_mut()
        .unwrap()
        .request
        .outside_vapor_pressure_pa[0] = 5000.;
    assert!(advance(&mut history, 0.5, 1.).is_err());
}

#[test]
fn dry_opt_in_and_zero_pressure_drop_do_not_create_evaporation() {
    let mut history = fixture(0., 1.);
    let expected = history
        .model
        .advance(
            &history.state,
            &geometry(1.),
            1.,
            &[super::super::boundary(history.request.boundaries[0]).unwrap()],
        )
        .unwrap();
    advance(&mut history, 1., 1.).unwrap();
    assert_eq!(
        history.state.temperature_c(),
        expected.state.temperature_c()
    );
    assert_eq!(history.water.as_ref().unwrap().evaporated, vec![0.]);
    let mut history = fixture(0.1, 1.);
    history
        .water
        .as_mut()
        .unwrap()
        .request
        .outside_vapor_pressure_pa[0] = 4000.;
    advance(&mut history, 0.5, 1.).unwrap();
    near(history.state.temperature_c()[0][0], 20.);
    assert_eq!(history.water.as_ref().unwrap().remaining, vec![0.05]);
    assert_eq!(history.water.as_ref().unwrap().latent_j, 0.);
}

#[test]
fn nonbinary_regular_steps_have_no_phantom_event_or_extra_budget_charge() {
    for loading in [0., 0.1] {
        let mut history = fixture(loading, 0.1);
        history.request.max_cell_steps = 10;
        advance(&mut history, 0.5, 1.).unwrap();
        assert_eq!(history.cell_steps, 10);
        assert_eq!(history.thermal_steps, 10);
        assert_eq!(history.time_s, 1.);
        near(history.balance_error_j(), 0.);
    }
}

fn with_finite_supply(mut history: SurfaceHistory, mass: f64, temperature: f64) -> SurfaceHistory {
    let mut request = history.water.as_ref().unwrap().request.clone();
    let supply = request.supply.as_mut().unwrap();
    supply.schema = "ftx-textile-liquid-supply/2".into();
    supply.finite_reservoir = Some(serde_json::from_value(json!({
        "schema":"ftx-textile-liquid-reservoir/1",
        "model":"well_mixed_constant_temperature_liquid_inventory/1",
        "initial_liquid_mass_kg":mass,"temperature_c":temperature,
        "source":{"reference":"test:finite-liquid-donor","accessed_on":"2026-11-20",
            "note":"Synthetic finite homogeneous liquid stock; no body or measured textile claim"},
        "evidence":"estimate","allow_estimates":true,
        "method":"Known initial inventory with prescribed constant-temperature withdrawal",
        "qualification":"Synthetic homogeneous source of the declared liquid, with no refill or unreported heat exchange"
    })).unwrap());
    request.validate(history.request.boundaries.len()).unwrap();
    let water = history.water.as_mut().unwrap();
    water.supply_reservoir = Some(supply::State::new(
        request
            .supply
            .as_ref()
            .unwrap()
            .finite_reservoir
            .as_ref()
            .unwrap(),
    ));
    water.request = request.clone();
    history.request.surface_water = Some(request);
    history
}

#[test]
fn finite_supply_shares_stock_across_unequal_pieces_and_solves_the_actual_depletion_time() {
    let mut base = with_finite_supply(supplied_fixture(0., 1., vec![0.02], vec![40.]), 0.03, 40.);
    constant_wet_pressure(&mut base, 1000.);
    let (mut history, mut positions) = conditioned_fixture(base);
    positions[4] = Vec3::new(6., 0., 0.); // Stretch current area; source ownership stays 1 m².
    let water = history.water.as_mut().unwrap();
    water
        .request
        .supply
        .as_mut()
        .unwrap()
        .bindings
        .get_mut("warm:0")
        .unwrap()
        .rate_kg_m2_s[0] = 0.03;
    history.request.surface_water = Some(water.request.clone());
    let before = finite_snapshot(&history);
    let proposal = history
        .water
        .as_ref()
        .unwrap()
        .plan(&history.model, &history.state, &positions, 0, 1.)
        .unwrap();
    // Reference demands are .5*.02 + 1*.03 = .04 kg/s, so .03 kg lasts .75 s.
    near(proposal.seconds, 0.75);
    near(proposal.supplied[0], 0.0075);
    near(proposal.supplied[1], 0.0225);
    assert_eq!(before, finite_snapshot(&history)); // A proposal cannot consume the donor.
    history
        .advance(&positions, 1., 0, 0, None, None, None)
        .unwrap();
    assert_eq!(history.thermal_steps, 2);
    let report = finite_snapshot(&history);
    let source = &report["supply_reservoir"];
    near(source["supplied_liquid_mass_kg"].as_f64().unwrap(), 0.03);
    near(source["requested_liquid_mass_kg"].as_f64().unwrap(), 0.04);
    near(source["unmet_liquid_mass_kg"].as_f64().unwrap(), 0.01);
    near(source["demand_balance_error_kg"].as_f64().unwrap(), 0.);
    assert_eq!(source["remaining_liquid_mass_kg"], 0.);
    assert_eq!(source["exhaustion_events"], 1);
    near(source["elapsed_seconds"].as_f64().unwrap(), 1.);
    near(
        source["exported_liquid_enthalpy_j"].as_f64().unwrap(),
        1200.,
    );
    near(source["liquid_enthalpy_change_j"].as_f64().unwrap(), -1200.);
    // Independent two-stage RC solution: full requested feed until .75 s, then dry source.
    for (patch, (area, current_area, old, supplied)) in
        [(0.5, 0.5, 10., 0.0075), (1., 2., 35., 0.0225)]
            .into_iter()
            .enumerate()
    {
        let dry_capacity = area * 0.2 * 1000.;
        let capacity = dry_capacity + supplied * 1000.;
        let conductance = 2. * current_area / 1.2;
        let first = (dry_capacity * old + supplied * 1000. * 40. + 0.75 * conductance * 20.)
            / (capacity + 0.75 * conductance);
        let final_temperature =
            (capacity * first + 0.25 * conductance * 20.) / (capacity + 0.25 * conductance);
        near(history.state.temperature_c()[patch][0], final_temperature);
        near(
            report["patches"][patch]["supplied_liquid_kg"]
                .as_f64()
                .unwrap(),
            supplied,
        );
    }
    near(history.balance_error_j(), 0.);
    near(report["mass_balance_error_kg"].as_f64().unwrap(), 0.);
    near(source["mass_balance_error_kg"].as_f64().unwrap(), 0.);
    history
        .advance(&positions, 2., 0, 1, None, None, None)
        .unwrap();
    let after = finite_snapshot(&history);
    assert_eq!(after["supplied_liquid_kg"], report["supplied_liquid_kg"]);
    assert_eq!(after["supply_reservoir"]["exhaustion_events"], 1);
    near(
        after["supply_reservoir"]["requested_liquid_mass_kg"]
            .as_f64()
            .unwrap(),
        0.08,
    );
    near(
        after["supply_reservoir"]["unmet_liquid_mass_kg"]
            .as_f64()
            .unwrap(),
        0.05,
    );
    near(
        after["supply_reservoir"]["elapsed_seconds"]
            .as_f64()
            .unwrap(),
        2.,
    );
}

#[test]
fn finite_supply_depletion_and_textile_dryout_are_distinct_conservative_events() {
    for (loading, steps) in [(0.005, 2), (0.015, 3)] {
        let mut history = with_finite_supply(
            supplied_fixture(loading, 1., vec![0.01], vec![20.]),
            0.00125,
            20.,
        );
        constant_wet_pressure(&mut history, 4000.);
        history.water.as_mut().unwrap().begin_mechanical_interval();
        advance(&mut history, 0.5, 1.).unwrap();
        let water = history.water.as_ref().unwrap();
        assert_eq!(history.thermal_steps, steps);
        assert_eq!(water.remaining, vec![0.]);
        assert_eq!(water.dryout_events, 1);
        near(water.supplied[0], 0.00125);
        near(water.evaporated[0], 0.5 * loading + 0.00125);
        let flow = water.mechanical_flow.as_ref().unwrap();
        near(flow.supplied[0], 0.00125);
        near(flow.outgoing[0], 0.5 * loading + 0.00125);
        let report = finite_snapshot(&history);
        assert_eq!(report["supply_reservoir"]["remaining_liquid_mass_kg"], 0.);
        assert_eq!(report["supply_reservoir"]["exhaustion_events"], 1);
        near(history.balance_error_j(), 0.);
        near(
            report["supply_reservoir"]["enthalpy_balance_error_j"]
                .as_f64()
                .unwrap(),
            0.,
        );
    }
}

#[test]
fn finite_supply_and_finite_vapor_close_one_combined_inventory_and_energy_account() {
    let mut base = finite_fixture(0., 0.5, 1. / 65536., 1000.);
    base.water
        .as_mut()
        .unwrap()
        .request
        .supply
        .as_mut()
        .unwrap()
        .bindings
        .get_mut("sheet")
        .unwrap()
        .rate_kg_m2_s[0] = 1. / 32.;
    let mut history = with_finite_supply(base, 1. / 512., 20.);
    constant_wet_pressure(&mut history, 4000.);
    let before = finite_snapshot(&history);
    let mut probes = 0;
    assert!(
        history
            .water
            .as_ref()
            .unwrap()
            .plan_with_pressure_work(
                &history.model,
                &history.state,
                &geometry(0.5),
                0,
                0.,
                0.5,
                &mut || {
                    probes += 1;
                    if probes == 3 {
                        Err(invalid("synthetic pressure budget"))
                    } else {
                        Ok(())
                    }
                },
            )
            .is_err()
    );
    assert_eq!(probes, 3);
    assert_eq!(before, finite_snapshot(&history));
    advance(&mut history, 0.5, 0.5).unwrap();
    let report = finite_snapshot(&history);
    let liquid = &report["supply_reservoir"];
    let vapor = &report["vapor_reservoir"];
    assert_eq!(liquid["remaining_liquid_mass_kg"], 0.);
    near(report["supplied_liquid_kg"].as_f64().unwrap(), 1. / 512.);
    near(
        report["remaining_liquid_kg"].as_f64().unwrap()
            + vapor["remaining_vapor_mass_kg"].as_f64().unwrap(),
        before["vapor_reservoir"]["initial_vapor_mass_kg"]
            .as_f64()
            .unwrap()
            + 1. / 512.,
    );
    finite_energy_balance(&history);
    near(
        history.stored_j
            + report["liquid_stored_change_j"].as_f64().unwrap()
            + vapor["vapor_enthalpy_change_j"].as_f64().unwrap()
            + vapor["isothermal_heat_removed_j"].as_f64().unwrap()
            + liquid["liquid_enthalpy_change_j"].as_f64().unwrap(),
        history.inside_j - history.outside_j,
    );
}

#[test]
fn finite_supply_preserves_unexhausted_and_empty_physics_and_enthalpy_reference() {
    let base = supplied_fixture(0.01, 0.05, vec![0.001], vec![40.]);
    let mut finite = with_finite_supply(base.clone(), 0.125, 40.);
    let mut unlimited = base.clone();
    let mut shifted = finite.clone();
    shifted.water.as_mut().unwrap().request.enthalpy_reference_c = 15.;
    for history in [&mut finite, &mut unlimited, &mut shifted] {
        advance(history, 0.5, 0.2).unwrap();
        near(history.balance_error_j(), 0.);
    }
    assert_eq!(
        finite.state.temperature_c(),
        unlimited.state.temperature_c()
    );
    assert_eq!(finite.state.temperature_c(), shifted.state.temperature_c());
    assert_eq!(
        finite.water.as_ref().unwrap().remaining,
        unlimited.water.as_ref().unwrap().remaining
    );
    assert_eq!(
        finite.water.as_ref().unwrap().supplied,
        unlimited.water.as_ref().unwrap().supplied
    );
    let a = finite_snapshot(&finite);
    let b = finite_snapshot(&shifted);
    assert_eq!(a["supply_reservoir"]["exhaustion_events"], 0);
    near(
        a["supply_reservoir"]["requested_liquid_mass_kg"]
            .as_f64()
            .unwrap(),
        0.0001,
    );
    assert_eq!(a["supply_reservoir"]["unmet_liquid_mass_kg"], 0.);
    near(
        a["supply_reservoir"]["remaining_liquid_mass_kg"]
            .as_f64()
            .unwrap(),
        0.1249,
    );
    near(
        b["supply_reservoir"]["enthalpy_balance_error_j"]
            .as_f64()
            .unwrap(),
        0.,
    );
    let mut empty = with_finite_supply(base, 0., 40.);
    let mut closed = supplied_fixture(0.01, 0.05, vec![0.], vec![40.]);
    for history in [&mut empty, &mut closed] {
        advance(history, 0.5, 0.2).unwrap();
    }
    assert_eq!(empty.state.temperature_c(), closed.state.temperature_c());
    assert_eq!(
        empty.water.as_ref().unwrap().remaining,
        closed.water.as_ref().unwrap().remaining
    );
    let empty_report = finite_snapshot(&empty);
    assert_eq!(empty_report["supply_reservoir"]["exhaustion_events"], 0);
    assert_eq!(empty_report["supplied_liquid_kg"], 0.);
    near(
        empty_report["supply_reservoir"]["requested_liquid_mass_kg"]
            .as_f64()
            .unwrap(),
        0.0001,
    );
    assert_eq!(
        empty_report["supply_reservoir"]["requested_liquid_mass_kg"],
        empty_report["supply_reservoir"]["unmet_liquid_mass_kg"]
    );
    near(
        empty_report["supply_reservoir"]["elapsed_seconds"]
            .as_f64()
            .unwrap(),
        0.2,
    );
}

#[test]
fn finite_supply_shortfall_follows_reference_area_and_changing_accepted_intervals() {
    let mut history = with_finite_supply(
        supplied_fixture(0., 0.125, vec![0.02, 0., 0.03], vec![20., 20., 20.]),
        0.0025,
        20.,
    );
    constant_wet_pressure(&mut history, 1000.);
    // The reference area is 0.5 m² even when the moving current area changes. The first
    // interval requests 0.005 kg, delivered stock is 0.0025 kg, then the valve closes.
    for (time, interval, area) in [(0.5, 0, 1.), (1., 1, 0.25), (1.5, 2, 1.5)] {
        history
            .advance(&geometry(area), time, interval, interval, None, None, None)
            .unwrap();
    }
    let report = finite_snapshot(&history);
    let donor = &report["supply_reservoir"];
    near(donor["requested_liquid_mass_kg"].as_f64().unwrap(), 0.0125);
    near(donor["supplied_liquid_mass_kg"].as_f64().unwrap(), 0.0025);
    near(donor["unmet_liquid_mass_kg"].as_f64().unwrap(), 0.01);
    assert_eq!(donor["remaining_liquid_mass_kg"], 0.);
    assert_eq!(donor["exhaustion_events"], 1);
    near(donor["demand_balance_error_kg"].as_f64().unwrap(), 0.);
    near(history.balance_error_j(), 0.);
}

#[test]
fn finite_supply_refuses_unsupported_sources_and_preserves_physical_case_identity() {
    let history = with_finite_supply(supplied_fixture(0., 1., vec![0.01], vec![20.]), 0.02, 20.);
    let request = history.water.as_ref().unwrap().request.clone();
    let value = serde_json::to_value(&request).unwrap();
    let refused = |value| {
        if let Ok(request) = serde_json::from_value::<Request>(value) {
            assert!(request.validate(1).is_err());
        }
    };
    for (path, replacement) in [
        ("/supply/schema", json!("ftx-textile-liquid-supply/1")),
        ("/supply/finite_reservoir", Value::Null),
        (
            "/supply/finite_reservoir/initial_liquid_mass_kg",
            json!(-1.),
        ),
        ("/supply/finite_reservoir/temperature_c", json!(19.)),
        ("/supply/finite_reservoir/allow_estimates", json!(false)),
        ("/supply/finite_reservoir/qualification", json!("")),
        (
            "/supply/finite_reservoir/model",
            json!("inferred_body_sweat"),
        ),
        ("/supply/bindings/sheet/temperature_c", json!([21.])),
    ] {
        let mut invalid = value.clone();
        *invalid.pointer_mut(path).unwrap() = replacement;
        refused(invalid);
    }
    let mut missing = value.clone();
    missing["supply"]
        .as_object_mut()
        .unwrap()
        .remove("finite_reservoir");
    refused(missing);
    let mut old_null = value.clone();
    old_null["supply"]["schema"] = json!("ftx-textile-liquid-supply/1");
    old_null["supply"]["finite_reservoir"] = Value::Null;
    assert!(serde_json::from_value::<Request>(old_null).is_err());
    let mut alternative = request.clone();
    alternative
        .bindings
        .get_mut("sheet")
        .unwrap()
        .material_sha256 = "b".repeat(64);
    alternative
        .supply
        .as_mut()
        .unwrap()
        .finite_reservoir
        .as_mut()
        .unwrap()
        .source
        .reference = "test:independent-same-liquid-donor".into();
    validate_alternatives([&request, &alternative], 1).unwrap();
    alternative
        .supply
        .as_mut()
        .unwrap()
        .finite_reservoir
        .as_mut()
        .unwrap()
        .initial_liquid_mass_kg = 0.03;
    assert!(validate_alternatives([&request, &alternative], 1).is_err());
}

#[test]
fn finite_supply_late_loading_failure_rolls_back_donor_and_every_accepted_owner() {
    let mut history = with_finite_supply(
        supplied_fixture(0., 0.5, vec![0.02, 0.15], vec![20., 20.]),
        0.075,
        20.,
    );
    constant_wet_pressure(&mut history, 1000.);
    history
        .advance(&geometry(0.5), 0.5, 0, 0, None, None, None)
        .unwrap();
    let before = finite_snapshot(&history);
    let temperatures = history.state.temperature_c().to_vec();
    let steps = history.thermal_steps;
    let error = history
        .advance(&geometry(0.5), 1.5, 1, 1, None, None, None)
        .unwrap_err();
    assert!(
        error
            .message
            .contains("qualified reference-area loading domain"),
        "{error:?}"
    );
    assert_eq!(before, finite_snapshot(&history));
    assert_eq!(history.state.temperature_c(), temperatures);
    assert_eq!(history.thermal_steps, steps);
    assert_eq!(history.time_s, 0.5);
    assert_eq!(history.trace.len(), 1);
}
