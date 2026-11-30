//! Programmed continuous yarn dyeing forward physics, exact discrete adjoints, Sobol-CVaR
//! Bertsekas Two-Metric Projected L-BFGS inverse optimizer, and 5-regime Pareto selector
//! (`FTX-K14`, `FTX-K15`).
//!
//! Strictly enforces linear radiometric CIE XYZ spatial mixing (yarn segments + draped pore
//! grin-through) BEFORE nonlinear CIE `L*a*b*` / `C^infty` smooth CIEDE2000 perceptual loss.

pub mod inverse;
pub mod lifted_immersion;
pub mod lifted_optics;
#[path = "lifted_transport/mod.rs"]
pub mod lifted_transport;
pub mod optics;
pub mod transport;

pub use inverse::{
    DriftParameters, DyeInverseConfig, DyeInverseResult, DyeObjectiveEval, DyeRegimeScore,
    DyeUncertaintyContext, KnitStitchMap, MappedKnitDyeRun, Stage1TransportModel, StitchArcMapping,
    StitchMapBudget, coherent_open_loop_horizons, evaluate_dye_objective_and_grad,
    evaluate_dye_objective_and_grad_with_transport, knit_doc_to_stitch_map,
    optimize_yarn_dye_program, optimize_yarn_dye_program_with_context,
    optimize_yarn_dye_program_with_transport, rank_five_regime_pareto, select_dye_yarn_run,
    stretch_and_pore_from_drape_receipt,
};
pub use lifted_immersion::{
    IMMERSION_INVERSE_GOLDEN_FNV64, IMMERSION_INVERSE_GOLDEN_SHA256,
    compute_ftx_golden_digests as compute_ftx_immersion_golden_digests,
};
pub use lifted_optics::{
    OPTICS_KERNEL_GOLDEN_FNV64, OPTICS_KERNEL_GOLDEN_SHA256,
    compute_ftx_golden_digests as compute_ftx_optics_golden_digests,
};
pub use lifted_transport::{
    FtxDetMath, TRANSPORT_KERNEL_GOLDEN_FNV64, TRANSPORT_KERNEL_GOLDEN_SHA256,
    compute_ftx_golden_digests, run_yarn_porous_transport, vjp_yarn_porous_transport,
};
pub use optics::{
    CieLab, CieXyz, DyeOpticsModel, PrimarySpectralCard, ResolvedDyeOptics, ciede2000_exact,
    ciede2000_sq_smooth, ciede2000_sq_smooth_grad, kubelka_munk_finite_slab, kubelka_munk_r_inf,
    linear_xyz_to_lab, saunderson_correct, srgb_u8_to_xyz_d65, xyz_d65_to_srgb_u8,
};
pub use transport::{
    CapillaryTransportConfig, CapillaryTransportOutput, forward_capillary_transport,
    vjp_capillary_transport,
};
