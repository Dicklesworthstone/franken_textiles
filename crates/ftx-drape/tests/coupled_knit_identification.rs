//! Independent uniform-strip force answers exercise coupled inverse recovery and publication.
//! These synthetic numerical cases do not establish measured-knit or garment agreement.

use std::sync::OnceLock;

use ftx_core::RefusalCode;
use ftx_drape::strip::{
    self,
    fit::{self, Experiment, Input, Observation, Report, Width},
};
use ftx_pattern::{
    material_calibration::{Partition, fitted_domain},
    material_catalog::Selection,
    material_knit::KnitMembraneParameters,
    materials::{Evidence, Source},
};

fn truth() -> Selection {
    let mut selection: Selection = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap();
    let material = selection.record.as_mut().unwrap();
    let response = material.knit_response.as_mut().unwrap();
    response.hysteresis = None;
    // With zero origin coupling, axis-aligned extension has exact uniform zero lateral strain.
    // Nonzero cross-quartic and barrier terms stay selected and retain their original source.
    response.membrane.parameters.q12 = 0.0;
    response
        .membrane
        .conditions
        .insert("temperature_c".into(), "20".into());
    material.properties.clear();
    selection
}

fn force(m: KnitMembraneParameters, width: f64, extension: f64, axis: usize) -> f64 {
    let stretch = 1.0 + extension;
    let e = 0.5 * (stretch * stretch - 1.0);
    let (q, c, jam) = if axis == 0 {
        (m.q11, m.c1111, m.e1_jam)
    } else {
        (m.q22, m.c2222, m.e2_jam)
    };
    let r2 = (e / jam).powi(2);
    width
        * stretch
        * (q * e + c * e.powi(3) + 2.0 * m.kappa_jam * r2 / (1.0 - r2) * e / (jam * jam))
}

fn input() -> Input {
    let mut material = truth().record.unwrap();
    let m = material.knit_response.as_ref().unwrap().membrane.parameters;
    let conditions = material
        .knit_response
        .as_ref()
        .unwrap()
        .membrane
        .conditions
        .clone();
    let mut experiments = Vec::new();
    for (axis, direction) in [[0.0, 1.0], [1.0, 0.0]].into_iter().enumerate() {
        for partition in [Partition::Fit, Partition::Check] {
            let id = format!("synthetic-{partition:?}-{axis}");
            material.sources.insert(id.clone(), Source {
                reference: format!("test:analytic-coupled-strip/{id}"), accessed_on: "2026-11-28".into(),
                note: "Independent closed-form uniform stretch forces; synthetic numerical evidence only".into(),
            });
            let extensions = if partition == Partition::Fit {
                vec![0.05, 0.12, 0.2]
            } else {
                vec![0.08]
            };
            experiments.push(Experiment {
                id: id.clone(),
                source: id.clone(),
                evidence: Evidence::Estimate,
                partition,
                fixture: strip::Fixture {
                    gauge_length_m: 0.1,
                    width_m: 0.06,
                    warp_axis: direction,
                    cells: [2, 2],
                },
                observations: extensions
                    .into_iter()
                    .enumerate()
                    .map(|(i, extension)| Observation {
                        id: format!("{id}-{i}"),
                        extension_fraction: extension,
                        force_n: force(m, 0.06, extension, axis),
                        scale_n: 0.01,
                        mid_width: Some(Width {
                            value_m: 0.06,
                            scale_m: 0.001,
                        }),
                        extensometers: vec![],
                    })
                    .collect(),
            });
        }
    }
    serde_json::from_value(serde_json::json!({
        "schema": "ftx-strip-calibration/1", "material": material, "conditions": conditions,
        "method": "Synthetic analytical uniform Green-strain loading through actual full-width grips",
        "fitted_on": "2026-11-28", "experiments": experiments,
        "coupled_knit": {
            "model": "fixed_hull_coupled_knit/1", "allow_estimated_prior": true,
            "green_strain_range": [[-0.25, 0.4], [-0.25, 0.5], [-0.5, 0.5]],
            "parameters": [
                {"coefficient": "q11", "bounds": [120.0, 240.0]},
                {"coefficient": "q22", "bounds": [65.0, 135.0]},
                {"coefficient": "c1111", "bounds": [500.0, 1400.0]},
                {"coefficient": "c2222", "bounds": [200.0, 700.0]}
            ]
        },
        "admit_planar_elastic_model": true, "replace_existing": true,
        "allow_estimated_observations": true, "allow_estimates": true,
        "controls": {"tolerance_m": 1e-11, "force_tolerance_n": 1e-7, "max_newton": 100},
        "policy": {"max_rms_scaled": 0.01, "max_peak_scaled": 0.02, "max_mesh_scaled": 0.01,
            "min_excitation_pivot": 1e-4, "max_iterations": 40,
            "max_forward_solves": 4000, "sensitivity": "adjoint"}
    })).unwrap()
}

fn baseline() -> &'static Report {
    static REPORT: OnceLock<Report> = OnceLock::new();
    REPORT.get_or_init(|| fit::calibrate(&input()).unwrap())
}

#[test]
fn coupled_fit_recovers_nonlinearity_and_publishes_only_fitted_support() {
    let result = baseline();
    assert!(result.accepted, "{:?}", result.reasons);
    assert!(result.domain_replay_verified);
    assert!(result.adjoint_solves > 0);
    for (&value, expected) in result.parameters.iter().zip([180.0, 95.0, 900.0, 420.0]) {
        assert!(
            (value - expected).abs() < 1e-5 * expected,
            "{value} != {expected}"
        );
    }
    let material = result.material.as_ref().unwrap();
    assert!(
        material.properties.is_empty(),
        "missing physical observations must not be fabricated"
    );
    let response = material.knit_response.as_ref().unwrap();
    assert_eq!(response.membrane.evidence, Evidence::Estimate);
    assert_eq!(response.membrane.conditions["temperature_c"], "20");
    assert_eq!(
        Some(response.membrane.parameters),
        result.coupled_knit_parameters
    );
    let original = input().material.knit_response.unwrap();
    assert_eq!(
        serde_json::to_value(&response.bending).unwrap(),
        serde_json::to_value(&original.bending).unwrap()
    );
    let candidate = response.membrane.parameters;
    let prior = original.membrane.parameters;
    assert_eq!(
        [
            candidate.q12,
            candidate.q66,
            candidate.c1122,
            candidate.kappa_jam,
            candidate.e1_jam,
            candidate.e2_jam,
            candidate.gamma_jam
        ],
        [
            prior.q12,
            prior.q66,
            prior.c1122,
            prior.kappa_jam,
            prior.e1_jam,
            prior.e2_jam,
            prior.gamma_jam
        ]
    );
    assert_eq!(
        fitted_domain(material).unwrap().unwrap().ranges(),
        result.fitted_green_strain_range
    );
    for experiment in &result.input.experiments {
        let mut fixture = experiment.fixture.clone();
        fixture.cells.iter_mut().for_each(|n| *n *= 2);
        let replay = strip::evaluate(&strip::Request {
            schema: "ftx-strip-experiment/1".into(),
            material: result.selection.clone().unwrap(),
            fixture,
            extensions: experiment
                .observations
                .iter()
                .map(|o| o.extension_fraction)
                .collect(),
            controls: result.input.controls.clone(),
        })
        .unwrap();
        let expected: Vec<_> = result
            .predictions
            .iter()
            .filter(|p| p.experiment == experiment.id)
            .map(|p| &p.state)
            .collect();
        assert_eq!(
            serde_json::to_value(&replay.states).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
    let escaped = strip::evaluate(&strip::Request {
        schema: "ftx-strip-experiment/1".into(),
        material: result.selection.clone().unwrap(),
        fixture: result.input.experiments[0].fixture.clone(),
        extensions: vec![0.3],
        controls: result.input.controls.clone(),
    })
    .unwrap_err();
    assert_eq!(escaped.code, RefusalCode::OutOfRange);
    let mut missing = material.clone();
    missing
        .knit_response
        .as_mut()
        .unwrap()
        .membrane
        .conditions
        .remove("fitted_green_strain_range");
    assert!(
        missing
            .validate()
            .unwrap_err()
            .message
            .contains("missing its Green-strain domain")
    );
}

#[test]
fn held_out_changes_do_not_fit_the_coupled_law_or_expand_its_support() {
    let expected = baseline();
    let mut changed = input();
    changed
        .experiments
        .iter_mut()
        .find(|e| e.partition == Partition::Check)
        .unwrap()
        .observations[0]
        .force_n += 5.0;
    let result = fit::calibrate(&changed).unwrap();
    assert!(!result.accepted);
    assert_eq!(result.parameters, expected.parameters);
    assert_eq!(
        result.fitted_green_strain_range,
        expected.fitted_green_strain_range
    );
    assert!(
        result
            .reasons
            .iter()
            .any(|r| r.contains("CHECK force/width residuals"))
    );
    assert!(result.material.is_none() && result.selection.is_none());
}

#[test]
fn coupled_adjoint_and_forward_differences_recover_the_same_conditional_coefficients() {
    let adjoint = baseline();
    let mut fd = input();
    fd.policy.sensitivity = fit::SensitivityMode::FiniteDifference;
    let result = fit::calibrate(&fd).unwrap();
    assert!(result.accepted, "{:?}", result.reasons);
    for (a, b) in result.parameters.iter().zip(&adjoint.parameters) {
        assert!((a - b).abs() < 1e-5 * b.abs());
    }
    assert!(adjoint.forward_solves < result.forward_solves);
}

#[test]
fn unobserved_coefficients_and_prior_support_cannot_be_invented_by_fitting() {
    let mut unobserved = input();
    unobserved
        .experiments
        .retain(|e| e.partition == Partition::Check || e.fixture.warp_axis == [0.0, 1.0]);
    let result = fit::calibrate(&unobserved).unwrap();
    assert!(!result.accepted);
    assert!(
        result
            .reasons
            .iter()
            .any(|r| r.contains("do not independently identify"))
    );
    assert!(result.material.is_none());

    let mut restricted = input();
    restricted
        .material
        .knit_response
        .as_mut()
        .unwrap()
        .membrane
        .conditions
        .insert(
            "fitted_green_strain_range".into(),
            "[[-0.1,0.1],[-0.1,0.1],[-0.1,0.1]]".into(),
        );
    let refusal = fit::calibrate(&restricted).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::InvalidDocument);
    assert!(refusal.message.contains("previous fitted law"));
}

#[test]
fn prior_history_mixed_models_evidence_and_unstable_boxes_refuse() {
    let mut value = input();
    value.coupled_knit = None;
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("explicit coupled_knit")
    );
    value = input();
    value.parameter_bounds = vec![[1.0, 2.0]; 4];
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("exclusive")
    );
    value = input();
    value.coupled_knit.as_mut().unwrap().allow_estimated_prior = false;
    assert!(fit::calibrate(&value).is_err());
    value = input();
    value.replace_existing = false;
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("replace_existing")
    );
    value = input();
    value.coupled_knit.as_mut().unwrap().parameters[0].bounds = [-1.0, 240.0];
    assert!(fit::calibrate(&value).is_err());
    value = input();
    value.conditions.insert(
        "conditioning".into(),
        "different synthetic treatment".into(),
    );
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("exact conditioning")
    );
    for replacement in [None, Some("25")] {
        value = input();
        value.conditions.remove("temperature_c");
        if let Some(temperature) = replacement {
            value
                .conditions
                .insert("temperature_c".into(), temperature.into());
        }
        assert!(
            fit::calibrate(&value)
                .unwrap_err()
                .message
                .contains("exact temperature_c")
        );
    }
    value = input();
    let membrane = &mut value.material.knit_response.as_mut().unwrap().membrane;
    membrane.conditions.insert(
        "fitted_green_strain_range".into(),
        "[[-0.25,0.4],[-0.25,0.5],[-0.5,0.5]]".into(),
    );
    value
        .material
        .sources
        .get_mut(&membrane.source)
        .unwrap()
        .reference = "local:ftx-strip-coupled-knit-calibration/previous-fit".into();
    // A prior calibration receipt hides its original FIT references; the independent CHECK
    // reference below therefore cannot prove independence of the retained fixed coefficients.
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("previous fitted law")
    );
    for prefix in [
        "local:ftx-cylinder-history-calibration/",
        "local:ftx-cylinder-plastic-calibration/",
        "local:ftx-cylinder-joint-calibration/",
    ] {
        value = input();
        let src = value
            .material
            .knit_response
            .as_ref()
            .unwrap()
            .membrane
            .source
            .clone();
        value.material.sources.get_mut(&src).unwrap().reference = format!("{prefix}previous-fit");
        assert!(
            fit::calibrate(&value)
                .unwrap_err()
                .message
                .contains("previous fitted law"),
            "{prefix}"
        );
    }
    value = input();
    value
        .experiments
        .iter_mut()
        .find(|e| e.partition == Partition::Check)
        .unwrap()
        .source = "synthetic".into();
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("prior cannot come from")
    );
    value = input();
    let with_history: Selection = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap();
    value.material.knit_response.as_mut().unwrap().hysteresis = with_history
        .record
        .unwrap()
        .knit_response
        .unwrap()
        .hysteresis;
    assert!(
        fit::calibrate(&value)
            .unwrap_err()
            .message
            .contains("yarn-slip history")
    );
    value = input();
    value.policy.max_forward_solves = 1;
    assert_eq!(
        fit::calibrate(&value).unwrap_err().code,
        RefusalCode::BudgetExceeded
    );
}
