//! Conformance tests for `FTX-K14` lifted `fs-transport::kernel` Pure-Kernel Leaf
//! (`ftx_drape::dye::lifted_transport`).

use core::ops::ControlFlow;

use ftx_drape::dye::lifted_transport::adjoint::{AdjointSeeds, vjp_transport};
use ftx_drape::dye::lifted_transport::capillary::{CapillaryConfig, EvaporationModel};
use ftx_drape::dye::lifted_transport::golden_vectors::{
    TRANSPORT_KERNEL_GOLDEN_FNV64, TRANSPORT_KERNEL_GOLDEN_SHA256, compute_golden_digests,
};
use ftx_drape::dye::lifted_transport::solute_sorption::{
    ShrinkageModel, SoluteSorptionConfig, TransportInputs, run_transport,
};
use ftx_drape::dye::lifted_transport::{
    BoundaryKind, CarrierCouplingMode, FtxDetMath, TransportNetwork,
};

#[test]
fn lifted_transport_matches_pinned_frankensim_golden_digests() {
    let (fnv_a, sha_a) = compute_golden_digests::<FtxDetMath>().unwrap();
    let (fnv_b, sha_b) = compute_golden_digests::<FtxDetMath>().unwrap();
    assert_eq!(
        fnv_a, fnv_b,
        "lifted_transport FNV-1a64 digest must be deterministic"
    );
    assert_eq!(
        sha_a, sha_b,
        "lifted_transport SHA-256 digest must be deterministic"
    );
    assert_eq!(
        fnv_a, TRANSPORT_KERNEL_GOLDEN_FNV64,
        "lifted_transport FNV-1a64 drifted from pinned fs-transport golden vector"
    );
    assert_eq!(
        sha_a, TRANSPORT_KERNEL_GOLDEN_SHA256,
        "lifted_transport SHA-256 drifted from pinned fs-transport golden vector"
    );
}

#[test]
fn lifted_transport_conserves_solute_mass_and_vjp_matches_central_fd() {
    let net = TransportNetwork::chain_1d(
        8,
        0.04,
        1.0e-6,
        0.65,
        1.0e-4,
        BoundaryKind::ZeroFluxNeumann,
        BoundaryKind::ZeroFluxNeumann,
    )
    .unwrap();
    let cap = CapillaryConfig {
        theta_sat: 0.95,
        d0_ref_m2_s: 2.0e-6,
        d0_activation_j_mol: 10_000.0,
        t_ref_k: 298.15,
        brooks_corey_m: 2.0,
        evaporation: EvaporationModel::None,
        max_picard_iters: 12,
        max_newton_iters: 12,
        residual_tol: 1e-11,
        temperature_k: 298.15,
    };
    let sol = SoluteSorptionConfig {
        n_species: 2,
        d_mol_m2_s: vec![1.5e-6, 1.0e-6],
        alpha_l_m: 1.0e-3,
        k_langmuir: vec![0.35, 0.20],
        q_max: 2.5,
        k_ads_s_inv: vec![0.40, 0.25],
        k_fix_s_inv: vec![0.30, 0.18],
        fix_activation_j_mol: vec![15_000.0, 18_000.0],
        t_ref_k: 298.15,
        temperature_k: 315.0,
        carrier_mode: CarrierCouplingMode::ConservativeAdvection,
        shrinkage: ShrinkageModel::Linear {
            eps_dry_max: 0.04,
            theta_ref: 0.80,
        },
        species_coupling_r_f: vec![0.85, 0.70],
    };

    let theta_init = vec![0.55; 8];
    let mut c_init = vec![0.0; 16];
    c_init[4] = 1.2;
    c_init[5] = 0.6;
    c_init[6] = 0.8;
    c_init[7] = 1.1;
    let q_init = vec![0.0; 16];
    let s_init = vec![0.0; 16];

    let run = |c0: &[f64]| {
        let inputs = TransportInputs {
            theta_init: &theta_init,
            c_init: c0,
            q_init: &q_init,
            s_init: &s_init,
            dt_s: 0.05,
            n_steps: 4,
            record_checkpoints: true,
        };
        run_transport::<FtxDetMath, _>(&net, &cap, &sol, &inputs, |_| ControlFlow::Continue(()))
            .unwrap()
    };

    let out = run(&c_init);
    // Exact zero-flux solute mass conservation across mobile + adsorbed + fixed compartments.
    let mut m0 = [0.0_f64; 2];
    let mut m1 = [0.0_f64; 2];
    for (ci, cell) in net.cells.iter().enumerate() {
        let vol = cell.pore_volume_m3();
        for k in 0..2 {
            let idx = ci * 2 + k;
            m0[k] += vol * (theta_init[ci] * c_init[idx] + q_init[idx] + s_init[idx]);
            m1[k] += vol * (out.theta[ci] * out.c[idx] + out.q[idx] + out.s_fixed[idx]);
        }
    }
    for k in 0..2 {
        assert!(
            (m0[k] - m1[k]).abs() < 1e-11 * m0[k].max(1e-12),
            "species {k} mass drifted: m0={} m1={}",
            m0[k],
            m1[k]
        );
    }

    // Reverse-mode VJP against central finite differences on fixed dry concentration objective.
    let w_fixed: Vec<f64> = (0..16).map(|i| 0.2 + 0.07 * (i as f64)).collect();
    let seeds = AdjointSeeds {
        d_theta: vec![0.0; 8],
        d_c: vec![0.0; 16],
        d_q: vec![0.0; 16],
        d_s_fixed: w_fixed.clone(),
        d_s_dry_fixed: vec![0.0; 16],
    };
    let adj = vjp_transport::<FtxDetMath, _>(&net, &cap, &sol, &out, &seeds, |_| {
        ControlFlow::Continue(())
    })
    .unwrap();
    let objective = |c0: &[f64]| -> f64 {
        let r = run(c0);
        r.s_fixed.iter().zip(&w_fixed).map(|(a, b)| a * b).sum()
    };
    let h = 1e-6;
    for idx in [4usize, 5, 6, 7] {
        let mut cp = c_init.clone();
        let mut cm = c_init.clone();
        cp[idx] += h;
        cm[idx] -= h;
        let fd = (objective(&cp) - objective(&cm)) / (2.0 * h);
        let analytic = adj.d_c_init[idx];
        assert!(
            (analytic - fd).abs() < 1e-5 * fd.abs().max(1e-6),
            "VJP mismatch at idx={idx}: analytic={analytic} fd={fd}"
        );
    }
}
