//! Gate `GK6` (`FTX-K19`): Unified dual-repo knitting & programmed yarn-dyeing gauntlet
//! certifying cross-repo bit-exact golden-digest parity across ALL 8 lifted FrankenSim
//! Pure-Kernel Leaves (`FS-K02`, `FS-K03`, `FS-K04`, `FS-K05`, `FS-K07`, `FS-K08`,
//! `FS-K11`, `FS-K12`) plus fail-closed safety and Four-Claims honesty invariants.

use ftx_drape::cloth::lifted_codim::FtxDetMath as CodimDetMath;
use ftx_drape::cloth::lifted_codim::golden_vectors::{
    CODIM_KERNEL_GOLDEN_FNV64, CODIM_KERNEL_GOLDEN_SHA256, compute_golden_digests as codim_digests,
};
use ftx_drape::cloth::lifted_codim_ipc::FtxDetMath as ContactDetMath;
use ftx_drape::cloth::lifted_codim_ipc::golden_vectors::{
    CONTACT_KERNEL_GOLDEN_FNV64, CONTACT_KERNEL_GOLDEN_SHA256,
    compute_golden_digests as contact_digests,
};
use ftx_drape::dye::lifted_immersion::{
    IMMERSION_INVERSE_GOLDEN_FNV64, IMMERSION_INVERSE_GOLDEN_SHA256,
    compute_ftx_golden_digests as immersion_digests,
};
use ftx_drape::dye::lifted_optics::{
    CieLab as LiftedLab, FtxDetMath as OpticsDetMath, OPTICS_KERNEL_GOLDEN_FNV64,
    OPTICS_KERNEL_GOLDEN_SHA256, ciede2000_exact as lifted_ciede2000_exact,
    ciede2000_sq_smooth_grad as lifted_ciede2000_sq_smooth_grad,
    compute_ftx_golden_digests as optics_digests,
};
use ftx_drape::dye::lifted_transport::{
    TRANSPORT_KERNEL_GOLDEN_FNV64, TRANSPORT_KERNEL_GOLDEN_SHA256,
    compute_ftx_golden_digests as transport_digests,
};
use ftx_export::dye::lifted_physical_verify::{
    PHYSICAL_VERIFY_GOLDEN_FNV64, PHYSICAL_VERIFY_GOLDEN_SHA256,
    compute_ftx_golden_digests as physical_verify_digests,
};
use ftx_pattern::knit::lifted_procir::golden_vectors::{
    PROCIR_KERNEL_GOLDEN_FNV64, PROCIR_KERNEL_GOLDEN_SHA256,
    compute_golden_digests as procir_digests,
};
use ftx_pattern::knit::lifted_tangle::FtxDetMath as TangleDetMath;
use ftx_pattern::knit::lifted_tangle::golden_vectors::{
    TANGLE_KERNEL_GOLDEN_FNV64, TANGLE_KERNEL_GOLDEN_SHA256,
    compute_golden_digests as tangle_digests,
};

#[test]
fn gk6_all_eight_lifted_frankensim_kernels_match_pinned_golden_digests() {
    // 1. FS-K02 fs-tangle
    let (fnv, sha) = tangle_digests::<TangleDetMath>();
    assert_eq!(fnv, TANGLE_KERNEL_GOLDEN_FNV64, "fs-tangle FNV-1a mismatch");
    assert_eq!(
        sha, TANGLE_KERNEL_GOLDEN_SHA256,
        "fs-tangle SHA-256 mismatch"
    );

    // 2. FS-K03 fs-procir
    let (fnv, sha) = procir_digests();
    assert_eq!(fnv, PROCIR_KERNEL_GOLDEN_FNV64, "fs-procir FNV-1a mismatch");
    assert_eq!(
        sha, PROCIR_KERNEL_GOLDEN_SHA256,
        "fs-procir SHA-256 mismatch"
    );

    // 3. FS-K04 fs-contact::codim_ipc
    let (fnv, sha) = contact_digests::<ContactDetMath>();
    assert_eq!(
        fnv, CONTACT_KERNEL_GOLDEN_FNV64,
        "fs-contact FNV-1a mismatch"
    );
    assert_eq!(
        sha, CONTACT_KERNEL_GOLDEN_SHA256,
        "fs-contact SHA-256 mismatch"
    );

    // 4. FS-K05 fs-codim
    let (fnv, sha) = codim_digests::<CodimDetMath>();
    assert_eq!(fnv, CODIM_KERNEL_GOLDEN_FNV64, "fs-codim FNV-1a mismatch");
    assert_eq!(sha, CODIM_KERNEL_GOLDEN_SHA256, "fs-codim SHA-256 mismatch");

    // 5. FS-K07 fs-transport
    let (fnv, sha) = transport_digests().expect("lifted_transport golden digests");
    assert_eq!(
        fnv, TRANSPORT_KERNEL_GOLDEN_FNV64,
        "fs-transport FNV-1a mismatch"
    );
    assert_eq!(
        sha, TRANSPORT_KERNEL_GOLDEN_SHA256,
        "fs-transport SHA-256 mismatch"
    );

    // 6. FS-K08 fs-optics
    let (fnv, sha) = optics_digests();
    assert_eq!(fnv, OPTICS_KERNEL_GOLDEN_FNV64, "fs-optics FNV-1a mismatch");
    assert_eq!(
        sha, OPTICS_KERNEL_GOLDEN_SHA256,
        "fs-optics SHA-256 mismatch"
    );

    // 7. FS-K11 fs-fab::physical_verify
    let (fnv, sha) = physical_verify_digests();
    assert_eq!(
        fnv, PHYSICAL_VERIFY_GOLDEN_FNV64,
        "fs-fab::physical_verify FNV-1a mismatch"
    );
    assert_eq!(
        sha, PHYSICAL_VERIFY_GOLDEN_SHA256,
        "fs-fab::physical_verify SHA-256 mismatch"
    );

    // 8. FS-K12 fs-fab::immersion_inverse
    let (fnv, sha) = immersion_digests();
    assert_eq!(
        fnv, IMMERSION_INVERSE_GOLDEN_FNV64,
        "fs-fab::immersion_inverse FNV-1a mismatch"
    );
    assert_eq!(
        sha, IMMERSION_INVERSE_GOLDEN_SHA256,
        "fs-fab::immersion_inverse SHA-256 mismatch"
    );
}

#[test]
fn gk6_lifted_optics_sharma_and_neutral_white_smooth_grad_parity() {
    // Sharma (2005) pair #1: exact CIEDE2000 == 2.0425
    let de = lifted_ciede2000_exact::<OpticsDetMath>(
        LiftedLab {
            l: 50.0,
            a: 2.6772,
            b: -79.7751,
        },
        LiftedLab {
            l: 50.0,
            a: 0.0,
            b: -82.7485,
        },
    );
    assert!((de - 2.0425).abs() < 1e-4, "Sharma pair #1 got {de}");

    // Neutral white yarn (a*=b*=0) -> saturated blue has finite, FD-verified smooth gradient
    let white = LiftedLab {
        l: 95.0,
        a: 0.0,
        b: 0.0,
    };
    let blue = LiftedLab {
        l: 45.0,
        a: 12.0,
        b: -48.0,
    };
    let eps = 1e-4;
    let (val, grad) = lifted_ciede2000_sq_smooth_grad::<OpticsDetMath>(white, blue, eps).unwrap();
    assert!(val.is_finite() && val > 0.0);
    let h = 1e-6;
    for axis in 0..3 {
        let mut p = [white.l, white.a, white.b];
        let mut m = p;
        p[axis] += h;
        m[axis] -= h;
        let (vp, _) = lifted_ciede2000_sq_smooth_grad::<OpticsDetMath>(
            LiftedLab {
                l: p[0],
                a: p[1],
                b: p[2],
            },
            blue,
            eps,
        )
        .unwrap();
        let (vm, _) = lifted_ciede2000_sq_smooth_grad::<OpticsDetMath>(
            LiftedLab {
                l: m[0],
                a: m[1],
                b: m[2],
            },
            blue,
            eps,
        )
        .unwrap();
        let fd = (vp - vm) / (2.0 * h);
        let rel = (grad[axis] - fd).abs() / fd.abs().max(1.0);
        assert!(
            grad[axis].is_finite() && rel < 1e-7,
            "neutral-white smooth grad axis {axis}: analytic={}, fd={fd}, rel={rel}",
            grad[axis]
        );
    }
}

#[test]
fn gk6_lifted_physical_verify_uncertain_limits_and_zero_speed_fail_closed() {
    use ftx_export::dye::lifted_physical_verify::{
        CapstanCascadeSpec, FtxDetMath as PvDetMath, GuidePinContact, PhysicalVerifyError,
        ThermalDwellSpec, verify_capstan_cascade, verify_thermal_dwell,
    };

    let uncertain_cap = CapstanCascadeSpec {
        inlet_tension_n: 0.5,
        pins: vec![GuidePinContact {
            friction_mu: 0.2,
            wrap_angle_rad: 1.0,
            is_wet_zone: true,
        }],
        dry_tenacity_n: Some(10.0),
        wet_retention_ratio: None,
        safety_factor: 0.5,
    };
    assert_eq!(
        verify_capstan_cascade::<PvDetMath>(&uncertain_cap),
        Err(PhysicalVerifyError::UncertainHazardLimit {
            limit: "wet_retention_ratio"
        })
    );

    let zero_speed_oven = ThermalDwellSpec {
        oven_length_m: 1.0,
        oven_temp_c: 120.0,
        glass_transition_tg_c: Some(160.0),
        tg_creep_margin_c: 15.0,
        tau_fix_min_s: Some(4.0),
        tau_scorch_max_s: Some(40.0),
        applicator_to_feeder_path_m: 1.0,
        ramp_length_m: 0.5,
        startup_leader_m: 1.2,
        shutdown_trailer_m: 1.2,
        segment_speed_bands_m_s: vec![(0.0, 0.15)],
    };
    assert_eq!(
        verify_thermal_dwell(&zero_speed_oven),
        Err(PhysicalVerifyError::ZeroSpeedOvenScorch { segment_index: 0 })
    );

    // Lifted accumulator buffer and diagonal span-strain verifiers fail closed on bounds breaches.
    use ftx_export::dye::lifted_physical_verify::{
        AccumulatorSpec, IntakeTimelineEvent, SpanSegment, verify_accumulator_timeline,
        verify_span_strains,
    };
    let acc_spec = AccumulatorSpec {
        capacity_m: 1.0,
        min_fill_frac: 0.05,
        max_fill_frac: 0.95,
        initial_buffer_m: 0.50,
        target_buffer_m: 0.50,
        nominal_supply_m_s: 0.06,
        kp_s_inv: 0.2,
        v_supply_min_m_s: 0.04,
        v_supply_max_m_s: 0.12,
        max_substep_s: 0.05,
    };
    let ok_acc = verify_accumulator_timeline(
        &acc_spec,
        &[IntakeTimelineEvent {
            duration_s: 4.0,
            intake_speed_m_s: 0.06,
        }],
    )
    .unwrap();
    assert!(ok_acc.min_buffer_m >= 0.05 && ok_acc.max_buffer_m <= 0.95);
    let overflow_err = verify_accumulator_timeline(
        &acc_spec,
        &[IntakeTimelineEvent {
            duration_s: 20.0,
            intake_speed_m_s: 0.0,
        }],
    )
    .unwrap_err();
    assert!(matches!(
        overflow_err,
        PhysicalVerifyError::AccumulatorBoundViolated { .. }
    ));

    let span_err = verify_span_strains::<PvDetMath>(
        &[SpanSegment {
            start_m: [0.0, 0.0, 0.0],
            end_m: [0.10, 0.08, 0.0],
            rest_length_m: 0.10,
        }],
        Some(0.15),
        0.5,
    )
    .unwrap_err();
    assert!(matches!(
        span_err,
        PhysicalVerifyError::SpanStrainExceeded { .. }
    ));
}

#[test]
fn gk6_lifted_immersion_cvar_and_bertsekas_lbfgs_converges_from_zero() {
    use ftx_drape::dye::lifted_immersion::{
        BertsekasLbfgsConfig, DriftScenario, FtxDetMath as ImmDetMath, ImmersionError,
        ImmersionInverseConfig, ImmersionScenario, ImmersionStage1, compute_residual_budget_split,
        eval_brownian_walk, solve_immersion_inverse,
    };

    struct IdentityBlur;
    impl ImmersionStage1 for IdentityBlur {
        fn forward(&self, u: &[f64]) -> Result<Vec<f64>, ImmersionError> {
            Ok(u.to_vec())
        }
        fn vjp(
            &self,
            _u: &[f64],
            _state: &[f64],
            adj_state: &[f64],
        ) -> Result<Vec<f64>, ImmersionError> {
            Ok(adj_state.to_vec())
        }
    }

    struct QuadraticDriftTarget {
        target: Vec<f64>,
    }
    impl ImmersionScenario for QuadraticDriftTarget {
        fn eval_and_vjp(
            &self,
            state: &[f64],
            scenario: &DriftScenario,
        ) -> Result<(f64, Vec<f64>), ImmersionError> {
            let n = self.target.len();
            let mut loss = 0.0;
            let mut grad = vec![0.0; n];
            let inv_n = 1.0 / (n as f64);
            for i in 0..n {
                let t = (i as f64) / ((n - 1).max(1) as f64);
                let shift = 0.02
                    * (scenario.systematic_eps + eval_brownian_walk::<ImmDetMath>(scenario, t));
                let shifted_target = (self.target[i] + shift).clamp(0.0, 1.0);
                let d = state[i] - shifted_target;
                loss += 0.5 * inv_n * d * d;
                grad[i] = inv_n * d;
            }
            Ok((loss, grad))
        }
    }

    let target = vec![0.2, 0.4, 0.7, 0.9, 0.6, 0.3, 0.1, 0.5];
    let cfg = ImmersionInverseConfig {
        n_cells: 8,
        n_channels: 1,
        n_scenarios: 8,
        systematic_eps_max: 0.005,
        cvar_alpha: 0.85,
        cvar_tau: 1e-3,
        beta_sob: 1e-3,
        beta_purge: 1e-3,
        huber_eps_sw: 0.05,
        lbfgs: BertsekasLbfgsConfig {
            max_iters: 60,
            ..BertsekasLbfgsConfig::default()
        },
    };
    let sol = solve_immersion_inverse::<ImmDetMath, _, _>(
        &IdentityBlur,
        &QuadraticDriftTarget {
            target: target.clone(),
        },
        &[0.0; 8],
        &[1.0; 8],
        &cfg,
    )
    .unwrap();
    assert!(sol.final_objective < 0.05 * sol.initial_objective);
    assert!(sol.u_opt.iter().all(|&v| (0.0..=1.0).contains(&v)));

    let split = compute_residual_budget_split(&target, &target, &sol.u_opt, &[1.0; 8]);
    assert!(split.gamut_floor_energy == 0.0);
    assert!(split.unreproducible_energy_fraction < 0.10);
}

#[test]
fn gk6_knit_and_dye_safety_refusals_tier_b_handoff_and_tamper_rejection() {
    use std::collections::BTreeMap;

    use ftx_core::RefusalCode;
    use ftx_export::dye::verify_and_export_dye_program_with_receipt;
    use ftx_export::knit::{
        export_tier_b_vendor_handoff, refuse_proprietary_binary_target,
        verify_tier_b_handoff_bundle,
    };
    use ftx_pattern::dye::{
        DYE_PROGRAM_SCHEMA, DressedAppearanceSummary, DyeDriftLedger, DyeFeatureFloorSummary,
        DyeMachineProfile, DyePlanUncertaintyInput, DyePlanUncertaintyReceipt, DyeSegment,
        DyeingRegime, IntakeEvent, IntakeEventKind, OpticalMeasurementBasis, Regime3IntakeTimeline,
        YarnDyeProgram, YarnDyeingQualification,
    };
    use ftx_pattern::knit::{
        Bed, CarrierId, GaugeSpec, KNITOUT_SCHEMA, KnitSafetyContext, KnitSwatchQualification,
        KnitoutHeader, KnitoutOp, KnitoutProgram, MachineProfile, Needle, ParametricPanelSpec,
        WearerAgeClass, compile_knit_doc, draft_calibration_swatch, draft_connected_panel,
        draft_shaped_panel, verify_knitout_program,
    };
    use ftx_pattern::materials::{Evidence, Source};

    let kniterate = MachineProfile::kniterate_7e();
    let gauge = GaugeSpec {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: kniterate.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    };
    let knit_qual = KnitSwatchQualification {
        id: "gk6-swatch".to_string(),
        material_sha256: "gk6-mat-sha".to_string(),
        machine_sha256: kniterate.canonical_sha256().unwrap(),
        yarn_lot_id: "lot-gk6".to_string(),
        was_washed_and_blocked: true,
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        thickness_mm: 2.0,
        cam_stitch_setting: 7.0,
        wick_dispersion_mm: None,
        shrinkage_axial_pct: None,
        yarn_intake_drift_eps: Some(0.002),
        yarn_intake_drift_sigma_eta: Some(0.015),
        evidence: Evidence::Measured,
        source: Source {
            reference: "local:gk6-swatch".to_string(),
            accessed_on: "2026-11-28".to_string(),
            note: "synthetic GK6 swatch".to_string(),
        },
        method: "washed flat 24h".to_string(),
        conditioning: BTreeMap::new(),
        allow_estimates: false,
    };

    // Knit safety & VM refusal gates:
    // (1) Child drawstring ban (EN 14682)
    let drawstring_spec = ParametricPanelSpec {
        name: "gk6_infant_drawstring".to_string(),
        wearer_age_class: WearerAgeClass::InfantUnder3,
        hem_width_mm: 180.0,
        chest_width_mm: 200.0,
        length_mm: 200.0,
        armhole_depth_mm: 60.0,
        armhole_inset_total_mm: 20.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 4,
        cam_setting: 7.0,
        yarn_id: "merino-200tex".to_string(),
        carrier_id: CarrierId("1".to_string()),
        has_hood_or_neck_drawstring: true,
    };
    let drawstring_doc = draft_shaped_panel(&drawstring_spec, &gauge, &kniterate).unwrap();
    assert_eq!(
        compile_knit_doc(
            &drawstring_doc,
            &kniterate,
            Some(&knit_qual),
            Some("gk6-mat-sha"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );

    // (2) Unqualified wearable knit garment refused
    let mut clean_spec = drawstring_spec.clone();
    clean_spec.has_hood_or_neck_drawstring = false;
    let clean_doc = draft_shaped_panel(&clean_spec, &gauge, &kniterate).unwrap();
    assert_eq!(
        compile_knit_doc(&clean_doc, &kniterate, None, None, None)
            .unwrap_err()
            .code,
        RefusalCode::UnqualifiedProcess
    );

    // (3) Manual-carriage Brother AYAB refuses connected split increases
    let ayab = MachineProfile::brother_kh930_ayab();
    assert_eq!(
        draft_connected_panel(&clean_spec, &gauge, &ayab)
            .unwrap_err()
            .code,
        RefusalCode::MachineStateInfeasible
    );

    // (4)-(6) VM hardware/safety refusals: slider on non-slider machine, rack limit, empty drop
    let make_prog = |ops: Vec<KnitoutOp>| KnitoutProgram {
        schema: KNITOUT_SCHEMA.to_string(),
        header: KnitoutHeader {
            machine: kniterate.name.clone(),
            gauge: format!("{}", kniterate.gauge_e),
            width: kniterate.needle_count,
            position: "Center".to_string(),
            carriers: vec![CarrierId("1".to_string())],
            extra: BTreeMap::new(),
        },
        ops,
    };
    let vm_ctx = KnitSafetyContext {
        wearer_age_class: WearerAgeClass::Adult,
        blocked_wale_pitch_mm: 5.0,
        source_doc: None,
        speed_fraction: Some(0.5),
        takedown_fraction: Some(0.5),
    };
    assert_eq!(
        verify_knitout_program(
            &make_prog(vec![
                KnitoutOp::In {
                    carriers: vec![CarrierId("1".to_string())],
                },
                KnitoutOp::Xfer {
                    from: Needle::new(Bed::Front, 1),
                    to: Needle::new(Bed::FrontSlider, 1),
                },
            ]),
            &kniterate,
            &vm_ctx,
        )
        .unwrap_err()
        .code,
        RefusalCode::MachineStateInfeasible
    );
    assert_eq!(
        verify_knitout_program(
            &make_prog(vec![KnitoutOp::Rack {
                quarter_pitches: 99 * 4,
            }]),
            &kniterate,
            &vm_ctx,
        )
        .unwrap_err()
        .code,
        RefusalCode::MachineStateInfeasible
    );
    assert_eq!(
        verify_knitout_program(
            &make_prog(vec![KnitoutOp::Knit {
                dir: ftx_pattern::knit::CourseDir::Plus,
                needle: Needle::new(Bed::Front, 1),
                carriers: vec![CarrierId("1".to_string())],
            }]),
            &kniterate,
            &vm_ctx,
        )
        .unwrap_err()
        .code,
        RefusalCode::MachineStateInfeasible
    );

    // (7) Tier-B proprietary refusal + vendor handoff tamper rejection
    let shima = MachineProfile::shima_seiki_12e_handoff();
    assert_eq!(
        refuse_proprietary_binary_target(&shima, ".dat")
            .unwrap_err()
            .code,
        RefusalCode::OpaqueProprietaryTarget
    );
    let shima_doc = draft_calibration_swatch(&shima, "merino-120tex", 16, 6, &[5.0]).unwrap();
    let shima_comp = compile_knit_doc(&shima_doc, &shima, None, Some("gk6-mat"), None).unwrap();
    let mut handoff = export_tier_b_vendor_handoff(&shima_comp, &shima, ".dat").unwrap();
    assert!(!handoff.manifest.hardware_execution_authorized);
    assert!(!handoff.manifest.fit_claimed);
    let shima_ctx = KnitSafetyContext {
        wearer_age_class: WearerAgeClass::CalibrationSwatchOnly,
        blocked_wale_pitch_mm: 100.0 / shima_doc.gauge.wales_per_100mm,
        source_doc: Some(&shima_doc),
        speed_fraction: Some(0.5),
        takedown_fraction: Some(0.5),
    };
    verify_tier_b_handoff_bundle(&handoff, &shima, &shima_ctx).unwrap();
    handoff.manifest.hardware_execution_authorized = true;
    assert_eq!(
        verify_tier_b_handoff_bundle(&handoff, &shima, &shima_ctx)
            .unwrap_err()
            .code,
        RefusalCode::VerificationMismatch
    );

    // Dye hazard & tamper gates (7+1):
    let dye_machine = DyeMachineProfile::benchtop_piezo_cmyk();
    let mhash = dye_machine.canonical_sha256().unwrap();
    let base_qual = YarnDyeingQualification {
        id: "gk6-dq".to_string(),
        material_sha256: "gk6-dye-mat".to_string(),
        dye_machine_sha256: mhash.clone(),
        yarn_lot_id: "lot-gk6".to_string(),
        dye_lot_id: "dye-gk6".to_string(),
        wick_dispersion_mm: 1.5,
        shrinkage_axial_pct: 2.0,
        wet_tenacity_retention_ratio: 0.90,
        yarn_breaking_force_n: 8.5,
        yarn_tg_c: Some(150.0),
        optical_measurement_basis: OpticalMeasurementBasis::SpectrophotometerD65_10Deg,
        washing_off_validated: true,
        iso_105_c06_grade: Some(4.5),
        iso_105_x12_wet_rub_grade: Some(4.5),
        saliva_fastness_validated: true,
        evidence: Evidence::Measured,
        source: Source {
            reference: "local:gk6-exp4".to_string(),
            accessed_on: "2026-11-28".to_string(),
            note: "synthetic GK6 dye qual".to_string(),
        },
        method: "Exp-4".to_string(),
        conditioning: BTreeMap::new(),
        allow_estimates: false,
    };
    let base_prog = YarnDyeProgram {
        schema: DYE_PROGRAM_SCHEMA.to_string(),
        name: "gk6-dye-base".to_string(),
        run_id: 0,
        yarn_id: "cotton-120tex".to_string(),
        wearer_age_class: WearerAgeClass::InfantUnder3,
        regime: DyeingRegime::Regime1AStripes,
        machine_sha256: mhash.clone(),
        qualification_sha256: None,
        startup_leader_m: 1.4,
        shutdown_trailer_m: 0.3,
        segments: vec![DyeSegment {
            s_start_m: 0.0,
            s_end_m: 2.5,
            target_speed_m_s: 0.08,
            doses: vec![0.25, 0.2, 0.1, 0.0],
            fiducial_mark: false,
        }],
        regime3_intake_timeline: None,
        expected_delta_e00_p50: Some(1.5),
        expected_delta_e00_p95: Some(3.0),
        gamut_floor_delta_e00: Some(0.5),
        unreproducible_energy_fraction: Some(0.02),
        not_for_garment_wear: false,
        metadata: BTreeMap::new(),
    };
    let mut receipt = DyePlanUncertaintyReceipt::seal(DyePlanUncertaintyInput {
        program_sha256: base_prog.canonical_sha256().unwrap(),
        machine_sha256: mhash,
        qualification_sha256: Some(base_qual.canonical_sha256().unwrap()),
        regime: DyeingRegime::Regime1AStripes,
        optical_measurement_basis: OpticalMeasurementBasis::SpectrophotometerD65_10Deg,
        drift_ledger: DyeDriftLedger {
            topology_multiplier: 1.0,
            drift_epsilon: 0.002,
            drift_sigma_eta: 0.015,
            max_stitch_phase_shift: 0.2,
            coherent_course_horizon: 12,
            coherent_horizon_circular_stitches: 200,
            coherent_horizon_flatbed_stitches: 80,
        },
        feature_floor: DyeFeatureFloorSummary {
            sigma_wick_mm: 1.5,
            sigma_wick_stitches: 0.3,
            min_reproducible_feature_mm: 3.3,
            chromatographic_halo_mm: 0.3,
            unreproducible_energy_fraction: 0.02,
        },
        dressed_appearance: DressedAppearanceSummary {
            delta_e00_mean: 1.2,
            delta_e00_p50: 1.5,
            delta_e00_p95: 3.0,
            gamut_floor_delta_e00: 0.5,
            aspect_ratio_stretch_bound: 1.0,
            differential_shrinkage_stretch_perturbation_flagged: false,
            pore_grin_through_alert_zones: Vec::new(),
        },
        evidence: Evidence::Measured,
        gating_flags: Vec::new(),
    })
    .unwrap();
    let exported = verify_and_export_dye_program_with_receipt(
        &base_prog,
        &dye_machine,
        Some(&base_qual),
        Some("gk6-dye-mat"),
        Some(&receipt),
    )
    .unwrap();
    assert!(!exported.cert.hardware_execution_authorized);
    assert!(!exported.cert.physical_dyeing_validated);

    // (1) Wet tenacity breach, (2) T_g creep, (3) scorch dwell, (4) startup leader,
    // (5) Regime III pause overflow, (6) infant saliva fastness, (7) tampered Seam-4 receipt.
    let mut q_wet = base_qual.clone();
    q_wet.wet_tenacity_retention_ratio = 0.05;
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &base_prog,
            &dye_machine,
            Some(&q_wet),
            Some("gk6-dye-mat"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );
    let mut q_tg = base_qual.clone();
    q_tg.yarn_tg_c = Some(120.0);
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &base_prog,
            &dye_machine,
            Some(&q_tg),
            Some("gk6-dye-mat"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );
    let mut p_scorch = base_prog.clone();
    p_scorch.segments[0].target_speed_m_s = 0.02;
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &p_scorch,
            &dye_machine,
            Some(&base_qual),
            Some("gk6-dye-mat"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );
    let mut p_leader = base_prog.clone();
    p_leader.startup_leader_m = 0.1;
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &p_leader,
            &dye_machine,
            Some(&base_qual),
            Some("gk6-dye-mat"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );
    let mut p_r3 = base_prog.clone();
    p_r3.regime = DyeingRegime::Regime3InlineDancer;
    p_r3.regime3_intake_timeline = Some(Regime3IntakeTimeline {
        events: vec![IntakeEvent {
            duration_s: 35.0,
            yarn_intake_speed_m_s: 0.0,
            kind: IntakeEventKind::TransferPause,
        }],
        dt_verify_s: 0.1,
    });
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &p_r3,
            &dye_machine,
            Some(&base_qual),
            Some("gk6-dye-mat"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );
    let mut q_saliva = base_qual.clone();
    q_saliva.saliva_fastness_validated = false;
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &base_prog,
            &dye_machine,
            Some(&q_saliva),
            Some("gk6-dye-mat"),
            None,
        )
        .unwrap_err()
        .code,
        RefusalCode::MaterialProcessHazard
    );
    receipt.dressed_appearance.delta_e00_p95 = 0.01;
    assert_eq!(
        verify_and_export_dye_program_with_receipt(
            &base_prog,
            &dye_machine,
            Some(&base_qual),
            Some("gk6-dye-mat"),
            Some(&receipt),
        )
        .unwrap_err()
        .code,
        RefusalCode::VerificationMismatch
    );
}

#[test]
fn gk6_synthetic_toddler_raglan_and_porous_dye_end_to_end_round() {
    use std::collections::BTreeMap;

    use ftx_core::{TargetRaster, Vec3, det};
    use ftx_drape::PartFrame;
    use ftx_drape::cloth::local_patch_audit::{LocalPatchAuditConfig, audit_flagged_patch};
    use ftx_drape::dye::{
        CapillaryTransportConfig, DriftParameters, DyeInverseConfig, DyeOpticsModel,
        DyeUncertaintyContext, KnitStitchMap, Stage1TransportModel,
        optimize_yarn_dye_program_with_transport, rank_five_regime_pareto, srgb_u8_to_xyz_d65,
    };
    use ftx_drape::knit::{KnitDrapeOptions, drape_knit_doc};
    use ftx_drape::run::{DrapeBody, DrapeOptions};
    use ftx_drape::scene::PartFrames;
    use ftx_export::knit::{
        check_hand_knit_pdf, check_hand_knit_svg, export_brother_ayab, export_hand_knit_document,
        export_kniterate_kc, export_knitout_v2,
    };
    use ftx_pattern::dye::{DyeMachineProfile, DyeingRegime};
    use ftx_pattern::knit::{
        CarrierId, GaugeSpec, KnitSwatchQualification, MachineProfile, RaglanPulloverSpec,
        WearerAgeClass, compile_knit_doc, draft_calibration_swatch, draft_seamless_raglan_tube,
    };
    use ftx_pattern::materials::{Evidence, Source};
    use serde_json::{Value, json};

    struct SyntheticTorsoFrames(f64);
    impl PartFrames for SyntheticTorsoFrames {
        fn frame(&self, part: &str) -> Option<PartFrame> {
            (part == "torso").then_some(PartFrame {
                origin: Vec3::ZERO,
                up: Vec3::new(0.0, 0.0, 1.0),
                front: Vec3::new(0.0, -1.0, 0.0),
                lat: Vec3::new(1.0, 0.0, 0.0),
            })
        }
        fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
            (part == "torso" && name == "snp").then_some(self.0)
        }
        fn section_radius(&self, _part: &str, _height: f64) -> f64 {
            0.020
        }
    }

    // 1. Draft a synthetic toddler raglan torso tube on Kniterate 7E (tapered across 4 increase
    //    courses from neck to chest so both shaping seams and tubular draping are exercised).
    let kniterate = MachineProfile::kniterate_7e();
    let gauge = GaugeSpec {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: kniterate.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    };
    let raglan = RaglanPulloverSpec {
        name: "gk6_toddler_raglan".to_string(),
        wearer_age_class: WearerAgeClass::InfantUnder3,
        neck_girth_mm: 160.0,
        chest_girth_mm: 200.0,
        yoke_depth_mm: 48.0,
        body_length_below_arm_mm: 24.0,
        collar_rib_courses: 0,
        hem_rib_courses: 0,
        rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
        back_neck_short_row_pairs: 0,
        cam_setting: 7.0,
        yarn_id: "merino-200tex".to_string(),
        carrier_id: CarrierId("1".to_string()),
        has_hood_or_neck_drawstring: false,
    };
    let rag_doc = draft_seamless_raglan_tube(&raglan, &gauge, &kniterate).unwrap();

    // 2. Rung-2 knit drape + Rung-1 Kirchhoff-Love patch audit on a synthetic torso collider.
    let mut selection: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap();
    selection["record"]["knit_response"]["bending"]["parameters"]["kappa0"] =
        json!([0.0, 0.0, 0.0]);
    selection["record"]["knit_response"]
        .as_object_mut()
        .unwrap()
        .remove("hysteresis");
    let resolved_mat = ftx_pattern::textile_import::resolve_fabric(&json!({"material": selection}))
        .unwrap()
        .unwrap();
    let mat_sha = resolved_mat.sha256().to_string();

    let (rings, segs, r_cyl, h_cyl) = (6usize, 12usize, 0.020_f64, 0.25_f64);
    let mut verts = Vec::new();
    let mut tris = Vec::new();
    for r in 0..=rings {
        for s in 0..segs {
            let theta = std::f64::consts::TAU * (s as f64) / (segs as f64);
            let (sin, cos) = det::sin_cos(theta);
            verts.push(Vec3::new(
                r_cyl * cos,
                r_cyl * sin,
                (r as f64 / rings as f64) * h_cyl,
            ));
        }
    }
    for r in 0..rings {
        for s in 0..segs {
            let next = (s + 1) % segs;
            let (a, b, c, d) = (
                r * segs + s,
                r * segs + next,
                (r + 1) * segs + next,
                (r + 1) * segs + s,
            );
            tris.extend([[a, b, c], [a, c, d]]);
        }
    }
    let frames = SyntheticTorsoFrames(200.0);
    let body = DrapeBody {
        frames: &frames,
        collision: (&verts, &tris),
        display: (&verts, &tris),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let drape = drape_knit_doc(
        &rag_doc,
        &body,
        &KnitDrapeOptions {
            drape_opts: DrapeOptions {
                sew_steps: 4,
                drape_steps: 2,
                step: 1e-4,
                ..DrapeOptions::default()
            },
            material: resolved_mat,
        },
    )
    .unwrap();
    let r1_audit =
        audit_flagged_patch(&drape, &rag_doc, "all", &LocalPatchAuditConfig::default()).unwrap();
    assert!(!r1_audit.hardware_execution_authorized);
    assert!(!r1_audit.physical_knitting_validated);
    assert!(!r1_audit.fit_claimed);
    assert_eq!(r1_audit.evidence, Evidence::Estimate);

    // 3. 4-stage lifted porous-PDE dye plan + 5-regime Pareto on the circular garment grid.
    let target = TargetRaster::from_opaque_srgb(
        4,
        4,
        (0..16)
            .map(|i| {
                if i < 8 {
                    [35, 130, 185]
                } else {
                    [215, 165, 45]
                }
            })
            .collect(),
    )
    .unwrap();
    let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.010, true, 0.05);
    let dye_machine = DyeMachineProfile::benchtop_piezo_cmyk();
    let optics = DyeOpticsModel::synthetic_cmyk_cotton();
    let tr_cfg = CapillaryTransportConfig {
        ds_m: stitch_map.total_yarn_length_m / (8.0 * 0.98),
        sigma_wick_m: 0.002,
        rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
        fixation_efficiency: vec![0.92, 0.94, 0.95, 0.90],
        shrinkage_axial_frac: 0.02,
    };
    let drift = DriftParameters {
        systematic_eps: 0.002,
        stochastic_sigma_eta: 0.015,
    };
    let dye_res = optimize_yarn_dye_program_with_transport(
        &target,
        &stitch_map,
        &dye_machine,
        &optics,
        &tr_cfg,
        &DyeInverseConfig {
            name: "gk6-toddler-stripes".to_string(),
            yarn_id: "merino-200tex".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 8,
            n_sobol_scenarios: 4,
            cvar_alpha: 0.85,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 16,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift,
        },
        &DyeUncertaintyContext::default(),
        Stage1TransportModel::porous_default(),
    )
    .unwrap();
    assert_eq!(
        dye_res.program.metadata["stage1_transport_model"],
        "lifted_fs_transport_porous_pde"
    );
    assert!(dye_res.delta_e00_p50 < 15.0);
    dye_res.uncertainty_receipt.verify_integrity().unwrap();
    let pareto = rank_five_regime_pareto(&target, &stitch_map, &dye_machine, drift, 4);
    assert_eq!(pareto.len(), 5);

    // 4. Tier-A exports (.k, .kc, hand-knit SVG/PDF, AYAB swatch) + Four-Claims certificates.
    let qual = KnitSwatchQualification {
        id: "gk6-toddler-qual".to_string(),
        material_sha256: mat_sha.clone(),
        machine_sha256: kniterate.canonical_sha256().unwrap(),
        yarn_lot_id: "lot-gk6".to_string(),
        was_washed_and_blocked: true,
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        thickness_mm: 2.0,
        cam_stitch_setting: 7.0,
        wick_dispersion_mm: None,
        shrinkage_axial_pct: None,
        yarn_intake_drift_eps: Some(0.002),
        yarn_intake_drift_sigma_eta: Some(0.015),
        evidence: Evidence::Measured,
        source: Source {
            reference: "local:gk6-toddler-swatch".to_string(),
            accessed_on: "2026-11-28".to_string(),
            note: "synthetic GK6 toddler swatch".to_string(),
        },
        method: "washed flat 24h".to_string(),
        conditioning: BTreeMap::new(),
        allow_estimates: false,
    };
    let compiled =
        compile_knit_doc(&rag_doc, &kniterate, Some(&qual), Some(&mat_sha), None).unwrap();
    let ko = export_knitout_v2(&compiled).unwrap();
    let kc = export_kniterate_kc(&compiled, &kniterate).unwrap();
    let hand = export_hand_knit_document(&rag_doc, "2026-11-28T08:00").unwrap();
    assert!(!ko.cert.hardware_execution_authorized);
    assert!(!ko.cert.physical_knitting_validated);
    assert!(!ko.cert.four_claims.fit_claimed);
    assert!(!kc.verification.hardware_execution_authorized);
    assert!(
        check_hand_knit_svg(&hand.svg_text, "raglan.svg")
            .iter()
            .all(|c| c.ok)
    );
    assert!(
        check_hand_knit_pdf(&hand.pdf_bytes, "raglan.pdf")
            .iter()
            .all(|c| c.ok)
    );

    let ayab = MachineProfile::brother_kh930_ayab();
    let ayab_doc = draft_calibration_swatch(&ayab, "fingering-100tex", 20, 8, &[5.0, 7.0]).unwrap();
    let ayab_comp = compile_knit_doc(&ayab_doc, &ayab, None, None, None).unwrap();
    let ayab_bundle = export_brother_ayab(&ayab_doc, &ayab, &ayab_comp).unwrap();
    assert!(ayab_bundle.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(!ayab_bundle.instructions_text.is_empty());
    assert!(!ayab_bundle.schedule_csv.is_empty());
    assert!(!ayab_bundle.cert.hardware_execution_authorized);
}
