//! Synthetic-lab end-to-end verification of the self-serve bench characterization kit
//! (`ftx-bench-kit/1`), D-optimal Fisher-information advisor (`ftx-doe-design/1`), and
//! fail-closed ingestion (`bench-ingest`) across three distinct synthetic archetypes
//! (linen-like woven, leather-like hide, knit-like performance knit) on the fixed
//! `zouave_bolero-920` pattern (`ftx-materials-bench-kit-doe-5raw`).
//!
//! Four-Claims Honesty:
//! - All observations in this test are explicitly synthetic (`synthetic_lab_only: true`),
//!   emitting `real_specimen_qualified: false`, `fit_claim: false`, and
//!   `empirical_validation_claim: false`.
//! - Real-specimen qualification (`ftx-tm2` / `ftx-tm8`) remains open until physical
//!   coupons are acquired and ingested.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Vec3, det, receipt::sha256_hex};
use ftx_drape::material::resolve;
use ftx_drape::run::{DrapeBody, DrapeOptions, drape};
use ftx_drape::scene::PartFrames;
use ftx_drape::strip::doe::{
    DOE_DESIGN_SCHEMA, DesignRequest, ScalarBenchProtocol, StripCutSpec, StripStationSpec,
    analyze_design, analyze_design_json, design_from_bench_kit_request,
};
use ftx_drape::strip::{Controls, Fixture};
use ftx_drape::{Body, PartFrame};
use ftx_pattern::Pattern;
use ftx_pattern::material_bench_kit::{
    BENCH_OBSERVATIONS_SCHEMA, BenchKitRequest, BenchObservations, ConditioningMetadata,
    GRAVITY_M_S2, InclinedPlaneSeries, MassObservations, MembraneStripObservations,
    PEIRCE_ANGLE_DEG, PeirceBendingObservations, PeirceSample, StripStation, ThicknessObservations,
    WeightedStripRecord, generate_bench_kit, ingest_bench_observations, peirce_factor,
};
use ftx_pattern::material_calibration::Partition;
use ftx_pattern::materials::{Component, Evidence, Form};
use serde_json::{Value, json};

struct BoleroForm;
impl PartFrames for BoleroForm {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        match part {
            "torso" => Some(PartFrame {
                origin: Vec3::ZERO,
                up: Vec3::new(0.0, 0.0, 1.0),
                front: Vec3::new(0.0, -1.0, 0.0),
                lat: Vec3::new(1.0, 0.0, 0.0),
            }),
            "arm_R" => {
                let (s, c) = det::sin_cos(35.0_f64.to_radians());
                let up = Vec3::new(-c, 0.0, s).normalized();
                let front = Vec3::new(0.0, -1.0, 0.0);
                let lat = up.cross(front).normalized();
                let shoulder_tip = Vec3::new(0.165, 0.0, 0.25);
                Some(PartFrame {
                    origin: shoulder_tip - up * 0.25,
                    up,
                    front,
                    lat,
                })
            }
            _ => None,
        }
    }

    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        match (part, name) {
            ("torso", "waist") => Some(0.0),
            ("arm_R", "shoulder_tip") => Some(250.0),
            _ => None,
        }
    }

    fn section_radius(&self, part: &str, _h_mm: f64) -> f64 {
        match part {
            "torso" => 82.0,
            "arm_R" => 24.0,
            _ => 30.0,
        }
    }
}

fn synthetic_bolero_body() -> Body {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut add_cyl = |frame: PartFrame, h0: f64, h1: f64, r: f64, segs: usize| {
        let base = vertices.len();
        for &h in &[h0, h1] {
            for k in 0..segs {
                let th = std::f64::consts::TAU * (k as f64) / (segs as f64);
                let (s, c) = det::sin_cos(th);
                vertices.push(
                    frame.origin + frame.up * h + frame.lat * (r * c) + frame.front * (r * s),
                );
            }
        }
        for k in 0..segs {
            let kn = (k + 1) % segs;
            triangles.push([base + k, base + kn, base + segs + kn]);
            triangles.push([base + k, base + segs + kn, base + segs + k]);
        }
    };
    let torso = BoleroForm.frame("torso").unwrap();
    add_cyl(torso, -0.05, 0.36, 0.075, 16);
    let arm_r = BoleroForm.frame("arm_R").unwrap();
    add_cyl(arm_r, -0.02, 0.21, 0.022, 12);
    let arm_l_up = Vec3::new(-arm_r.up.x, arm_r.up.y, arm_r.up.z);
    let arm_l = PartFrame {
        origin: Vec3::new(-arm_r.origin.x, arm_r.origin.y, arm_r.origin.z),
        up: arm_l_up,
        front: arm_r.front,
        lat: arm_l_up.cross(arm_r.front).normalized(),
    };
    add_cyl(arm_l, -0.02, 0.21, 0.022, 12);
    Body::new(vertices, triangles, 0.01).unwrap()
}

fn load_zouave_bolero_920() -> Value {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/oracle/pattern/drafts.json"
    ))
    .expect("read drafts.json oracle");
    let doc: Value = serde_json::from_str(&raw).expect("parse drafts.json");
    doc["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"].as_str() == Some("zouave_bolero-920"))
        .expect("find zouave_bolero-920")
        .get("input")
        .unwrap()
        .get("pattern")
        .unwrap()
        .clone()
}

struct Archetype {
    id: &'static str,
    name: &'static str,
    form: Form,
    fiber: &'static str,
    areal_g_m2: f64,
    thickness_mm: f64,
    bending_nm: f64,
    mu_skin: f64,
    mu_self: f64,
    e1: f64,
    e2: f64,
    nu12: f64,
    g12: f64,
}

fn synthesize_observations(a: &Archetype) -> (BenchKitRequest, BenchObservations) {
    let req = BenchKitRequest {
        material_id: a.id.into(),
        name: a.name.into(),
        form: a.form,
        lot_id: format!("SYN-LOT-{}", a.id.replace('/', "-")),
        supplier_id: "SYNTHETIC-LAB-BENCH-SUITE".into(),
        test_date: "2026-12-09".into(),
        composition: vec![Component {
            fiber: a.fiber.into(),
            fraction: 1.0,
            source: "bench_kit_acquisition".into(),
        }],
        composition_complete: true,
        structure: BTreeMap::from([("archetype".into(), a.id.into())]),
        include_bias_45: true,
        body_counterface: "silicone_body_surrogate".into(),
        unlike_counterface: None,
        strip_width_mm: 50.0,
        strip_gauge_mm: 150.0,
        min_repeats: 5,
    };

    // Deterministic tiny synthetic noise offsets so repeat variance & bootstrap SD are strictly > 0.
    let noise5 = [-0.008, 0.006, -0.003, 0.009, -0.004];
    let mass_fit: Vec<f64> = noise5.iter().map(|&n| a.areal_g_m2 * (1.0 + n)).collect();
    let mass_check = vec![a.areal_g_m2 * 1.005, a.areal_g_m2 * 0.996];

    let plies = 4usize;
    let stack_nom = a.thickness_mm * plies as f64;
    let thick_fit: Vec<f64> = noise5.iter().map(|&n| stack_nom * (1.0 + n)).collect();
    let thick_check = vec![stack_nom * 1.004];

    let areal_kg = a.areal_g_m2 * 1e-3;
    let pf = peirce_factor(PEIRCE_ANGLE_DEG);
    let lo_mm = (det::cbrt(a.bending_nm / (areal_kg * GRAVITY_M_S2)) / pf) * 1000.0;
    let bend_samples = vec![
        PeirceSample {
            id: "w1".into(),
            direction_deg: 0.0,
            overhang: lo_mm * 1.02,
            partition: Partition::Fit,
        },
        PeirceSample {
            id: "w2".into(),
            direction_deg: 0.0,
            overhang: lo_mm * 1.01,
            partition: Partition::Fit,
        },
        PeirceSample {
            id: "f1".into(),
            direction_deg: 90.0,
            overhang: lo_mm * 0.98,
            partition: Partition::Fit,
        },
        PeirceSample {
            id: "f2".into(),
            direction_deg: 90.0,
            overhang: lo_mm * 0.99,
            partition: Partition::Fit,
        },
        PeirceSample {
            id: "b1".into(),
            direction_deg: 45.0,
            overhang: lo_mm * 1.00,
            partition: Partition::Fit,
        },
        PeirceSample {
            id: "wc".into(),
            direction_deg: 0.0,
            overhang: lo_mm * 1.015,
            partition: Partition::Check,
        },
        PeirceSample {
            id: "fc".into(),
            direction_deg: 90.0,
            overhang: lo_mm * 0.985,
            partition: Partition::Check,
        },
    ];

    let deg_skin = det::atan(a.mu_skin) * (180.0 / std::f64::consts::PI);
    let deg_self = det::atan(a.mu_self) * (180.0 / std::f64::consts::PI);
    let skin_fit: Vec<f64> = noise5.iter().map(|&n| deg_skin * (1.0 + n)).collect();
    let self_fit: Vec<f64> = noise5.iter().map(|&n| deg_self * (1.0 + n)).collect();

    let e45 = 4.0 / (1.0 / a.e1 + 1.0 / a.e2 + 1.0 / a.g12 - 2.0 * a.nu12 / a.e1);
    let w = 0.050;
    let g = 0.150;
    let mk_station = |e: f64, eps: f64, noise: f64, with_nu: Option<f64>| StripStation {
        load_n: e * w * eps * (1.0 + noise),
        extension: eps * g * 1000.0,
        mid_width_after: with_nu.map(|nu| w * (1.0 - nu * eps) * 1000.0),
    };

    let obs = BenchObservations {
        schema: BENCH_OBSERVATIONS_SCHEMA.into(),
        material_id: req.material_id.clone(),
        name: req.name.clone(),
        form: req.form,
        composition: req.composition.clone(),
        composition_complete: req.composition_complete,
        structure: req.structure.clone(),
        conditioning: ConditioningMetadata {
            relative_humidity_pct: 65.0,
            temperature_c: 20.0,
            conditioning_hours: 24.0,
            lot_id: req.lot_id.clone(),
            supplier_id: req.supplier_id.clone(),
            test_date: req.test_date.clone(),
            operator_uncertainty_rel: 0.02,
            notes: BTreeMap::from([("purpose".into(), "synthetic_lab_e2e_verification".into())]),
        },
        mass: MassObservations {
            unit: "g/m2".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.8,
            fit_values: mass_fit,
            check_values: mass_check,
            max_check_rel_residual: 0.05,
        },
        thickness: ThicknessObservations {
            acquisition_mode: "unloaded_stack_caliper".into(),
            applied_pressure_kpa: Some(0.0),
            unit: "mm".into(),
            plies,
            evidence: Evidence::Measured,
            instrument_sigma: 0.04,
            fit_stack_values: thick_fit,
            check_stack_values: thick_check,
            max_check_rel_residual: 0.05,
        },
        bending: PeirceBendingObservations {
            incline_angle_deg: PEIRCE_ANGLE_DEG,
            overhang_unit: "mm".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 1.0,
            samples: bend_samples,
            max_check_rel_residual: 0.08,
        },
        friction_skin: InclinedPlaneSeries {
            counterface: req.body_counterface.clone(),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: skin_fit,
            check_angles: vec![deg_skin * 1.003],
            max_check_abs_mu: 0.06,
        },
        friction_self: InclinedPlaneSeries {
            counterface: format!("self:{}", req.material_id),
            angle_unit: "deg".into(),
            evidence: Evidence::Measured,
            instrument_sigma: 0.5,
            fit_angles: self_fit,
            check_angles: vec![deg_self * 0.997],
            max_check_abs_mu: 0.06,
        },
        unlike_friction: Vec::new(),
        membrane_strips: MembraneStripObservations {
            length_unit: "mm".into(),
            evidence: Evidence::Measured,
            force_sigma_n: 0.05,
            length_sigma: 0.15,
            strips: vec![
                WeightedStripRecord {
                    id: "warp_fit".into(),
                    orientation_deg: 0.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        mk_station(a.e1, 0.02, 0.005, Some(a.nu12)),
                        mk_station(a.e1, 0.04, -0.004, Some(a.nu12)),
                        mk_station(a.e1, 0.06, 0.002, Some(a.nu12)),
                    ],
                },
                WeightedStripRecord {
                    id: "weft_fit".into(),
                    orientation_deg: 90.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        mk_station(a.e2, 0.02, -0.004, None),
                        mk_station(a.e2, 0.04, 0.005, None),
                        mk_station(a.e2, 0.06, -0.002, None),
                    ],
                },
                WeightedStripRecord {
                    id: "bias_fit".into(),
                    orientation_deg: 45.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Fit,
                    stations: vec![
                        mk_station(e45, 0.02, 0.004, None),
                        mk_station(e45, 0.05, -0.003, None),
                    ],
                },
                WeightedStripRecord {
                    id: "check_all".into(),
                    orientation_deg: 45.0,
                    width: 50.0,
                    gauge: 150.0,
                    partition: Partition::Check,
                    stations: vec![mk_station(e45, 0.035, 0.004, None)],
                },
            ],
            max_check_rel_residual: 0.05,
            max_check_abs_width: None,
        },
        allow_estimate_output: false,
        synthetic_lab_only: true,
    };
    (req, obs)
}

#[test]
fn three_archetype_bench_kit_doe_ingest_and_fixed_bolero_drape_e2e() {
    let archetypes = [
        Archetype {
            id: "bench_syn/linen_plain_205",
            name: "Synthetic-lab plain-weave linen",
            form: Form::Woven,
            fiber: "flax_linen",
            areal_g_m2: 205.0,
            thickness_mm: 0.45,
            bending_nm: 3.2e-5,
            mu_skin: 0.28,
            mu_self: 0.40,
            e1: 1100.0,
            e2: 820.0,
            nu12: 0.22,
            g12: 190.0,
        },
        Archetype {
            id: "bench_syn/cow_leather_680",
            name: "Synthetic-lab full-grain cow leather",
            form: Form::Hide,
            fiber: "bovine_collagen_hide",
            areal_g_m2: 680.0,
            thickness_mm: 1.20,
            bending_nm: 4.5e-4,
            mu_skin: 0.48,
            mu_self: 0.62,
            e1: 2400.0,
            e2: 2100.0,
            nu12: 0.28,
            g12: 620.0,
        },
        Archetype {
            id: "bench_syn/perf_knit_240",
            name: "Synthetic-lab performance jersey knit",
            form: Form::Knit,
            fiber: "polyamide_elastane_blend",
            areal_g_m2: 240.0,
            thickness_mm: 0.72,
            bending_nm: 1.1e-5,
            mu_skin: 0.22,
            mu_self: 0.30,
            e1: 160.0,
            e2: 110.0,
            nu12: 0.32,
            g12: 38.0,
        },
    ];

    let base_pattern = load_zouave_bolero_920();
    let base_pieces = base_pattern["pieces"].clone();
    let base_seams = base_pattern["seams"].clone();
    let body = synthetic_bolero_body();
    let opts = DrapeOptions {
        spacing: 22.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 2e-3,
        self_contact: None,
        ..DrapeOptions::default()
    };
    let opts_with_self = DrapeOptions {
        self_contact: Some(DrapeOptions::default().contact),
        ..opts
    };

    let mut material_hashes = BTreeSet::new();
    let mut vertex_digests = BTreeSet::new();
    let mut areal_masses = Vec::new();
    let mut final_energies = Vec::new();
    let mut thicknesses = Vec::new();

    for arch in &archetypes {
        let (req, obs) = synthesize_observations(arch);

        // 1. Generate bench-kit worksheet + printable SVG checklist.
        let worksheet = generate_bench_kit(&req).unwrap();
        assert!(
            worksheet
                .gauge_checklist_svg
                .contains("xmlns=\"http://www.w3.org/2000/svg\"")
        );
        assert!(!worksheet.fit_claim);

        // 2. Run D-optimal Fisher-information design check BEFORE cutting!
        let doe_req = design_from_bench_kit_request(&req);
        let doe_rep = analyze_design(&doe_req).unwrap();
        assert_eq!(doe_rep.parameter_count, 7);
        assert_eq!(doe_rep.rank, 7);
        assert!(
            doe_rep.identifiable,
            "bench-kit 3-axis + 3 scalar protocol must be identifiable for {}",
            arch.id
        );
        assert!(doe_rep.planning_prior_only);

        // 3. Ingest noisy synthetic observations fail-closed -> frozen Measured selection.
        let ingest = ingest_bench_observations(&obs).unwrap();
        assert!(
            ingest.mechanics_ready,
            "{} must be mechanics_ready",
            arch.id
        );
        assert!(ingest.missing_mechanics.is_empty());
        assert!(!ingest.fit_claim);
        assert!(!ingest.empirical_validation_claim);
        assert!(ingest.synthetic_lab_only);
        assert!(
            !ingest.real_specimen_qualified,
            "synthetic-lab run must never claim real specimen qualification"
        );
        assert!(material_hashes.insert(ingest.material_sha256.clone()));

        // 4. Bind frozen selection onto the EXACT fixed zouave_bolero-920 pattern without editing geometry.
        let mut bound = base_pattern.clone();
        bound["fabric"] = json!({ "material": ingest.selection });
        assert_eq!(
            bound["pieces"], base_pieces,
            "pattern pieces must remain byte-for-byte unchanged"
        );
        assert_eq!(
            bound["seams"], base_seams,
            "pattern seams must remain byte-for-byte unchanged"
        );
        let pattern = Pattern::new(bound);

        // 5. Resolve through production drape resolver (with BOTH body and self-contact enabled!)
        //    then run real cloth drape on the fixed bolero pattern.
        let resolved = resolve(&pattern, &opts_with_self).unwrap();
        areal_masses.push(resolved.fabric.areal_kg_m2);
        thicknesses.push(resolved.options.contact.thickness);
        assert!(
            resolved.options.self_contact.is_some(),
            "{} must resolve self-contact thickness & friction_self",
            arch.id
        );

        let run = drape(
            &pattern,
            &json!({}),
            &DrapeBody {
                frames: &BoleroForm,
                collision: (&body.vertices, &body.triangles),
                display: (&body.vertices, &body.triangles),
                arm_deg: 35.0,
                arm_pose: None,
            },
            &opts,
            |_| {},
        )
        .unwrap();
        assert_eq!(
            run.drape.unconverged, 0,
            "{} bolero drape must converge",
            arch.id
        );
        let elastic_j = run.scene.solver.model.elastic_energy(&run.scene.solver.x);
        final_energies.push(elastic_j);

        let mut bytes = Vec::with_capacity(run.scene.solver.x.len() * 24);
        for p in &run.scene.solver.x {
            bytes.extend_from_slice(&p.x.to_bits().to_le_bytes());
            bytes.extend_from_slice(&p.y.to_bits().to_le_bytes());
            bytes.extend_from_slice(&p.z.to_bits().to_le_bytes());
        }
        assert!(
            vertex_digests.insert(sha256_hex(&bytes)),
            "{} produced identical vertex digest to another archetype",
            arch.id
        );
    }

    assert_eq!(material_hashes.len(), 3);
    assert_eq!(vertex_digests.len(), 3);
    // Distinct mass, thickness, and energy across linen, leather, and knit!
    assert!(
        areal_masses[1] > 2.5 * areal_masses[0],
        "leather must be >2.5x heavier than linen"
    );
    assert!(
        thicknesses[1] > 2.0 * thicknesses[0],
        "leather must be >2x thicker than linen"
    );
    assert!(
        (final_energies[0] - final_energies[1]).abs() > 1e-4
            && (final_energies[0] - final_energies[2]).abs() > 1e-4
            && (final_energies[1] - final_energies[2]).abs() > 1e-4,
        "distinct archetypes must produce distinct drape energies: {final_energies:?}"
    );
}

#[test]
fn doe_json_dispatch_catches_two_axis_bench_kit_without_bias_cut() {
    // BenchKitRequest with include_bias_45 = false -> DOE must flag unidentifiable shear_stiffness
    // and recommend adding a 45 deg bias strip BEFORE cutting!
    let req = BenchKitRequest {
        material_id: "bench_syn/two_axis_only".into(),
        name: "Two-axis warp/weft test (missing bias)".into(),
        form: Form::Woven,
        lot_id: "LOT-2AXIS".into(),
        supplier_id: "SYNTHETIC-LAB".into(),
        test_date: "2026-12-09".into(),
        composition: Vec::new(),
        composition_complete: false,
        structure: BTreeMap::new(),
        include_bias_45: false,
        body_counterface: "silicone_body_surrogate".into(),
        unlike_counterface: None,
        strip_width_mm: 50.0,
        strip_gauge_mm: 150.0,
        min_repeats: 5,
    };
    let raw = serde_json::to_string(&req).unwrap();
    let rep = analyze_design_json(&raw).unwrap();
    assert!(!rep.identifiable);
    assert_eq!(rep.recommended_additions[0].id, "add_bias_45deg_strip");
    assert!(rep.recommended_additions[0].identifiable_after);

    // Explicit DesignRequest with 1-axis only -> rank deficient on both weft and shear.
    let single_axis = DesignRequest {
        schema: DOE_DESIGN_SCHEMA.into(),
        nominal_membrane: [1000.0, 800.0, 0.25, 200.0],
        cuts: vec![StripCutSpec {
            id: "warp_only".into(),
            fixture: Fixture {
                gauge_length_m: 0.15,
                width_m: 0.05,
                warp_axis: [0.0, 1.0],
                cells: [4, 8],
            },
            stations: vec![StripStationSpec {
                extension_fraction: 0.04,
                force_sigma_n: 0.05,
                width_sigma_m: None,
            }],
        }],
        scalar_bench: Some(ScalarBenchProtocol {
            areal_kg_m2: 0.20,
            bending_nm: 3e-5,
            peirce_repeats: 5,
            peirce_overhang_sigma_m: 0.001,
            peirce_angle_deg: 41.5,
            friction_skin: 0.35,
            skin_repeats: 5,
            skin_angle_sigma_deg: 0.5,
            friction_self: 0.45,
            self_repeats: 5,
            self_angle_sigma_deg: 0.5,
        }),
        controls: Controls::default(),
        max_condition_number: 1e6,
        recommend_additional_steps: true,
    };
    let rep_1 = analyze_design(&single_axis).unwrap();
    assert!(rep_1.rank < 7);
    assert!(!rep_1.identifiable);
}
