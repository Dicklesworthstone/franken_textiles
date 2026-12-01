use super::*;
use ftx_pattern::knit::{
    KNITOUT_SCHEMA, KnitoutHeader, compile_knit_doc, draft_calibration_swatch,
};

const KEEP: &str = include_str!("../../../tests/fixtures/kniterate/position-keep.kc");
const XFER: &str = include_str!("../../../tests/fixtures/kniterate/xfer-style.kc");
const STALE_SPLIT: &str = include_str!("../../../tests/fixtures/kniterate/split.kc");

#[test]
fn reads_frozen_upstream_files_without_running_the_emitter() {
    let keep = read_kniterate_kc(KEEP).unwrap();
    assert_eq!(
        (
            keep.pass_count,
            keep.tuck_count,
            keep.knit_count,
            keep.drop_count
        ),
        (5, 7, 14, 7)
    );
    assert_eq!(keep.needle_operation_count, 28);
    let xfer = read_kniterate_kc(XFER).unwrap();
    assert_eq!(
        (
            xfer.pass_count,
            xfer.tuck_count,
            xfer.knit_count,
            xfer.transfer_count,
            xfer.drop_count
        ),
        (47, 8, 72, 68, 8)
    );
    assert_eq!(xfer.needle_operation_count, 156);
    // Upstream commit b19ae3d fixed negative split directions in the converter,
    // but did not regenerate this older fixture. Keep the original bytes and
    // require a rejection instead of teaching the reader to accept the defect.
    let refusal = read_kniterate_kc(STALE_SPLIT).unwrap_err();
    assert!(refusal.message.contains("receiving cam direction"));
}

#[test]
fn rejects_upstream_raster_and_motion_corruption() {
    for text in [
        KEEP.replacen("FRNT:", "FRNT:-", 1),
        KEEP.replacen("STIF:5", "STIF:G", 1),
        KEEP.replacen(">> Tu-Tu 6", "<< Tu-Tu 6", 1),
        KEEP.replacen("RACK:0", "RACK:5", 1),
        KEEP.replacen("/....6", "/....5", 1),
        XFER.replacen("<< Tr-Rl", "<< Tr-Rr", 1),
        "HEADER MACHINE=KNITERATE_7E\nEND\n".to_string(),
    ] {
        assert_eq!(
            read_kniterate_kc(&text).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
    }
}

#[test]
fn exports_actual_passes_calibrated_dials_and_executable_manual_stop() {
    let profile = MachineProfile::kniterate_7e();
    let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 12, 4, &[6.0, 10.0]).unwrap();
    let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
    let kc = export_kniterate_kc(&bundle, &profile).unwrap();
    assert!(kc.kc_text.starts_with("HOME\nRACK:0\n"));
    assert!(kc.kc_text.contains("FRNT:"));
    assert!(kc.kc_text.contains("STIF:AAAA"));
    assert!(kc.kc_text.contains("\nPause\n"));
    assert_eq!(kc.verification.operator_pause_count, 1);
    assert_eq!(kc.verification.needle_operation_count, doc.stitches.len());
    assert_eq!(kc.verification.kc_sha256, kc.kc_sha256);
    assert_eq!(kc.verification.program_sha256, bundle.cert.program_sha256);
    assert!(!kc.cert.hardware_execution_authorized);
    assert!(!kc.verification.hardware_execution_authorized);
    verify_kniterate_kc_roundtrip(&kc.kc_text, &bundle, &profile).unwrap();
    assert_eq!(
        kc.kc_text,
        export_kniterate_kc(&bundle, &profile).unwrap().kc_text
    );
    for changed in [
        kc.kc_text
            .replacen("STIF:6", "STIF:7", 1)
            .replace("6666", "7777"),
        kc.kc_text.replacen(" 150 100", " 151 100", 1),
        kc.kc_text.replacen(" 150 100", " 150 101", 1),
        kc.kc_text.replace("\nPause\n", "\n// Pause\n"),
    ] {
        assert_ne!(changed, kc.kc_text);
        assert_eq!(
            verify_kniterate_kc_roundtrip(&changed, &bundle, &profile)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
    }
}

fn program(ops: Vec<KnitoutOp>) -> KnitoutProgram {
    KnitoutProgram {
        schema: KNITOUT_SCHEMA.into(),
        header: KnitoutHeader {
            machine: "kniterate-7e".into(),
            gauge: "7".into(),
            width: 252,
            position: "Center".into(),
            carriers: vec![CarrierId("1".into()), CarrierId("2".into())],
            extra: BTreeMap::new(),
        },
        ops,
    }
}

#[test]
fn transfers_splits_racking_cams_and_two_carriers_preserve_source_actions() {
    let c1 = vec![CarrierId("1".into())];
    let c2 = vec![CarrierId("2".into())];
    let f = |n| Needle::new(Bed::Front, n);
    let b = |n| Needle::new(Bed::Back, n);
    let p = program(vec![
        KnitoutOp::In {
            carriers: c1.clone(),
        },
        KnitoutOp::Stitch {
            leading: 60,
            trailing: 60,
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(100),
            carriers: c1.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(101),
            carriers: c1.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Minus,
            needle: f(101),
            carriers: c1.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Minus,
            needle: f(100),
            carriers: c1.clone(),
        },
        KnitoutOp::Xfer {
            from: f(100),
            to: b(100),
        },
        KnitoutOp::Rack { quarter_pitches: 4 },
        KnitoutOp::Xfer {
            from: b(100),
            to: f(101),
        },
        KnitoutOp::Rack { quarter_pitches: 0 },
        KnitoutOp::Split {
            dir: CourseDir::Plus,
            from: f(101),
            to: b(101),
            carriers: c1.clone(),
        },
        KnitoutOp::Stitch {
            leading: 70,
            trailing: 70,
        },
        KnitoutOp::Knit {
            dir: CourseDir::Minus,
            needle: f(101),
            carriers: c1.clone(),
        },
        KnitoutOp::Split {
            dir: CourseDir::Minus,
            from: b(101),
            to: f(101),
            carriers: c1.clone(),
        },
        KnitoutOp::In {
            carriers: c2.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(110),
            carriers: c2.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Minus,
            needle: f(110),
            carriers: c2.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Plus,
            needle: f(101),
            carriers: c1.clone(),
        },
        KnitoutOp::Pause {
            note: Some("Secure both tails".into()),
        },
        KnitoutOp::Out { carriers: c1 },
        KnitoutOp::Out { carriers: c2 },
        KnitoutOp::Drop { needle: f(101) },
        KnitoutOp::Drop { needle: f(110) },
    ]);
    let entries = schedule(&p, &MachineProfile::kniterate_7e()).unwrap();
    let kc = render(&entries).unwrap();
    let (report, takedown) =
        check_readback(&kc, &p, &entries, &MachineProfile::kniterate_7e()).unwrap();
    assert!(!takedown.physical_takedown_calibrated);
    assert!(takedown.max_held_advance_units <= takedown.limit_units);
    assert_eq!(report.transfer_count, 2);
    assert_eq!(report.split_count, 2);
    assert_eq!(report.operator_pause_count, 1);
    assert_eq!(report.drop_count, 2);
    assert_eq!(report.max_abs_rack, 1);
    for changed in [
        kc.replace("// Operator: Secure both tails\n", ""),
        kc.replace("Secure both tails", "Cut both tails now"),
    ] {
        let decoded = readback::decode(&changed).unwrap();
        assert!(readback::compare_program(&decoded, &p).is_err());
        assert!(readback::compare_schedule(&decoded, &entries).is_err());
    }
}

#[test]
fn rack_changes_keep_pause_order_and_final_state_without_another_pass() {
    let carrier = vec![CarrierId("1".into())];
    let p = program(vec![
        KnitoutOp::In {
            carriers: carrier.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: Needle::new(Bed::Front, 100),
            carriers: carrier.clone(),
        },
        KnitoutOp::Out { carriers: carrier },
        KnitoutOp::Rack { quarter_pitches: 4 },
        KnitoutOp::Pause {
            note: Some("Inspect aligned beds".into()),
        },
        KnitoutOp::Rack { quarter_pitches: 0 },
        KnitoutOp::Pause {
            note: Some("Remove work".into()),
        },
        KnitoutOp::Rack {
            quarter_pitches: -8,
        },
    ]);
    let profile = MachineProfile::kniterate_7e();
    let entries = schedule(&p, &profile).unwrap();
    let kc = render(&entries).unwrap();
    assert!(kc.ends_with(
        "RACK:1\n// Operator: Inspect aligned beds\nPause\nRACK:0\n// Operator: Remove work\nPause\nRACK:-2\n"
    ));
    let (report, _) = check_readback(&kc, &p, &entries, &profile).unwrap();
    assert_eq!(report.operator_pause_count, 2);
    assert_eq!(report.max_abs_rack, 2);
    assert_eq!(report.final_rack, -2);

    let missing_reset = kc.replace(
        "\nRACK:0\n// Operator: Remove work",
        "\n// Operator: Remove work",
    );
    let moved_reset = kc.replace(
        "RACK:0\n// Operator: Remove work\nPause\n",
        "// Operator: Remove work\nPause\nRACK:0\n",
    );
    let changed_transient = kc.replace(
        "RACK:1\n// Operator: Inspect aligned beds",
        "RACK:2\n// Operator: Inspect aligned beds",
    );
    let missing_final = kc.strip_suffix("RACK:-2\n").unwrap().to_string();
    for changed in [missing_reset, moved_reset, changed_transient, missing_final] {
        assert_ne!(changed, kc);
        let decoded = readback::decode(&changed).unwrap();
        let refusal = readback::compare_program(&decoded, &p).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::VerificationMismatch);
        assert!(refusal.message.contains("rack changes"));
        assert!(readback::compare_schedule(&decoded, &entries).is_err());
    }

    // Repeating the current setting is harmless, including at the end.
    let repeated = format!("{kc}RACK:-2\n");
    check_readback(&repeated, &p, &entries, &profile).unwrap();
}

#[test]
fn independent_reader_observes_rack_changes_after_a_frozen_upstream_program() {
    // Keep the independently sourced fixture untouched. Appended controls exercise
    // the reader without obtaining any command bytes from the candidate renderer.
    let text = format!("{}\nRACK:3\nPause\nRACK:1\n", KEEP.trim_end());
    let report = read_kniterate_kc(&text).unwrap();
    assert_eq!(report.pass_count, 5);
    assert_eq!(report.needle_operation_count, 28);
    assert_eq!(report.operator_pause_count, 1);
    assert_eq!(report.max_abs_rack, 3);
    assert_eq!(report.final_rack, 1);
}

#[test]
fn redundant_rack_settings_do_not_split_passes_or_break_readback_equivalence() {
    let carrier = vec![CarrierId("1".into())];
    let baseline = program(vec![
        KnitoutOp::In {
            carriers: carrier.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: Needle::new(Bed::Front, 100),
            carriers: carrier.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: Needle::new(Bed::Front, 101),
            carriers: carrier.clone(),
        },
        KnitoutOp::Out { carriers: carrier },
    ]);
    let mut redundant = baseline.clone();
    redundant
        .ops
        .insert(2, KnitoutOp::Rack { quarter_pitches: 0 });
    redundant
        .ops
        .insert(0, KnitoutOp::Rack { quarter_pitches: 0 });
    redundant.ops.push(KnitoutOp::Rack { quarter_pitches: 0 });
    let profile = MachineProfile::kniterate_7e();
    let baseline_entries = schedule(&baseline, &profile).unwrap();
    let entries = schedule(&redundant, &profile).unwrap();
    let kc = render(&entries).unwrap();
    assert_eq!(kc, render(&baseline_entries).unwrap());
    check_readback(&kc, &baseline, &baseline_entries, &profile).unwrap();
    check_readback(&kc, &redundant, &entries, &profile).unwrap();
    let repeated = format!(
        "{}RACK:0\n",
        kc.replacen("HOME\nRACK:0\n", "HOME\nRACK:0\nRACK:0\n", 1)
    );
    check_readback(&repeated, &redundant, &entries, &profile).unwrap();
}

#[test]
fn miss_moves_the_carrier_without_moving_its_yarn_attachment() {
    let c1 = vec![CarrierId("1".into())];
    let c2 = vec![CarrierId("2".into())];
    let f = |n| Needle::new(Bed::Front, n);
    let p = program(vec![
        KnitoutOp::In {
            carriers: c1.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(10),
            carriers: c1.clone(),
        },
        KnitoutOp::Miss {
            dir: CourseDir::Plus,
            needle: f(30),
            carriers: c1.clone(),
        },
        KnitoutOp::In {
            carriers: c2.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(20),
            carriers: c2.clone(),
        },
        KnitoutOp::Out {
            carriers: c1.clone(),
        },
        KnitoutOp::Out { carriers: c2 },
    ]);
    let profile = MachineProfile::kniterate_7e();
    let entries = schedule(&p, &profile).unwrap();
    let second_carrier_action = entries.iter().position(|entry| {
        matches!(entry, Entry::Pass(pass) if pass.carrier == 2 && pass.front.contains_key(&20))
    }).unwrap();
    assert!(entries[..second_carrier_action].iter().any(|entry| {
        matches!(entry, Entry::Pass(pass) if pass.carrier == 1
            && pass.dir == CourseDir::Minus && pass.yarn == Some([15, 65])
            && pass.front.is_empty() && pass.back.is_empty())
    }));
    let kc = render(&entries).unwrap();
    check_readback(&kc, &p, &entries, &profile).unwrap();

    let unattached = program(vec![
        KnitoutOp::In {
            carriers: c1.clone(),
        },
        KnitoutOp::Miss {
            dir: CourseDir::Plus,
            needle: f(30),
            carriers: c1.clone(),
        },
        KnitoutOp::Out { carriers: c1 },
    ]);
    assert!(schedule(&unattached, &profile).is_err());
}

#[test]
fn unrepresentable_dials_and_identity_changes_are_not_silently_converted() {
    let profile = MachineProfile::kniterate_7e();
    let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 12, 4, &[6.5]).unwrap();
    let fractional = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
    assert_eq!(
        export_kniterate_kc(&fractional, &profile).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
    let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 12, 4, &[6.0]).unwrap();
    let mut bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
    let mut changed = profile.clone();
    changed.child_float_cap_mm += 1.0;
    assert_eq!(
        export_kniterate_kc(&bundle, &changed).unwrap_err().code,
        RefusalCode::VerificationMismatch
    );
    bundle
        .program
        .ops
        .push(KnitoutOp::Rack { quarter_pitches: 0 });
    assert_eq!(
        export_kniterate_kc(&bundle, &profile).unwrap_err().code,
        RefusalCode::VerificationMismatch
    );
}

#[test]
fn connected_split_panel_exports_and_verifies_exact_kniterate_kcode() {
    use ftx_pattern::knit::{
        GaugeSpec, KnitSwatchQualification, ParametricPanelSpec, WearerAgeClass,
        draft_connected_panel,
    };
    use ftx_pattern::materials::{Evidence, Source};

    let profile = MachineProfile::kniterate_7e();
    let gauge = GaugeSpec {
        wales_per_100mm: 25.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    };
    let spec = ParametricPanelSpec {
        name: "kniterate-connected-split-panel".into(),
        wearer_age_class: WearerAgeClass::Adult,
        hem_width_mm: 80.0,
        chest_width_mm: 112.0,
        length_mm: 160.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 0,
        cam_setting: 4.0,
        yarn_id: "synthetic-yarn".into(),
        carrier_id: CarrierId("1".into()),
        has_hood_or_neck_drawstring: false,
    };
    let doc = draft_connected_panel(&spec, &gauge, &profile).unwrap();
    let qual = KnitSwatchQualification {
        id: "synthetic-split-qual".into(),
        material_sha256: "synthetic-split-material".into(),
        machine_sha256: profile.canonical_sha256().unwrap(),
        yarn_lot_id: "synthetic-yarn".into(),
        was_washed_and_blocked: true,
        wales_per_100mm: 25.0,
        courses_per_100mm: 25.0,
        thickness_mm: 2.0,
        cam_stitch_setting: 4.0,
        wick_dispersion_mm: None,
        shrinkage_axial_pct: Some(0.0),
        yarn_intake_drift_eps: Some(0.0),
        yarn_intake_drift_sigma_eta: Some(0.01),
        evidence: Evidence::Measured,
        source: Source {
            reference: "test:synthetic-split-qual".into(),
            accessed_on: "2026-11-29".into(),
            note: "Synthetic admission fixture only; no physical machine experiment.".into(),
        },
        method: "synthetic test values".into(),
        conditioning: BTreeMap::new(),
        allow_estimates: false,
    };
    let bundle = compile_knit_doc(
        &doc,
        &profile,
        Some(&qual),
        Some("synthetic-split-material"),
        None,
    )
    .unwrap();
    let exported = export_kniterate_kc(&bundle, &profile).unwrap();
    verify_kniterate_kc_roundtrip(&exported.kc_text, &bundle, &profile).unwrap();
    assert!(!exported.verification.hardware_execution_authorized);
    assert!(
        exported.verification.takedown.max_held_advance_units
            <= exported.verification.takedown.limit_units
    );
}

#[test]
fn mid_pass_split_exports_exact_single_course_kniterate_roller_advance() {
    use ftx_pattern::knit::{
        CamStitchSetting, GaugeSpec, KnitDoc, KnitSwatchQualification, LoopKind, ParentRef,
        SplitDestination, StitchNode, WearerAgeClass, YarnRun,
    };
    use ftx_pattern::materials::{Evidence, Source};

    let profile = MachineProfile::kniterate_7e();
    let carrier = CarrierId("1".into());
    let cam = CamStitchSetting {
        setting: 4.0,
        machine_family: profile.id.clone(),
    };
    let stitch = |id, course, wale, kind, parents: &[u32], split_to| StitchNode {
        id,
        course,
        wale,
        bed: Bed::Front,
        kind,
        parents: parents
            .iter()
            .enumerate()
            .map(|(stack_pos, &stitch_id)| ParentRef {
                stitch_id,
                stack_pos: stack_pos as u8,
            })
            .collect(),
        split_to,
        carrier_ids: vec![carrier.clone()],
        yarn_id: "synthetic-yarn".into(),
        cam_stitch_setting: cam.clone(),
        yarn_length_mm: Some(9.0),
    };
    // Course 0 (Plus): CastOn f0, f2, f3.
    // Course 1 (Minus): Knit f3 -> Split f2 (dest f1) -> Knit f0 (one 100-unit roller budget).
    // Course 2 (Plus): Knit f0..f3.
    let doc = KnitDoc {
        schema: ftx_pattern::knit::KNIT_SCHEMA.into(),
        name: "mid-pass-split-roller-budget".into(),
        wearer_age_class: WearerAgeClass::Adult,
        gauge: GaugeSpec {
            wales_per_100mm: 25.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        },
        stitches: vec![
            stitch(0, 0, 0, LoopKind::CastOn, &[], None),
            stitch(1, 0, 2, LoopKind::CastOn, &[], None),
            stitch(2, 0, 3, LoopKind::CastOn, &[], None),
            stitch(3, 1, 3, LoopKind::Knit, &[2], None),
            stitch(
                4,
                1,
                2,
                LoopKind::Increase,
                &[1],
                Some(SplitDestination {
                    bed: Bed::Front,
                    wale: 1,
                }),
            ),
            stitch(5, 1, 0, LoopKind::Knit, &[0], None),
            stitch(6, 2, 0, LoopKind::Knit, &[5], None),
            stitch(7, 2, 1, LoopKind::Knit, &[1], None),
            stitch(8, 2, 2, LoopKind::Knit, &[4], None),
            stitch(9, 2, 3, LoopKind::Knit, &[3], None),
        ],
        passes: Vec::new(),
        yarn_runs: vec![YarnRun {
            run_id: 0,
            carrier_id: carrier,
            yarn_id: "synthetic-yarn".into(),
            start_course: 0,
            end_course: 2,
            total_yarn_length_m: 0.09,
            cut_tail_mm: Some(15.0),
        }],
        short_row_turns: Vec::new(),
        cable_groups: Vec::new(),
        has_hood_or_neck_drawstring: false,
        metadata: BTreeMap::new(),
    };
    let qual = KnitSwatchQualification {
        id: "synthetic-mid-split-qual".into(),
        material_sha256: "synthetic-mid-split-material".into(),
        machine_sha256: profile.canonical_sha256().unwrap(),
        yarn_lot_id: "synthetic-yarn".into(),
        was_washed_and_blocked: true,
        wales_per_100mm: 25.0,
        courses_per_100mm: 25.0,
        thickness_mm: 2.0,
        cam_stitch_setting: 4.0,
        wick_dispersion_mm: None,
        shrinkage_axial_pct: Some(0.0),
        yarn_intake_drift_eps: Some(0.0),
        yarn_intake_drift_sigma_eta: Some(0.01),
        evidence: Evidence::Measured,
        source: Source {
            reference: "test:synthetic-mid-split-qual".into(),
            accessed_on: "2026-11-29".into(),
            note: "Synthetic admission fixture only; no physical machine experiment.".into(),
        },
        method: "synthetic test values".into(),
        conditioning: BTreeMap::new(),
        allow_estimates: false,
    };
    let bundle = compile_knit_doc(
        &doc,
        &profile,
        Some(&qual),
        Some("synthetic-mid-split-material"),
        None,
    )
    .unwrap();
    let exported = export_kniterate_kc(&bundle, &profile).unwrap();
    verify_kniterate_kc_roundtrip(&exported.kc_text, &bundle, &profile).unwrap();
    // 3 source courses -> exactly 300 nominal roller units (Knit f0 after mid-pass Split adds 0).
    assert_eq!(exported.verification.takedown.roller_pass_count, 3);
    assert_eq!(exported.verification.takedown.roller_advance_units, 300);
}

#[test]
fn miss_ops_merge_with_forming_passes_and_do_not_multiply_roller_advance() {
    let c1 = vec![CarrierId("1".into())];
    let f = |n| Needle::new(Bed::Front, n);
    let p = program(vec![
        KnitoutOp::In {
            carriers: c1.clone(),
        },
        KnitoutOp::Stitch {
            leading: 50,
            trailing: 50,
        },
        // Course 0 (Plus): cast-on f10..=f14
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(10),
            carriers: c1.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(11),
            carriers: c1.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(12),
            carriers: c1.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(13),
            carriers: c1.clone(),
        },
        KnitoutOp::Tuck {
            dir: CourseDir::Plus,
            needle: f(14),
            carriers: c1.clone(),
        },
        // Course 1 (Minus): leading Miss + alternating Knit/Miss -> single Kn-Kn pass (roller 100)
        KnitoutOp::Miss {
            dir: CourseDir::Minus,
            needle: f(14),
            carriers: c1.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Minus,
            needle: f(13),
            carriers: c1.clone(),
        },
        KnitoutOp::Miss {
            dir: CourseDir::Minus,
            needle: f(12),
            carriers: c1.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Minus,
            needle: f(11),
            carriers: c1.clone(),
        },
        KnitoutOp::Miss {
            dir: CourseDir::Minus,
            needle: f(10),
            carriers: c1.clone(),
        },
        // Course 2 (Plus): Knit/Miss/Knit/Miss/Knit -> single Kn-Kn pass (roller 100)
        KnitoutOp::Knit {
            dir: CourseDir::Plus,
            needle: f(10),
            carriers: c1.clone(),
        },
        KnitoutOp::Miss {
            dir: CourseDir::Plus,
            needle: f(11),
            carriers: c1.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Plus,
            needle: f(12),
            carriers: c1.clone(),
        },
        KnitoutOp::Miss {
            dir: CourseDir::Plus,
            needle: f(13),
            carriers: c1.clone(),
        },
        KnitoutOp::Knit {
            dir: CourseDir::Plus,
            needle: f(14),
            carriers: c1.clone(),
        },
        // Standalone Miss after rack bounce must carry 0 roller advance.
        KnitoutOp::Rack { quarter_pitches: 4 },
        KnitoutOp::Rack { quarter_pitches: 0 },
        KnitoutOp::Miss {
            dir: CourseDir::Minus,
            needle: f(10),
            carriers: c1.clone(),
        },
        KnitoutOp::Out { carriers: c1 },
    ]);
    let profile = MachineProfile::kniterate_7e();
    let entries = schedule(&p, &profile).unwrap();
    let kc = render(&entries).unwrap();
    let (report, takedown) = check_readback(&kc, &p, &entries, &profile).unwrap();
    // 3 forming courses (1 Tuck + 2 Knit/Miss) -> exactly 3 forming passes and 300 roller units.
    assert_eq!(takedown.forming_pass_count, 3);
    assert_eq!(takedown.roller_pass_count, 3);
    assert_eq!(takedown.roller_advance_units, 300);
    assert_eq!(report.tuck_count, 5);
    assert_eq!(report.knit_count, 5);
}

#[test]
fn same_rack_transfers_batch_into_single_kniterate_carriage_passes() {
    use ftx_pattern::knit::{
        GaugeSpec, KnitSwatchQualification, ParametricPanelSpec, StitchTexture, TextureZone,
        WearerAgeClass, apply_stitch_texture, draft_shaped_panel,
    };
    use ftx_pattern::materials::{Evidence, Source};

    let profile = MachineProfile::kniterate_7e();
    let gauge = GaugeSpec {
        wales_per_100mm: 100.0 / profile.needle_pitch_mm,
        courses_per_100mm: 25.0,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    };
    let spec = ParametricPanelSpec {
        name: "kniterate-batched-garter".into(),
        wearer_age_class: WearerAgeClass::Adult,
        hem_width_mm: 16.0 * profile.needle_pitch_mm,
        chest_width_mm: 16.0 * profile.needle_pitch_mm,
        length_mm: 32.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 0,
        cam_setting: 5.0,
        yarn_id: "synthetic-yarn".into(),
        carrier_id: CarrierId("1".into()),
        has_hood_or_neck_drawstring: false,
    };
    let base = draft_shaped_panel(&spec, &gauge, &profile).unwrap();
    let garter = apply_stitch_texture(
        &base,
        &StitchTexture::Garter,
        &TextureZone {
            preserve_selvedge_wales: 1,
            ..TextureZone::default()
        },
        &profile,
    )
    .unwrap();
    let qual = KnitSwatchQualification {
        id: "synthetic-garter-qual".into(),
        material_sha256: "synthetic-garter-material".into(),
        machine_sha256: profile.canonical_sha256().unwrap(),
        yarn_lot_id: "synthetic-yarn".into(),
        was_washed_and_blocked: true,
        wales_per_100mm: gauge.wales_per_100mm,
        courses_per_100mm: gauge.courses_per_100mm,
        thickness_mm: 2.0,
        cam_stitch_setting: 5.0,
        wick_dispersion_mm: None,
        shrinkage_axial_pct: Some(0.0),
        yarn_intake_drift_eps: Some(0.0),
        yarn_intake_drift_sigma_eta: Some(0.01),
        evidence: Evidence::Measured,
        source: Source {
            reference: "test:synthetic-garter-qual".into(),
            accessed_on: "2026-11-30".into(),
            note: "Synthetic admission fixture only; no physical machine experiment.".into(),
        },
        method: "synthetic test values".into(),
        conditioning: BTreeMap::new(),
        allow_estimates: false,
    };
    let bundle = compile_knit_doc(
        &garter.doc,
        &profile,
        Some(&qual),
        Some("synthetic-garter-material"),
        None,
    )
    .unwrap();
    let exported = export_kniterate_kc(&bundle, &profile).unwrap();
    verify_kniterate_kc_roundtrip(&exported.kc_text, &bundle, &profile).unwrap();
    let entries = schedule(&bundle.program, &profile).unwrap();
    let readback = read_kniterate_kc(&exported.kc_text).unwrap();
    assert!(
        readback.transfer_count >= 80,
        "garter panel must perform many bed transfers"
    );
    let max_transfers_in_one_pass = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Pass(pass) if matches!(pass.kind, Kind::Transfer(_)) => Some(pass.front.len()),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    // All 14 interior wales of each garter course batch into a single physical transfer pass.
    assert_eq!(
        max_transfers_in_one_pass, 14,
        "expected all 14 interior garter wales to batch into one Kniterate transfer pass"
    );
    let multi_transfer_passes = entries
        .iter()
        .filter(|entry| {
            matches!(
                entry,
                Entry::Pass(pass) if matches!(pass.kind, Kind::Transfer(_)) && pass.front.len() == 14
            )
        })
        .count();
    assert!(
        multi_transfer_passes >= 6,
        "expected >= 6 batched 14-needle garter transfer passes, got {multi_transfer_passes}"
    );
    // Also check a bind-off-free garter panel where overall physical passes stay far below transfers.
    let mut swatch = draft_calibration_swatch(&profile, "synthetic-yarn", 16, 8, &[5.0]).unwrap();
    swatch.wearer_age_class = WearerAgeClass::Adult;
    swatch.gauge = gauge;
    let garter_swatch = apply_stitch_texture(
        &swatch,
        &StitchTexture::Garter,
        &TextureZone {
            preserve_selvedge_wales: 1,
            ..TextureZone::default()
        },
        &profile,
    )
    .unwrap();
    let swatch_bundle = compile_knit_doc(
        &garter_swatch.doc,
        &profile,
        Some(&qual),
        Some("synthetic-garter-material"),
        None,
    )
    .unwrap();
    let swatch_kc = export_kniterate_kc(&swatch_bundle, &profile).unwrap();
    verify_kniterate_kc_roundtrip(&swatch_kc.kc_text, &swatch_bundle, &profile).unwrap();
    let swatch_readback = read_kniterate_kc(&swatch_kc.kc_text).unwrap();
    assert!(
        swatch_readback.transfer_count >= 84
            && swatch_readback.pass_count * 3 < swatch_readback.transfer_count,
        "expected batched swatch passes ({}) < transfer_count ({}) / 3",
        swatch_readback.pass_count,
        swatch_readback.transfer_count
    );
}
