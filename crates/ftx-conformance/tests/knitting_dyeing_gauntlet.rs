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
}
