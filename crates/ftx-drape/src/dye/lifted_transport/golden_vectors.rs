//! Deterministic golden test vectors and FNV-1a / SHA-256 digest pinning
//! for `fs-transport::kernel`.
//!
//! Provenance: lifted verbatim from `/data/projects/frankensim/crates/fs-transport/src/kernel/golden_vectors.rs`
//! (`FS-K07`, workspace snapshot `2026-11-28`, golden FNV64 `0xf77b_f0a3_2521_f79f`).

use core::ops::ControlFlow;

use super::adjoint::{AdjointSeeds, vjp_transport};
use super::capillary::{CapillaryConfig, EvaporationModel, step_capillary};
use super::solute_sorption::{
    ShrinkageModel, SoluteSorptionConfig, TransportInputs, run_transport,
};
use super::{
    BoundaryFace, BoundaryKind, CarrierCouplingMode, CellSpec, DetMath, FaceSpec, Fnv1a64,
    JunctionArm, JunctionSpec, Sha256, TransportError, TransportNetwork,
};

/// Pinned 64-bit FNV-1a digest of [`compute_golden_digests`].
pub const TRANSPORT_KERNEL_GOLDEN_FNV64: u64 = 0xf77b_f0a3_2521_f79f;

/// Pinned FIPS 180-4 SHA-256 digest of [`compute_golden_digests`].
pub const TRANSPORT_KERNEL_GOLDEN_SHA256: [u8; 32] = [
    0x20, 0x32, 0xa2, 0xe4, 0x0b, 0x1d, 0xfc, 0xb4, 0xc9, 0x35, 0x0a, 0x9a, 0x06, 0x14, 0xe7, 0xf3,
    0xb5, 0xf3, 0x7e, 0xdc, 0x8c, 0xd7, 0x87, 0x10, 0xcd, 0xb1, 0x5e, 0x01, 0x4a, 0x06, 0xc9, 0x27,
];

fn feed_slice(fnv: &mut Fnv1a64, sha: &mut Sha256, data: &[f64]) {
    for &x in data {
        fnv.feed_f64(x);
        sha.feed_f64(x);
    }
}

/// Execute the canonical 4-scenario `fs-transport` kernel golden vector suite
/// using `M: DetMath` and return `(fnv1a_64, sha256)`.
#[allow(clippy::too_many_lines)]
pub fn compute_golden_digests<M: DetMath>() -> Result<(u64, [u8; 32]), TransportError> {
    let mut fnv = Fnv1a64::new();
    let mut sha = Sha256::new();
    sha.update(b"fs-transport.kernel.golden_vectors.v1");
    fnv.update(b"fs-transport.kernel.golden_vectors.v1");

    // Scenario 1: 1D capillary wicking (m=2, Arrhenius) + saturating evaporation.
    let net1 = TransportNetwork::chain_1d(
        16,
        0.04,
        1.0e-6,
        0.65,
        1.0e-4,
        BoundaryKind::DirichletReservoir {
            theta: 0.9,
            species_conc: vec![],
        },
        BoundaryKind::ZeroFluxNeumann,
    )?;
    let cap1 = CapillaryConfig {
        theta_sat: 0.95,
        d0_ref_m2_s: 4.0e-6,
        d0_activation_j_mol: 12_000.0,
        t_ref_k: 298.15,
        brooks_corey_m: 2.0,
        evaporation: EvaporationModel::Saturating {
            k_evap_ref_s_inv: 0.02,
            ea_evap_j_mol: 18_000.0,
            half_sat_frac: 0.1,
        },
        ..CapillaryConfig::default()
    };
    let mut th1 = vec![0.0; 16];
    let temps1 = vec![310.15; 16];
    let rhs1 = vec![0.45; 16];
    let qinj1 = vec![0.0; 16];
    for step_idx in 0..8 {
        let out = step_capillary::<M, _>(
            &net1,
            &cap1,
            step_idx,
            0.25,
            &th1,
            &[],
            &temps1,
            &rhs1,
            &qinj1,
            |_| ControlFlow::Continue(()),
        )?;
        th1 = out.theta_next;
        feed_slice(&mut fnv, &mut sha, &out.face_flux_m3_s);
    }
    feed_slice(&mut fnv, &mut sha, &th1);

    // Scenario 2: 3-branch Y-junction Kirchhoff network (9 cells, 1 junction).
    let cells2 = vec![
        CellSpec {
            length_m: 0.005,
            area_m2: 2.0e-6,
            porosity: 0.7,
        };
        9
    ];
    let faces2 = vec![
        FaceSpec {
            left_cell: 0,
            right_cell: 1,
            area_m2: 2.0e-6,
            distance_m: 0.005,
            adv_velocity_m_s: 0.0,
        },
        FaceSpec {
            left_cell: 1,
            right_cell: 2,
            area_m2: 2.0e-6,
            distance_m: 0.005,
            adv_velocity_m_s: 0.0,
        },
        FaceSpec {
            left_cell: 3,
            right_cell: 4,
            area_m2: 1.0e-6,
            distance_m: 0.005,
            adv_velocity_m_s: 0.0,
        },
        FaceSpec {
            left_cell: 4,
            right_cell: 5,
            area_m2: 1.0e-6,
            distance_m: 0.005,
            adv_velocity_m_s: 0.0,
        },
        FaceSpec {
            left_cell: 6,
            right_cell: 7,
            area_m2: 1.0e-6,
            distance_m: 0.005,
            adv_velocity_m_s: 0.0,
        },
        FaceSpec {
            left_cell: 7,
            right_cell: 8,
            area_m2: 1.0e-6,
            distance_m: 0.005,
            adv_velocity_m_s: 0.0,
        },
    ];
    let boundaries2 = vec![
        BoundaryFace {
            cell: 0,
            area_m2: 2.0e-6,
            half_distance_m: 0.0025,
            adv_velocity_m_s: 0.0,
            kind: BoundaryKind::DirichletReservoir {
                theta: 0.8,
                species_conc: vec![1.0],
            },
        },
        BoundaryFace {
            cell: 5,
            area_m2: 1.0e-6,
            half_distance_m: 0.0025,
            adv_velocity_m_s: 0.0,
            kind: BoundaryKind::ZeroFluxNeumann,
        },
        BoundaryFace {
            cell: 8,
            area_m2: 1.0e-6,
            half_distance_m: 0.0025,
            adv_velocity_m_s: 0.0,
            kind: BoundaryKind::ZeroFluxNeumann,
        },
    ];
    let junctions2 = vec![JunctionSpec {
        porosity: 0.7,
        arms: vec![
            JunctionArm {
                cell: 2,
                area_m2: 2.0e-6,
                half_distance_m: 0.0025,
                adv_velocity_m_s: 0.0,
            },
            JunctionArm {
                cell: 3,
                area_m2: 1.0e-6,
                half_distance_m: 0.0025,
                adv_velocity_m_s: 0.0,
            },
            JunctionArm {
                cell: 6,
                area_m2: 1.0e-6,
                half_distance_m: 0.0025,
                adv_velocity_m_s: 0.0,
            },
        ],
    }];
    let net2 = TransportNetwork {
        cells: cells2,
        faces: faces2,
        boundaries: boundaries2,
        junctions: junctions2,
    };
    let cap2 = CapillaryConfig {
        theta_sat: 1.0,
        d0_ref_m2_s: 2.0e-5,
        brooks_corey_m: 1.5,
        ..CapillaryConfig::default()
    };
    let sol2 = SoluteSorptionConfig {
        n_species: 1,
        rf_retardation: vec![0.8],
        diffusivity_m2_s: vec![1.0e-7],
        k_fix_ref_s_inv: vec![0.15],
        ea_fix_j_mol: vec![0.0],
        t_ref_k: 298.15,
        s_max: 5.0,
        theta_irr: 0.05,
        theta_perc: 0.25,
        eps_theta: 1.0e-12,
        thermal_threshold_k: 273.15,
        ea_dwell_j_mol: 0.0,
        shrinkage: ShrinkageModel::Uniform(0.02),
    };
    let inputs2 = TransportInputs {
        dt_steps_s: vec![0.2; 6],
        theta_base_init: vec![0.1; 9],
        q_base_step: vec![vec![0.0; 9]; 6],
        m_base_init: vec![0.0; 9],
        c_fix_init: vec![0.0; 9],
        u_init: vec![0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        u_step: vec![vec![0.05, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]; 6],
        temperature_step_k: vec![vec![305.15; 9]; 6],
        rh_step: vec![vec![0.5; 9]; 6],
        coupling: CarrierCouplingMode::ConstantVolumeCarrier,
    };
    let out2 = run_transport::<M, _>(&net2, &cap2, &sol2, &inputs2, |_| ControlFlow::Continue(()))?;
    feed_slice(&mut fnv, &mut sha, &out2.theta_final);
    feed_slice(&mut fnv, &mut sha, &out2.m_final);
    feed_slice(&mut fnv, &mut sha, &out2.c_fix_final);

    // Scenarios 3 & 4: 2-species Darcy advection, competitive fixation,
    // PeakSaturationLse shrinkage, and reverse-mode VJP under BOTH carrier modes.
    let net3 = TransportNetwork::chain_1d(
        10,
        0.05,
        1.0e-6,
        0.6,
        0.0,
        BoundaryKind::ZeroFluxNeumann,
        BoundaryKind::ZeroFluxNeumann,
    )?;
    let cap3 = CapillaryConfig {
        theta_sat: 1.0,
        d0_ref_m2_s: 5.0e-6,
        brooks_corey_m: 2.0,
        evaporation: EvaporationModel::Linear {
            k_evap_ref_s_inv: 0.08,
            ea_evap_j_mol: 0.0,
        },
        ..CapillaryConfig::default()
    };
    let sol3 = SoluteSorptionConfig {
        n_species: 2,
        rf_retardation: vec![0.9, 0.45],
        diffusivity_m2_s: vec![1.0e-7, 5.0e-8],
        k_fix_ref_s_inv: vec![0.4, 0.25],
        ea_fix_j_mol: vec![15_000.0, 12_000.0],
        t_ref_k: 298.15,
        s_max: 2.5,
        theta_irr: 0.05,
        theta_perc: 0.30,
        eps_theta: 1.0e-12,
        thermal_threshold_k: 290.0,
        ea_dwell_j_mol: 5_000.0,
        shrinkage: ShrinkageModel::PeakSaturationLse {
            max_shrinkage: 0.08,
            beta: 25.0,
        },
    };
    let mut u_init3 = vec![0.0; 20];
    u_init3[4 * 2] = 0.8;
    u_init3[4 * 2 + 1] = 0.6;
    let mut u_step3_row = vec![0.0; 20];
    u_step3_row[4 * 2] = 0.2;
    u_step3_row[4 * 2 + 1] = 0.15;

    for coupling in [
        CarrierCouplingMode::ConstantVolumeCarrier,
        CarrierCouplingMode::DoseCoupledDropVolume {
            alpha_per_species: vec![0.05, 0.04],
        },
    ] {
        let inputs3 = TransportInputs {
            dt_steps_s: vec![0.25; 5],
            theta_base_init: vec![0.25; 10],
            q_base_step: vec![vec![0.0; 10]; 5],
            m_base_init: vec![0.0; 20],
            c_fix_init: vec![0.0; 20],
            u_init: u_init3.clone(),
            u_step: vec![u_step3_row.clone(); 5],
            temperature_step_k: vec![vec![320.15; 10]; 5],
            rh_step: vec![vec![0.3; 10]; 5],
            coupling,
        };
        let out3 =
            run_transport::<M, _>(&net3, &cap3, &sol3, &inputs3, |_| ControlFlow::Continue(()))?;
        feed_slice(&mut fnv, &mut sha, &out3.theta_final);
        feed_slice(&mut fnv, &mut sha, &out3.m_final);
        feed_slice(&mut fnv, &mut sha, &out3.c_fix_final);
        feed_slice(&mut fnv, &mut sha, &out3.c_dry_fix);
        feed_slice(&mut fnv, &mut sha, &out3.ds_dry_m);
        feed_slice(&mut fnv, &mut sha, &out3.eps_shrink);
        feed_slice(&mut fnv, &mut sha, &out3.thermal_dwell_k_s);
        feed_slice(&mut fnv, &mut sha, &out3.arrhenius_dwell_s);

        let mut seeds = AdjointSeeds::zeros(10, 2);
        for i in 0..10 {
            seeds.adj_theta_final[i] = 0.1 * ((i + 1) as f64);
            seeds.adj_ds_dry[i] = 0.5;
            seeds.adj_c_dry_fix[i * 2] = 1.0 + 0.05 * (i as f64);
            seeds.adj_c_dry_fix[i * 2 + 1] = 0.7 - 0.02 * (i as f64);
        }
        let adj3 = vjp_transport::<M, _>(&net3, &cap3, &sol3, &inputs3, &out3, &seeds, |_| {
            ControlFlow::Continue(())
        })?;
        feed_slice(&mut fnv, &mut sha, &adj3.adj_u_init);
        for row in &adj3.adj_u_step {
            feed_slice(&mut fnv, &mut sha, row);
        }
        feed_slice(&mut fnv, &mut sha, &adj3.adj_theta_base_init);
        for row in &adj3.adj_q_base_step {
            feed_slice(&mut fnv, &mut sha, row);
        }
    }

    Ok((fnv.finish(), sha.finalize()))
}
