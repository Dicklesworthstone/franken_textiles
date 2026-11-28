#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)]

//! Pure-Kernel Leaf lifted from `/data/projects/frankensim/crates/fs-transport/src/kernel/` (`FS-K07` / `FTX-K14`).
//!
//! Provenance:
//! - Source files: `/data/projects/frankensim/crates/fs-transport/src/kernel/{mod.rs,capillary.rs,solute_sorption.rs,adjoint.rs,golden_vectors.rs}`
//! - Upstream bead: `FS-K07` (`/data/projects/frankensim` workspace snapshot `2026-11-28`; note
//!   `/data/projects/frankensim` has no `.git` directory, post-`frankensim-source-manifest.json`
//!   `source_root` `f6c2ec6714e374fa3253654042d5ce3aed56e19dffc166f7e212617b226751b3`)
//! - Pinned golden digests:
//!   - `TRANSPORT_KERNEL_GOLDEN_FNV64 = 0xf77b_f0a3_2521_f79f`
//!   - `TRANSPORT_KERNEL_GOLDEN_SHA256 = 2032a2e40b1dfcb4c9350a9a0614e7f3b5f37edc8cd78710cdb15e014a06c927`
//! - Local adaptations:
//!   - Added [`FtxDetMath`] binding [`DetMath`] to `ftx_core::det::{sqrt, ln, exp, expm1, pow}`
//!     (zero platform libm, bit-identical across native & `wasm32`).
//!   - Added [`compute_ftx_golden_digests`] convenience entry point and golden-digest verification tests.
//!   - Added [`run_yarn_porous_transport`] / [`vjp_yarn_porous_transport`] adapters mapping
//!     [`super::transport::CapillaryTransportConfig`] onto the lifted Brooks–Corey porous capillary,
//!     multi-species Darcy advection-diffusion, competitive sorption, and drying shrinkage solver.
//!
//! Invariants of this leaf module:
//! - `#![forbid(unsafe_code)]`
//! - Zero cross-crate FrankenSim imports (`fs_*`)
//! - All transcendentals routed via [`DetMath`] path syntax (`M::exp`, `M::ln`,
//!   `M::expm1`, `M::pow`, `M::sqrt`)
//! - Zero `.mul_add` and zero `.powi(n)` with `|n| > 3`
//! - Zero `HashMap` / `HashSet` iteration
//! - Strict SI units (`m`, `s`, `K`, `J/mol`, `mol/m^3`, dimensionless fractions)

pub mod adjoint;
pub mod capillary;
pub mod golden_vectors;
pub mod solute_sorption;

use core::fmt;
use core::ops::ControlFlow;

use ftx_core::{Refusal, RefusalCode};

use super::transport::CapillaryTransportConfig;
pub use adjoint::{AdjointSeeds, TransportAdjoint, vjp_transport};
pub use capillary::{CapillaryConfig, CapillaryStepResult, EvaporationModel, step_capillary};
pub use golden_vectors::{
    TRANSPORT_KERNEL_GOLDEN_FNV64, TRANSPORT_KERNEL_GOLDEN_SHA256, compute_golden_digests,
};
pub use solute_sorption::{
    ShrinkageModel, SoluteSorptionConfig, TransportCheckpoints, TransportInputs, TransportOutput,
    run_transport,
};

/// Universal molar gas constant in SI (`J / (mol * K)`).
pub const GAS_CONSTANT_J_MOL_K: f64 = 8.314_462_618_153_24;

/// Deterministic elementary-function interface decoupling pure kernel math
/// from platform `libm`.
///
/// Associated-function path syntax (`M::exp(x)`) ensures static dispatch and
/// zero platform `libm` method calls inside `src/kernel/`.
pub trait DetMath {
    /// Deterministic IEEE-754 square root.
    fn sqrt(x: f64) -> f64;
    /// Deterministic natural logarithm.
    fn ln(x: f64) -> f64;
    /// Deterministic exponential `e^x`.
    fn exp(x: f64) -> f64;
    /// Deterministic `e^x - 1` accurate near zero.
    fn expm1(x: f64) -> f64;
    /// Deterministic power `x^y`.
    fn pow(x: f64, y: f64) -> f64;
}

/// Canonical [`DetMath`] binding backed by `ftx_core::det` (`FTX-K14`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FtxDetMath;

impl DetMath for FtxDetMath {
    #[inline]
    fn sqrt(x: f64) -> f64 {
        ftx_core::det::sqrt(x)
    }

    #[inline]
    fn ln(x: f64) -> f64 {
        ftx_core::det::ln(x)
    }

    #[inline]
    fn exp(x: f64) -> f64 {
        ftx_core::det::exp(x)
    }

    #[inline]
    fn expm1(x: f64) -> f64 {
        ftx_core::det::expm1(x)
    }

    #[inline]
    fn pow(x: f64, y: f64) -> f64 {
        ftx_core::det::pow(x, y)
    }
}

/// Executes the pinned 4-scenario `fs-transport::kernel` golden vector suite using [`FtxDetMath`].
///
/// # Errors
/// Propagates [`TransportError`] if any golden scenario fails internally.
pub fn compute_ftx_golden_digests() -> Result<(u64, [u8; 32]), TransportError> {
    compute_golden_digests::<FtxDetMath>()
}

/// Maps a [`TransportError`] into a structured FrankenTextiles [`Refusal`].
#[must_use]
pub fn transport_error_to_refusal(err: TransportError) -> Refusal {
    match err {
        TransportError::NonFiniteInput { context } => Refusal::new(
            RefusalCode::NonFinite,
            format!("lifted transport kernel non-finite input in {context}"),
        ),
        TransportError::InvalidParameter { detail } => Refusal::new(
            RefusalCode::OutOfRange,
            format!("lifted transport kernel invalid parameter: {detail}"),
        ),
        TransportError::InvalidTopology { detail } => Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!("lifted transport kernel invalid topology: {detail}"),
        ),
        TransportError::DimensionMismatch { expected, got } => Refusal::new(
            RefusalCode::InvalidDocument,
            format!("lifted transport kernel dimension mismatch: expected {expected}, got {got}"),
        ),
        TransportError::Oversaturated {
            cell,
            theta,
            theta_sat,
        } => Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "lifted transport cell {cell} oversaturated (theta={theta:.4} > theta_sat={theta_sat:.4})"
            ),
        ),
        TransportError::NonlinearDidNotConverge { step, residual } => Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "lifted transport capillary solver did not converge at step {step} (residual={residual:.3e})"
            ),
        ),
        TransportError::LinearSolveSingular { index } => Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!("lifted transport singular linear system at pivot {index}"),
        ),
        TransportError::MissingCheckpoint => Refusal::new(
            RefusalCode::InvalidDocument,
            "lifted transport reverse-mode adjoint invoked with missing or mismatched checkpoints",
        ),
        TransportError::Cancelled => Refusal::new(
            RefusalCode::InvalidDocument,
            "lifted transport execution cancelled",
        ),
        TransportError::BudgetExceeded { detail } => Refusal::new(
            RefusalCode::OutOfRange,
            format!("lifted transport execution budget exceeded: {detail}"),
        ),
    }
}

/// Builds a uniform 1D porous yarn network and coupled capillary/sorption/shrinkage configuration
/// from [`CapillaryTransportConfig`] (`FTX-K14`).
///
/// The effective molecular diffusivity per primary matches the calibrated wicking dispersion
/// variance `D_k = (sigma_wick * R_{f,k})^2 / (2 * t_total)` over `n_steps` implicit steps with
/// uniform shrinkage `cfg.shrinkage_axial_frac`.
///
/// # Errors
/// [`RefusalCode::OutOfRange`], [`RefusalCode::NonFinite`], or [`RefusalCode::InvalidDocument`].
pub fn build_yarn_porous_problem(
    doses: &[f64],
    n_cells: usize,
    cfg: &CapillaryTransportConfig,
    n_steps: usize,
    total_time_s: f64,
) -> Result<
    (
        TransportNetwork,
        CapillaryConfig,
        SoluteSorptionConfig,
        TransportInputs,
    ),
    Refusal,
> {
    cfg.validate()?;
    Refusal::finite("total_time_s", total_time_s)?;
    if n_cells == 0 || n_steps == 0 || total_time_s <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "porous yarn transport requires n_cells >= 1, n_steps >= 1, and total_time_s > 0",
        ));
    }
    let n_sp = cfg.rf_retardations.len();
    if doses.len() != n_cells * n_sp {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "expected {} dose entries, got {}",
                n_cells * n_sp,
                doses.len()
            ),
        ));
    }
    for (idx, &u) in doses.iter().enumerate() {
        Refusal::finite("dose", u)?;
        if u < 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("dye dose[{idx}] = {u} cannot be negative"),
            ));
        }
    }

    let total_length_m = cfg.ds_m * (n_cells as f64);
    let network = TransportNetwork::chain_1d(
        n_cells,
        total_length_m,
        1.0e-6,
        0.65,
        0.0,
        BoundaryKind::ZeroFluxNeumann,
        BoundaryKind::ZeroFluxNeumann,
    )
    .map_err(transport_error_to_refusal)?;

    let cap_cfg = CapillaryConfig {
        theta_sat: 1.0,
        d0_ref_m2_s: 0.0,
        evaporation: EvaporationModel::None,
        ..CapillaryConfig::default()
    };
    let mut diffusivity_m2_s = Vec::with_capacity(n_sp);
    let mut k_fix_ref_s_inv = Vec::with_capacity(n_sp);
    for p in 0..n_sp {
        let sigma_p = cfg.sigma_wick_m * cfg.rf_retardations[p];
        diffusivity_m2_s.push((sigma_p * sigma_p) / (2.0 * total_time_s));
        // Convert per-primary fixation uptake fraction eta_fix in (0, 1] into effective first-order rate:
        // 1 - exp(-k * t) = eta_fix => k = -ln(1 - min(eta_fix, 0.999999)) / t_total
        let eta = cfg.fixation_efficiency[p].min(0.999_999);
        k_fix_ref_s_inv.push(-ftx_core::det::ln(1.0 - eta) / total_time_s);
    }
    /// Fixed dilute sorbent capacity (`mol/m^3_bulk`) independent of `doses`, so
    /// `vjp_yarn_porous_transport` matches finite differences cleanly at every dose level.
    const DILUTE_SORBENT_CAPACITY: f64 = 1.0e6;
    let sol_cfg = SoluteSorptionConfig {
        n_species: n_sp,
        rf_retardation: cfg.rf_retardations.clone(),
        diffusivity_m2_s,
        k_fix_ref_s_inv,
        ea_fix_j_mol: vec![0.0; n_sp],
        t_ref_k: 298.15,
        s_max: DILUTE_SORBENT_CAPACITY,
        theta_irr: 0.05,
        theta_perc: 0.25,
        eps_theta: 1.0e-12,
        thermal_threshold_k: 293.15,
        ea_dwell_j_mol: 0.0,
        shrinkage: ShrinkageModel::Uniform(cfg.shrinkage_axial_frac),
    };
    let dt_s = total_time_s / (n_steps as f64);
    let inputs = TransportInputs {
        dt_steps_s: vec![dt_s; n_steps],
        theta_base_init: vec![0.5; n_cells],
        q_base_step: vec![vec![0.0; n_cells]; n_steps],
        m_base_init: vec![0.0; n_cells * n_sp],
        c_fix_init: vec![0.0; n_cells * n_sp],
        u_init: doses.to_vec(),
        u_step: vec![vec![0.0; n_cells * n_sp]; n_steps],
        temperature_step_k: vec![vec![298.15; n_cells]; n_steps],
        rh_step: vec![vec![0.5; n_cells]; n_steps],
        coupling: CarrierCouplingMode::ConstantVolumeCarrier,
    };
    Ok((network, cap_cfg, sol_cfg, inputs))
}

/// Runs the lifted `fs-transport::kernel` coupled porous capillary + competitive fixation +
/// shrinkage forward solver for a 1D yarn dose schedule (`FTX-K14`).
///
/// # Errors
/// Maps any [`TransportError`] or config validation failure into [`Refusal`].
pub fn run_yarn_porous_transport(
    doses: &[f64],
    n_cells: usize,
    cfg: &CapillaryTransportConfig,
    n_steps: usize,
    total_time_s: f64,
) -> Result<TransportOutput, Refusal> {
    let (net, cap_cfg, sol_cfg, inputs) =
        build_yarn_porous_problem(doses, n_cells, cfg, n_steps, total_time_s)?;
    run_transport::<FtxDetMath, _>(&net, &cap_cfg, &sol_cfg, &inputs, |_| {
        ControlFlow::Continue(())
    })
    .map_err(transport_error_to_refusal)
}

/// Computes exact discrete reverse-mode VJP `dL/d(doses)` through the lifted `fs-transport::kernel`
/// with respect to `c_dry_fix` cotangents (`FTX-K14`).
///
/// # Errors
/// Maps any [`TransportError`] or dimension mismatch into [`Refusal`].
pub fn vjp_yarn_porous_transport(
    doses: &[f64],
    adj_c_dry_fix: &[f64],
    n_cells: usize,
    cfg: &CapillaryTransportConfig,
    n_steps: usize,
    total_time_s: f64,
    forward_out: &TransportOutput,
) -> Result<Vec<f64>, Refusal> {
    let (net, cap_cfg, sol_cfg, inputs) =
        build_yarn_porous_problem(doses, n_cells, cfg, n_steps, total_time_s)?;
    let n_sp = cfg.rf_retardations.len();
    if adj_c_dry_fix.len() != n_cells * n_sp {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "expected {} adjoint c_dry_fix entries, got {}",
                n_cells * n_sp,
                adj_c_dry_fix.len()
            ),
        ));
    }
    let mut seeds = AdjointSeeds::zeros(n_cells, n_sp);
    seeds.adj_c_dry_fix = adj_c_dry_fix.to_vec();
    let adj = vjp_transport::<FtxDetMath, _>(
        &net,
        &cap_cfg,
        &sol_cfg,
        &inputs,
        forward_out,
        &seeds,
        |_| ControlFlow::Continue(()),
    )
    .map_err(transport_error_to_refusal)?;
    Ok(adj.adj_u_init)
}

/// Typed fail-closed errors returned by the `fs-transport` Pure-Kernel Leaf
/// and outer L3 facade.
#[derive(Clone, Debug, PartialEq)]
pub enum TransportError {
    /// A required input scalar or array contained `NaN` or `±Inf`.
    NonFiniteInput {
        /// Context naming the offending field or operation.
        context: &'static str,
    },
    /// A numeric parameter violated its physical domain constraint.
    InvalidParameter {
        /// Explanation of the violated constraint.
        detail: &'static str,
    },
    /// Porous network topology or boundary specification is invalid.
    InvalidTopology {
        /// Explanation of the topology error.
        detail: &'static str,
    },
    /// Array length did not match the expected cell, species, or step count.
    DimensionMismatch {
        /// Expected length.
        expected: usize,
        /// Actual length.
        got: usize,
    },
    /// Implicit liquid saturation exceeded `theta_sat * (1 + 1e-9)`.
    /// Refuses fail-closed rather than clamping silently.
    Oversaturated {
        /// Cell index where oversaturation occurred.
        cell: usize,
        /// Computed saturation.
        theta: f64,
        /// Configured saturation limit.
        theta_sat: f64,
    },
    /// Nonlinear capillary solver did not reach `residual_tol` within the
    /// configured Picard + Newton iteration budget.
    NonlinearDidNotConverge {
        /// Time step index.
        step: usize,
        /// Final infinity-norm residual.
        residual: f64,
    },
    /// Linear solver encountered a zero or near-zero pivot.
    LinearSolveSingular {
        /// Row/column index of the singular pivot.
        index: usize,
    },
    /// Reverse-mode adjoint invoked without matching forward checkpoints.
    MissingCheckpoint,
    /// Execution was cancelled via caller cancellation callback or `fs_exec::Cx`.
    Cancelled,
    /// Execution exceeded an admitted `fs_exec::AdmittedBudget` quota.
    BudgetExceeded {
        /// Reason reported by budget accounting.
        detail: &'static str,
    },
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput { context } => write!(f, "non-finite input in {context}"),
            Self::InvalidParameter { detail } => write!(f, "invalid parameter: {detail}"),
            Self::InvalidTopology { detail } => write!(f, "invalid topology: {detail}"),
            Self::DimensionMismatch { expected, got } => {
                write!(f, "dimension mismatch: expected {expected}, got {got}")
            }
            Self::Oversaturated {
                cell,
                theta,
                theta_sat,
            } => write!(
                f,
                "cell {cell} oversaturated: theta={theta:.6e} > theta_sat={theta_sat:.6e}"
            ),
            Self::NonlinearDidNotConverge { step, residual } => {
                write!(
                    f,
                    "nonlinear capillary solve did not converge at step {step} (residual={residual:.3e})"
                )
            }
            Self::LinearSolveSingular { index } => {
                write!(f, "singular linear system at index {index}")
            }
            Self::MissingCheckpoint => write!(f, "missing or mismatched forward checkpoint data"),
            Self::Cancelled => write!(f, "transport execution cancelled"),
            Self::BudgetExceeded { detail } => write!(f, "execution budget exceeded: {detail}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Coupling mode between solute dose control `u` and carrier liquid volume.
#[derive(Clone, Debug, PartialEq)]
pub enum CarrierCouplingMode {
    /// Carrier liquid saturation `theta` is fixed independently of solute dose
    /// (`d(theta)/d(u) == 0`).
    ConstantVolumeCarrier,
    /// Solute dosing adds carrier liquid volume proportional to `alpha_k`:
    /// `theta_0 = theta_base_0 + (1/phi) * sum_k alpha_k * u_init_k` and
    /// `q_inj = q_base + (1/phi) * sum_k alpha_k * u_step_k`.
    DoseCoupledDropVolume {
        /// Carrier volume added per unit bulk solute dose (`m^3_liq / mol`),
        /// one non-negative entry per species.
        alpha_per_species: Vec<f64>,
    },
}

/// Finite-volume porous cell geometry and porosity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellSpec {
    /// Cell length along the 1D branch (`m`), strictly positive.
    pub length_m: f64,
    /// Cross-sectional area (`m^2`), strictly positive.
    pub area_m2: f64,
    /// Porosity fraction `phi in (0, 1]`.
    pub porosity: f64,
}

impl CellSpec {
    /// Bulk cell volume `area_m2 * length_m` (`m^3`).
    #[must_use]
    pub fn bulk_volume_m3(&self) -> f64 {
        self.area_m2 * self.length_m
    }

    /// Pore volume `porosity * area_m2 * length_m` (`m^3`).
    #[must_use]
    pub fn pore_volume_m3(&self) -> f64 {
        self.porosity * self.area_m2 * self.length_m
    }
}

/// Internal finite-volume face connecting `left_cell` and `right_cell`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceSpec {
    /// Left cell index (`0..n_cells`).
    pub left_cell: usize,
    /// Right cell index (`0..n_cells`, distinct from `left_cell`).
    pub right_cell: usize,
    /// Face cross-sectional area (`m^2`), strictly positive.
    pub area_m2: f64,
    /// Center-to-center distance (`m`), strictly positive.
    pub distance_m: f64,
    /// External bulk Darcy advection velocity (`m/s`), positive `left -> right`.
    pub adv_velocity_m_s: f64,
}

/// Boundary condition type at a terminal face of the porous network.
#[derive(Clone, Debug, PartialEq)]
pub enum BoundaryKind {
    /// Zero liquid and zero solute total flux.
    ZeroFluxNeumann,
    /// Fixed reservoir saturation `theta` and species concentrations `c_k`.
    DirichletReservoir {
        /// Reservoir liquid saturation `theta in [0, theta_sat]`.
        theta: f64,
        /// Reservoir solute concentrations (`mol/m^3_liq`), length `n_species`.
        species_conc: Vec<f64>,
    },
}

/// External boundary face attached to a single cell.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundaryFace {
    /// Interior cell index (`0..n_cells`).
    pub cell: usize,
    /// Boundary face area (`m^2`), strictly positive.
    pub area_m2: f64,
    /// Distance from cell center to boundary face (`m`), strictly positive.
    pub half_distance_m: f64,
    /// External advection velocity directed **from boundary into `cell`** (`m/s`).
    /// Ignored when `kind` is [`BoundaryKind::ZeroFluxNeumann`].
    pub adv_velocity_m_s: f64,
    /// Boundary condition specification.
    pub kind: BoundaryKind,
}

/// Arm connecting an interior cell to a Kirchhoff network junction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JunctionArm {
    /// Connected interior cell index (`0..n_cells`).
    pub cell: usize,
    /// Arm cross-sectional area (`m^2`), strictly positive.
    pub area_m2: f64,
    /// Distance from cell center to the junction node (`m`), strictly positive.
    pub half_distance_m: f64,
    /// External advection velocity directed **from `cell` to junction** (`m/s`).
    pub adv_velocity_m_s: f64,
}

/// Multi-branch Kirchhoff junction enforcing zero net liquid and solute flux.
#[derive(Clone, Debug, PartialEq)]
pub struct JunctionSpec {
    /// Incident arms (`>= 2`).
    pub arms: Vec<JunctionArm>,
    /// Effective junction porosity `phi_v in (0, 1]`.
    pub porosity: f64,
}

/// Complete 1D or branching porous network topology.
#[derive(Clone, Debug, PartialEq)]
pub struct TransportNetwork {
    /// Porous finite-volume cells.
    pub cells: Vec<CellSpec>,
    /// Internal faces connecting pairs of cells.
    pub faces: Vec<FaceSpec>,
    /// Terminal boundary faces.
    pub boundaries: Vec<BoundaryFace>,
    /// Kirchhoff junctions connecting `>= 2` cells.
    pub junctions: Vec<JunctionSpec>,
}

impl TransportNetwork {
    /// Construct a uniform 1D porous chain of `n_cells` elements over total
    /// length `total_length_m`.
    ///
    /// # Errors
    /// Returns [`TransportError`] on invalid topology or non-finite parameters.
    pub fn chain_1d(
        n_cells: usize,
        total_length_m: f64,
        area_m2: f64,
        porosity: f64,
        adv_velocity_m_s: f64,
        left_bc: BoundaryKind,
        right_bc: BoundaryKind,
    ) -> Result<Self, TransportError> {
        if n_cells == 0 {
            return Err(TransportError::InvalidTopology {
                detail: "chain_1d requires n_cells >= 1",
            });
        }
        if !total_length_m.is_finite() || total_length_m <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "total_length_m must be finite and > 0",
            });
        }
        if !area_m2.is_finite() || area_m2 <= 0.0 {
            return Err(TransportError::InvalidParameter {
                detail: "area_m2 must be finite and > 0",
            });
        }
        if !porosity.is_finite() || porosity <= 0.0 || porosity > 1.0 {
            return Err(TransportError::InvalidParameter {
                detail: "porosity must be in (0, 1]",
            });
        }
        if !adv_velocity_m_s.is_finite() {
            return Err(TransportError::NonFiniteInput {
                context: "adv_velocity_m_s",
            });
        }
        let dx = total_length_m / (n_cells as f64);
        let cells = vec![
            CellSpec {
                length_m: dx,
                area_m2,
                porosity,
            };
            n_cells
        ];
        let mut faces = Vec::with_capacity(n_cells.saturating_sub(1));
        for i in 0..n_cells.saturating_sub(1) {
            faces.push(FaceSpec {
                left_cell: i,
                right_cell: i + 1,
                area_m2,
                distance_m: dx,
                adv_velocity_m_s,
            });
        }
        let boundaries = vec![
            BoundaryFace {
                cell: 0,
                area_m2,
                half_distance_m: 0.5 * dx,
                adv_velocity_m_s,
                kind: left_bc,
            },
            BoundaryFace {
                cell: n_cells - 1,
                area_m2,
                half_distance_m: 0.5 * dx,
                adv_velocity_m_s: -adv_velocity_m_s,
                kind: right_bc,
            },
        ];
        let net = Self {
            cells,
            faces,
            boundaries,
            junctions: Vec::new(),
        };
        net.validate()?;
        Ok(net)
    }

    /// Validate all cell, face, boundary, and junction invariants.
    ///
    /// # Errors
    /// Returns [`TransportError`] on out-of-range indices or invalid parameters.
    #[allow(clippy::too_many_lines)]
    pub fn validate(&self) -> Result<(), TransportError> {
        let n = self.cells.len();
        if n == 0 {
            return Err(TransportError::InvalidTopology {
                detail: "network must have at least 1 cell",
            });
        }
        for c in &self.cells {
            if !c.length_m.is_finite() || !c.area_m2.is_finite() || !c.porosity.is_finite() {
                return Err(TransportError::NonFiniteInput {
                    context: "cell specification",
                });
            }
            if c.length_m <= 0.0 || c.area_m2 <= 0.0 || c.porosity <= 0.0 || c.porosity > 1.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "cell length_m > 0, area_m2 > 0, porosity in (0, 1]",
                });
            }
        }
        for f in &self.faces {
            if f.left_cell >= n || f.right_cell >= n || f.left_cell == f.right_cell {
                return Err(TransportError::InvalidTopology {
                    detail: "face cell index out of range or self-loop",
                });
            }
            if !f.area_m2.is_finite()
                || !f.distance_m.is_finite()
                || !f.adv_velocity_m_s.is_finite()
            {
                return Err(TransportError::NonFiniteInput {
                    context: "face specification",
                });
            }
            if f.area_m2 <= 0.0 || f.distance_m <= 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "face area_m2 and distance_m must be > 0",
                });
            }
        }
        for b in &self.boundaries {
            if b.cell >= n {
                return Err(TransportError::InvalidTopology {
                    detail: "boundary cell index out of range",
                });
            }
            if !b.area_m2.is_finite()
                || !b.half_distance_m.is_finite()
                || !b.adv_velocity_m_s.is_finite()
            {
                return Err(TransportError::NonFiniteInput {
                    context: "boundary specification",
                });
            }
            if b.area_m2 <= 0.0 || b.half_distance_m <= 0.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "boundary area_m2 and half_distance_m must be > 0",
                });
            }
            if let BoundaryKind::DirichletReservoir {
                theta,
                species_conc,
            } = &b.kind
            {
                if !theta.is_finite() || *theta < 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "Dirichlet boundary theta must be finite and >= 0",
                    });
                }
                for &c in species_conc {
                    if !c.is_finite() || c < 0.0 {
                        return Err(TransportError::InvalidParameter {
                            detail: "Dirichlet boundary species_conc must be finite and >= 0",
                        });
                    }
                }
            }
        }
        for j in &self.junctions {
            if j.arms.len() < 2 {
                return Err(TransportError::InvalidTopology {
                    detail: "junction requires at least 2 arms",
                });
            }
            if !j.porosity.is_finite() || j.porosity <= 0.0 || j.porosity > 1.0 {
                return Err(TransportError::InvalidParameter {
                    detail: "junction porosity must be in (0, 1]",
                });
            }
            for a in &j.arms {
                if a.cell >= n {
                    return Err(TransportError::InvalidTopology {
                        detail: "junction arm cell index out of range",
                    });
                }
                if !a.area_m2.is_finite()
                    || !a.half_distance_m.is_finite()
                    || !a.adv_velocity_m_s.is_finite()
                {
                    return Err(TransportError::NonFiniteInput {
                        context: "junction arm specification",
                    });
                }
                if a.area_m2 <= 0.0 || a.half_distance_m <= 0.0 {
                    return Err(TransportError::InvalidParameter {
                        detail: "junction arm area_m2 and half_distance_m must be > 0",
                    });
                }
            }
        }
        Ok(())
    }

    /// Return `true` when the network is a contiguous 1D chain (`(i, i+1)` faces
    /// and zero junctions), allowing the `O(N)` Thomas tridiagonal fast path.
    #[must_use]
    pub fn is_contiguous_1d(&self) -> bool {
        if !self.junctions.is_empty() || self.faces.len() + 1 != self.cells.len() {
            return false;
        }
        self.faces
            .iter()
            .enumerate()
            .all(|(i, f)| f.left_cell == i && f.right_cell == i + 1)
    }

    /// Cell centers along a contiguous 1D chain (cumulative sum of `length_m`),
    /// or `None` if junctions are present or faces are not a 1D chain.
    #[must_use]
    pub fn cell_centers_1d(&self) -> Option<Vec<f64>> {
        if !self.is_contiguous_1d() {
            return None;
        }
        let mut centers = Vec::with_capacity(self.cells.len());
        let mut x = 0.0;
        for c in &self.cells {
            centers.push(x + 0.5 * c.length_m);
            x += c.length_m;
        }
        Some(centers)
    }
}

/// Evaluate Arrhenius temperature scaling:
/// `k_ref * exp(-(ea / R) * (1 / T - 1 / T_ref))`.
pub(crate) fn arrhenius_rate<M: DetMath>(
    k_ref: f64,
    ea_j_mol: f64,
    temp_k: f64,
    t_ref_k: f64,
) -> Result<f64, TransportError> {
    if !temp_k.is_finite() || temp_k <= 0.0 {
        return Err(TransportError::InvalidParameter {
            detail: "temperature_k must be finite and > 0",
        });
    }
    if ea_j_mol == 0.0 || k_ref == 0.0 {
        return Ok(k_ref);
    }
    let exponent = -(ea_j_mol / GAS_CONSTANT_J_MOL_K) * (1.0 / temp_k - 1.0 / t_ref_k);
    Ok(k_ref * M::exp(exponent))
}

// ---------------------------------------------------------------------------
// Self-contained deterministic hashing (FNV-1a 64 + FIPS 180-4 SHA-256).
// Zero external crate dependencies inside src/kernel/.
// ---------------------------------------------------------------------------

/// Streaming FNV-1a 64-bit hasher for kernel golden vectors.
#[derive(Clone, Debug)]
pub(crate) struct Fnv1a64(u64);

impl Fnv1a64 {
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    pub(crate) fn feed_f64(&mut self, x: f64) {
        let normalized = if x == 0.0 { 0.0 } else { x };
        self.update(&normalized.to_bits().to_le_bytes());
    }

    pub(crate) fn finish(self) -> u64 {
        self.0
    }
}

/// Pure safe-Rust FIPS 180-4 SHA-256 implementation for self-contained kernel
/// golden digests.
#[derive(Clone, Debug)]
pub(crate) struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    pub(crate) fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().enumerate().take(16) {
            let j = 4 * i;
            *word = u32::from_be_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for (&k_i, &w_i) in Self::K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k_i)
                .wrapping_add(w_i);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    pub(crate) fn update(&mut self, bytes: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((bytes.len() as u64) * 8);
        let mut idx = 0;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(bytes.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&bytes[..take]);
            self.buf_len += take;
            idx += take;
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
        while idx + 64 <= bytes.len() {
            let mut block = [0u8; 64];
            block.copy_from_slice(&bytes[idx..idx + 64]);
            Self::compress(&mut self.state, &block);
            idx += 64;
        }
        let rem = bytes.len() - idx;
        if rem > 0 {
            self.buf[..rem].copy_from_slice(&bytes[idx..]);
            self.buf_len = rem;
        }
    }

    pub(crate) fn feed_f64(&mut self, x: f64) {
        let normalized = if x == 0.0 { 0.0 } else { x };
        self.update(&normalized.to_bits().to_le_bytes());
    }

    pub(crate) fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            Self::compress(&mut self.state, &block);
            self.buf = [0u8; 64];
            self.buf_len = 0;
        } else {
            for b in &mut self.buf[self.buf_len..56] {
                *b = 0;
            }
        }
        self.buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.state, &block);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifted_fs_transport_golden_digests_match_frankensim_bit_for_bit() {
        let (fnv64, sha256) = compute_ftx_golden_digests().unwrap();
        assert_eq!(
            fnv64, TRANSPORT_KERNEL_GOLDEN_FNV64,
            "FNV-1a golden digest drifted from frankensim fs-transport::kernel"
        );
        assert_eq!(
            sha256, TRANSPORT_KERNEL_GOLDEN_SHA256,
            "SHA-256 golden digest drifted from frankensim fs-transport::kernel"
        );
    }

    #[test]
    fn porous_yarn_transport_conserves_mass_and_vjp_matches_central_fd() {
        let cfg = CapillaryTransportConfig {
            ds_m: 0.005,
            sigma_wick_m: 0.004,
            rf_retardations: vec![0.85, 0.55],
            fixation_efficiency: vec![0.90, 0.75],
            shrinkage_axial_frac: 0.04,
        };
        let n_cells = 10;
        let mut doses = vec![0.0; n_cells * 2];
        for i in 0..n_cells {
            doses[i * 2] = if (3..6).contains(&i) { 0.8 } else { 0.05 };
            doses[i * 2 + 1] = 0.1 + 0.04 * (i as f64);
        }
        let out = run_yarn_porous_transport(&doses, n_cells, &cfg, 4, 2.0).unwrap();
        assert_eq!(out.c_dry_fix.len(), n_cells * 2);

        // Total solute mass conservation: sum(m_final + c_fix_final) * ds_wet == sum(u_init) * ds_wet
        for p in 0..2 {
            let m_in: f64 = (0..n_cells).map(|i| doses[i * 2 + p]).sum();
            let m_out: f64 = (0..n_cells)
                .map(|i| out.m_final[i * 2 + p] + out.c_fix_final[i * 2 + p])
                .sum();
            assert!(
                (m_in - m_out).abs() < 1e-11,
                "porous mass conservation failed for species {p}: {m_in} vs {m_out}"
            );
            // Dry shrinkage densification conservation: sum(c_dry * ds_dry) == sum(c_fix * ds_wet)
            let dry_fixed: f64 = (0..n_cells)
                .map(|i| out.c_dry_fix[i * 2 + p] * out.ds_dry_m[i])
                .sum();
            let wet_fixed: f64 = (0..n_cells)
                .map(|i| out.c_fix_final[i * 2 + p] * cfg.ds_m)
                .sum();
            assert!(
                (dry_fixed - wet_fixed).abs() < 1e-12,
                "shrinkage densification conservation failed for species {p}: {dry_fixed} vs {wet_fixed}"
            );
        }

        // Exact discrete reverse-mode VJP vs central finite differences
        let w: Vec<f64> = (0..n_cells * 2)
            .map(|k| ((k * 13 + 5) % 11) as f64 * 0.1 - 0.4)
            .collect();
        let adj = vjp_yarn_porous_transport(&doses, &w, n_cells, &cfg, 4, 2.0, &out).unwrap();
        let h = 1e-6;
        for idx in [0, 6, 7, 11, 19] {
            let mut up = doses.clone();
            let mut um = doses.clone();
            up[idx] += h;
            um[idx] -= h;
            let op = run_yarn_porous_transport(&up, n_cells, &cfg, 4, 2.0).unwrap();
            let om = run_yarn_porous_transport(&um, n_cells, &cfg, 4, 2.0).unwrap();
            let lp: f64 = op.c_dry_fix.iter().zip(&w).map(|(a, b)| a * b).sum();
            let lm: f64 = om.c_dry_fix.iter().zip(&w).map(|(a, b)| a * b).sum();
            let fd = (lp - lm) / (2.0 * h);
            assert!(
                (adj[idx] - fd).abs() < 1e-7,
                "porous VJP[{idx}] mismatch: analytic={} fd={fd}",
                adj[idx]
            );
        }

        // Large doses (> 1.0) must also satisfy exact VJP vs central FD without dose-dependent s_max kinks.
        let large_doses: Vec<f64> = doses.iter().map(|&u| u * 4.0 + 1.5).collect();
        let out_hi = run_yarn_porous_transport(&large_doses, n_cells, &cfg, 4, 2.0).unwrap();
        let adj_hi =
            vjp_yarn_porous_transport(&large_doses, &w, n_cells, &cfg, 4, 2.0, &out_hi).unwrap();
        for idx in [0, 6, 11] {
            let mut up = large_doses.clone();
            let mut um = large_doses.clone();
            up[idx] += h;
            um[idx] -= h;
            let op = run_yarn_porous_transport(&up, n_cells, &cfg, 4, 2.0).unwrap();
            let om = run_yarn_porous_transport(&um, n_cells, &cfg, 4, 2.0).unwrap();
            let lp: f64 = op.c_dry_fix.iter().zip(&w).map(|(a, b)| a * b).sum();
            let lm: f64 = om.c_dry_fix.iter().zip(&w).map(|(a, b)| a * b).sum();
            let fd = (lp - lm) / (2.0 * h);
            assert!(
                (adj_hi[idx] - fd).abs() < 1e-7,
                "large-dose porous VJP[{idx}] mismatch: analytic={} fd={fd}",
                adj_hi[idx]
            );
        }
    }
}
