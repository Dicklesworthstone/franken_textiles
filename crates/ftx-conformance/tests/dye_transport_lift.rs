//! Conformance tests for `FTX-K14` lifted `fs-transport::kernel` Pure-Kernel Leaf
//! (`ftx_drape::dye::lifted_transport`).

use core::ops::ControlFlow;

use ftx_drape::dye::CapillaryTransportConfig;
use ftx_drape::dye::lifted_transport::adjoint::{AdjointSeeds, vjp_transport};
use ftx_drape::dye::lifted_transport::capillary::CapillaryConfig;
use ftx_drape::dye::lifted_transport::golden_vectors::{
    TRANSPORT_KERNEL_GOLDEN_FNV64, TRANSPORT_KERNEL_GOLDEN_SHA256, compute_golden_digests,
};
use ftx_drape::dye::lifted_transport::solute_sorption::{
    ShrinkageModel, SoluteSorptionConfig, TransportInputs, run_transport,
};
use ftx_drape::dye::lifted_transport::{
    BoundaryKind, CarrierCouplingMode, FtxDetMath, TransportNetwork, compute_ftx_golden_digests,
    run_yarn_porous_transport, vjp_yarn_porous_transport,
};

#[test]
fn lifted_transport_matches_pinned_frankensim_golden_digests() {
    let (fnv_a, sha_a) = compute_golden_digests::<FtxDetMath>().unwrap();
    let (fnv_b, sha_b) = compute_ftx_golden_digests().unwrap();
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
    let n_cells = 8usize;
    let n_sp = 2usize;
    let net = TransportNetwork::chain_1d(
        n_cells,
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
        ..CapillaryConfig::default()
    };
    let sol = SoluteSorptionConfig {
        n_species: n_sp,
        rf_retardation: vec![0.85, 0.70],
        diffusivity_m2_s: vec![1.5e-6, 1.0e-6],
        k_fix_ref_s_inv: vec![0.30, 0.18],
        ea_fix_j_mol: vec![0.0, 0.0],
        t_ref_k: 298.15,
        s_max: 1.0e6,
        theta_irr: 0.05,
        theta_perc: 0.25,
        eps_theta: 1.0e-12,
        thermal_threshold_k: 293.15,
        ea_dwell_j_mol: 0.0,
        shrinkage: ShrinkageModel::Uniform(0.04),
    };

    let mut u_init = vec![0.0; n_cells * n_sp];
    u_init[4] = 1.2;
    u_init[5] = 0.6;
    u_init[6] = 0.8;
    u_init[7] = 1.1;

    let make_inputs = |u0: &[f64]| TransportInputs {
        dt_steps_s: vec![0.25; 4],
        theta_base_init: vec![0.55; n_cells],
        q_base_step: vec![vec![0.0; n_cells]; 4],
        m_base_init: vec![0.0; n_cells * n_sp],
        c_fix_init: vec![0.0; n_cells * n_sp],
        u_init: u0.to_vec(),
        u_step: vec![vec![0.0; n_cells * n_sp]; 4],
        temperature_step_k: vec![vec![305.0; n_cells]; 4],
        rh_step: vec![vec![0.50; n_cells]; 4],
        coupling: CarrierCouplingMode::ConstantVolumeCarrier,
    };

    let inputs = make_inputs(&u_init);
    let out =
        run_transport::<FtxDetMath, _>(&net, &cap, &sol, &inputs, |_| ControlFlow::Continue(()))
            .unwrap();

    // Exact zero-flux solute mass conservation across mobile + fixed compartments.
    for k in 0..n_sp {
        let m_in: f64 = (0..n_cells).map(|ci| u_init[ci * n_sp + k]).sum();
        let m_out: f64 = (0..n_cells)
            .map(|ci| out.m_final[ci * n_sp + k] + out.c_fix_final[ci * n_sp + k])
            .sum();
        assert!(
            (m_in - m_out).abs() < 1e-11 * m_in.max(1e-12),
            "species {k} mass drifted: m_in={m_in} m_out={m_out}"
        );
    }

    // Reverse-mode VJP against central finite differences on dry fixed concentration objective.
    let w_dry: Vec<f64> = (0..n_cells * n_sp)
        .map(|i| 0.2 + 0.07 * (i as f64))
        .collect();
    let mut seeds = AdjointSeeds::zeros(n_cells, n_sp);
    seeds.adj_c_dry_fix = w_dry.clone();
    let adj = vjp_transport::<FtxDetMath, _>(&net, &cap, &sol, &inputs, &out, &seeds, |_| {
        ControlFlow::Continue(())
    })
    .unwrap();
    let objective = |u0: &[f64]| -> f64 {
        let inp = make_inputs(u0);
        let r =
            run_transport::<FtxDetMath, _>(&net, &cap, &sol, &inp, |_| ControlFlow::Continue(()))
                .unwrap();
        r.c_dry_fix.iter().zip(&w_dry).map(|(a, b)| a * b).sum()
    };
    let h = 1e-6;
    for idx in [4usize, 5, 6, 7] {
        let mut up = u_init.clone();
        let mut um = u_init.clone();
        up[idx] += h;
        um[idx] -= h;
        let fd = (objective(&up) - objective(&um)) / (2.0 * h);
        let analytic = adj.adj_u_init[idx];
        assert!(
            (analytic - fd).abs() < 1e-6 * fd.abs().max(1e-6),
            "VJP mismatch at idx={idx}: analytic={analytic} fd={fd}"
        );
    }

    // High-level yarn adapter round-trip check.
    let yarn_cfg = CapillaryTransportConfig {
        ds_m: 0.005,
        sigma_wick_m: 0.004,
        rf_retardations: vec![0.85, 0.70],
        fixation_efficiency: vec![0.90, 0.80],
        shrinkage_axial_frac: 0.04,
    };
    let yarn_out = run_yarn_porous_transport(&u_init, n_cells, &yarn_cfg, 4, 1.5).unwrap();
    let yarn_adj =
        vjp_yarn_porous_transport(&u_init, &w_dry, n_cells, &yarn_cfg, 4, 1.5, &yarn_out).unwrap();
    assert_eq!(yarn_adj.len(), u_init.len());
    assert!(yarn_adj.iter().all(|v| v.is_finite()));
}
