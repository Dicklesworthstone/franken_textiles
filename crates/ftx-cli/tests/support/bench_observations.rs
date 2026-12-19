//! Synthetic bench readings shared by the intake and actual fixed-body replay regressions.

use std::collections::BTreeMap;

use ftx_pattern::material_bench_kit::{
    BENCH_OBSERVATIONS_SCHEMA, BenchObservations, ConditioningMetadata, InclinedPlaneSeries,
    MassObservations, MembraneStripObservations, PeirceBendingObservations, PeirceSample,
    StripStation, ThicknessObservations, WeightedStripRecord, plan_25_trio_specs,
};
use ftx_pattern::material_calibration::Partition;
use ftx_pattern::materials::Evidence;

pub(crate) fn make_synthetic_observations(
    archetype: &str,
    synthetic_lab_only: bool,
) -> BenchObservations {
    let spec = plan_25_trio_specs()
        .into_iter()
        .find(|s| s.archetype == archetype)
        .expect("plan-25 archetype exists");
    let [e1, e2, nu12, g12] = spec.planning_nominal_membrane;
    let e45 = 4.0 / (1.0 / e1 + 1.0 / e2 + 1.0 / g12 - 2.0 * nu12 / e1);
    let w = 0.050;
    let g = 0.150;
    let station = |e: f64, eps: f64, with_nu: Option<f64>| StripStation {
        load_n: e * w * eps,
        extension: eps * g * 1000.0,
        mid_width_after: with_nu.map(|nu| w * (1.0 - nu * eps) * 1000.0),
    };
    let (mass_g_m2, stack_4_mm, overhang_mm, skin_deg, self_deg) = match archetype {
        "woven_linen" => (210.0, 1.92, 60.0, 22.8, 29.2),
        "bovine_leather" => (850.0, 5.20, 88.0, 25.6, 31.8),
        "performance_knit" => (240.0, 2.40, 38.0, 19.3, 23.7),
        _ => unreachable!(),
    };
    let s0 = spec.recommended_strain_stations[0];
    let s1 = spec.recommended_strain_stations[1];
    let s_mid = 0.5 * (s0 + s1);
    BenchObservations {
        schema: BENCH_OBSERVATIONS_SCHEMA.into(),
        material_id: spec.request.material_id,
        name: spec.request.name,
        form: spec.request.form,
        composition: spec.request.composition,
        composition_complete: spec.request.composition_complete,
        structure: spec.request.structure,
        conditioning: ConditioningMetadata {
            relative_humidity_pct: 64.5,
            temperature_c: 20.5,
            conditioning_hours: 24.0,
            lot_id: format!("SYNTH-LAB-{archetype}"),
            supplier_id: "SYNTHETIC-BENCH-LOT-A".into(),
            test_date: "2026-12-10".into(),
            operator_uncertainty_rel: 0.02,
            notes: BTreeMap::new(),
        },
        mass: MassObservations {
            unit: "g/m2".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.8,
            fit_values: vec![
                mass_g_m2 - 0.8,
                mass_g_m2 + 0.4,
                mass_g_m2 + 0.9,
                mass_g_m2 - 0.5,
                mass_g_m2,
            ],
            check_values: vec![mass_g_m2 + 0.2, mass_g_m2 - 0.3],
            max_check_rel_residual: 0.05,
        },
        thickness: ThicknessObservations {
            acquisition_mode: "unloaded_stack_caliper".into(),
            applied_pressure_kpa: Some(0.0),
            unit: "mm".into(),
            plies: 4,
            evidence: Evidence::Measured,
            instrument_sigma: 0.04,
            fit_stack_values: vec![
                stack_4_mm - 0.02,
                stack_4_mm + 0.01,
                stack_4_mm,
                stack_4_mm - 0.01,
                stack_4_mm + 0.02,
            ],
            check_stack_values: vec![stack_4_mm],
            max_check_rel_residual: 0.05,
        },
        bending: PeirceBendingObservations {
            incline_angle_deg: 41.5,
            overhang_unit: "mm".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 1.0,
            samples: vec![
                PeirceSample {
                    id: "w1".into(),
                    direction_deg: 0.0,
                    overhang: overhang_mm + 2.0,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "w2".into(),
                    direction_deg: 0.0,
                    overhang: overhang_mm + 2.5,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "f1".into(),
                    direction_deg: 90.0,
                    overhang: overhang_mm - 2.0,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "f2".into(),
                    direction_deg: 90.0,
                    overhang: overhang_mm - 2.4,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "b1".into(),
                    direction_deg: 45.0,
                    overhang: overhang_mm,
                    partition: Partition::Fit,
                },
                PeirceSample {
                    id: "wc".into(),
                    direction_deg: 0.0,
                    overhang: overhang_mm + 2.2,
                    partition: Partition::Check,
                },
                PeirceSample {
                    id: "fc".into(),
                    direction_deg: 90.0,
                    overhang: overhang_mm - 2.1,
                    partition: Partition::Check,
                },
            ],
            max_check_rel_residual: 0.08,
        },
        friction_skin: InclinedPlaneSeries {
            counterface: "silicone_body_surrogate_or_forearm_skin".into(),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: vec![
                skin_deg - 0.3,
                skin_deg,
                skin_deg + 0.4,
                skin_deg - 0.1,
                skin_deg + 0.2,
            ],
            check_angles: vec![skin_deg + 0.1, skin_deg - 0.1],
            max_check_abs_mu: 0.05,
        },
        friction_self: InclinedPlaneSeries {
            counterface: format!("self:{archetype}"),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: vec![
                self_deg - 0.3,
                self_deg + 0.1,
                self_deg + 0.3,
                self_deg - 0.2,
                self_deg,
            ],
            check_angles: vec![self_deg + 0.1],
            max_check_abs_mu: 0.05,
        },
        unlike_friction: Vec::new(),
        membrane_strips: MembraneStripObservations {
            length_unit: "mm".into(),
            evidence: Evidence::Measured,
            force_sigma_n: 0.05,
            length_sigma: 0.15,
            strips: vec![
                WeightedStripRecord {
                    id: "axis_0_fit".into(),
                    orientation_deg: 0.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        station(e1, s0, Some(nu12)),
                        station(e1, s_mid, Some(nu12)),
                        station(e1, s1, Some(nu12)),
                    ],
                },
                WeightedStripRecord {
                    id: "axis_90_fit".into(),
                    orientation_deg: 90.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        station(e2, s0, None),
                        station(e2, s_mid, None),
                        station(e2, s1, None),
                    ],
                },
                WeightedStripRecord {
                    id: "bias_45_fit".into(),
                    orientation_deg: 45.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![station(e45, s0, None), station(e45, s1, None)],
                },
                WeightedStripRecord {
                    id: "bias_45_check".into(),
                    orientation_deg: 45.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Check,
                    stations: vec![station(e45, s_mid, None)],
                },
            ],
            max_check_rel_residual: 0.05,
            max_check_abs_width: None,
        },
        allow_estimate_output: false,
        synthetic_lab_only,
    }
}
