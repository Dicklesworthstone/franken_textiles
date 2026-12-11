//! Bounded, deterministic inverse identification for 3D cylindrical-holder experiments.
//!
//! Identifies caller-declared subsets (`1..=5`) of canonical scalar orthotropic membrane and
//! hinge-bending properties (`warp_stiffness`, `weft_stiffness`, `poisson_warp_weft`,
//! `shear_stiffness`, `bending_rigidity`) by solving the production 3D cylindrical-holder
//! shell model (`super::Fixture`, isometric chord radius `R_mesh`, explicit `L_0 + Δz_pre + Δz - u_slip`,
//! explicit force/torque tare offsets, and grain-axis rotation) across `FIT` experiments and
//! refining each coarse solution on doubled `[2 * n_theta, 2 * n_z]` meshes, then verifying
//! fixed-parameter predictions on independent held-out `CHECK` experiments and both mesh levels.
//! Independently qualified nonlinear membrane and directional panel-bending laws remain active
//! when that response is not targeted; their original source observations are retained unchanged.
//! Version 2 additionally identifies explicitly selected Maxwell branch ratios or recovery times
//! through pristine production history integration, with fixed-candidate temporal subdivision
//! checks on the doubled mesh. Branch identities, untargeted observations and source bounds survive.
//! Version 3 retains an independently qualified elastoplastic equilibrium branch while identifying
//! named Maxwell coefficients. Both histories are compiled and advanced as one source-locked
//! parallel network; its fixed elastic tensor, yield, hardening and validity observations survive.
//! Version 4 identifies selected directional yield/hardening coefficients of that equilibrium
//! branch while retaining the complete independently qualified Maxwell law and all other properties.
//! Version 5 jointly identifies explicitly selected plastic and Maxwell coefficients in the same
//! qualified parallel network, preserving its elastic tensor and all untargeted observations.
//! Version 6 identifies selected coefficients of an explicitly qualified directional bending
//! tensor, preserving its kinematics, preferred curvature and all unselected observations.
//!
//! Published coefficients remain `Evidence::Estimate` with explicit `fitted_green_strain_range`
//! support. Unloaded contact `thickness` is never fabricated from presser-foot `reported_thickness`,
//! missing `friction_skin` is never invented, and `simulation_ready` stays `false` whenever any
//! garment mechanics prerequisite or estimate admission is absent.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode, Vec3, det, linalg::lstsq, receipt::sha256_hex};
use ftx_pattern::{
    material_bending::BendingTensor,
    material_calibration::{Partition, fitted_domain},
    material_catalog::Selection,
    material_relaxation::Relaxation,
    material_response::{CompiledMembrane, StrainDomain},
    materials::{CATALOG_SCHEMA, Catalog, Evidence, Form, Material, Quantity, Source},
    textile_import,
};
use serde::{Deserialize, Serialize};

use super::{
    Controls, Fixture, NominalProtocol, ProtocolAudit, State, Waypoint, assemble_solver,
    audit_protocol, budget, build_cylinder_mesh, holder_separation_m, invalid, out_of_range,
    record_state, record_state_with_step, set_ring_positions, set_ring_velocities,
    validate_history_start,
};
use crate::{Membrane, Solver};

/// Schema identifier of [`Input`].
pub const INPUT_SCHEMA: &str = "ftx-cylinder-calibration/1";
/// Schema identifier of [`Report`].
pub const REPORT_SCHEMA: &str = "ftx-cylinder-calibration-report/1";
/// Opt-in history-aware identification; legacy elastic requests keep their original contract.
pub const HISTORY_INPUT_SCHEMA: &str = "ftx-cylinder-calibration/2";
/// History-aware diagnostics include independently bounded temporal refinement.
pub const HISTORY_REPORT_SCHEMA: &str = "ftx-cylinder-calibration-report/2";
/// Opt-in Maxwell identification with an independently qualified fixed permanent-set branch.
pub const PARALLEL_INPUT_SCHEMA: &str = "ftx-cylinder-calibration/3";
/// Parallel-network history diagnostics retain the complete fixed plastic law.
pub const PARALLEL_REPORT_SCHEMA: &str = "ftx-cylinder-calibration-report/3";
/// Opt-in selected permanent-set identification with an independently qualified fixed Maxwell law.
pub const PLASTIC_INPUT_SCHEMA: &str = "ftx-cylinder-calibration/4";
/// Selected plastic-network diagnostics retain every unselected observation and the fixed Maxwell law.
pub const PLASTIC_REPORT_SCHEMA: &str = "ftx-cylinder-calibration-report/4";
/// Opt-in joint identification of existing permanent-set and Maxwell coefficients.
pub const JOINT_INPUT_SCHEMA: &str = "ftx-cylinder-calibration/5";
/// Joint diagnostics bind both selected coefficient families to one FIT-only source receipt.
pub const JOINT_REPORT_SCHEMA: &str = "ftx-cylinder-calibration-report/5";
/// Opt-in identification of an existing directional panel-bending tensor.
pub const PANEL_BENDING_INPUT_SCHEMA: &str = "ftx-cylinder-calibration/6";
/// Directional bending diagnostics retain the exact original kinematic model and fixed properties.
pub const PANEL_BENDING_REPORT_SCHEMA: &str = "ftx-cylinder-calibration-report/6";

const FIT_SCOPE: &str = "Bounded 3D cylindrical-holder inverse identification on an isometric chord-radius welded shell: rigid coaxial lower/upper holder rings, explicit pretension offset (never delta/nominal_height), explicit force/torque tare subtraction, grain-rotated scalar or independently qualified nonlinear Green-strain membrane, scalar hinge and independently qualified directional panel bending, three-start projected Levenberg-Marquardt search with doubled-mesh refinement, sensitivity Gram-pivot check on the reported prediction mesh, coarse-to-doubled-mesh stability check, held-out CHECK verification and fitted Green-strain domain replay. Zero gravity. Identified coefficients are model estimates; unloaded contact thickness, skin friction, inside-clamp slip physics, moisture/thermal coupling and physical garment fit are never inferred.";
const HISTORY_FIT_SCOPE: &str = "Bounded 3D cylindrical-holder identification with an explicitly supplied source-qualified Maxwell law, pristine timed loading and actual production history integration. Caller-selected proportional branch stiffness ratios, proportional or orthotropic branch recovery times, and scalar equilibrium/bending coefficients share the existing three-start finite-difference search, excitation and FIT/CHECK gates. Untargeted branch tensors and initialization/integration policies remain unchanged. Doubled-mesh predictions additionally require a fixed-candidate half-time-step check under the same aggregate solve and path limits. FIT-only strain support is enforced on frozen material replay. No inferred branch count, unmeasured direction, grip slip/compliance, plastic law, statistical confidence, empirical validation or garment-fit claim.";

const PARALLEL_FIT_SCOPE: &str = "Bounded 3D cylindrical-holder Maxwell identification with an independently source-qualified fixed elastoplastic equilibrium branch and an explicit parallel_green_maxwell_plastic/1 network. Only named Maxwell stiffness ratios and recovery times are identified. The complete elastic tensor, directional yield/hardening, permanent-strain and accumulation bounds, network qualification, untargeted branch observations and initialization/integration policies remain unchanged. Every pristine loading, hold, unload and reload advances both production histories with matching complete-material locks. Three-start finite-difference search, excitation, FIT/CHECK isolation, doubled-mesh and half-time-step checks and FIT-only domain replay remain required. No inferred permanent-set coefficients, nonlinear or damaged equilibrium law, bending plasticity, same-branch viscoplasticity, statistical confidence, empirical validation or garment-fit claim.";

const PLASTIC_FIT_SCOPE: &str = "Bounded 3D cylindrical-holder identification of selected directional equilibrium-branch yield and isotropic hardening in an explicitly source-qualified parallel_green_maxwell_plastic/1 network. The complete independently qualified Maxwell law, elastic tensor, unselected plastic observations, strain/accumulation limits and network qualification remain fixed. Pristine loading, hold, unload and reload advance both production histories with matching complete-material locks. Three-start finite-difference search, excitation, FIT/CHECK isolation, doubled-mesh and half-time-step checks and FIT-only domain replay remain required. Selected coefficients are model estimates, not newly measured observations. No inferred Maxwell coefficients, missing plastic law, nonlinear or damaged equilibrium response, bending plasticity, same-branch viscoplasticity, statistical confidence, empirical validation or garment-fit claim.";

const JOINT_FIT_SCOPE: &str = "Bounded 3D cylindrical-holder joint identification of selected directional yield/hardening and exact-branch Maxwell stiffness ratios/recovery times in an explicitly source-qualified parallel_green_maxwell_plastic/1 network. The elastic tensor, unselected plastic and Maxwell observations, strain/accumulation limits and network qualification remain fixed. Pristine loading, hold, unload and reload advance the same production histories with matching complete-material locks. Three-start finite-difference search, joint excitation, FIT/CHECK isolation, doubled-mesh and half-time-step checks and FIT-only domain replay remain required. Only selected coefficients become model estimates under one joint source receipt. No inferred missing laws, branch count, nonlinear or damaged equilibrium response, bending plasticity, same-branch viscoplasticity, statistical confidence, empirical validation or garment-fit claim.";

const PANEL_BENDING_FIT_SCOPE: &str = "Bounded 3D cylindrical-holder identification of selected source-qualified directional panel-bending coefficients. The complete declared parameter box is positive definite. The original vector-Hessian or normal-projected model, preferred curvature, unselected tensor coefficients and scalar seam rigidity remain fixed; scalar membrane coefficients may be explicitly selected alongside bending. Every finite-difference trial and doubled-mesh FIT/CHECK replay uses the ordinary production tensor. Three-start convergence, excitation, residual and FIT-only strain replay gates remain required. Selected bending coefficients and any fitted scalar membrane tensor become estimates. No inferred bending model, missing tensor entries, curvature validity range, history law, statistical confidence, empirical calibration or garment-fit claim.";

fn has_parallel_history(schema: &str) -> bool {
    matches!(
        schema,
        PARALLEL_INPUT_SCHEMA | PLASTIC_INPUT_SCHEMA | JOINT_INPUT_SCHEMA
    )
}

fn has_history(schema: &str) -> bool {
    matches!(
        schema,
        HISTORY_INPUT_SCHEMA | PARALLEL_INPUT_SCHEMA | PLASTIC_INPUT_SCHEMA | JOINT_INPUT_SCHEMA
    )
}

fn report_schema(schema: &str) -> &'static str {
    match schema {
        PANEL_BENDING_INPUT_SCHEMA => PANEL_BENDING_REPORT_SCHEMA,
        JOINT_INPUT_SCHEMA => JOINT_REPORT_SCHEMA,
        PLASTIC_INPUT_SCHEMA => PLASTIC_REPORT_SCHEMA,
        PARALLEL_INPUT_SCHEMA => PARALLEL_REPORT_SCHEMA,
        HISTORY_INPUT_SCHEMA => HISTORY_REPORT_SCHEMA,
        _ => REPORT_SCHEMA,
    }
}

fn model_scope(schema: &str) -> &'static str {
    match schema {
        PANEL_BENDING_INPUT_SCHEMA => PANEL_BENDING_FIT_SCOPE,
        JOINT_INPUT_SCHEMA => JOINT_FIT_SCOPE,
        PLASTIC_INPUT_SCHEMA => PLASTIC_FIT_SCOPE,
        PARALLEL_INPUT_SCHEMA => PARALLEL_FIT_SCOPE,
        HISTORY_INPUT_SCHEMA => HISTORY_FIT_SCOPE,
        _ => FIT_SCOPE,
    }
}

/// Scalar equilibrium, bending, plastic or explicitly named Maxwell coefficient identifiable from cylinders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    /// Warp/wale tensile stiffness `E_1` (`N/m`).
    WarpStiffness,
    /// Weft/course tensile stiffness `E_2` (`N/m`).
    WeftStiffness,
    /// Major orthotropic Poisson ratio `nu_12` (`1`).
    PoissonWarpWeft,
    /// In-plane membrane shear stiffness `G_12` (`N/m`).
    ShearStiffness,
    /// Scalar dihedral hinge bending rigidity `B` (`N*m`).
    BendingRigidity,
    /// Positive source-panel warp bending stiffness `D11` (`N*m`).
    BendingWarp,
    /// Positive source-panel weft bending stiffness `D22` (`N*m`).
    BendingWeft,
    /// Signed source-panel normal-curvature coupling `D12` (`N*m`).
    BendingCoupling,
    /// Positive source-panel engineering-twist stiffness `D66` (`N*m`).
    BendingTwist,
    /// Positive multiplier of the equilibrium tangent for the explicitly named proportional branch.
    MaxwellStiffnessRatio,
    /// Positive recovery time of the explicitly named proportional or orthotropic Maxwell branch.
    MaxwellRelaxationTime,
    /// Positive equilibrium-branch warp yield resultant (`N/m`).
    MembraneYieldWarp,
    /// Positive equilibrium-branch weft yield resultant (`N/m`).
    MembraneYieldWeft,
    /// Positive equilibrium-branch engineering shear yield resultant (`N/m`).
    MembraneYieldShear,
    /// Nonnegative equilibrium-branch warp isotropic hardening (`N/m`).
    MembraneHardeningWarp,
    /// Nonnegative equilibrium-branch weft isotropic hardening (`N/m`).
    MembraneHardeningWeft,
    /// Nonnegative equilibrium-branch engineering shear isotropic hardening (`N/m`).
    MembraneHardeningShear,
}

impl TargetKind {
    /// Canonical `Material::properties` key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::WarpStiffness => "warp_stiffness",
            Self::WeftStiffness => "weft_stiffness",
            Self::PoissonWarpWeft => "poisson_warp_weft",
            Self::ShearStiffness => "shear_stiffness",
            Self::BendingRigidity => "bending_rigidity",
            Self::BendingWarp => "bending_warp",
            Self::BendingWeft => "bending_weft",
            Self::BendingCoupling => "bending_coupling",
            Self::BendingTwist => "bending_twist",
            Self::MaxwellStiffnessRatio => "maxwell_stiffness_ratio",
            Self::MaxwellRelaxationTime => "maxwell_relaxation_time",
            Self::MembraneYieldWarp => "membrane_yield_warp",
            Self::MembraneYieldWeft => "membrane_yield_weft",
            Self::MembraneYieldShear => "membrane_yield_shear",
            Self::MembraneHardeningWarp => "membrane_hardening_warp",
            Self::MembraneHardeningWeft => "membrane_hardening_weft",
            Self::MembraneHardeningShear => "membrane_hardening_shear",
        }
    }

    /// Canonical SI unit string stored on `Quantity`.
    #[must_use]
    pub const fn unit(self) -> &'static str {
        match self {
            Self::WarpStiffness
            | Self::WeftStiffness
            | Self::ShearStiffness
            | Self::MembraneYieldWarp
            | Self::MembraneYieldWeft
            | Self::MembraneYieldShear
            | Self::MembraneHardeningWarp
            | Self::MembraneHardeningWeft
            | Self::MembraneHardeningShear => "N/m",
            Self::PoissonWarpWeft | Self::MaxwellStiffnessRatio => "1",
            Self::BendingRigidity
            | Self::BendingWarp
            | Self::BendingWeft
            | Self::BendingCoupling
            | Self::BendingTwist => "N*m",
            Self::MaxwellRelaxationTime => "s",
        }
    }

    const fn requires_positive_lower_bound(self) -> bool {
        !matches!(self, Self::PoissonWarpWeft | Self::BendingCoupling) && !self.is_hardening()
    }

    const fn is_panel_bending(self) -> bool {
        matches!(
            self,
            Self::BendingWarp | Self::BendingWeft | Self::BendingCoupling | Self::BendingTwist
        )
    }

    const fn is_hardening(self) -> bool {
        matches!(
            self,
            Self::MembraneHardeningWarp
                | Self::MembraneHardeningWeft
                | Self::MembraneHardeningShear
        )
    }

    const fn is_plastic(self) -> bool {
        matches!(
            self,
            Self::MembraneYieldWarp
                | Self::MembraneYieldWeft
                | Self::MembraneYieldShear
                | Self::MembraneHardeningWarp
                | Self::MembraneHardeningWeft
                | Self::MembraneHardeningShear
        )
    }

    const fn is_maxwell(self) -> bool {
        matches!(
            self,
            Self::MaxwellStiffnessRatio | Self::MaxwellRelaxationTime
        )
    }

    const fn is_membrane(self) -> bool {
        matches!(
            self,
            Self::WarpStiffness
                | Self::WeftStiffness
                | Self::PoissonWarpWeft
                | Self::ShearStiffness
        )
    }
}

/// One caller-selected parameter and its explicit admissible search interval `[lo, hi]`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetParameter {
    /// Canonical property to identify.
    pub parameter: TargetKind,
    /// Explicit finite search bounds `[lo, hi]` with `hi > lo`; yield/stiffness/time lower bounds
    /// are strictly positive, hardening lower bounds may be zero, and Poisson bounds may be signed.
    pub bounds: [f64; 2],
    /// History schemas require an exact existing branch ID for Maxwell targets. Scalar targets omit it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "branch_id"
    )]
    pub branch_id: Option<String>,
}

fn branch_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

/// Descriptor of one identified parameter in [`Report`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParameterDescriptor {
    /// Canonical property key.
    pub key: String,
    /// Canonical SI unit.
    pub unit: String,
    /// Declared search bounds `[lo, hi]`.
    pub bounds: [f64; 2],
    /// Exact Maxwell branch for a history coefficient; omitted for equilibrium/bending scalars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<String>,
}

/// Measured scalar channel reading and its explicit residual weighting scale.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    /// Observed reading in the channel's SI unit (`N`, `N*m`, or `m`).
    pub value: f64,
    /// Positive residual weighting scale in the same SI unit (`> 0`), not an inferred confidence interval.
    pub scale: f64,
}

/// Observed holder reactions and/or mid-height radius at one loading waypoint.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// Globally unique observation row identifier across all experiments in [`Input`].
    pub id: String,
    /// Index into `experiment.loading` (`0..experiment.loading.len()`).
    pub waypoint_index: usize,
    /// Optional tare-adjusted upper axial force reading (`tare_adjusted_force_n`, `N`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_n: Option<Channel>,
    /// Optional tare-adjusted driven-ring axial torque reading (`tare_adjusted_torque_nm`, `N*m`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub torque_nm: Option<Channel>,
    /// Optional mid-height mean cylinder radius reading (`mid_radius_range_m[2]`, `m`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean_mid_radius_m: Option<Channel>,
}

impl Observation {
    fn channel_count(&self) -> usize {
        usize::from(self.force_n.is_some())
            + usize::from(self.torque_nm.is_some())
            + usize::from(self.mean_mid_radius_m.is_some())
    }
}

/// One cylindrical-holder specimen/orientation/protocol acquisition assigned to `FIT` or `CHECK`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    /// Unique experiment identifier.
    pub id: String,
    /// Cylindrical holder dimensions, pretension, tare, grain axis and coarse mesh cells.
    pub fixture: Fixture,
    /// Prescribed holder kinematic waypoints (`1..=129`).
    pub loading: Vec<Waypoint>,
    /// Optional declared nominal rates/travel for protocol-discrepancy auditing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nominal_protocol: Option<NominalProtocol>,
    /// Source key in `input.material.sources` backing these observations.
    pub source: String,
    /// Evidence class of the observations.
    pub evidence: Evidence,
    /// `FIT` (participates in optimization) or held-out `CHECK` (evaluated only after parameters are fixed).
    pub partition: Partition,
    /// Nonempty list of waypoint observations.
    pub observations: Vec<Observation>,
}

/// Differentiation mode used during FIT search and excitation certification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensitivityMode {
    /// Finite differences via additional forward cylinder solves (default).
    #[default]
    FiniteDifference,
    /// Exact implicit-function-theorem (IFT) adjoint pullback reusing the converged static LDLᵀ
    /// factor (`Solver::reaction_gradient` for holder axial force/torque and
    /// `Solver::constitutive_gradient` for mid-height radius). Supported for static
    /// single-waypoint homogeneous scalar orthotropic membrane + hinge bending identification
    /// without self-contact; refuses multi-waypoint dynamic trajectories, nonlinear membrane laws,
    /// directional panel bending, or self-contact fail-closed.
    Adjoint,
}

impl SensitivityMode {
    #[allow(clippy::trivially_copy_pass_by_ref)]
    const fn is_default(&self) -> bool {
        matches!(self, Self::FiniteDifference)
    }
}

const fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// Numerical residual, mesh-stability, identifiability and bounded-work gates.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Maximum scaled RMS residual, enforced independently on `FIT` and `CHECK`.
    pub max_rms_scaled: f64,
    /// Maximum absolute scaled residual, enforced independently on `FIT` and `CHECK`.
    pub max_peak_scaled: f64,
    /// Maximum coarse-to-doubled-mesh change divided by each channel's scale.
    pub max_mesh_scaled: f64,
    /// History schemas require a positive half-time-step prediction tolerance in channel-scale units.
    /// Version 1 omits this field and performs its original spatial check only.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "time_tolerance"
    )]
    pub max_time_scaled: Option<f64>,
    /// Minimum column-normalized sensitivity Gram Cholesky pivot (`0 < pivot < 1`).
    pub min_excitation_pivot: f64,
    /// Per-start Levenberg-Marquardt iteration cap across coarse search and refinement (`1..=80`).
    pub max_iterations: usize,
    /// Aggregate static + dynamic Newton equilibrium solve cap (`1..=32768`).
    pub max_forward_solves: usize,
    /// Sensitivity differentiation mode; omitted on the wire when default `finite_difference`.
    #[serde(default, skip_serializing_if = "SensitivityMode::is_default")]
    pub sensitivity: SensitivityMode,
}

fn time_tolerance<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<f64>, D::Error> {
    f64::deserialize(deserializer).map(Some)
}

/// Fixed-candidate time refinement on the reported doubled spatial mesh, charged to ordinary work.
#[derive(Clone, Debug, Serialize)]
pub struct TemporalRefinement {
    /// Each ordinary authored-interval step is replaced by this many equal substeps, exactly two.
    pub subdivision_factor: usize,
    /// Maximum integration step used for the reported predictions, s.
    pub max_step_s: f64,
    /// Independently checked maximum step, exactly half the original limit, s.
    pub refined_max_step_s: f64,
    /// Largest observed channel change divided by its declared residual scale.
    pub peak_scaled: f64,
    /// Whether the complete temporal check met the separately declared numerical tolerance.
    pub accepted: bool,
}

/// Reproducible cylindrical-holder constitutive identification request.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// One of [`INPUT_SCHEMA`], [`HISTORY_INPUT_SCHEMA`], [`PARALLEL_INPUT_SCHEMA`],
    /// [`PLASTIC_INPUT_SCHEMA`], [`JOINT_INPUT_SCHEMA`] or [`PANEL_BENDING_INPUT_SCHEMA`].
    pub schema: String,
    /// Base sheet record carrying `areal_density`, non-targeted baseline moduli and observation sources.
    pub material: Material,
    /// Explicit apparatus, clamping, pretension, tare and conditioning protocol description.
    pub method: String,
    /// Explicit test conditions recorded on published quantities.
    pub conditions: BTreeMap<String, String>,
    /// Caller-supplied date (`YYYY-MM-DD`) for deterministic source receipts.
    pub fitted_on: String,
    /// `1..=5` unique target parameters and their search bounds.
    pub targets: Vec<TargetParameter>,
    /// `1..=16` cylindrical-holder acquisitions (`<= 64` total observations), including held-out `CHECK` for publication.
    pub experiments: Vec<Experiment>,
    /// Explicit acknowledgment of the 3D cylindrical-shell forward model assumptions.
    pub admit_cylindrical_shell_model: bool,
    /// Explicit consent to fit against `Evidence::Estimate` observations or baseline properties.
    #[serde(default)]
    pub allow_estimated_observations: bool,
    /// Explicit consent to replace targeted properties already present on `material`.
    #[serde(default)]
    pub replace_existing: bool,
    /// Explicit consent to admit the resulting `Evidence::Estimate` properties on the returned `Selection`.
    #[serde(default)]
    pub allow_estimates: bool,
    /// Shared static/dynamic Newton and optional self-contact solver controls.
    #[serde(default)]
    pub controls: Controls,
    /// Acceptance and bounded-work policy.
    pub policy: Policy,
}

/// Scaled residual summary across active scalar observation channels.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Quality {
    /// Number of scalar observation channels summarized.
    pub components: usize,
    /// Root-mean-square scaled residual.
    pub rms_scaled: f64,
    /// Peak absolute scaled residual.
    pub peak_scaled: f64,
}

/// Diagnostic trace of one deterministic bounded local search start.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Start {
    /// Uniform normalized initial coordinate in `[0, 1]^N`.
    pub initial_fraction: f64,
    /// Final physical parameter values in `input.targets` order.
    pub parameters: Vec<f64>,
    /// Sum of squared scaled `FIT` residuals on the doubled mesh at this start's final point.
    pub fit_sse: f64,
    /// Whether first-order stationarity (`gradient < 1e-6`) was reached before `max_iterations`.
    pub converged: bool,
    /// Levenberg-Marquardt iterations executed across coarse search and refinement.
    pub iterations: usize,
}

/// Bounded numerical recovery counters during exploratory `FIT` probes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchRecovery {
    /// Exploratory forward solves refused by domain or Newton convergence gates.
    pub refused_forward_solves: usize,
    /// Finite-difference step halvings after a refused probe.
    pub sensitivity_halvings: usize,
    /// Sensitivity columns computed one-sided from the admitted center and one admissible neighbor.
    pub one_sided_sensitivity_columns: usize,
}

/// Predicted doubled-mesh state and signed channel residuals for one [`Observation`].
#[derive(Clone, Debug, Serialize)]
pub struct Prediction {
    /// Parent experiment ID.
    pub experiment: String,
    /// Observation ID.
    pub observation: String,
    /// `FIT` or held-out `CHECK` partition.
    pub partition: Partition,
    /// Waypoint index in `experiment.loading`.
    pub waypoint_index: usize,
    /// Protocol rate and pretension audit for the parent experiment.
    pub protocol_audit: ProtocolAudit,
    /// Production 3D cylinder state on the doubled `[2 * n_theta, 2 * n_z]` mesh.
    pub state: State,
    /// Predicted minus observed tare-adjusted upper axial force (`N`), when observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force_residual_n: Option<f64>,
    /// Predicted minus observed tare-adjusted driven-ring axial torque (`N*m`), when observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torque_residual_nm: Option<f64>,
    /// Predicted minus observed mid-height mean cylinder radius (`m`), when observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean_mid_radius_residual_m: Option<f64>,
}

/// Complete cylindrical-holder calibration diagnostics and conditional frozen material publication.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// Equals the report schema corresponding to the admitted input version.
    pub schema: String,
    /// Complete source input retained for exact audit and replay.
    pub input: Input,
    /// SHA-256 of canonical serialized `input`.
    pub input_sha256: String,
    /// Best `FIT` candidate values in `input.targets` order, whether or not accepted.
    pub parameters: Vec<f64>,
    /// Target keys, units and bounds in `parameters` order.
    pub parameter_descriptors: Vec<ParameterDescriptor>,
    /// Whether convergence, excitation, mesh, optional time, `FIT`, `CHECK` and domain replay passed.
    pub accepted: bool,
    /// Explicit reasons blocking publication when `accepted == false` (empty when `accepted == true`).
    pub reasons: Vec<String>,
    /// Published `Material` with `Evidence::Estimate` target properties only when `accepted == true`.
    pub material: Option<Material>,
    /// Frozen `Selection` carrying `input.allow_estimates` only when `accepted == true`.
    pub selection: Option<Selection>,
    /// Exact Rust JSON serialization of `selection` for lossless browser/CLI handoff.
    pub selection_json: Option<String>,
    /// All three deterministic starts (`0.25`, `0.5`, `0.75`).
    pub starts: Vec<Start>,
    /// Column-normalized `FIT` sensitivity Gram Cholesky pivot.
    pub excitation_pivot: f64,
    /// Total charged initializations and physical Newton solves attempted across the entire run.
    pub forward_solves: usize,
    /// Total static IFT adjoint linear solves executed (omitted on the wire when zero).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub adjoint_solves: usize,
    /// Present only when at least one exploratory `FIT` solve was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_recovery: Option<SearchRecovery>,
    /// `FIT` residual summary on the doubled mesh.
    pub fit: Quality,
    /// Held-out `CHECK` residual summary on the doubled mesh, when present.
    pub check: Option<Quality>,
    /// Largest coarse-to-doubled-mesh channel change in measurement-scale units.
    pub mesh_change_peak_scaled: f64,
    /// Present only for explicit history schemas /2 and /3; CHECK never refits a time coefficient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temporal_refinement: Option<TemporalRefinement>,
    /// Whether every coarse and doubled `FIT` and `CHECK` experiment replayed cleanly inside `fitted_green_strain_range`.
    pub domain_replay_verified: bool,
    /// Pathwise `FIT` Green-strain envelope `[E_11, E_22, 2E_12]` including `[0, 0]` reference.
    pub fitted_green_strain_range: [[f64; 2]; 3],
    /// Predictions for all input observations in input order.
    pub predictions: Vec<Prediction>,
    /// Explicit physical and no-claim scope of this identification.
    pub model_scope: String,
}

#[derive(Clone)]
struct Baseline {
    mass_kg_m2: f64,
    warp_n_m: f64,
    weft_n_m: f64,
    poisson: f64,
    shear_n_m: f64,
    bending_nm: f64,
    membrane_response: Option<CompiledMembrane>,
    panel_bending: Option<BendingTensor>,
    self_contact: Option<(f64, f64)>,
    relaxation: Option<Relaxation>,
}

impl Baseline {
    fn apply(&self, targets: &[TargetParameter], values: &[f64]) -> Result<Self, Refusal> {
        let mut result = self.clone();
        let mut panel = self.panel_bending.map(|law| law.matrix());
        let mut panel_changed = false;
        for (target, &val) in targets.iter().zip(values) {
            match target.parameter {
                TargetKind::WarpStiffness => result.warp_n_m = val,
                TargetKind::WeftStiffness => result.weft_n_m = val,
                TargetKind::PoissonWarpWeft => result.poisson = val,
                TargetKind::ShearStiffness => result.shear_n_m = val,
                TargetKind::BendingRigidity => result.bending_nm = val,
                TargetKind::BendingWarp
                | TargetKind::BendingWeft
                | TargetKind::BendingCoupling
                | TargetKind::BendingTwist => {
                    let matrix = panel.as_mut().ok_or_else(|| {
                        invalid("directional bending target requires the original complete tensor")
                    })?;
                    match target.parameter {
                        TargetKind::BendingWarp => matrix[0][0] = val,
                        TargetKind::BendingWeft => matrix[1][1] = val,
                        TargetKind::BendingCoupling => {
                            matrix[0][1] = val;
                            matrix[1][0] = val;
                        }
                        TargetKind::BendingTwist => matrix[2][2] = val,
                        _ => unreachable!(),
                    }
                    panel_changed = true;
                }
                TargetKind::MaxwellStiffnessRatio | TargetKind::MaxwellRelaxationTime => {
                    let quantity = target_quantity_mut(
                        result.relaxation.as_mut().expect("validated Maxwell law"),
                        target,
                    )
                    .expect("validated Maxwell target");
                    quantity.value = val;
                    // Replacement is explicit; the old observation's uncertainty is not a bound
                    // on the declared inverse search or an uncertainty interval for its estimate.
                    quantity.bounds = None;
                }
                TargetKind::MembraneYieldWarp
                | TargetKind::MembraneYieldWeft
                | TargetKind::MembraneYieldShear
                | TargetKind::MembraneHardeningWarp
                | TargetKind::MembraneHardeningWeft
                | TargetKind::MembraneHardeningShear => {
                    // Plastic coefficients are replaced on the complete trial material so
                    // both production histories receive the same new source-qualified lock.
                }
            }
        }
        if panel_changed {
            let original = self
                .panel_bending
                .expect("validated complete bending tensor");
            let matrix = panel.expect("validated complete bending tensor");
            let law =
                original.with_stiffness(matrix[0][0], matrix[1][1], matrix[0][1], matrix[2][2])?;
            result.panel_bending = Some(law);
        }
        Ok(result)
    }
}

fn target_quantity_mut<'a>(
    law: &'a mut Relaxation,
    target: &TargetParameter,
) -> Option<&'a mut Quantity> {
    let id = target.branch_id.as_deref()?;
    match target.parameter {
        TargetKind::MaxwellStiffnessRatio => law
            .branches
            .iter_mut()
            .find(|branch| branch.id == id)
            .map(|branch| &mut branch.stiffness_ratio),
        TargetKind::MaxwellRelaxationTime => {
            if let Some(branch) = law.branches.iter_mut().find(|branch| branch.id == id) {
                Some(&mut branch.relaxation_time)
            } else {
                law.orthotropic_branches
                    .iter_mut()
                    .find(|branch| branch.id == id)
                    .map(|branch| &mut branch.relaxation_time)
            }
        }
        _ => None,
    }
}

enum ForwardFailure {
    Fatal(Refusal),
    Trial(Refusal),
}

impl ForwardFailure {
    fn refusal(self) -> Refusal {
        match self {
            Self::Fatal(r) | Self::Trial(r) => r,
        }
    }
}

impl From<Refusal> for ForwardFailure {
    fn from(r: Refusal) -> Self {
        Self::Fatal(r)
    }
}

struct ExperimentRun {
    waypoint_states: Vec<State>,
    path_strain_range: [[f64; 2]; 3],
    protocol_audit: ProtocolAudit,
    static_solver: Option<Solver>,
}

struct Budget<'a> {
    used: usize,
    adjoint_solves: usize,
    limit: usize,
    inherited_domain: Option<StrainDomain>,
    baseline: Baseline,
    input: &'a Input,
    recovery: SearchRecovery,
}

fn intersect(a: StrainDomain, b: StrainDomain) -> Result<StrainDomain, Refusal> {
    let a = a.ranges();
    let b = b.ranges();
    StrainDomain::new(std::array::from_fn(|i| {
        [a[i][0].max(b[i][0]), a[i][1].min(b[i][1])]
    }))
}

fn merge_strain_range(acc: &mut [[f64; 2]; 3], next: [[f64; 2]; 3]) {
    for (dst, src) in acc.iter_mut().zip(next) {
        dst[0] = dst[0].min(src[0]);
        dst[1] = dst[1].max(src[1]);
    }
}

fn validate_loading_counts(
    fixture: &Fixture,
    loading: &[Waypoint],
    controls: &Controls,
    refine_time: bool,
) -> Result<Vec<usize>, Refusal> {
    fixture.validate()?;
    controls.validate()?;
    if refine_time && controls.max_step_s * 0.5 <= 0.0 {
        return Err(invalid(
            "refined cylinder time-step bound is not representable",
        ));
    }
    if loading.is_empty() || loading.len() > 129 {
        return Err(invalid(
            "cylinder calibration experiment loading requires 1..=129 waypoints",
        ));
    }
    if loading[0].time_s != 0.0 {
        return Err(invalid(
            "cylinder calibration experiment loading must start at time_s = 0",
        ));
    }
    holder_separation_m(fixture, &loading[0])?;
    let mut total_steps = 0usize;
    let mut counts = Vec::with_capacity(loading.len().saturating_sub(1));
    for pair in loading.windows(2) {
        holder_separation_m(fixture, &pair[1])?;
        let dt = pair[1].time_s - pair[0].time_s;
        if !dt.is_finite() || dt <= 0.0 {
            return Err(invalid("cylinder loading times must increase strictly"));
        }
        if pair[1].clamp_slip_m + 1e-15 < pair[0].clamp_slip_m {
            return Err(invalid(
                "clamp_slip_m is cumulative irreversible pull-out and must not decrease",
            ));
        }
        let raw_count =
            (dt / controls.max_step_s).ceil().max(1.0) * if refine_time { 2.0 } else { 1.0 };
        if !raw_count.is_finite()
            || raw_count > controls.max_steps.saturating_sub(total_steps) as f64
        {
            return Err(budget(
                "cylinder calibration experiment exceeds controls.max_steps",
            ));
        }
        let count = raw_count as usize;
        total_steps += count;
        counts.push(count);
    }
    let [n_theta, n_z] = fixture.cells;
    if n_theta * (n_z + 1) * (total_steps + 1) > 524_288 {
        return Err(budget(
            "cylinder calibration experiment exceeds 524288 vertex states",
        ));
    }
    Ok(counts)
}

impl Budget<'_> {
    fn admit(&mut self) -> Result<(), Refusal> {
        if self.used >= self.limit {
            return Err(budget(
                "cylinder calibration exhausted policy.max_forward_solves; no material is published",
            ));
        }
        self.used += 1;
        Ok(())
    }

    fn within_inherited_domain(&self, domain: StrainDomain) -> Result<StrainDomain, Refusal> {
        let Some(inherited) = self.inherited_domain else {
            return Ok(domain);
        };
        intersect(inherited, domain)
    }

    fn execute(
        &mut self,
        experiment: &Experiment,
        fixture: &Fixture,
        parameters: &[f64],
        domain: Option<StrainDomain>,
        keep_static_solver: bool,
        refine_time: bool,
    ) -> Result<ExperimentRun, ForwardFailure> {
        let controls = self.input.controls.clone();
        let coeffs = self.baseline.apply(&self.input.targets, parameters)?;
        let membrane = Membrane::orthotropic(
            coeffs.warp_n_m,
            coeffs.weft_n_m,
            coeffs.poisson,
            coeffs.shear_n_m,
            1.0,
        );
        membrane.validate()?;
        if !coeffs.bending_nm.is_finite() || coeffs.bending_nm < 0.0 {
            return Err(out_of_range("bending_rigidity must be finite and nonnegative").into());
        }
        let any_net_compression = experiment.loading.iter().any(|w| {
            fixture.pretension_displacement_m + w.axial_displacement_m - w.clamp_slip_m < -1e-12
        });
        if any_net_compression && coeffs.bending_nm == 0.0 && coeffs.panel_bending.is_none() {
            return Err(invalid(
                "cylinder axial compression below nominal_free_height_m requires positive bending_rigidity or a BendingTensor",
            )
            .into());
        }
        let counts = validate_loading_counts(fixture, &experiment.loading, &controls, refine_time)?;
        let has_history = coeffs.relaxation.is_some();
        if has_history {
            validate_history_start(fixture, &experiment.loading)?;
        }
        let (relaxation, membrane_plasticity) = if has_parallel_history(&self.input.schema) {
            // A parallel half-law cannot be compiled independently. Re-resolve the complete
            // trial record once so both histories carry the same normalized material lock.
            // Embedded records require no unrelated bundled catalog on every search probe.
            let mut material = self.input.material.clone();
            material.membrane_relaxation = coeffs.relaxation.clone();
            for (target, &value) in self.input.targets.iter().zip(parameters) {
                if target.parameter.is_plastic() {
                    let quantity = material
                        .properties
                        .get_mut(target.parameter.key())
                        .expect("validated existing plastic target");
                    quantity.value = value;
                    quantity.unit = target.parameter.unit().into();
                    quantity.bounds = None;
                }
            }
            let resolved = Catalog {
                schema: CATALOG_SCHEMA.into(),
                materials: Vec::new(),
            }
            .resolve(&Selection {
                id: material.id.clone(),
                record: Some(material),
                allow_estimates: self.input.allow_estimated_observations,
                ..Selection::default()
            })?;
            (
                resolved.membrane_relaxation()?,
                resolved.membrane_plasticity()?,
            )
        } else {
            (
                coeffs
                    .relaxation
                    .as_ref()
                    .map(|law| {
                        law.compile(
                            &self.input.material.sources,
                            self.input.allow_estimated_observations,
                            membrane.q,
                        )
                    })
                    .transpose()?,
                None,
            )
        };
        let protocol_audit = audit_protocol(
            fixture,
            &experiment.loading,
            experiment.nominal_protocol.as_ref(),
            self.input
                .material
                .structure
                .get("source_discrepancy")
                .cloned(),
        )?;
        let mesh = build_cylinder_mesh(fixture);
        let self_contact = if fixture.self_contact {
            coeffs.self_contact
        } else {
            None
        };

        self.admit()?;
        let map_trial = |refusal: Refusal| match refusal.code {
            RefusalCode::OutOfRange
            | RefusalCode::NotConverged
            | RefusalCode::DegenerateGeometry => ForwardFailure::Trial(refusal),
            _ => ForwardFailure::Fatal(refusal),
        };

        let (mut solver, initial_solve) = assemble_solver(
            fixture,
            &controls,
            &mesh,
            membrane,
            coeffs.bending_nm,
            coeffs.mass_kg_m2,
            coeffs.membrane_response,
            domain,
            coeffs.panel_bending,
            relaxation,
            membrane_plasticity,
            None,
            self_contact,
            &experiment.loading[0],
        )
        .map_err(map_trial)?;

        let zero_vel = vec![Vec3::ZERO; mesh.n_verts];
        let first_state = record_state(
            fixture,
            &controls,
            &solver,
            &experiment.loading[0],
            0.0,
            &zero_vel,
            initial_solve,
        )
        .map_err(map_trial)?;

        let mut path_strain_range = first_state.green_strain_range;
        let mut waypoint_states = Vec::with_capacity(experiment.loading.len());
        waypoint_states.push(first_state);

        let mut current_time = 0.0_f64;
        let mut prev_sep = holder_separation_m(fixture, &experiment.loading[0])?;
        let mut prev_rot_rad = experiment.loading[0].rotation_deg.to_radians();

        for (pair, count) in experiment.loading.windows(2).zip(counts) {
            let dt = pair[1].time_s - pair[0].time_s;
            for step in 1..=count {
                let frac = step as f64 / count as f64;
                let waypoint = if step == count {
                    pair[1].clone()
                } else {
                    Waypoint {
                        time_s: dt.mul_add(frac, pair[0].time_s),
                        axial_displacement_m: (pair[1].axial_displacement_m
                            - pair[0].axial_displacement_m)
                            .mul_add(frac, pair[0].axial_displacement_m),
                        rotation_deg: (pair[1].rotation_deg - pair[0].rotation_deg)
                            .mul_add(frac, pair[0].rotation_deg),
                        clamp_slip_m: (pair[1].clamp_slip_m - pair[0].clamp_slip_m)
                            .mul_add(frac, pair[0].clamp_slip_m),
                    }
                };
                let h = waypoint.time_s - current_time;
                if !h.is_finite() || h <= 0.0 {
                    return Err(invalid("cylinder time step is not representable").into());
                }
                let curr_sep = holder_separation_m(fixture, &waypoint)?;
                let curr_rot_rad = waypoint.rotation_deg.to_radians();
                let vz_m_s = (curr_sep - prev_sep) / h;
                let omega_rad_s = (curr_rot_rad - prev_rot_rad) / h;

                self.admit()?;
                let old_velocity = solver.v.clone();
                // The public Maxwell/qualified-parallel cylinder uses the same source-aware
                // Newton seed. Inertia and both accepted material memories remain unchanged.
                let guess = self_contact.is_none().then(|| {
                    super::affine_cylinder_guess(
                        &solver.x,
                        fixture,
                        curr_sep - prev_sep,
                        curr_rot_rad - prev_rot_rad,
                    )
                });
                let accepted_positions = guess.as_ref().map(|_| solver.x.clone());
                set_ring_positions(
                    &mut solver.x,
                    fixture,
                    mesh.mesh_radius_m,
                    curr_sep,
                    waypoint.rotation_deg,
                );
                let numerical = if let (Some(accepted), Some(guess)) =
                    (accepted_positions.as_deref(), guess.as_deref())
                {
                    solver.step_with_prescribed_boundary_guess(h, accepted, guess)
                } else {
                    solver.step_with_guess(h, None)
                }
                .map_err(map_trial)?;
                set_ring_velocities(&mut solver, fixture, omega_rad_s, vz_m_s);
                let st = record_state_with_step(
                    fixture,
                    &controls,
                    &solver,
                    None,
                    &waypoint,
                    h,
                    &old_velocity,
                    Some(numerical),
                    step == count,
                )
                .map_err(map_trial)?;
                merge_strain_range(&mut path_strain_range, st.green_strain_range);
                if step == count {
                    waypoint_states.push(st);
                }
                current_time = waypoint.time_s;
                prev_sep = curr_sep;
                prev_rot_rad = curr_rot_rad;
            }
        }

        Ok(ExperimentRun {
            waypoint_states,
            path_strain_range,
            protocol_audit,
            static_solver: (keep_static_solver && experiment.loading.len() == 1).then_some(solver),
        })
    }

    fn solve(
        &mut self,
        experiment: &Experiment,
        fixture: &Fixture,
        parameters: &[f64],
    ) -> Result<ExperimentRun, Refusal> {
        self.execute(
            experiment,
            fixture,
            parameters,
            self.inherited_domain,
            false,
            false,
        )
        .map_err(ForwardFailure::refusal)
    }

    fn replay(
        &mut self,
        experiment: &Experiment,
        fixture: &Fixture,
        parameters: &[f64],
        domain: StrainDomain,
    ) -> Result<ExperimentRun, Refusal> {
        let enforced = self.within_inherited_domain(domain)?;
        self.execute(
            experiment,
            fixture,
            parameters,
            Some(enforced),
            false,
            false,
        )
        .map_err(ForwardFailure::refusal)
    }

    fn refined_time(
        &mut self,
        experiment: &Experiment,
        fixture: &Fixture,
        parameters: &[f64],
        domain: Option<StrainDomain>,
    ) -> Result<ExperimentRun, Refusal> {
        let domain = domain
            .map(|domain| self.within_inherited_domain(domain))
            .transpose()?
            .or(self.inherited_domain);
        self.execute(experiment, fixture, parameters, domain, false, true)
            .map_err(ForwardFailure::refusal)
    }
}

fn resolve_baseline_and_validate(input: &Input) -> Result<Baseline, Refusal> {
    input.material.validate()?;
    input.controls.validate()?;
    let history = has_history(&input.schema);
    let joint_fit = input.schema == JOINT_INPUT_SCHEMA;
    let plastic_fit = input.schema == PLASTIC_INPUT_SCHEMA || joint_fit;
    let parallel = has_parallel_history(&input.schema);
    let panel_fit = input.schema == PANEL_BENDING_INPUT_SCHEMA;
    if input.schema != INPUT_SCHEMA && !history && !panel_fit {
        return Err(invalid(format!(
            "unsupported cylinder calibration schema {}; expected {INPUT_SCHEMA}, {HISTORY_INPUT_SCHEMA}, {PARALLEL_INPUT_SCHEMA}, {PLASTIC_INPUT_SCHEMA}, {JOINT_INPUT_SCHEMA} or {PANEL_BENDING_INPUT_SCHEMA}",
            input.schema
        )));
    }
    if !input.admit_cylindrical_shell_model
        || input.method.trim().is_empty()
        || input.fitted_on.trim().is_empty()
        || matches!(input.material.form, Form::Fiber | Form::Yarn | Form::Fill)
        || input.experiments.is_empty()
        || input.experiments.len() > 16
        || input.targets.is_empty()
        || input.targets.len() > 5
    {
        return Err(invalid(
            "cylinder calibration requires schema ftx-cylinder-calibration/1 through /6, explicit cylindrical-shell model consent, a sheet material, method/date, 1..=5 targets and 1..=16 experiments",
        ));
    }
    let targets_panel = input.targets.iter().any(|t| t.parameter.is_panel_bending());
    if panel_fit != targets_panel
        || (panel_fit
            && (!input.replace_existing
                || input.policy.sensitivity != SensitivityMode::FiniteDifference
                || input
                    .targets
                    .iter()
                    .any(|t| !t.parameter.is_panel_bending() && !t.parameter.is_membrane())))
    {
        return Err(invalid(
            "directional bending identification requires schema /6, at least one existing panel coefficient, explicit replace_existing and finite_difference sensitivity; only scalar membrane coefficients may be fitted alongside it",
        ));
    }
    if (input.material.membrane_relaxation.is_some() && !history)
        || (!parallel
            && input
                .material
                .structure
                .contains_key("membrane_plasticity_model"))
        || input
            .material
            .structure
            .contains_key("membrane_damage_model")
        || input
            .material
            .structure
            .contains_key("bending_plasticity_model")
    {
        return Err(invalid(
            "cylinder scalar calibration cannot erase existing viscoelastic or plastic history laws",
        ));
    }
    if parallel
        && (!input
            .material
            .structure
            .contains_key("membrane_plasticity_model")
            || input
                .material
                .membrane_relaxation
                .as_ref()
                .is_none_or(|law| law.parallel_plasticity.is_none())
            || input.targets.iter().any(|target| {
                if joint_fit {
                    !target.parameter.is_plastic() && !target.parameter.is_maxwell()
                } else if plastic_fit {
                    !target.parameter.is_plastic()
                } else {
                    !target.parameter.is_maxwell()
                }
            }))
    {
        return Err(invalid(if joint_fit {
            "cylinder calibration /5 requires an explicitly qualified parallel permanent-set/Maxwell network and only selected plastic or named Maxwell targets; the elastic tensor and all unselected coefficients remain fixed"
        } else if plastic_fit {
            "cylinder calibration /4 requires an explicitly qualified parallel permanent-set/Maxwell network and only selected plastic yield/hardening targets; the complete Maxwell law and elastic tensor remain fixed"
        } else {
            "cylinder calibration /3 requires an explicitly qualified parallel permanent-set/Maxwell network and only named Maxwell targets; the elastic tensor and all plastic coefficients remain fixed"
        }));
    }
    if joint_fit
        && (!input
            .targets
            .iter()
            .any(|target| target.parameter.is_plastic())
            || !input
                .targets
                .iter()
                .any(|target| target.parameter.is_maxwell()))
    {
        return Err(invalid(
            "cylinder calibration /5 requires at least one plastic and one exact-branch Maxwell target; use /3 or /4 for a single family",
        ));
    }
    if !plastic_fit
        && input
            .targets
            .iter()
            .any(|target| target.parameter.is_plastic())
    {
        return Err(invalid(
            "plastic yield/hardening targets require cylinder calibration /4 or /5",
        ));
    }
    if plastic_fit && !input.replace_existing {
        return Err(invalid(
            "cylinder calibration /4 or /5 requires source-complete existing plastic observations and explicit replace_existing",
        ));
    }
    let policy = &input.policy;
    if history {
        let law = input.material.membrane_relaxation.as_ref().ok_or_else(|| {
            invalid("history-aware cylinder calibration requires an explicitly source-qualified Maxwell law")
        })?;
        if (law.parallel_plasticity.is_some() && !parallel)
            || policy
                .max_time_scaled
                .is_none_or(|value| !value.is_finite() || value <= 0.0)
            || policy.sensitivity != SensitivityMode::FiniteDifference
        {
            return Err(invalid(
                "history-aware cylinder calibration requires finite_difference sensitivity and positive max_time_scaled; a parallel plastic network additionally requires schema /3, /4 or /5",
            ));
        }
        validate_history_conditions(input, law)?;
    } else if policy.max_time_scaled.is_some()
        || input
            .targets
            .iter()
            .any(|target| target.parameter.is_maxwell() || target.branch_id.is_some())
    {
        return Err(invalid(
            "Maxwell targets, branch_id and max_time_scaled require a supported history-aware cylinder calibration schema",
        ));
    }
    if [
        policy.max_rms_scaled,
        policy.max_peak_scaled,
        policy.max_mesh_scaled,
        policy.min_excitation_pivot,
    ]
    .iter()
    .any(|v| !v.is_finite() || *v <= 0.0)
        || policy.min_excitation_pivot >= 1.0
        || !(1..=80).contains(&policy.max_iterations)
        || !(1..=32_768).contains(&policy.max_forward_solves)
    {
        return Err(invalid(
            "invalid cylinder residual, mesh-refinement, excitation or bounded-work policy",
        ));
    }

    let mut target_kinds = BTreeSet::new();
    let mut fits_membrane = false;
    let mut fits_bending = false;
    for target in &input.targets {
        if !target_kinds.insert((target.parameter, target.branch_id.as_deref())) {
            return Err(invalid(format!(
                "duplicate cylinder calibration target {}",
                target.parameter.key()
            )));
        }
        if target.parameter.is_maxwell() {
            let mut law = input
                .material
                .membrane_relaxation
                .clone()
                .ok_or_else(|| invalid("Maxwell target requires an existing source law"))?;
            if target
                .branch_id
                .as_ref()
                .is_none_or(|id| id.trim().is_empty() || id.len() > 512)
                || target_quantity_mut(&mut law, target).is_none()
            {
                return Err(invalid(
                    "Maxwell target requires an exact existing branch_id; stiffness ratios apply only to proportional branches",
                ));
            }
        } else if target.branch_id.is_some() {
            return Err(invalid("scalar cylinder targets must omit branch_id"));
        }
        if target.parameter.is_plastic()
            && !input
                .material
                .properties
                .contains_key(target.parameter.key())
        {
            return Err(invalid(
                "plastic cylinder targets require an existing source-qualified observation; missing coefficients are not fabricated",
            ));
        }
        let [lo, hi] = target.bounds;
        if !lo.is_finite()
            || !hi.is_finite()
            || hi <= lo
            || !(hi - lo).is_finite()
            || (target.parameter.requires_positive_lower_bound() && lo <= 0.0)
            || (target.parameter.is_hardening() && lo < 0.0)
        {
            return Err(invalid(format!(
                "cylinder target {} requires finite bounds [lo, hi] with hi > lo{}",
                target.parameter.key(),
                if target.parameter.requires_positive_lower_bound() {
                    " and lo > 0"
                } else if target.parameter.is_hardening() {
                    " and lo >= 0"
                } else {
                    ""
                }
            )));
        }
        if target.parameter == TargetKind::BendingRigidity {
            fits_bending = true;
        } else if target.parameter.is_membrane() {
            fits_membrane = true;
        }
        if !input.replace_existing
            && (target.parameter.is_maxwell()
                || input
                    .material
                    .properties
                    .contains_key(target.parameter.key()))
        {
            return Err(invalid(format!(
                "cylinder calibration would replace existing {}; explicit replace_existing is required",
                target.parameter.key()
            )));
        }
    }
    if fits_membrane && input.material.membrane_response.is_some() {
        return Err(invalid(
            "cylinder scalar membrane identification cannot discard an existing nonlinear membrane_response",
        ));
    }
    if fits_bending && input.material.structure.contains_key("bending_model") {
        return Err(invalid(
            "cylinder scalar bending_rigidity identification cannot discard an existing directional bending_response",
        ));
    }

    let allow_obs = input.allow_estimated_observations;
    let mass_kg_m2 = input.material.mechanical_areal_density(allow_obs)?;
    let resolved = textile_import::catalog()?.resolve(&Selection {
        id: input.material.id.clone(),
        record: Some(input.material.clone()),
        allow_estimates: allow_obs,
        ..Selection::default()
    })?;
    if history {
        // Validate the complete original law and its equilibrium binding before replacing any
        // selected quantities; fixed branches retain their ordinary evidence-admission policy.
        resolved.membrane_relaxation()?;
        if parallel && resolved.membrane_plasticity()?.is_none() {
            return Err(invalid(
                "cylinder calibration /3, /4 or /5 lacks its qualified permanent-set branch",
            ));
        }
    }
    // Untargeted constitutive laws are the same source-qualified authority used by the public
    // forward experiment and the published selection, never a scalar surrogate during fitting.
    let membrane_response = resolved.membrane_response()?;
    let panel_bending = resolved.bending_response()?;
    if panel_fit {
        let matrix = panel_bending
            .ok_or_else(|| invalid("directional bending identification requires an existing source-qualified complete bending_model"))?
            .matrix();
        let bounds = |kind: TargetKind, fixed: f64| {
            input
                .targets
                .iter()
                .find(|target| target.parameter == kind)
                .map_or([fixed, fixed], |target| target.bounds)
        };
        let warp = bounds(TargetKind::BendingWarp, matrix[0][0]);
        let weft = bounds(TargetKind::BendingWeft, matrix[1][1]);
        let coupling = bounds(TargetKind::BendingCoupling, matrix[0][1]);
        let twist = bounds(TargetKind::BendingTwist, matrix[2][2]);
        let greatest_coupling = coupling[0].abs().max(coupling[1].abs());
        BendingTensor::new(warp[0], weft[0], greatest_coupling, twist[0]).map_err(|_| {
            invalid(
                "the entire declared directional bending parameter box must be positive-definite",
            )
        })?;
    }
    let reference_moduli = membrane_response
        .as_ref()
        .map(CompiledMembrane::reference_moduli)
        .transpose()?;
    let membrane_value = |index, key, unit| {
        reference_moduli.map_or_else(
            || input.material.require(key, unit, allow_obs),
            |values| Ok(values[index]),
        )
    };
    let find_target = |kind: TargetKind| {
        input
            .targets
            .iter()
            .find(|t| t.parameter == kind)
            .map(|t| t.bounds)
    };
    let warp_bounds = match find_target(TargetKind::WarpStiffness) {
        Some(b) => b,
        None => {
            let v = membrane_value(0, "warp_stiffness", "N/m")?;
            [v, v]
        }
    };
    let weft_bounds = match find_target(TargetKind::WeftStiffness) {
        Some(b) => b,
        None => {
            let v = membrane_value(1, "weft_stiffness", "N/m")?;
            [v, v]
        }
    };
    let nu_bounds = match find_target(TargetKind::PoissonWarpWeft) {
        Some(b) => b,
        None => {
            let v = membrane_value(2, "poisson_warp_weft", "1")?;
            [v, v]
        }
    };
    let shear_bounds = match find_target(TargetKind::ShearStiffness) {
        Some(b) => b,
        None => {
            let v = membrane_value(3, "shear_stiffness", "N/m")?;
            [v, v]
        }
    };
    let bending_bounds = match find_target(TargetKind::BendingRigidity) {
        Some(b) => b,
        None => {
            let v = if input.material.properties.contains_key("bending_rigidity") {
                let b = input
                    .material
                    .require("bending_rigidity", "N*m", allow_obs)?;
                if b < 0.0 {
                    return Err(out_of_range("bending_rigidity must be nonnegative"));
                }
                b
            } else {
                0.0
            };
            [v, v]
        }
    };

    let nu_abs_max = nu_bounds[0].abs().max(nu_bounds[1].abs());
    if warp_bounds[0] <= 0.0
        || weft_bounds[0] <= 0.0
        || shear_bounds[0] <= 0.0
        || nu_abs_max * nu_abs_max * weft_bounds[1] / warp_bounds[0] >= 1.0
    {
        return Err(invalid(
            "the entire declared orthotropic parameter box must be positive-definite",
        ));
    }
    Membrane::orthotropic(
        warp_bounds[0],
        weft_bounds[0],
        nu_bounds[0],
        shear_bounds[0],
        1.0,
    )
    .validate()?;
    Membrane::orthotropic(
        warp_bounds[0],
        weft_bounds[1],
        nu_bounds[1],
        shear_bounds[0],
        1.0,
    )
    .validate()?;

    let needs_self_contact = input.experiments.iter().any(|e| e.fixture.self_contact);
    let self_contact = if needs_self_contact {
        let thickness_m = resolved.unloaded_thickness()?.value;
        let mu_self = input.material.require("friction_self", "1", allow_obs)?;
        if mu_self < 0.0 {
            return Err(out_of_range("friction_self must be nonnegative"));
        }
        Some((thickness_m, mu_self))
    } else {
        None
    };

    let total_observations: usize = input.experiments.iter().map(|e| e.observations.len()).sum();
    if total_observations > 64 {
        return Err(invalid(
            "cylinder calibration admits at most 64 observed states across all experiments",
        ));
    }

    let mut exp_ids = BTreeSet::new();
    let mut obs_ids = BTreeSet::new();
    let mut fit_channels = 0usize;
    for experiment in &input.experiments {
        validate_loading_counts(
            &experiment.fixture,
            &experiment.loading,
            &input.controls,
            false,
        )?;
        if history {
            validate_history_start(&experiment.fixture, &experiment.loading)?;
        }
        let mut doubled = experiment.fixture.clone();
        doubled.cells = doubled.cells.map(|n| n * 2);
        doubled.validate().map_err(|_| {
            invalid(
                "inverse cylinder meshes must permit doubling [2 * n_theta, 2 * n_z] within the 64x32 and 1024-cell forward limit",
            )
        })?;
        validate_loading_counts(&doubled, &experiment.loading, &input.controls, false)?;
        if history {
            validate_loading_counts(&doubled, &experiment.loading, &input.controls, true)?;
        }
        audit_protocol(
            &experiment.fixture,
            &experiment.loading,
            experiment.nominal_protocol.as_ref(),
            None,
        )?;
        if experiment.id.trim().is_empty()
            || !exp_ids.insert(&experiment.id)
            || !input.material.sources.contains_key(&experiment.source)
            || experiment.observations.is_empty()
            || (experiment.evidence == Evidence::Estimate && !allow_obs)
        {
            return Err(invalid(
                "cylinder experiment needs a unique ID, retained material source, observations and admitted evidence",
            ));
        }
        let any_net_compression = experiment.loading.iter().any(|w| {
            experiment.fixture.pretension_displacement_m + w.axial_displacement_m - w.clamp_slip_m
                < -1e-12
        });
        if any_net_compression && bending_bounds[0] <= 0.0 && panel_bending.is_none() {
            return Err(invalid(
                "cylinder axial compression below nominal_free_height_m requires positive bending_rigidity or a BendingTensor across the entire search domain",
            ));
        }
        let mut seen_waypoints = BTreeSet::new();
        for obs in &experiment.observations {
            if obs.id.trim().is_empty()
                || !obs_ids.insert(&obs.id)
                || obs.waypoint_index >= experiment.loading.len()
                || !seen_waypoints.insert(obs.waypoint_index)
                || obs.channel_count() == 0
            {
                return Err(invalid(
                    "cylinder observation needs a unique ID, valid unique waypoint_index and at least one measured channel",
                ));
            }
            for ch in [&obs.force_n, &obs.torque_nm].into_iter().flatten() {
                if !ch.value.is_finite() || !ch.scale.is_finite() || ch.scale <= 0.0 {
                    return Err(invalid(
                        "cylinder force and torque channels require finite values and positive residual scales",
                    ));
                }
            }
            if let Some(radius) = &obs.mean_mid_radius_m
                && (!radius.value.is_finite()
                    || radius.value <= 0.0
                    || !radius.scale.is_finite()
                    || radius.scale <= 0.0)
            {
                return Err(invalid(
                    "cylinder mean_mid_radius_m channel requires positive finite value and scale",
                ));
            }
            if experiment.partition == Partition::Fit {
                fit_channels += obs.channel_count();
            }
        }
    }
    if fit_channels < input.targets.len() {
        return Err(invalid(
            "cylinder calibration requires at least one measured FIT channel per target parameter",
        ));
    }

    for fit in input
        .experiments
        .iter()
        .filter(|e| e.partition == Partition::Fit)
    {
        for check in input
            .experiments
            .iter()
            .filter(|e| e.partition == Partition::Check)
        {
            let fit_source = &input.material.sources[&fit.source].reference;
            let check_source = &input.material.sources[&check.source].reference;
            let same_grain = fit.fixture.warp_axis == check.fixture.warp_axis
                || fit.fixture.warp_axis == check.fixture.warp_axis.map(|v| -v);
            let same_loading = fit.loading.len() == check.loading.len()
                && fit.loading.iter().zip(&check.loading).all(|(a, b)| {
                    a.time_s == b.time_s
                        && a.axial_displacement_m == b.axial_displacement_m
                        && a.rotation_deg == b.rotation_deg
                        && a.clamp_slip_m == b.clamp_slip_m
                });
            if fit_source == check_source
                && fit.fixture.holder_radius_m == check.fixture.holder_radius_m
                && fit.fixture.nominal_free_height_m == check.fixture.nominal_free_height_m
                && fit.fixture.pretension_displacement_m == check.fixture.pretension_displacement_m
                && same_grain
                && same_loading
            {
                return Err(invalid(
                    "FIT and CHECK reuse the same source acquisition, fixture, grain axis and loading protocol; renamed rows or changed meshes do not establish independent held-out evidence",
                ));
            }
        }
    }

    if input.policy.sensitivity == SensitivityMode::Adjoint {
        if membrane_response.is_some() || panel_bending.is_some() {
            return Err(invalid(
                "adjoint cylinder sensitivity supports homogeneous scalar orthotropic membrane and hinge bending only; nonlinear membrane or directional panel-bending laws require finite_difference sensitivity",
            ));
        }
        if input
            .experiments
            .iter()
            .filter(|e| e.partition == Partition::Fit)
            .any(|e| e.loading.len() != 1 || e.fixture.self_contact)
        {
            return Err(invalid(
                "adjoint cylinder sensitivity requires static single-waypoint FIT experiments without self-contact; multi-waypoint dynamic trajectories or self-contact require finite_difference sensitivity",
            ));
        }
    }

    Ok(Baseline {
        mass_kg_m2,
        warp_n_m: 0.5 * (warp_bounds[0] + warp_bounds[1]),
        weft_n_m: 0.5 * (weft_bounds[0] + weft_bounds[1]),
        poisson: 0.5 * (nu_bounds[0] + nu_bounds[1]),
        shear_n_m: 0.5 * (shear_bounds[0] + shear_bounds[1]),
        bending_nm: 0.5 * (bending_bounds[0] + bending_bounds[1]),
        membrane_response,
        panel_bending,
        self_contact,
        relaxation: input.material.membrane_relaxation.clone(),
    })
}

fn validate_history_conditions(input: &Input, law: &Relaxation) -> Result<(), Refusal> {
    if ["specimen_id", "conditioning"].iter().any(|key| {
        law.conditions
            .get(*key)
            .is_none_or(|value| value.trim().is_empty())
    }) {
        return Err(invalid(
            "history-aware cylinder identification needs an exact Maxwell specimen_id and conditioning",
        ));
    }
    let matches = |conditions: &BTreeMap<String, String>| {
        law.conditions
            .iter()
            .all(|(key, value)| conditions.get(key) == Some(value))
    };
    if !matches(&input.conditions) {
        return Err(invalid(
            "cylinder acquisition conditions must match the source Maxwell specimen and conditioning",
        ));
    }
    let mut conditions = Vec::new();
    if let Some(response) = &input.material.membrane_response {
        conditions.extend([
            &response.warp.conditions,
            &response.weft.conditions,
            &response.shear.conditions,
            &response.coupling.conditions,
        ]);
        if let Some(area) = &response.area_response {
            conditions.extend([&area.quadratic.conditions, &area.log_squared.conditions]);
        }
    } else {
        for key in [
            "warp_stiffness",
            "weft_stiffness",
            "poisson_warp_weft",
            "shear_stiffness",
        ] {
            conditions.push(&input.material.properties.get(key)
                .ok_or_else(|| invalid("history-aware cylinder calibration needs characterized equilibrium properties"))?.conditions);
        }
    }
    for branch in &law.branches {
        conditions.extend([
            &branch.stiffness_ratio.conditions,
            &branch.relaxation_time.conditions,
        ]);
    }
    for branch in &law.orthotropic_branches {
        conditions.extend([
            &branch.stiffness.warp.conditions,
            &branch.stiffness.weft.conditions,
            &branch.stiffness.coupling.conditions,
            &branch.stiffness.shear.conditions,
            &branch.relaxation_time.conditions,
        ]);
    }
    if conditions
        .into_iter()
        .any(|conditions| !matches(conditions))
    {
        return Err(invalid(
            "cylinder Maxwell branches and equilibrium observations must share the declared specimen and conditioning",
        ));
    }
    Ok(())
}

fn physical<const N: usize>(input: &Input, p: [f64; N]) -> [f64; N] {
    std::array::from_fn(|i| {
        let [lo, hi] = input.targets[i].bounds;
        (hi - lo).mul_add(p[i], lo)
    })
}

struct Evaluation {
    residuals: Vec<f64>,
    sse: f64,
    adjoint_solvers: Vec<Solver>,
}

fn append_observation_residuals(obs: &Observation, state: &State, residuals: &mut Vec<f64>) {
    if let Some(force) = &obs.force_n {
        residuals.push((state.tare_adjusted_force_n - force.value) / force.scale);
    }
    if let Some(torque) = &obs.torque_nm {
        residuals.push((state.tare_adjusted_torque_nm - torque.value) / torque.scale);
    }
    if let Some(radius) = &obs.mean_mid_radius_m {
        residuals.push((state.mid_radius_range_m[2] - radius.value) / radius.scale);
    }
}

fn evaluate_fit<const N: usize>(
    input: &Input,
    p: [f64; N],
    budget: &mut Budget<'_>,
) -> Result<Evaluation, ForwardFailure> {
    let parameters = physical(input, p);
    let keep_solvers = input.policy.sensitivity == SensitivityMode::Adjoint;
    let mut residuals = Vec::new();
    let mut adjoint_solvers = Vec::new();
    for experiment in input
        .experiments
        .iter()
        .filter(|e| e.partition == Partition::Fit)
    {
        let run = match budget.execute(
            experiment,
            &experiment.fixture,
            &parameters,
            budget.inherited_domain,
            keep_solvers,
            false,
        ) {
            Ok(run) => run,
            Err(failure @ ForwardFailure::Trial(_)) => {
                budget.recovery.refused_forward_solves += 1;
                return Err(failure);
            }
            Err(failure) => return Err(failure),
        };
        for obs in &experiment.observations {
            append_observation_residuals(
                obs,
                &run.waypoint_states[obs.waypoint_index],
                &mut residuals,
            );
        }
        if let Some(solver) = run.static_solver {
            adjoint_solvers.push(solver);
        }
    }
    let sse = residuals.iter().map(|v| v * v).sum::<f64>();
    if !sse.is_finite() {
        return Err(invalid("cylinder calibration objective overflow").into());
    }
    Ok(Evaluation {
        residuals,
        sse,
        adjoint_solvers,
    })
}

fn adjoint_jacobian<const N: usize>(
    input: &Input,
    p: [f64; N],
    budget: &mut Budget<'_>,
    eval: &mut Evaluation,
) -> Result<Vec<[f64; N]>, Refusal> {
    if budget.baseline.membrane_response.is_some()
        || budget.baseline.panel_bending.is_some()
        || budget.baseline.relaxation.is_some()
    {
        return Err(invalid(
            "adjoint cylinder Jacobian requires homogeneous scalar orthotropic membrane and hinge bending",
        ));
    }
    let phys = physical(input, p);
    let coeffs = budget.baseline.apply(&input.targets, &phys)?;
    let target_row =
        |grad: crate::adjoint::ConstitutiveGradient, scale: f64| -> Result<[f64; N], Refusal> {
            let d_ortho = crate::adjoint::orthotropic_chain_rule(
                coeffs.warp_n_m,
                coeffs.weft_n_m,
                coeffs.poisson,
                coeffs.shear_n_m,
                grad.dq,
            )?;
            let row = std::array::from_fn(|k| {
                let deriv = match input.targets[k].parameter {
                    TargetKind::WarpStiffness => d_ortho[0],
                    TargetKind::WeftStiffness => d_ortho[1],
                    TargetKind::PoissonWarpWeft => d_ortho[2],
                    TargetKind::ShearStiffness => d_ortho[3],
                    TargetKind::BendingRigidity => grad.d_bending,
                    TargetKind::MaxwellStiffnessRatio
                    | TargetKind::MaxwellRelaxationTime
                    | TargetKind::BendingWarp
                    | TargetKind::BendingWeft
                    | TargetKind::BendingCoupling
                    | TargetKind::BendingTwist
                    | TargetKind::MembraneYieldWarp
                    | TargetKind::MembraneYieldWeft
                    | TargetKind::MembraneYieldShear
                    | TargetKind::MembraneHardeningWarp
                    | TargetKind::MembraneHardeningWeft
                    | TargetKind::MembraneHardeningShear => {
                        unreachable!("history and directional bending require finite differences")
                    }
                };
                let [lo, hi] = input.targets[k].bounds;
                deriv * (hi - lo) / scale
            });
            if row.iter().any(|v| !v.is_finite()) {
                return Err(invalid("cylinder adjoint sensitivity overflow"));
            }
            Ok(row)
        };
    let mut rows = Vec::with_capacity(eval.residuals.len());
    let mut solvers = eval.adjoint_solvers.iter_mut();
    for experiment in input
        .experiments
        .iter()
        .filter(|e| e.partition == Partition::Fit)
    {
        if experiment.loading.len() != 1 || experiment.fixture.self_contact {
            return Err(invalid(
                "adjoint cylinder Jacobian requires static single-waypoint FIT experiments without self-contact",
            ));
        }
        let solver = solvers.next().ok_or_else(|| {
            invalid("missing converged static cylinder solver state for adjoint sensitivity")
        })?;
        let [n_theta, n_z] = experiment.fixture.cells;
        let n_verts = n_theta * (n_z + 1);
        if solver.x.len() != n_verts {
            return Err(invalid(
                "cylinder adjoint solver topology mismatch against experiment fixture",
            ));
        }
        let upper_start = n_z * n_theta;
        let mid_start = (n_z / 2) * n_theta;
        let mut force_weights = None;
        let mut torque_weights = None;
        for obs in &experiment.observations {
            if let Some(ch) = &obs.force_n {
                let weights = force_weights.get_or_insert_with(|| {
                    let mut w = vec![Vec3::ZERO; n_verts];
                    for slot in &mut w[upper_start..upper_start + n_theta] {
                        *slot = Vec3::new(0.0, 0.0, 1.0);
                    }
                    w
                });
                let grad = solver.reaction_gradient(weights)?;
                budget.adjoint_solves += 1;
                rows.push(target_row(grad, ch.scale)?);
            }
            if let Some(ch) = &obs.torque_nm {
                let weights = torque_weights.get_or_insert_with(|| {
                    let mut w = vec![Vec3::ZERO; n_verts];
                    for i in 0..n_theta {
                        let idx = experiment.fixture.rotating_holder.index() * upper_start + i;
                        let pos = solver.x[idx];
                        w[idx] = Vec3::new(-pos.y, pos.x, 0.0);
                    }
                    w
                });
                let grad = solver.reaction_gradient(weights)?;
                budget.adjoint_solves += 1;
                rows.push(target_row(grad, ch.scale)?);
            }
            if let Some(ch) = &obs.mean_mid_radius_m {
                let mut dj_dx = vec![Vec3::ZERO; n_verts];
                let inv_n = 1.0 / (n_theta as f64);
                for i in 0..n_theta {
                    let pos = solver.x[mid_start + i];
                    let r = det::hypot(pos.x, pos.y);
                    if !r.is_finite() || r <= 0.0 {
                        return Err(invalid(
                            "degenerate cylinder mid-height radius in adjoint sensitivity",
                        ));
                    }
                    dj_dx[mid_start + i] = Vec3::new(pos.x / r, pos.y / r, 0.0) * inv_n;
                }
                let grad = solver.constitutive_gradient(&dj_dx, [0.0; 4], 0.0)?;
                budget.adjoint_solves += 1;
                rows.push(target_row(grad, ch.scale)?);
            }
        }
    }
    if solvers.next().is_some() || rows.len() != eval.residuals.len() {
        return Err(invalid(
            "cylinder adjoint Jacobian row count does not match FIT residual count",
        ));
    }
    Ok(rows)
}

fn jacobian<const N: usize>(
    input: &Input,
    p: [f64; N],
    budget: &mut Budget<'_>,
    center: Option<&Evaluation>,
) -> Result<Vec<[f64; N]>, Refusal> {
    let mut rows = Vec::new();
    let mut computed_center = None;
    for j in 0..N {
        let mut delta = 1e-4_f64;
        let mut admissible = [None, None];
        let mut refused = None;
        let mut column = None;
        if let Some(middle) = center {
            // Forward/backward finite difference reusing the already-evaluated center point during LM steps.
            for attempt in 0..=8 {
                let first = if p[j] + delta <= 1.0 {
                    (p[j] + delta).min(1.0)
                } else {
                    (p[j] - delta).max(0.0)
                };
                let second = if p[j] + delta <= 1.0 {
                    (p[j] - delta).max(0.0)
                } else {
                    (p[j] + delta).min(1.0)
                };
                for coordinate in [first, second] {
                    if (coordinate - p[j]).abs() == 0.0 {
                        continue;
                    }
                    let mut probe = p;
                    probe[j] = coordinate;
                    match evaluate_fit(input, probe, budget) {
                        Ok(neighbor) => {
                            column = Some(
                                middle
                                    .residuals
                                    .iter()
                                    .zip(&neighbor.residuals)
                                    .map(|(a, b)| (b - a) / (coordinate - p[j]))
                                    .collect::<Vec<_>>(),
                            );
                            break;
                        }
                        Err(ForwardFailure::Trial(r)) => {
                            refused = Some(r);
                        }
                        Err(ForwardFailure::Fatal(r)) => return Err(r),
                    }
                }
                if column.is_some() {
                    break;
                }
                if attempt < 8 {
                    delta *= 0.5;
                    budget.recovery.sensitivity_halvings += 1;
                }
            }
            if column.is_none() {
                return Err(refused.unwrap_or_else(|| {
                    invalid("cylinder sensitivity has no distinct admissible neighboring state")
                }));
            }
        } else {
            // Central difference at the final solution for second-order excitation certification.
            for attempt in 0..=8 {
                let coordinates = [(p[j] - delta).max(0.0), (p[j] + delta).min(1.0)];
                let mut pair = [None, None];
                for (side, coordinate) in coordinates.into_iter().enumerate() {
                    let mut probe = p;
                    probe[j] = coordinate;
                    match evaluate_fit(input, probe, budget) {
                        Ok(value) => pair[side] = Some((coordinate, value)),
                        Err(ForwardFailure::Trial(r)) => {
                            refused = Some(r);
                        }
                        Err(ForwardFailure::Fatal(r)) => return Err(r),
                    }
                }
                if let [Some((lo, left)), Some((hi, right))] = &pair
                    && (hi - lo).abs() > 0.0
                {
                    column = Some(
                        left.residuals
                            .iter()
                            .zip(&right.residuals)
                            .map(|(a, b)| (b - a) / (hi - lo))
                            .collect::<Vec<_>>(),
                    );
                    break;
                }
                for (retained, candidate) in admissible.iter_mut().zip(pair) {
                    if candidate.as_ref().is_some_and(|(q, _)| *q != p[j]) {
                        *retained = candidate;
                    }
                }
                if attempt < 8 {
                    delta *= 0.5;
                    budget.recovery.sensitivity_halvings += 1;
                }
            }
        }
        let column = if let Some(column) = column {
            column
        } else {
            let Some((coordinate, neighbor)) = admissible
                .iter()
                .flatten()
                .min_by(|a, b| (a.0 - p[j]).abs().total_cmp(&(b.0 - p[j]).abs()))
            else {
                return Err(refused.unwrap_or_else(|| {
                    invalid("cylinder sensitivity has no distinct admissible neighboring state")
                }));
            };
            if computed_center.is_none() {
                computed_center =
                    Some(evaluate_fit(input, p, budget).map_err(ForwardFailure::refusal)?);
            }
            let middle = computed_center
                .as_ref()
                .ok_or_else(|| invalid("cylinder sensitivity requires an admitted center state"))?;
            budget.recovery.one_sided_sensitivity_columns += 1;
            middle
                .residuals
                .iter()
                .zip(&neighbor.residuals)
                .map(|(a, b)| (b - a) / (coordinate - p[j]))
                .collect()
        };
        if rows.is_empty() {
            rows = vec![[0.0; N]; column.len()];
        }
        for (row, value) in rows.iter_mut().zip(column) {
            row[j] = value;
        }
    }
    if rows.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("cylinder sensitivity overflow"));
    }
    Ok(rows)
}

fn norms<const N: usize>(j: &[[f64; N]]) -> [f64; N] {
    std::array::from_fn(|k| j.iter().map(|row| row[k] * row[k]).sum::<f64>().sqrt())
}

/// Nonnegative maximum over an iterator that propagates any `NaN` rather than absorbing it into `0.0`.
fn max_or_nan(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut best = 0.0_f64;
    for v in values {
        if v.is_nan() {
            return f64::NAN;
        }
        if v > best {
            best = v;
        }
    }
    best
}

fn gradient<const N: usize>(p: [f64; N], j: &[[f64; N]], e: &Evaluation) -> f64 {
    let scales = norms(j);
    max_or_nan((0..N).map(|k| {
        let value = j
            .iter()
            .zip(&e.residuals)
            .map(|(row, r)| row[k] * r)
            .sum::<f64>();
        let projected = if (p[k] <= 0.0 && value > 0.0) || (p[k] >= 1.0 && value < 0.0) {
            0.0
        } else {
            value
        };
        if scales[k] == 0.0 {
            0.0
        } else {
            projected.abs() / (scales[k] * (1.0 + e.sse.sqrt()))
        }
    }))
}

fn excitation<const N: usize>(j: &[[f64; N]]) -> f64 {
    let scales = norms(j);
    if scales.iter().any(|s| !s.is_finite() || *s <= 1e-10) {
        return 0.0;
    }
    let mut lower = [[0.0; N]; N];
    let mut pivot = 1.0_f64;
    for i in 0..N {
        for k in 0..=i {
            let dot = j
                .iter()
                .map(|row| (row[i] / scales[i]) * (row[k] / scales[k]))
                .sum::<f64>();
            let value = dot - (0..k).map(|n| lower[i][n] * lower[k][n]).sum::<f64>();
            if i == k {
                if !value.is_finite() || value <= 0.0 {
                    return 0.0;
                }
                lower[i][k] = value.sqrt();
                pivot = pivot.min(value);
            } else {
                lower[i][k] = value / lower[k][k];
            }
        }
    }
    pivot
}

type SearchOutcome<const N: usize> = (Start, [f64; N], Evaluation, Option<Vec<[f64; N]>>);

fn search<const N: usize>(
    input: &Input,
    initial: f64,
    mut p: [f64; N],
    max_iterations: usize,
    budget: &mut Budget<'_>,
) -> Result<SearchOutcome<N>, Refusal> {
    let mut e = evaluate_fit(input, p, budget).map_err(ForwardFailure::refusal)?;
    let mut lambda = 1e-3_f64;
    let mut converged = false;
    let mut iterations = 0;
    let mut cached_adjoint_j = None;
    for _ in 0..max_iterations {
        iterations += 1;
        let j = match input.policy.sensitivity {
            SensitivityMode::FiniteDifference => jacobian(input, p, budget, Some(&e))?,
            SensitivityMode::Adjoint => adjoint_jacobian(input, p, budget, &mut e)?,
        };
        if gradient(p, &j, &e) < 1e-6 {
            converged = true;
            if input.policy.sensitivity == SensitivityMode::Adjoint {
                cached_adjoint_j = Some(j);
            }
            break;
        }
        let scales = norms(&j);
        if scales.iter().any(|s| *s <= 1e-10) {
            if input.policy.sensitivity == SensitivityMode::Adjoint {
                cached_adjoint_j = Some(j);
            }
            break;
        }
        let active: [bool; N] = std::array::from_fn(|k| {
            let g = j
                .iter()
                .zip(&e.residuals)
                .map(|(row, r)| row[k] * r)
                .sum::<f64>();
            (p[k] <= 0.0 && g > 0.0) || (p[k] >= 1.0 && g < 0.0)
        });
        let mut accepted = false;
        for _ in 0..10 {
            let mut rows: Vec<[f64; N]> = j
                .iter()
                .map(|row| {
                    std::array::from_fn(|k| if active[k] { 0.0 } else { row[k] / scales[k] })
                })
                .collect();
            let mut target: Vec<f64> = e.residuals.iter().map(|r| -r).collect();
            for k in 0..N {
                let mut row = [0.0; N];
                row[k] = if active[k] { 1.0 } else { lambda.sqrt() };
                rows.push(row);
                target.push(0.0);
            }
            let scaled = lstsq(&rows, &target);
            let mut step: [f64; N] = std::array::from_fn(|k| {
                if active[k] {
                    0.0
                } else {
                    scaled[k] / scales[k]
                }
            });
            let max = max_or_nan(step.iter().map(|v| v.abs()));
            if !max.is_finite() {
                return Err(invalid("cylinder inverse step overflow"));
            }
            if max > 0.25 {
                step.iter_mut().for_each(|v| *v *= 0.25 / max);
            }
            let candidate = std::array::from_fn(|k| (p[k] + step[k]).clamp(0.0, 1.0));
            let moved = max_or_nan((0..N).map(|k| (candidate[k] - p[k]).abs()));
            if !moved.is_finite() {
                return Err(invalid("cylinder inverse candidate is not finite"));
            }
            if moved < 1e-11 {
                converged = gradient(p, &j, &e) < 1e-4;
                break;
            }
            let trial = match evaluate_fit(input, candidate, budget) {
                Ok(trial) => trial,
                Err(ForwardFailure::Trial(_)) => {
                    lambda *= 10.0;
                    continue;
                }
                Err(ForwardFailure::Fatal(r)) => return Err(r),
            };
            if trial.sse < e.sse {
                p = candidate;
                e = trial;
                lambda = (lambda * 0.2).max(1e-10);
                accepted = true;
                break;
            }
            lambda *= 10.0;
        }
        if !accepted {
            if input.policy.sensitivity == SensitivityMode::Adjoint {
                cached_adjoint_j = Some(j);
            }
            break;
        }
    }
    Ok((
        Start {
            initial_fraction: initial,
            parameters: physical(input, p).to_vec(),
            fit_sse: e.sse,
            converged,
            iterations,
        },
        p,
        e,
        cached_adjoint_j,
    ))
}

fn quality(values: &[f64]) -> Quality {
    Quality {
        components: values.len(),
        rms_scaled: (values.iter().map(|v| v * v).sum::<f64>() / values.len() as f64).sqrt(),
        peak_scaled: max_or_nan(values.iter().map(|v| v.abs())),
    }
}

/// Identify caller-declared canonical membrane/bending parameters from cylindrical-holder experiments.
///
/// Every trial solves the actual 3D cylindrical-holder model (`R_mesh` isometric chord wrap,
/// `L_0 + Δz_pre + Δz - u_slip`, tare subtraction, and `warp_axis` rotation). Three deterministic
/// starts refined on the reported doubled mesh, local sensitivity excitation, coarse-to-doubled-mesh
/// stability, held-out `CHECK` verification, and `fitted_green_strain_range` replay are publication gates.
///
/// # Errors
/// Invalid geometry, source, evidence or parameter-box input, exhausted `max_forward_solves`,
/// or a non-recoverable forward failure. Inadequate fits return `Ok(Report)` with `accepted = false`
/// and `selection = None`.
pub fn calibrate(input: &Input) -> Result<Report, Refusal> {
    let baseline = resolve_baseline_and_validate(input)?;
    match input.targets.len() {
        1 => calibrate_n::<1>(input, baseline),
        2 => calibrate_n::<2>(input, baseline),
        3 => calibrate_n::<3>(input, baseline),
        4 => calibrate_n::<4>(input, baseline),
        5 => calibrate_n::<5>(input, baseline),
        _ => Err(invalid(
            "cylinder calibration supports 1..=5 target parameters",
        )),
    }
}

fn calibrate_n<const N: usize>(input: &Input, baseline: Baseline) -> Result<Report, Refusal> {
    let inherited_domain = fitted_domain(&input.material)?;
    if inherited_domain.is_some_and(|domain| !domain.contains([0.0; 3])) {
        return Err(invalid(
            "the inherited material domain must admit the undeformed reference state",
        ));
    }

    let mut budget = Budget {
        used: 0,
        adjoint_solves: 0,
        limit: input.policy.max_forward_solves,
        inherited_domain,
        baseline,
        input,
        recovery: SearchRecovery::default(),
    };

    // Coarse discretization error can otherwise be absorbed into the material coefficients while
    // the report describes a different, refined objective. Use coarse solutions only as initial
    // coordinates for the prediction mesh; both stages share every original work limit.
    let mut refined_input = input.clone();
    for experiment in &mut refined_input.experiments {
        experiment.fixture.cells = experiment.fixture.cells.map(|n| n * 2);
    }

    let mut starts = Vec::with_capacity(3);
    let mut coordinates = Vec::with_capacity(3);
    let mut evaluations = Vec::with_capacity(3);
    let mut cached_jacobians = Vec::with_capacity(3);
    for initial in [0.25, 0.5, 0.75] {
        let (coarse, p, _, _) = search::<N>(
            input,
            initial,
            [initial; N],
            input.policy.max_iterations,
            &mut budget,
        )?;
        let (mut start, p, eval, cached_j) = search::<N>(
            &refined_input,
            initial,
            p,
            input.policy.max_iterations - coarse.iterations,
            &mut budget,
        )?;
        start.iterations += coarse.iterations;
        starts.push(start);
        coordinates.push(p);
        evaluations.push(eval);
        cached_jacobians.push(cached_j);
    }
    let best = (0..starts.len())
        .min_by(|&a, &b| starts[a].fit_sse.total_cmp(&starts[b].fit_sse))
        .unwrap_or(0);
    let p = coordinates[best];
    let parameters = starts[best].parameters.clone();
    let j = match input.policy.sensitivity {
        SensitivityMode::FiniteDifference => jacobian(&refined_input, p, &mut budget, None)?,
        SensitivityMode::Adjoint => match cached_jacobians[best].take() {
            Some(j) => j,
            None => adjoint_jacobian(&refined_input, p, &mut budget, &mut evaluations[best])?,
        },
    };
    let pivot = excitation(&j);

    let mut reasons = Vec::new();
    if starts.iter().any(|s| !s.converged) {
        reasons.push("not all three bounded starts reached objective stationarity".into());
    }
    if p.iter().any(|v| *v <= 2e-4 || *v >= 1.0 - 2e-4) {
        reasons
            .push("best fit lies at a parameter bound; expand justified bounds and repeat".into());
    }
    if pivot < input.policy.min_excitation_pivot {
        reasons.push(format!(
            "FIT cylinder reactions do not independently excite all {} target parameters (pivot {:.3e} < {:.3e})",
            parameters.len(),
            pivot,
            input.policy.min_excitation_pivot
        ));
    }
    for (i, start) in starts.iter().enumerate() {
        if start.fit_sse <= starts[best].fit_sse + 1e-8 * (1.0 + starts[best].fit_sse)
            && coordinates[i]
                .iter()
                .zip(p)
                .any(|(a, b)| (a - b).abs() > 0.02)
        {
            reasons.push("equivalent FIT minima have materially different parameters".into());
            break;
        }
    }

    let mut predictions = Vec::new();
    let mut fit_errors = Vec::new();
    let mut check_errors = Vec::new();
    let mut check_strain_ranges = Vec::new();
    let mut mesh_peak = 0.0_f64;
    let mut time_peak = 0.0_f64;
    let mut ranges = [[0.0_f64; 2]; 3];

    for experiment in &input.experiments {
        let mut refined = experiment.fixture.clone();
        refined.cells = refined.cells.map(|n| n * 2);
        let coarse_run = budget.solve(experiment, &experiment.fixture, &parameters)?;
        let refined_run = budget.solve(experiment, &refined, &parameters)?;
        let temporal_run = input
            .policy
            .max_time_scaled
            .map(|_| budget.refined_time(experiment, &refined, &parameters, None))
            .transpose()?;

        if experiment.partition == Partition::Fit {
            merge_strain_range(&mut ranges, coarse_run.path_strain_range);
            merge_strain_range(&mut ranges, refined_run.path_strain_range);
            if let Some(run) = &temporal_run {
                merge_strain_range(&mut ranges, run.path_strain_range);
            }
        } else {
            check_strain_ranges.push(coarse_run.path_strain_range);
            check_strain_ranges.push(refined_run.path_strain_range);
            if let Some(run) = &temporal_run {
                check_strain_ranges.push(run.path_strain_range);
            }
        }

        for obs in &experiment.observations {
            let coarse_state = &coarse_run.waypoint_states[obs.waypoint_index];
            let state = refined_run.waypoint_states[obs.waypoint_index].clone();
            if let Some(run) = &temporal_run {
                let refined_state = &run.waypoint_states[obs.waypoint_index];
                for (channel, original, refined) in [
                    (
                        &obs.force_n,
                        state.tare_adjusted_force_n,
                        refined_state.tare_adjusted_force_n,
                    ),
                    (
                        &obs.torque_nm,
                        state.tare_adjusted_torque_nm,
                        refined_state.tare_adjusted_torque_nm,
                    ),
                    (
                        &obs.mean_mid_radius_m,
                        state.mid_radius_range_m[2],
                        refined_state.mid_radius_range_m[2],
                    ),
                ] {
                    if let Some(channel) = channel {
                        time_peak = time_peak.max((original - refined).abs() / channel.scale);
                    }
                }
            }
            let errors = if experiment.partition == Partition::Fit {
                &mut fit_errors
            } else {
                &mut check_errors
            };

            let force_residual_n = obs.force_n.as_ref().map(|ch| {
                mesh_peak = mesh_peak.max(
                    (state.tare_adjusted_force_n - coarse_state.tare_adjusted_force_n).abs()
                        / ch.scale,
                );
                let err = state.tare_adjusted_force_n - ch.value;
                errors.push(err / ch.scale);
                err
            });
            let torque_residual_nm = obs.torque_nm.as_ref().map(|ch| {
                mesh_peak = mesh_peak.max(
                    (state.tare_adjusted_torque_nm - coarse_state.tare_adjusted_torque_nm).abs()
                        / ch.scale,
                );
                let err = state.tare_adjusted_torque_nm - ch.value;
                errors.push(err / ch.scale);
                err
            });
            let mean_mid_radius_residual_m = obs.mean_mid_radius_m.as_ref().map(|ch| {
                mesh_peak = mesh_peak.max(
                    (state.mid_radius_range_m[2] - coarse_state.mid_radius_range_m[2]).abs()
                        / ch.scale,
                );
                let err = state.mid_radius_range_m[2] - ch.value;
                errors.push(err / ch.scale);
                err
            });

            predictions.push(Prediction {
                experiment: experiment.id.clone(),
                observation: obs.id.clone(),
                partition: experiment.partition,
                waypoint_index: obs.waypoint_index,
                protocol_audit: refined_run.protocol_audit.clone(),
                state,
                force_residual_n,
                torque_residual_nm,
                mean_mid_radius_residual_m,
            });
        }
    }

    ranges = budget
        .within_inherited_domain(StrainDomain::new(ranges)?)?
        .ranges();

    let fit = quality(&fit_errors);
    let check = (!check_errors.is_empty()).then(|| quality(&check_errors));

    if check_strain_ranges.iter().any(|actual| {
        actual
            .iter()
            .zip(ranges)
            .any(|(a, fitted)| a[0] < fitted[0] || a[1] > fitted[1])
    }) {
        reasons.push(
            "held-out CHECK cylinder states escape the FIT-only local strain domain; CHECK data cannot enlarge the fitted law's domain".into(),
        );
    }
    if check.is_none() {
        reasons.push(
            "an independent held-out CHECK cylinder experiment is required before publishing a material"
                .into(),
        );
    }
    for (name, q) in [("FIT", Some(&fit)), ("CHECK", check.as_ref())] {
        if let Some(q) = q
            && (!q.rms_scaled.is_finite()
                || !q.peak_scaled.is_finite()
                || q.rms_scaled > input.policy.max_rms_scaled
                || q.peak_scaled > input.policy.max_peak_scaled)
        {
            reasons.push(format!(
                "{name} cylinder force/torque/radius residuals exceed the declared model budget"
            ));
        }
    }
    if !mesh_peak.is_finite() || mesh_peak > input.policy.max_mesh_scaled {
        reasons.push(
            "doubling the cylinder mesh changes predictions beyond the declared numerical budget"
                .into(),
        );
    }
    let temporal_refinement = input
        .policy
        .max_time_scaled
        .map(|limit| TemporalRefinement {
            subdivision_factor: 2,
            max_step_s: input.controls.max_step_s,
            refined_max_step_s: input.controls.max_step_s * 0.5,
            peak_scaled: time_peak,
            accepted: time_peak.is_finite() && time_peak <= limit,
        });
    if temporal_refinement
        .as_ref()
        .is_some_and(|report| !report.accepted)
    {
        reasons.push("halving the cylinder time step changes predictions beyond the declared temporal budget".into());
    }

    let mut domain_replay_verified = false;
    if reasons.is_empty() {
        let domain = StrainDomain::new(ranges)?;
        'replay: for experiment in &input.experiments {
            for factor in [1usize, 2usize] {
                let mut fixture = experiment.fixture.clone();
                fixture.cells = fixture.cells.map(|n| n * factor);
                if let Err(refusal) = budget.replay(experiment, &fixture, &parameters, domain) {
                    if refusal.code == RefusalCode::BudgetExceeded {
                        return Err(refusal);
                    }
                    reasons.push(format!(
                        "fitted-domain replay failed for {} at mesh factor {factor}: {}; no domain was widened",
                        experiment.id, refusal.message
                    ));
                    break 'replay;
                }
            }
            if temporal_refinement.is_some() {
                let mut fixture = experiment.fixture.clone();
                fixture.cells = fixture.cells.map(|n| n * 2);
                if let Err(refusal) =
                    budget.refined_time(experiment, &fixture, &parameters, Some(domain))
                {
                    if refusal.code == RefusalCode::BudgetExceeded {
                        return Err(refusal);
                    }
                    reasons.push(format!(
                        "fitted-domain temporal replay failed for {}: {}; no domain was widened",
                        experiment.id, refusal.message
                    ));
                    break 'replay;
                }
            }
        }
        domain_replay_verified = reasons.is_empty();
    }

    let digest = sha256_hex(&serde_json::to_vec(input).map_err(invalid)?);
    let material = if reasons.is_empty() {
        let published_domain = budget.within_inherited_domain(StrainDomain::new(ranges)?)?;
        Some(publish(
            input,
            &budget.baseline,
            &digest,
            &parameters,
            published_domain.ranges(),
        )?)
    } else {
        None
    };
    let selection = material
        .as_ref()
        .map(|mat| {
            textile_import::catalog()?
                .resolve(&Selection {
                    id: mat.id.clone(),
                    record: Some(mat.clone()),
                    allow_estimates: input.allow_estimates,
                    ..Selection::default()
                })
                .map(|m| m.frozen_selection())
        })
        .transpose()?;
    let selection_json = selection
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(invalid)?;

    let parameter_descriptors = input
        .targets
        .iter()
        .map(|t| ParameterDescriptor {
            key: t.parameter.key().into(),
            unit: t.parameter.unit().into(),
            bounds: t.bounds,
            branch_id: t.branch_id.clone(),
        })
        .collect();

    Ok(Report {
        schema: report_schema(&input.schema).into(),
        input: input.clone(),
        input_sha256: digest,
        parameters,
        parameter_descriptors,
        accepted: material.is_some(),
        reasons,
        material,
        selection,
        selection_json,
        starts,
        excitation_pivot: pivot,
        forward_solves: budget.used,
        adjoint_solves: budget.adjoint_solves,
        search_recovery: (budget.recovery.refused_forward_solves > 0)
            .then(|| budget.recovery.clone()),
        fit,
        check,
        mesh_change_peak_scaled: mesh_peak,
        temporal_refinement,
        domain_replay_verified,
        fitted_green_strain_range: ranges,
        predictions,
        model_scope: model_scope(&input.schema).into(),
    })
}

fn publish(
    input: &Input,
    baseline: &Baseline,
    digest: &str,
    parameters: &[f64],
    ranges: [[f64; 2]; 3],
) -> Result<Material, Refusal> {
    let mut material = input.material.clone();
    let history = has_history(&input.schema);
    let joint = input.schema == JOINT_INPUT_SCHEMA;
    let report_schema = report_schema(&input.schema);
    let source = format!("cylinder-{digest}");
    if material.sources.contains_key(&source) {
        return Err(invalid("cylinder calibration source key already exists"));
    }
    material.sources.insert(
        source.clone(),
        Source {
            reference: format!("local:ftx-cylinder{}-calibration/{digest}", if input.schema == PANEL_BENDING_INPUT_SCHEMA { "-panel-bending" } else if joint { "-joint" } else if input.schema == PLASTIC_INPUT_SCHEMA { "-plastic" } else if history { "-history" } else { "" }),
            accessed_on: input.fitted_on.clone(),
            note: format!(
                "Inverse 3D cylindrical-holder model; complete experiments, pretension/tare protocol audit, sensitivity and doubled-mesh checks retained in {report_schema} input {digest}. {}",
                input.method
            ),
        },
    );
    let mut conditions = input.conditions.clone();
    conditions.insert(
        "fitted_green_strain_range".into(),
        serde_json::to_string(&ranges).map_err(invalid)?,
    );
    conditions.insert("held_out_checks".into(), "true".into());
    conditions.insert("fixture_model".into(), model_scope(&input.schema).into());

    let coeffs = baseline.apply(&input.targets, parameters)?;
    let fits_membrane = input.targets.iter().any(|t| t.parameter.is_membrane());
    let method = "Bounded inverse 3D cylindrical-holder shell identification using isometric chord-radius clamping, explicit pretension/tare, local sensitivity pivot and held-out doubled-mesh checks. No unloaded contact thickness or skin friction is inferred.";

    if fits_membrane {
        for (key, unit, value) in [
            ("warp_stiffness", "N/m", coeffs.warp_n_m),
            ("weft_stiffness", "N/m", coeffs.weft_n_m),
            ("poisson_warp_weft", "1", coeffs.poisson),
            ("shear_stiffness", "N/m", coeffs.shear_n_m),
        ] {
            material.properties.insert(
                key.into(),
                Quantity {
                    value,
                    unit: unit.into(),
                    evidence: Evidence::Estimate,
                    source: source.clone(),
                    method: method.into(),
                    conditions: conditions.clone(),
                    bounds: None,
                },
            );
        }
    }
    if input
        .targets
        .iter()
        .any(|t| t.parameter == TargetKind::BendingRigidity)
    {
        material.properties.insert(
            "bending_rigidity".into(),
            Quantity {
                value: coeffs.bending_nm,
                unit: "N*m".into(),
                evidence: Evidence::Estimate,
                source: source.clone(),
                method: method.into(),
                conditions: conditions.clone(),
                bounds: None,
            },
        );
    }
    if history {
        let mut law = coeffs.relaxation.expect("validated Maxwell law");
        for target in input
            .targets
            .iter()
            .filter(|target| target.parameter.is_maxwell())
        {
            let quantity = target_quantity_mut(&mut law, target).expect("validated Maxwell target");
            quantity.evidence = Evidence::Estimate;
            quantity.source.clone_from(&source);
            quantity.method = if joint {
                "Bounded inverse 3D cylindrical-holder joint permanent-set/Maxwell identification using actual grip reactions, exact branch identity, joint excitation, independent FIT/CHECK and mesh/time refinement. The elastic tensor and all unselected observations are preserved."
            } else {
                "Bounded inverse 3D cylindrical-holder Maxwell history using actual grip reactions, fixed branch identity, independent FIT/CHECK and mesh/time refinement. Unselected branch observations and equilibrium evidence are preserved."
            }.into();
            quantity.conditions.clone_from(&conditions);
            quantity
                .conditions
                .insert("cylinder_history_fit_sha256".into(), digest.into());
            if joint {
                quantity
                    .conditions
                    .insert("cylinder_joint_fit_sha256".into(), digest.into());
            }
            quantity.bounds = None;
        }
        material.membrane_relaxation = Some(law);
    }
    for (target, &value) in input.targets.iter().zip(parameters) {
        if target.parameter.is_panel_bending() {
            let quantity = material
                .properties
                .get_mut(target.parameter.key())
                .expect("validated existing directional bending coefficient");
            quantity.value = value;
            quantity.evidence = Evidence::Estimate;
            quantity.source.clone_from(&source);
            quantity.method = "Bounded inverse 3D cylindrical-holder directional panel-bending identification using the original kinematic model, complete positive-definite parameter box, independent FIT/CHECK and doubled-mesh refinement; unselected coefficients and preferred curvature remain unchanged.".into();
            quantity.conditions.extend(conditions.clone());
            quantity
                .conditions
                .insert("cylinder_panel_bending_fit_sha256".into(), digest.into());
            quantity.bounds = None;
        } else if target.parameter.is_plastic() {
            let quantity = material
                .properties
                .get_mut(target.parameter.key())
                .expect("validated existing plastic target");
            quantity.value = value;
            quantity.unit = target.parameter.unit().into();
            quantity.evidence = Evidence::Estimate;
            quantity.source.clone_from(&source);
            quantity.method = if joint {
                "Bounded inverse 3D cylindrical-holder joint plastic yield/hardening and Maxwell identification using actual grip reactions, joint excitation, independent FIT/CHECK and mesh/time refinement. Only FIT loading determines the published strain support; the elastic tensor and all unselected observations remain unchanged."
            } else {
                "Bounded inverse 3D cylindrical-holder plastic yield/hardening identification using actual grip reactions, independently fixed Maxwell memory, independent FIT/CHECK and mesh/time refinement. Only FIT loading determines the published strain support; unselected observations remain unchanged."
            }.into();
            quantity.conditions.extend(conditions.clone());
            quantity
                .conditions
                .insert("cylinder_plastic_fit_sha256".into(), digest.into());
            if joint {
                quantity
                    .conditions
                    .insert("cylinder_joint_fit_sha256".into(), digest.into());
            } else {
                quantity.conditions.remove("cylinder_joint_fit_sha256");
            }
            quantity.bounds = None;
        }
    }
    material.validate()?;
    if has_parallel_history(&input.schema) {
        // New fit metadata changes the complete-material lock and effective domain. Validate
        // the published pair itself, including shared qualification conditions, before it can
        // escape. Estimate consent here is only for publication validation; the returned
        // Selection retains the caller's separate frozen-consumer admission policy.
        let resolved = Catalog {
            schema: CATALOG_SCHEMA.into(),
            materials: Vec::new(),
        }
        .resolve(&Selection {
            id: material.id.clone(),
            record: Some(material.clone()),
            allow_estimates: true,
            ..Selection::default()
        })?;
        let maxwell = resolved.membrane_relaxation()?.ok_or_else(|| {
            invalid("published cylinder calibration lacks its qualified Maxwell branch")
        })?;
        let plastic = resolved.membrane_plasticity()?.ok_or_else(|| {
            invalid("published cylinder calibration lacks its permanent-set branch")
        })?;
        if !plastic.accepts_parallel(&maxwell) {
            return Err(invalid(
                "published cylinder calibration must retain matching complete-material history locks",
            ));
        }
    }
    Ok(material)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder;
    use serde_json::json;

    fn history_input() -> Input {
        serde_json::from_str(include_str!(
            "../../../../examples/cylinder-maxwell-calibration.json"
        ))
        .unwrap()
    }

    fn parallel_input() -> Input {
        serde_json::from_str(include_str!(
            "../../../../examples/cylinder-parallel-calibration.json"
        ))
        .unwrap()
    }

    fn plastic_input() -> Input {
        serde_json::from_str(include_str!(
            "../../../../examples/cylinder-plastic-calibration.json"
        ))
        .unwrap()
    }

    fn history_budget(input: &Input) -> Budget<'_> {
        Budget {
            used: 0,
            adjoint_solves: 0,
            limit: input.policy.max_forward_solves,
            inherited_domain: fitted_domain(&input.material).unwrap(),
            baseline: resolve_baseline_and_validate(input).unwrap(),
            input,
            recovery: SearchRecovery::default(),
        }
    }

    fn joint_input() -> Input {
        let mut input = plastic_input();
        input.schema = JOINT_INPUT_SCHEMA.into();
        input.targets.extend([
            TargetParameter {
                parameter: TargetKind::MaxwellStiffnessRatio,
                bounds: [0.2, 0.9],
                branch_id: Some("recovery".into()),
            },
            TargetParameter {
                parameter: TargetKind::MaxwellRelaxationTime,
                bounds: [0.05, 0.3],
                branch_id: Some("recovery".into()),
            },
        ]);
        let branch = &mut input
            .material
            .membrane_relaxation
            .as_mut()
            .unwrap()
            .branches[0];
        branch.stiffness_ratio.value = 0.4;
        branch.relaxation_time.value = 0.22;
        for quantity in [&mut branch.stiffness_ratio, &mut branch.relaxation_time] {
            quantity.method = "Synthetic initial estimate for joint identification".into();
        }
        input
    }

    #[test]
    fn joint_cylinder_admission_publication_and_later_single_family_refits() {
        let input = joint_input();
        let original = serde_json::to_value(&input).unwrap();
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        for schema in [
            INPUT_SCHEMA,
            HISTORY_INPUT_SCHEMA,
            PARALLEL_INPUT_SCHEMA,
            PLASTIC_INPUT_SCHEMA,
        ] {
            let mut legacy = input.clone();
            legacy.schema = schema.into();
            assert!(resolve_baseline_and_validate(&legacy).is_err(), "{schema}");
        }
        for fault in [
            "only_plastic",
            "only_maxwell",
            "elastic",
            "branch",
            "source",
            "consent",
        ] {
            let mut invalid = input.clone();
            match fault {
                "only_plastic" => invalid.targets.truncate(2),
                "only_maxwell" => invalid.targets = invalid.targets[2..].to_vec(),
                "elastic" => invalid.targets[0].parameter = TargetKind::WarpStiffness,
                "branch" => invalid.targets[2].branch_id = Some("unknown".into()),
                "source" => {
                    invalid
                        .material
                        .membrane_relaxation
                        .as_mut()
                        .unwrap()
                        .branches[0]
                        .relaxation_time
                        .source = "missing".into();
                }
                "consent" => invalid.replace_existing = false,
                _ => unreachable!(),
            }
            assert!(resolve_baseline_and_validate(&invalid).is_err(), "{fault}");
        }
        let digest = sha256_hex(b"joint cylinder source publication");
        let domain = [[0.0, 0.07], [-1e-4, 1e-4], [-0.002, 0.002]];
        let truth = [12.0, 100.0, 0.6, 0.15];
        let published = publish(&input, &baseline, &digest, &truth, domain).unwrap();
        assert_eq!(published.structure, input.material.structure);
        for (key, quantity) in &input.material.properties {
            if !input
                .targets
                .iter()
                .any(|target| target.parameter.key() == key)
            {
                assert_eq!(
                    serde_json::to_value(&published.properties[key]).unwrap(),
                    serde_json::to_value(quantity).unwrap(),
                    "unselected {key}"
                );
            }
        }
        let law = published.membrane_relaxation.as_ref().unwrap();
        let branch = &law.branches[0];
        for quantity in [
            &published.properties["membrane_yield_warp"],
            &published.properties["membrane_hardening_warp"],
            &branch.stiffness_ratio,
            &branch.relaxation_time,
        ] {
            assert_eq!(quantity.evidence, Evidence::Estimate);
            assert_eq!(quantity.conditions["cylinder_joint_fit_sha256"], digest);
            assert_eq!(quantity.conditions["held_out_checks"], "true");
            assert_eq!(
                published.sources[&quantity.source].reference,
                format!("local:ftx-cylinder-joint-calibration/{digest}")
            );
        }
        assert_eq!(fitted_domain(&published).unwrap().unwrap().ranges(), domain);
        assert_eq!(
            serde_json::to_value(&law.parallel_plasticity).unwrap(),
            serde_json::to_value(
                &input
                    .material
                    .membrane_relaxation
                    .as_ref()
                    .unwrap()
                    .parallel_plasticity
            )
            .unwrap()
        );

        // A subsequent /3 or /4 request may refine one family while the other keeps its
        // original joint receipt. Its independent domain must intersect the retained support.
        let narrow = [[0.0, 0.06], [-1e-4, 1e-4], [-0.001, 0.001]];
        for (schema, targets, parameters) in [
            (
                PARALLEL_INPUT_SCHEMA,
                input.targets[2..].to_vec(),
                vec![0.6, 0.15],
            ),
            (
                PLASTIC_INPUT_SCHEMA,
                input.targets[..2].to_vec(),
                vec![12.0, 100.0],
            ),
        ] {
            let mut refit = input.clone();
            refit.schema = schema.into();
            refit.material = published.clone();
            refit.targets = targets;
            let baseline = resolve_baseline_and_validate(&refit).unwrap();
            let next_digest = sha256_hex(schema.as_bytes());
            let next = publish(&refit, &baseline, &next_digest, &parameters, narrow).unwrap();
            assert_eq!(fitted_domain(&next).unwrap().unwrap().ranges(), narrow);
            if schema == PLASTIC_INPUT_SCHEMA {
                assert!(
                    !next.properties["membrane_yield_warp"]
                        .conditions
                        .contains_key("cylinder_joint_fit_sha256")
                );
            }
        }
        assert_eq!(serde_json::to_value(&input).unwrap(), original);
    }

    #[test]
    fn joint_cylinder_trials_match_independent_cycle_and_both_families_change_reactions() {
        let input = joint_input();
        let experiment = &input.experiments[0];
        let truth = [12.0, 100.0, 0.6, 0.15];
        let mut budget = history_budget(&input);
        let reference = budget
            .solve(experiment, &experiment.fixture, &truth)
            .unwrap();
        // These immutable observations were calculated from scalar plastic return mapping and
        // the exact Maxwell convolution under each linear holder ramp, independently of this
        // cylinder solver. Both components are active in the first load and the later holds.
        for observation in &experiment.observations {
            let force = observation.force_n.as_ref().unwrap();
            let state = &reference.waypoint_states[observation.waypoint_index];
            assert!(
                (state.tare_adjusted_force_n - force.value).abs()
                    < input.policy.max_peak_scaled * force.scale
            );
            assert!(state.maxwell_dissipation_j > 0.0);
            assert!(state.membrane_plastic_dissipation_j > 0.0);
        }
        for parameters in [[11.0, 100.0, 0.6, 0.15], [12.0, 100.0, 0.4, 0.15]] {
            let changed = budget
                .solve(experiment, &experiment.fixture, &parameters)
                .unwrap();
            assert!(
                (changed.waypoint_states[1].tare_adjusted_force_n
                    - reference.waypoint_states[1].tare_adjusted_force_n)
                    .abs()
                    > 0.1
            );
        }
        let mut domain = [[0.0_f64; 2]; 3];
        merge_strain_range(&mut domain, reference.path_strain_range);
        let published = publish(
            &input,
            &budget.baseline,
            &sha256_hex(b"joint cylinder replay"),
            &truth,
            domain,
        )
        .unwrap();
        let replay = cylinder::evaluate(&cylinder::Request {
            schema: cylinder::REQUEST_SCHEMA.into(),
            geometry_output: cylinder::GeometryOutput::EveryStep,
            material: Selection {
                id: published.id.clone(),
                record: Some(published),
                allow_estimates: true,
                ..Selection::default()
            },
            fixture: experiment.fixture.clone(),
            loading: experiment.loading.clone(),
            nominal_protocol: experiment.nominal_protocol.clone(),
            controls: input.controls.clone(),
        })
        .unwrap();
        for state in &reference.waypoint_states {
            let ordinary = replay
                .states
                .iter()
                .find(|row| row.time_s == state.time_s)
                .unwrap();
            assert_eq!(state.tare_adjusted_force_n, ordinary.tare_adjusted_force_n);
            assert_eq!(state.maxwell_dissipation_j, ordinary.maxwell_dissipation_j);
            assert_eq!(
                state.membrane_plastic_dissipation_j,
                ordinary.membrane_plastic_dissipation_j
            );
        }
    }

    #[test]
    fn joint_cylinder_recovers_both_families_without_fitting_held_out_observations() {
        let input = joint_input();
        let report = calibrate(&input).unwrap();
        assert!(report.accepted, "{:?}", report.reasons);
        assert_eq!(report.schema, JOINT_REPORT_SCHEMA);
        for ((actual, truth), tolerance) in report
            .parameters
            .iter()
            .zip([12.0, 100.0, 0.6, 0.15])
            .zip([0.1, 3.0, 0.01, 0.005])
        {
            assert!(
                (actual - truth).abs() < tolerance,
                "{:?}",
                report.parameters
            );
        }
        assert!(report.domain_replay_verified);
        assert!(report.temporal_refinement.as_ref().unwrap().accepted);
        assert!(report.excitation_pivot >= input.policy.min_excitation_pivot);
        let mut corrupted = input.clone();
        corrupted
            .experiments
            .iter_mut()
            .find(|experiment| experiment.partition == Partition::Check)
            .unwrap()
            .observations[1]
            .force_n
            .as_mut()
            .unwrap()
            .value += 0.5;
        let rejected = calibrate(&corrupted).unwrap();
        assert!(!rejected.accepted);
        assert_eq!(rejected.parameters, report.parameters);
        assert_eq!(
            rejected.fitted_green_strain_range,
            report.fitted_green_strain_range
        );
        assert!(rejected.selection.is_none());
        assert!(rejected.selection_json.is_none());
    }

    #[test]
    fn plastic_calibration_preserves_fixed_laws_and_publishes_only_selected_fit_support() {
        let input = plastic_input();
        let original = serde_json::to_value(&input).unwrap();
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        let digest = sha256_hex(b"synthetic-cylinder-plastic-publication");
        let domain = [[0.0, 0.07], [-1e-4, 1e-4], [-0.002, 0.002]];
        let published = publish(&input, &baseline, &digest, &[12.0, 100.0], domain).unwrap();
        assert_eq!(published.structure, input.material.structure);
        assert_eq!(
            serde_json::to_value(&published.membrane_relaxation).unwrap(),
            serde_json::to_value(&input.material.membrane_relaxation).unwrap()
        );
        for (key, quantity) in &input.material.properties {
            if !input
                .targets
                .iter()
                .any(|target| target.parameter.key() == key)
            {
                assert_eq!(
                    serde_json::to_value(&published.properties[key]).unwrap(),
                    serde_json::to_value(quantity).unwrap(),
                    "unselected {key}"
                );
            }
        }
        for (key, source) in &input.material.sources {
            assert_eq!(
                serde_json::to_value(&published.sources[key]).unwrap(),
                serde_json::to_value(source).unwrap()
            );
        }
        assert_eq!(published.sources.len(), input.material.sources.len() + 1);
        for (target, value) in input.targets.iter().zip([12.0, 100.0]) {
            let quantity = &published.properties[target.parameter.key()];
            assert_eq!(quantity.value, value);
            assert_eq!(quantity.unit, "N/m");
            assert_eq!(quantity.evidence, Evidence::Estimate);
            assert!(quantity.bounds.is_none());
            assert_eq!(quantity.conditions["cylinder_plastic_fit_sha256"], digest);
            assert_eq!(quantity.conditions["held_out_checks"], "true");
            assert_eq!(
                published.sources[&quantity.source].reference,
                format!("local:ftx-cylinder-plastic-calibration/{digest}")
            );
        }
        assert_eq!(fitted_domain(&published).unwrap().unwrap().ranges(), domain);
        let resolved = Catalog {
            schema: CATALOG_SCHEMA.into(),
            materials: Vec::new(),
        }
        .resolve(&Selection {
            id: published.id.clone(),
            record: Some(published.clone()),
            allow_estimates: true,
            ..Selection::default()
        })
        .unwrap();
        let plastic = resolved.membrane_plasticity().unwrap().unwrap();
        let maxwell = resolved.membrane_relaxation().unwrap().unwrap();
        assert!(plastic.accepts_parallel(&maxwell));
        assert_eq!(plastic.parallel_material_sha256(), Some(resolved.sha256()));
        assert_eq!(maxwell.parallel_material_sha256(), Some(resolved.sha256()));
        assert!(!plastic.contains([0.071, 0.0, 0.0]));
        assert!(!maxwell.contains([0.071, 0.0, 0.0]));

        // Material validation alone accepts a zero-width reference-containing domain, but the
        // complete parallel compiler cannot use it. Publication must refuse this final record.
        let mut degenerate_domain = domain;
        degenerate_domain[1] = [0.0, 0.0];
        assert!(
            publish(
                &input,
                &baseline,
                &digest,
                &[12.0, 100.0],
                degenerate_domain,
            )
            .is_err()
        );

        let mut inherited = input.clone();
        inherited.material = published;
        assert_eq!(
            history_budget(&inherited)
                .inherited_domain
                .unwrap()
                .ranges(),
            domain
        );
        let narrow = [[0.0, 0.02], [-1e-4, 1e-4], [-0.002, 0.002]];
        let limited = publish(&input, &baseline, &digest, &[12.0, 100.0], narrow).unwrap();
        let experiment = &input.experiments[0];
        assert!(
            cylinder::evaluate(&cylinder::Request {
                schema: cylinder::REQUEST_SCHEMA.into(),
                geometry_output: cylinder::GeometryOutput::EveryStep,
                material: Selection {
                    id: limited.id.clone(),
                    record: Some(limited),
                    allow_estimates: true,
                    ..Selection::default()
                },
                fixture: experiment.fixture.clone(),
                loading: experiment.loading.clone(),
                nominal_protocol: experiment.nominal_protocol.clone(),
                controls: input.controls.clone(),
            })
            .is_err()
        );
        assert_eq!(serde_json::to_value(&input).unwrap(), original);
    }

    #[test]
    fn plastic_calibration_restricts_targets_bounds_sources_and_fixed_networks() {
        let input = plastic_input();
        let kinds = [
            TargetKind::MembraneYieldWarp,
            TargetKind::MembraneYieldWeft,
            TargetKind::MembraneYieldShear,
            TargetKind::MembraneHardeningWarp,
            TargetKind::MembraneHardeningWeft,
            TargetKind::MembraneHardeningShear,
        ];
        for kind in kinds {
            let mut selected = input.clone();
            selected.targets = vec![TargetParameter {
                parameter: kind,
                bounds: if kind.is_hardening() {
                    [0.0, 200.0]
                } else {
                    [9.0, 15.0]
                },
                branch_id: None,
            }];
            assert!(
                resolve_baseline_and_validate(&selected).is_ok(),
                "{}",
                kind.key()
            );
            assert_eq!(kind.unit(), "N/m");
            for schema in [INPUT_SCHEMA, HISTORY_INPUT_SCHEMA, PARALLEL_INPUT_SCHEMA] {
                let mut legacy = selected.clone();
                legacy.schema = schema.into();
                assert!(resolve_baseline_and_validate(&legacy).is_err());
            }
            selected.targets[0].bounds[0] = if kind.is_hardening() { -1.0 } else { 0.0 };
            assert!(resolve_baseline_and_validate(&selected).is_err());
        }
        let mut too_many = input.clone();
        too_many.targets = kinds
            .into_iter()
            .map(|parameter| TargetParameter {
                parameter,
                bounds: [9.0, 15.0],
                branch_id: None,
            })
            .collect();
        assert!(resolve_baseline_and_validate(&too_many).is_err());
        for fault in [
            "maxwell_target",
            "elastic_target",
            "branch_id",
            "duplicate",
            "missing_selected",
            "missing_source",
            "missing_network",
            "fixed_maxwell_source",
            "conditions",
            "replace_consent",
            "estimate_consent",
            "damage",
            "adjoint",
            "time_gate",
        ] {
            let mut candidate = input.clone();
            match fault {
                "maxwell_target" => {
                    candidate.targets[0].parameter = TargetKind::MaxwellRelaxationTime;
                    candidate.targets[0].branch_id = Some("recovery".into());
                }
                "elastic_target" => candidate.targets[0].parameter = TargetKind::WarpStiffness,
                "branch_id" => candidate.targets[0].branch_id = Some("recovery".into()),
                "duplicate" => candidate.targets.push(candidate.targets[0].clone()),
                "missing_selected" => {
                    candidate.material.properties.remove("membrane_yield_warp");
                }
                "missing_source" => {
                    candidate
                        .material
                        .properties
                        .get_mut("membrane_yield_warp")
                        .unwrap()
                        .source = "missing-source".into()
                }
                "missing_network" => {
                    candidate
                        .material
                        .membrane_relaxation
                        .as_mut()
                        .unwrap()
                        .parallel_plasticity = None
                }
                "fixed_maxwell_source" => {
                    candidate
                        .material
                        .membrane_relaxation
                        .as_mut()
                        .unwrap()
                        .branches[0]
                        .relaxation_time
                        .source = "missing-source".into()
                }
                "conditions" => {
                    candidate
                        .material
                        .properties
                        .get_mut("membrane_hardening_warp")
                        .unwrap()
                        .conditions
                        .insert("specimen_id".into(), "other-specimen".into());
                }
                "replace_consent" => candidate.replace_existing = false,
                "estimate_consent" => candidate.allow_estimated_observations = false,
                "damage" => {
                    candidate.material.structure.insert(
                        "membrane_damage_model".into(),
                        ftx_pattern::material_membrane_plasticity::DAMAGE_MODEL.into(),
                    );
                }
                "adjoint" => candidate.policy.sensitivity = SensitivityMode::Adjoint,
                "time_gate" => candidate.policy.max_time_scaled = None,
                _ => unreachable!(),
            }
            assert!(
                resolve_baseline_and_validate(&candidate).is_err(),
                "{fault}"
            );
        }
        let mut zero_hardening = input.clone();
        zero_hardening.targets.remove(0);
        let mut budget = history_budget(&zero_hardening);
        let experiment = &zero_hardening.experiments[0];
        assert!(
            budget
                .solve(experiment, &experiment.fixture, &[0.0])
                .is_ok()
        );
    }

    #[test]
    fn plastic_calibration_trials_match_complete_public_parallel_laws() {
        let input = plastic_input();
        let parameters = [12.0, 100.0];
        let mut budget = history_budget(&input);
        let mut material = input.material.clone();
        for (target, value) in input.targets.iter().zip(parameters) {
            let quantity = material.properties.get_mut(target.parameter.key()).unwrap();
            quantity.value = value;
            quantity.unit = "N/m".into();
            quantity.bounds = None;
        }
        for experiment in &input.experiments {
            let fitted = budget
                .solve(experiment, &experiment.fixture, &parameters)
                .unwrap();
            let ordinary = cylinder::evaluate(&cylinder::Request {
                schema: cylinder::REQUEST_SCHEMA.into(),
                geometry_output: cylinder::GeometryOutput::EveryStep,
                material: Selection {
                    id: material.id.clone(),
                    record: Some(material.clone()),
                    allow_estimates: true,
                    ..Selection::default()
                },
                fixture: experiment.fixture.clone(),
                loading: experiment.loading.clone(),
                nominal_protocol: experiment.nominal_protocol.clone(),
                controls: input.controls.clone(),
            })
            .unwrap();
            for state in &fitted.waypoint_states {
                let replay = ordinary
                    .states
                    .iter()
                    .find(|row| row.time_s == state.time_s)
                    .unwrap();
                assert_eq!(
                    serde_json::to_value(state).unwrap(),
                    serde_json::to_value(replay).unwrap()
                );
            }
        }
    }

    #[test]
    fn plastic_calibration_recovers_yield_and_hardening_without_refitting_maxwell_or_check() {
        let input = plastic_input();
        let original = serde_json::to_value(&input).unwrap();
        let report = calibrate(&input).unwrap();
        assert!(report.accepted, "{:?}", report.reasons);
        assert_eq!(report.schema, PLASTIC_REPORT_SCHEMA);
        assert!(
            (report.parameters[0] - 12.0).abs() < 0.1,
            "{:?}",
            report.parameters
        );
        assert!(
            (report.parameters[1] - 100.0).abs() < 3.0,
            "{:?}",
            report.parameters
        );
        assert!(report.domain_replay_verified);
        assert!(report.temporal_refinement.as_ref().unwrap().accepted);
        assert!(
            report
                .predictions
                .iter()
                .any(|row| row.state.membrane_plastic_dissipation_j > 0.0)
        );
        assert_eq!(
            serde_json::to_value(&report.material.as_ref().unwrap().membrane_relaxation).unwrap(),
            serde_json::to_value(&input.material.membrane_relaxation).unwrap()
        );
        assert!(
            report
                .parameter_descriptors
                .iter()
                .all(|descriptor| descriptor.unit == "N/m" && descriptor.branch_id.is_none())
        );
        assert_eq!(serde_json::to_value(&input).unwrap(), original);

        let mut corrupted = input.clone();
        let check = corrupted
            .experiments
            .iter_mut()
            .find(|experiment| experiment.partition == Partition::Check)
            .unwrap();
        check.observations[1].force_n.as_mut().unwrap().value += 0.5;
        let rejected = calibrate(&corrupted).unwrap();
        assert!(!rejected.accepted);
        assert_eq!(rejected.parameters, report.parameters);
        assert_eq!(
            rejected.fitted_green_strain_range,
            report.fitted_green_strain_range
        );
        assert!(rejected.selection.is_none());
        assert!(rejected.selection_json.is_none());
    }

    #[test]
    fn plastic_calibration_and_joint_cylinder_reject_subyield_acquisitions() {
        let mut input = plastic_input();
        input.experiments.retain(|experiment| {
            experiment
                .loading
                .iter()
                .all(|waypoint| waypoint.rotation_deg == 0.0)
        });
        // A fully sub-yield acquisition has an independent linear elastic + Maxwell answer.
        // Neither yield nor hardening can be identified from this path, even with zero noise.
        for experiment in &mut input.experiments {
            for waypoint in &mut experiment.loading {
                waypoint.axial_displacement_m *= 0.1;
            }
            let mut forces = vec![0.0];
            let mut transient = 0.0;
            for pair in experiment.loading.windows(2) {
                let duration = pair[1].time_s - pair[0].time_s;
                let r0 = pair[0].axial_displacement_m / experiment.fixture.nominal_free_height_m;
                let r1 = pair[1].axial_displacement_m / experiment.fixture.nominal_free_height_m;
                let rate = (r1 - r0) / duration;
                let decay = (-duration / 0.15).exp();
                transient = decay * transient
                    + rate * (1.0 + r0) * 0.15 * (1.0 - decay)
                    + rate * rate * (0.15 * duration - 0.15 * 0.15 * (1.0 - decay));
                let strain = r1 + 0.5 * r1 * r1;
                assert!(800.0 * strain < input.targets[0].bounds[0]);
                forces.push(
                    experiment.fixture.wrapped_circumference_m()
                        * (1.0 + r1)
                        * 800.0
                        * (strain + 0.6 * transient),
                );
            }
            for observation in &mut experiment.observations {
                observation.force_n.as_mut().unwrap().value = forces[observation.waypoint_index];
            }
        }
        input.policy.max_iterations = 2;
        let mut joint = input.clone();
        joint.schema = JOINT_INPUT_SCHEMA.into();
        joint
            .targets
            .extend(joint_input().targets[2..].iter().cloned());
        for input in [input, joint] {
            let report = calibrate(&input).unwrap();
            assert!(!report.accepted);
            assert!(report.excitation_pivot < input.policy.min_excitation_pivot);
            assert!(
                report
                    .reasons
                    .iter()
                    .any(|reason| reason.contains("independently excite"))
            );
            assert!(report.selection.is_none());
        }
    }

    #[test]
    fn parallel_calibration_cyclic_history_matches_independent_forces_and_public_replay() {
        let input = parallel_input();
        let parameters = [0.6, 0.15];
        let mut budget = history_budget(&input);
        let mut material = input.material.clone();
        let law = material.membrane_relaxation.as_mut().unwrap();
        for (target, value) in input.targets.iter().zip(parameters) {
            let quantity = target_quantity_mut(law, target).unwrap();
            quantity.value = value;
            quantity.bounds = None;
        }
        for experiment in input.experiments.iter().filter(|experiment| {
            experiment
                .loading
                .iter()
                .all(|waypoint| waypoint.rotation_deg == 0.0)
        }) {
            let mut expected = vec![(0.0_f64, 0.0_f64, 0.0_f64)];
            let (mut permanent, mut accumulated, mut transient) = (0.0_f64, 0.0_f64, 0.0_f64);
            for pair in experiment.loading.windows(2) {
                let duration = pair[1].time_s - pair[0].time_s;
                let r0 = pair[0].axial_displacement_m / experiment.fixture.nominal_free_height_m;
                let r1 = pair[1].axial_displacement_m / experiment.fixture.nominal_free_height_m;
                let rate = (r1 - r0) / duration;
                let decay = (-duration / 0.15).exp();
                // Exact continuous Maxwell convolution for quadratic Green strain during a
                // linear holder ramp. The plastic branch does not enter this transient strain.
                transient = decay * transient
                    + rate * (1.0 + r0) * 0.15 * (1.0 - decay)
                    + rate * rate * (0.15 * duration - 0.15 * 0.15 * (1.0 - decay));
                let strain = r1 + 0.5 * r1 * r1;
                let trial = 800.0 * (strain - permanent);
                let increment =
                    trial.signum() * (trial.abs() - 12.0 - 100.0 * accumulated).max(0.0) / 900.0;
                permanent += increment;
                accumulated += increment.abs();
                let stress = 800.0 * (strain - permanent) + 0.6 * 800.0 * transient;
                let force = experiment.fixture.wrapped_circumference_m() * (1.0 + r1) * stress;
                expected.push((force, permanent, accumulated));
            }
            assert!(expected.last().unwrap().1 > 0.01);
            for factor in [1usize, 2] {
                let mut fixture = experiment.fixture.clone();
                fixture.cells = fixture.cells.map(|n| n * factor);
                let fitted = budget.solve(experiment, &fixture, &parameters).unwrap();
                let ordinary = cylinder::evaluate(&cylinder::Request {
                    schema: cylinder::REQUEST_SCHEMA.into(),
                    geometry_output: cylinder::GeometryOutput::EveryStep,
                    material: Selection {
                        id: material.id.clone(),
                        record: Some(material.clone()),
                        allow_estimates: input.allow_estimated_observations,
                        ..Selection::default()
                    },
                    fixture,
                    loading: experiment.loading.clone(),
                    nominal_protocol: experiment.nominal_protocol.clone(),
                    controls: input.controls.clone(),
                })
                .unwrap();
                for state in &fitted.waypoint_states {
                    let replay = ordinary
                        .states
                        .iter()
                        .find(|row| row.time_s == state.time_s)
                        .unwrap();
                    assert_eq!(
                        serde_json::to_value(state).unwrap(),
                        serde_json::to_value(replay).unwrap()
                    );
                }
                for observation in &experiment.observations {
                    let Some(force) = &observation.force_n else {
                        continue;
                    };
                    let state = &fitted.waypoint_states[observation.waypoint_index];
                    let (answer, plastic, accumulated) = expected[observation.waypoint_index];
                    assert!((force.value - answer).abs() < 1e-12);
                    assert!(
                        (state.tare_adjusted_force_n - answer).abs()
                            < input.policy.max_peak_scaled * force.scale,
                        "mesh {factor}, {} at {}: {} versus independent {answer}",
                        experiment.id,
                        state.time_s,
                        state.tare_adjusted_force_n
                    );
                    let memory = state.membrane_plasticity.as_ref().unwrap();
                    for element in memory["elements"].as_array().unwrap() {
                        assert!(
                            (element["plastic_green_strain"][0].as_f64().unwrap() - plastic).abs()
                                < 5e-5
                        );
                        assert!(
                            (element["accumulated_plastic_green_strain"][0]
                                .as_f64()
                                .unwrap()
                                - accumulated)
                                .abs()
                                < 5e-5
                        );
                    }
                    assert!(state.maxwell_dissipation_j > 0.0);
                    assert!(state.membrane_plastic_dissipation_j > 0.0);
                    assert!(state.membrane_damage_dissipation_j.is_none());
                }
            }
        }
    }

    #[test]
    fn parallel_calibration_preserves_fixed_observations_and_compiles_matching_frozen_laws() {
        let mut input = parallel_input();
        let law = input.material.membrane_relaxation.as_mut().unwrap();
        let mut fixed = law.branches[0].clone();
        fixed.id = "independent-fixed-recovery".into();
        fixed.stiffness_ratio.value = 0.1;
        fixed.relaxation_time.value = 0.3;
        law.branches.push(fixed);
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        let domain = [[0.0, 0.07], [-1e-4, 1e-4], [-0.002, 0.002]];
        let published = publish(
            &input,
            &baseline,
            "synthetic-parallel-cylinder",
            &[0.6, 0.15],
            domain,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&published.properties).unwrap(),
            serde_json::to_value(&input.material.properties).unwrap()
        );
        assert_eq!(published.structure, input.material.structure);
        for (key, source) in &input.material.sources {
            assert_eq!(
                serde_json::to_value(&published.sources[key]).unwrap(),
                serde_json::to_value(source).unwrap()
            );
        }
        let original = input.material.membrane_relaxation.as_ref().unwrap();
        let fitted = published.membrane_relaxation.as_ref().unwrap();
        assert_eq!(
            serde_json::to_value(&fitted.parallel_plasticity).unwrap(),
            serde_json::to_value(&original.parallel_plasticity).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&fitted.branches[1]).unwrap(),
            serde_json::to_value(&original.branches[1]).unwrap()
        );
        assert_eq!(fitted.strain_range, original.strain_range);
        assert_eq!(fitted.conditions, original.conditions);
        assert_eq!(fitted.initialization, original.initialization);
        assert_eq!(fitted.integration, original.integration);
        assert_eq!(
            fitted.branches[0].stiffness_ratio.evidence,
            Evidence::Estimate
        );
        assert_eq!(
            fitted.branches[0].relaxation_time.evidence,
            Evidence::Estimate
        );
        assert_eq!(fitted_domain(&published).unwrap().unwrap().ranges(), domain);
        let resolved = Catalog {
            schema: CATALOG_SCHEMA.into(),
            materials: Vec::new(),
        }
        .resolve(&Selection {
            id: published.id.clone(),
            record: Some(published),
            allow_estimates: true,
            ..Selection::default()
        })
        .unwrap();
        let plastic = resolved.membrane_plasticity().unwrap().unwrap();
        let maxwell = resolved.membrane_relaxation().unwrap().unwrap();
        assert!(plastic.accepts_parallel(&maxwell));
        assert_eq!(plastic.parallel_material_sha256(), Some(resolved.sha256()));
        assert_eq!(maxwell.parallel_material_sha256(), Some(resolved.sha256()));
        assert!(!maxwell.contains([0.071, 0.0, 0.0]));
        assert!(!plastic.contains([0.071, 0.0, 0.0]));
    }

    #[test]
    fn parallel_calibration_refuses_unqualified_networks_and_changes_to_fixed_laws() {
        let input = parallel_input();
        assert!(resolve_baseline_and_validate(&input).is_ok());
        for schema in [INPUT_SCHEMA, HISTORY_INPUT_SCHEMA] {
            let mut candidate = input.clone();
            candidate.schema = schema.into();
            assert!(resolve_baseline_and_validate(&candidate).is_err());
        }
        for fault in [
            "missing_plastic",
            "missing_network",
            "network_conditions",
            "plastic_conditions",
            "plastic_source",
            "damage",
            "bending_plasticity",
            "elastic_target",
            "bending_target",
            "estimate_consent",
        ] {
            let mut candidate = input.clone();
            match fault {
                "missing_plastic" => {
                    candidate
                        .material
                        .structure
                        .remove("membrane_plasticity_model");
                }
                "missing_network" => {
                    candidate
                        .material
                        .membrane_relaxation
                        .as_mut()
                        .unwrap()
                        .parallel_plasticity = None;
                }
                "network_conditions" => {
                    candidate
                        .material
                        .membrane_relaxation
                        .as_mut()
                        .unwrap()
                        .parallel_plasticity
                        .as_mut()
                        .unwrap()
                        .conditions
                        .insert("conditioning".into(), "different state".into());
                }
                "plastic_conditions" => {
                    candidate
                        .material
                        .properties
                        .get_mut("membrane_yield_warp")
                        .unwrap()
                        .conditions
                        .insert("specimen_id".into(), "different specimen".into());
                }
                "plastic_source" => {
                    candidate
                        .material
                        .properties
                        .get_mut("membrane_hardening_weft")
                        .unwrap()
                        .source = "missing-acquisition".into();
                }
                "damage" => {
                    candidate.material.structure.insert(
                        "membrane_damage_model".into(),
                        ftx_pattern::material_membrane_plasticity::DAMAGE_MODEL.into(),
                    );
                }
                "bending_plasticity" => {
                    candidate.material.structure.insert(
                        "bending_plasticity_model".into(),
                        "unsupported-with-cylinder-calibration".into(),
                    );
                }
                "elastic_target" | "bending_target" => {
                    candidate.targets[0].parameter = if fault == "elastic_target" {
                        TargetKind::WarpStiffness
                    } else {
                        TargetKind::BendingRigidity
                    };
                    candidate.targets[0].branch_id = None;
                }
                "estimate_consent" => candidate.allow_estimated_observations = false,
                _ => unreachable!(),
            }
            assert!(
                resolve_baseline_and_validate(&candidate).is_err(),
                "{fault}"
            );
        }
        let mut bounded = input.clone();
        bounded.policy.max_forward_solves = 1;
        let source = serde_json::to_value(&bounded).unwrap();
        assert_eq!(
            calibrate(&bounded).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        assert_eq!(serde_json::to_value(&bounded).unwrap(), source);
    }

    #[test]
    fn parallel_calibration_resolves_small_history_steps_without_relaxing_tolerances() {
        let mut input = parallel_input();
        input.controls.velocity_tolerance_m_s = 1e-9;
        let law = input.material.membrane_relaxation.as_mut().unwrap();
        law.branches[0].stiffness_ratio.value = 0.6000000000000001;
        law.branches[0].relaxation_time.value = 0.175;
        let experiment = input
            .experiments
            .iter()
            .find(|experiment| experiment.id == "fit-bidirectional-torsion")
            .unwrap();
        let report = cylinder::evaluate(&cylinder::Request {
            schema: cylinder::REQUEST_SCHEMA.into(),
            geometry_output: cylinder::GeometryOutput::EveryStep,
            material: Selection {
                id: input.material.id.clone(),
                record: Some(input.material.clone()),
                allow_estimates: true,
                ..Selection::default()
            },
            fixture: experiment.fixture.clone(),
            loading: experiment.loading.clone(),
            nominal_protocol: experiment.nominal_protocol.clone(),
            controls: input.controls.clone(),
        })
        .unwrap();
        // This exact search center previously stagnated at t=.38, h=.02: its full Newton
        // correction reduced the residual from 5.79e-9 to 1.61e-14 N, but the apparent
        // 7.59e-18 J energy rise exceeded the incomplete 1.83e-18 J cancellation allowance.
        let critical = report
            .states
            .iter()
            .find(|state| (state.time_s - 0.38).abs() < 1e-14)
            .unwrap();
        assert!((critical.time_step_s - 0.02).abs() < 1e-14);
        assert!(report.states.iter().any(|state| {
            state
                .solve
                .as_ref()
                .is_some_and(|solve| solve.roundoff_steps > 0)
        }));
        for (step, state) in report.states.iter().enumerate().skip(1) {
            let solve = state.solve.as_ref().unwrap();
            assert!(solve.converged);
            assert!(solve.last_step / state.time_step_s < input.controls.velocity_tolerance_m_s);
            assert!(state.free_dynamic_residual_n <= input.controls.force_tolerance_n);
            assert_eq!(state.relaxation.as_ref().unwrap()["accepted_steps"], step);
            assert_eq!(
                state.membrane_plasticity.as_ref().unwrap()["accepted_steps"],
                step
            );
        }
    }

    #[test]
    fn parallel_calibration_identifies_recovery_time_without_refitting_permanent_set() {
        let mut input = parallel_input();
        input.targets.remove(0);
        input
            .material
            .membrane_relaxation
            .as_mut()
            .unwrap()
            .branches[0]
            .stiffness_ratio
            .value = 0.6;
        let report = calibrate(&input).unwrap();
        assert!(report.accepted, "{:?}", report.reasons);
        assert_eq!(report.schema, PARALLEL_REPORT_SCHEMA);
        assert!((report.parameters[0] - 0.15).abs() < 0.005);
        assert!(report.domain_replay_verified);
        assert!(report.temporal_refinement.as_ref().unwrap().accepted);
        assert!(
            report
                .predictions
                .iter()
                .any(|row| row.state.membrane_plastic_dissipation_j > 0.0)
        );
        assert_eq!(
            serde_json::to_value(&report.material.as_ref().unwrap().properties).unwrap(),
            serde_json::to_value(&input.material.properties).unwrap()
        );
    }

    #[test]
    fn history_calibration_forward_replays_source_law() {
        let mut input = history_input();
        for exp in &mut input.experiments {
            if exp.observations.iter().any(|obs| obs.torque_nm.is_some()) {
                exp.fixture.rotating_holder = cylinder::RotatingHolder::Lower;
            }
        }
        let parameters = [0.6, 0.15];
        let mut budget = history_budget(&input);
        let mut material = input.material.clone();
        let law = material.membrane_relaxation.as_mut().unwrap();
        for (target, value) in input.targets.iter().zip(parameters) {
            target_quantity_mut(law, target).unwrap().value = value;
        }
        for (experiment, factor) in input
            .experiments
            .iter()
            .flat_map(|experiment| [1, 2].map(|factor| (experiment, factor)))
        {
            let mut fixture = experiment.fixture.clone();
            fixture.cells = fixture.cells.map(|n| n * factor);
            let fitted = budget.solve(experiment, &fixture, &parameters).unwrap();
            let ordinary = cylinder::evaluate(&cylinder::Request {
                schema: cylinder::REQUEST_SCHEMA.into(),
                geometry_output: cylinder::GeometryOutput::EveryStep,
                material: Selection {
                    id: material.id.clone(),
                    record: Some(material.clone()),
                    allow_estimates: true,
                    ..Selection::default()
                },
                fixture,
                loading: experiment.loading.clone(),
                nominal_protocol: None,
                controls: input.controls.clone(),
            })
            .unwrap();
            assert!(fitted.waypoint_states[0].solve.is_none());
            assert!(fitted.waypoint_states[0].stored_membrane_energy_j.abs() < 1e-20);
            for state in &fitted.waypoint_states {
                let replay = ordinary
                    .states
                    .iter()
                    .find(|replay| replay.time_s == state.time_s)
                    .unwrap();
                assert_eq!(
                    serde_json::to_value(state).unwrap(),
                    serde_json::to_value(replay).unwrap()
                );
            }
            // Independent continuum Maxwell convolution for a linear grip ramp: Green strain
            // is quadratic in time. Neither source observations nor this answer use the fitter.
            let extension = experiment.loading[1].axial_displacement_m
                / experiment.fixture.nominal_free_height_m;
            let (ramp, tau, ratio) = (experiment.loading[1].time_s, 0.15_f64, 0.6_f64);
            let rate = extension / ramp;
            let one_minus_decay = 1.0 - (-ramp / tau).exp();
            let transient = rate * tau * one_minus_decay
                + rate * rate * (tau * ramp - tau * tau * one_minus_decay);
            for observation in &experiment.observations {
                let state = &fitted.waypoint_states[observation.waypoint_index];
                let axial_stress = 800.0
                    * (extension
                        + 0.5 * extension * extension
                        + ratio * transient * (-(state.time_s - ramp) / tau).exp());
                if let Some(force) = &observation.force_n {
                    let expected = experiment.fixture.wrapped_circumference_m()
                        * (1.0 + extension)
                        * axial_stress;
                    assert!((force.value - expected).abs() < 1e-12);
                    assert!(
                        (state.tare_adjusted_force_n - expected).abs() < 0.01,
                        "mesh {factor}, t {}: {} versus analytic {expected}",
                        state.time_s,
                        state.tare_adjusted_force_n
                    );
                }
                if let Some(torque) = &observation.torque_nm {
                    // Independent small-angle torsion convolution, including axial-stress
                    // stiffening from the preceding ramp. No production solver supplies a target.
                    let gamma = |waypoint: &Waypoint| {
                        experiment.fixture.holder_radius_m * waypoint.rotation_deg.to_radians()
                            / experiment.fixture.nominal_free_height_m
                    };
                    let mut shear_transient = 0.0;
                    for pair in experiment.loading[..=observation.waypoint_index].windows(2) {
                        let duration = pair[1].time_s - pair[0].time_s;
                        let decay = (-duration / tau).exp();
                        shear_transient = shear_transient * decay
                            + (gamma(&pair[1]) - gamma(&pair[0])) / duration * tau * (1.0 - decay);
                    }
                    let shear = gamma(&experiment.loading[observation.waypoint_index]);
                    let expected = experiment.fixture.wrapped_circumference_m()
                        * experiment.fixture.holder_radius_m
                        * (200.0 * (shear + ratio * shear_transient) + shear * axial_stress);
                    assert!((torque.value - expected).abs() < 1e-12);
                    assert!(
                        (state.tare_adjusted_torque_nm - expected).abs()
                            < input.policy.max_peak_scaled * torque.scale,
                        "mesh {factor}, t {}: {} versus small-angle continuum {expected}",
                        state.time_s,
                        state.tare_adjusted_torque_nm
                    );
                }
            }
        }
    }

    #[test]
    fn history_calibration_temporal_refinement_doubles_short_intervals() {
        let input = history_input();
        let mut experiment = input.experiments[0].clone();
        experiment.loading.truncate(3);
        experiment.loading[1].time_s = 0.01;
        experiment.loading[2].time_s = 0.02;
        experiment.loading[1].axial_displacement_m = 0.0005;
        experiment.loading[2].axial_displacement_m = 0.0005;
        let original = validate_loading_counts(
            &experiment.fixture,
            &experiment.loading,
            &input.controls,
            false,
        )
        .unwrap();
        let refined = validate_loading_counts(
            &experiment.fixture,
            &experiment.loading,
            &input.controls,
            true,
        )
        .unwrap();
        assert_eq!(original, [1, 1]);
        assert_eq!(refined, [2, 2]);
        let mut controls = input.controls.clone();
        controls.max_steps = 3;
        assert!(
            validate_loading_counts(&experiment.fixture, &experiment.loading, &controls, false)
                .is_ok()
        );
        assert_eq!(
            validate_loading_counts(&experiment.fixture, &experiment.loading, &controls, true)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );

        let mut budget = history_budget(&input);
        let original = budget
            .solve(&experiment, &experiment.fixture, &[0.6, 0.15])
            .unwrap();
        assert_eq!(budget.used, 3);
        let refined = budget
            .refined_time(&experiment, &experiment.fixture, &[0.6, 0.15], None)
            .unwrap();
        assert_eq!(budget.used, 8);
        assert_eq!(original.waypoint_states[1].time_step_s, 0.01);
        assert_eq!(refined.waypoint_states[1].time_step_s, 0.005);
        assert!(
            (original.waypoint_states[1].upper_force_n - refined.waypoint_states[1].upper_force_n)
                .abs()
                > 1e-8
        );
        budget.limit = budget.used + 3;
        assert_eq!(
            budget
                .refined_time(&experiment, &experiment.fixture, &[0.6, 0.15], None)
                .err()
                .unwrap()
                .code,
            RefusalCode::BudgetExceeded
        );
        assert_eq!(budget.used, budget.limit);
    }

    #[test]
    fn history_calibration_validates_branch_sources_and_pristine_histories() {
        let input = history_input();
        assert!(resolve_baseline_and_validate(&input).is_ok());
        let refuses = |candidate: Input, fragment: &str| {
            let refusal = resolve_baseline_and_validate(&candidate)
                .err()
                .expect("malformed history must refuse");
            assert!(refusal.message.contains(fragment), "{refusal:?}");
        };
        let mut candidate = input.clone();
        candidate.schema = INPUT_SCHEMA.into();
        refuses(candidate, "cannot erase");
        let mut candidate = input.clone();
        candidate.targets[0].branch_id = Some("unacquired".into());
        refuses(candidate, "branch_id");
        let mut candidate = input.clone();
        candidate.targets[0].branch_id = None;
        refuses(candidate, "branch_id");
        let mut candidate = input.clone();
        candidate.targets.push(candidate.targets[0].clone());
        refuses(candidate, "duplicate");
        let mut candidate = input.clone();
        candidate.targets[1].bounds = [0.0, 1.0];
        refuses(candidate, "lo > 0");
        let mut candidate = input.clone();
        candidate.replace_existing = false;
        refuses(candidate, "replace_existing");
        let mut candidate = input.clone();
        candidate.policy.max_time_scaled = None;
        refuses(candidate, "max_time_scaled");
        let mut candidate = input.clone();
        candidate.policy.sensitivity = SensitivityMode::Adjoint;
        refuses(candidate, "finite_difference");
        let mut candidate = input.clone();
        candidate
            .conditions
            .insert("specimen_id".into(), "other-specimen".into());
        refuses(candidate, "conditions");
        let mut candidate = input.clone();
        candidate
            .material
            .membrane_relaxation
            .as_mut()
            .unwrap()
            .branches[0]
            .relaxation_time
            .source = "missing-source".into();
        refuses(candidate, "sourced positive");
        let mut candidate = input.clone();
        candidate.experiments[0].fixture.pretension_displacement_m = 0.001;
        refuses(candidate, "pristine");
        let mut candidate = input.clone();
        candidate.experiments[0].loading.truncate(1);
        refuses(candidate, "timed loading");
        let mut value = serde_json::to_value(&input).unwrap();
        value["targets"][0]["branch_id"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<Input>(value).is_err());
        let mut value = serde_json::to_value(&input).unwrap();
        value["policy"]["max_time_scaled"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<Input>(value).is_err());
    }

    #[test]
    fn history_calibration_publication_preserves_fixed_coefficients_and_domain() {
        let mut input = history_input();
        input.targets.remove(0);
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        let domain = [[0.0, 0.05], [-1e-12, 1e-12], [-1e-12, 1e-12]];
        let material = publish(
            &input,
            &baseline,
            "synthetic-history-domain",
            &[0.15],
            domain,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&material.properties).unwrap(),
            serde_json::to_value(&input.material.properties).unwrap()
        );
        let original = input.material.membrane_relaxation.as_ref().unwrap();
        let published = material.membrane_relaxation.as_ref().unwrap();
        assert_eq!(
            serde_json::to_value(&published.branches[0].stiffness_ratio).unwrap(),
            serde_json::to_value(&original.branches[0].stiffness_ratio).unwrap()
        );
        assert_eq!(published.branches[0].relaxation_time.value, 0.15);
        assert_eq!(
            published.branches[0].relaxation_time.evidence,
            Evidence::Estimate
        );
        assert_eq!(published.strain_range, original.strain_range);
        assert_eq!(published.initialization, original.initialization);
        assert_eq!(published.integration, original.integration);
        assert_eq!(published.conditions, original.conditions);
        assert_eq!(fitted_domain(&material).unwrap().unwrap().ranges(), domain);
        let resolved = textile_import::catalog()
            .unwrap()
            .resolve(&Selection {
                id: material.id.clone(),
                record: Some(material.clone()),
                allow_estimates: true,
                ..Selection::default()
            })
            .unwrap();
        assert!(resolved.membrane_relaxation().unwrap().is_some());
        let mut incomplete = material.clone();
        incomplete.membrane_relaxation.as_mut().unwrap().branches[0]
            .relaxation_time
            .conditions
            .remove("fitted_green_strain_range");
        assert!(incomplete.validate().is_err());
    }

    #[test]
    fn history_calibration_identifies_named_orthotropic_time_without_replacing_its_tensor() {
        use ftx_pattern::material_relaxation::{OrthotropicBranch, OrthotropicStiffness};

        let mut input = history_input();
        let prototype = input.material.properties["warp_stiffness"].clone();
        let stiffness = |value| {
            let mut quantity = prototype.clone();
            quantity.value = value;
            quantity
        };
        let law = input.material.membrane_relaxation.as_mut().unwrap();
        law.orthotropic_branches.push(OrthotropicBranch {
            id: "directional-recovery".into(),
            stiffness: OrthotropicStiffness {
                warp: stiffness(50.0),
                weft: stiffness(20.0),
                coupling: stiffness(0.0),
                shear: stiffness(10.0),
            },
            relaxation_time: law.branches[0].relaxation_time.clone(),
        });
        input.targets = vec![TargetParameter {
            parameter: TargetKind::MaxwellRelaxationTime,
            branch_id: Some("directional-recovery".into()),
            bounds: [0.05, 0.3],
        }];
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        let domain = [[0.0, 0.05], [-1e-3, 1e-3], [-1e-2, 1e-2]];
        let published = publish(
            &input,
            &baseline,
            "directional-history-domain",
            &[0.15],
            domain,
        )
        .unwrap();
        let original = input.material.membrane_relaxation.as_ref().unwrap();
        let fitted = published.membrane_relaxation.as_ref().unwrap();
        assert_eq!(
            serde_json::to_value(&fitted.branches).unwrap(),
            serde_json::to_value(&original.branches).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&fitted.orthotropic_branches[0].stiffness).unwrap(),
            serde_json::to_value(&original.orthotropic_branches[0].stiffness).unwrap()
        );
        assert_eq!(fitted.orthotropic_branches[0].id, "directional-recovery");
        assert_eq!(fitted.orthotropic_branches[0].relaxation_time.value, 0.15);
        assert_eq!(fitted_domain(&published).unwrap().unwrap().ranges(), domain);

        input.targets[0].parameter = TargetKind::MaxwellStiffnessRatio;
        let refusal = resolve_baseline_and_validate(&input).err().unwrap();
        assert!(refusal.message.contains("proportional branches"));
        input.targets[0].parameter = TargetKind::WarpStiffness;
        let refusal = resolve_baseline_and_validate(&input).err().unwrap();
        assert!(refusal.message.contains("must omit branch_id"));
    }

    fn synthetic_base_material(include_unloaded_thickness: bool) -> Material {
        let mut props = json!({
            "areal_density": {
                "value": 0.21,
                "unit": "kg/m2",
                "evidence": "measured",
                "source": "spec",
                "method": "synthetic-coupon-mass"
            },
            "poisson_warp_weft": {
                "value": 0.25,
                "unit": "1",
                "evidence": "measured",
                "source": "spec",
                "method": "synthetic-biaxial-baseline"
            },
            "reported_thickness": {
                "value": 0.00055,
                "unit": "m",
                "evidence": "measured",
                "source": "spec",
                "method": "synthetic-presser-foot-gauge",
                "conditions": {"pressure_pa": "presser_foot_unspecified"}
            }
        });
        if include_unloaded_thickness {
            props["thickness"] = json!({
                "value": 0.0006,
                "unit": "m",
                "evidence": "measured",
                "source": "spec",
                "method": "synthetic-unloaded-optical-gauge",
                "conditions": {"pressure_pa": "0"}
            });
            props["friction_skin"] = json!({
                "value": 0.35,
                "unit": "1",
                "evidence": "measured",
                "source": "spec",
                "method": "synthetic-sled"
            });
        }
        serde_json::from_value(json!({
            "id": "synthetic/cylinder-coupon",
            "name": "Synthetic cylinder coupon",
            "form": "woven",
            "sources": {
                "spec": {
                    "reference": "synthetic:coupon-spec",
                    "accessed_on": "2026-11-11",
                    "note": "Synthetic baseline mass and presser-foot thickness"
                },
                "fit_acq": {
                    "reference": "synthetic:cylinder-fit-run",
                    "accessed_on": "2026-11-11",
                    "note": "Synthetic FIT cylindrical-holder acquisitions"
                },
                "check_acq": {
                    "reference": "synthetic:cylinder-check-run",
                    "accessed_on": "2026-11-11",
                    "note": "Independent synthetic CHECK cylindrical-holder acquisition"
                }
            },
            "properties": props
        }))
        .unwrap()
    }

    fn base_fixture(warp_axis: [f64; 2]) -> Fixture {
        Fixture {
            rotating_holder: Default::default(),
            holder_radius_m: 0.040,
            specimen_width_m: 0.260,
            specimen_height_m: 0.110,
            nominal_free_height_m: 0.050,
            pretension_displacement_m: 0.0005,
            tare_force_n: 0.12,
            tare_torque_nm: -0.002,
            warp_axis,
            cells: [24, 8],
            self_contact: false,
            grip_slip_force_limit_n: None,
            refuse_unmodeled_slip: false,
        }
    }

    fn reference_quantity(value: f64, unit: &str) -> Quantity {
        Quantity {
            value,
            unit: unit.into(),
            evidence: Evidence::Measured,
            source: "spec".into(),
            method: "synthetic independent baseline law".into(),
            conditions: BTreeMap::new(),
            bounds: None,
        }
    }

    fn fixed_law_input(nonlinear_membrane: bool) -> Input {
        let mut material = synthetic_base_material(false);
        for (key, value, unit) in [
            ("warp_stiffness", 900.0, "N/m"),
            ("weft_stiffness", 620.0, "N/m"),
            ("shear_stiffness", 180.0, "N/m"),
            ("bending_rigidity", 0.0, "N*m"),
        ] {
            material
                .properties
                .insert(key.into(), reference_quantity(value, unit));
        }
        let target = if nonlinear_membrane {
            let curve = |values: [[f64; 2]; 5]| {
                json!({"points": values, "source": "spec", "evidence": "measured",
                    "method": "synthetic independent nonlinear law"})
            };
            material.membrane_response = Some(
                serde_json::from_value(json!({
                    "model": "tabulated_green_strain/1",
                    "interpolation": "piecewise_linear",
                    "warp": curve([[-0.3,-270.0],[0.0,0.0],[0.02,18.0],[0.08,180.0],[0.5,1800.0]]),
                    "weft": curve([[-0.3,-186.0],[0.0,0.0],[0.02,12.4],[0.08,124.0],[0.5,1240.0]]),
                    "shear": curve([[-0.5,-180.0],[-0.04,-7.2],[0.0,0.0],[0.04,7.2],[0.5,180.0]]),
                    "coupling": reference_quantity(40.0, "N/m")
                }))
                .unwrap(),
            );
            // A tabulated membrane replaces these scalar observations in ordinary consumers.
            for key in [
                "warp_stiffness",
                "weft_stiffness",
                "poisson_warp_weft",
                "shear_stiffness",
            ] {
                material.properties.remove(key);
            }
            TargetParameter {
                parameter: TargetKind::BendingRigidity,
                bounds: [0.001, 0.005],
                branch_id: None,
            }
        } else {
            material.structure.insert(
                "bending_model".into(),
                ftx_pattern::material_bending::MODEL.into(),
            );
            for (key, value) in [
                ("bending_warp", 0.003),
                ("bending_weft", 0.005),
                ("bending_coupling", 0.0004),
                ("bending_twist", 0.002),
            ] {
                material
                    .properties
                    .insert(key.into(), reference_quantity(value, "N*m"));
            }
            TargetParameter {
                parameter: TargetKind::WarpStiffness,
                bounds: [600.0, 1400.0],
                branch_id: None,
            }
        };
        static_coupon_input(material, target, nonlinear_membrane)
    }

    fn directional_bending_input(target: TargetKind) -> Input {
        let mut input = fixed_law_input(false);
        input.schema = PANEL_BENDING_INPUT_SCHEMA.into();
        input.targets = vec![TargetParameter {
            parameter: target,
            bounds: if target == TargetKind::BendingCoupling {
                [-0.001, 0.001]
            } else {
                [0.001, 0.008]
            },
            branch_id: None,
        }];
        input
    }

    #[test]
    fn directional_bending_requires_complete_sources_and_a_stable_parameter_box() {
        for kind in [
            TargetKind::BendingWarp,
            TargetKind::BendingWeft,
            TargetKind::BendingCoupling,
            TargetKind::BendingTwist,
        ] {
            let input = directional_bending_input(kind);
            assert!(resolve_baseline_and_validate(&input).is_ok(), "{kind:?}");
            for schema in [
                INPUT_SCHEMA,
                HISTORY_INPUT_SCHEMA,
                PARALLEL_INPUT_SCHEMA,
                PLASTIC_INPUT_SCHEMA,
                JOINT_INPUT_SCHEMA,
            ] {
                let mut old = input.clone();
                old.schema = schema.into();
                assert!(resolve_baseline_and_validate(&old).is_err(), "{schema}");
            }
            for change in [
                "source",
                "unit",
                "model",
                "missing",
                "estimate",
                "replacement",
                "adjoint",
            ] {
                let mut invalid = input.clone();
                match change {
                    "source" => {
                        invalid
                            .material
                            .properties
                            .get_mut(kind.key())
                            .unwrap()
                            .source = "missing".into()
                    }
                    "unit" => {
                        invalid
                            .material
                            .properties
                            .get_mut(kind.key())
                            .unwrap()
                            .unit = "N/m".into()
                    }
                    "model" => {
                        invalid.material.structure.remove("bending_model");
                    }
                    "missing" => {
                        invalid.material.properties.remove(kind.key());
                    }
                    "estimate" => {
                        invalid
                            .material
                            .properties
                            .get_mut(kind.key())
                            .unwrap()
                            .evidence = Evidence::Estimate
                    }
                    "replacement" => invalid.replace_existing = false,
                    "adjoint" => invalid.policy.sensitivity = SensitivityMode::Adjoint,
                    _ => unreachable!(),
                }
                assert!(
                    resolve_baseline_and_validate(&invalid).is_err(),
                    "{kind:?} {change}"
                );
            }
        }
        let mut unstable = directional_bending_input(TargetKind::BendingWarp);
        unstable.targets[0].bounds = [0.00001, 0.008];
        assert!(
            resolve_baseline_and_validate(&unstable)
                .err()
                .unwrap()
                .message
                .contains("entire declared")
        );
        let mut negative = directional_bending_input(TargetKind::BendingTwist);
        negative.targets[0].bounds[0] = 0.0;
        assert!(resolve_baseline_and_validate(&negative).is_err());
        let mut coupling = directional_bending_input(TargetKind::BendingCoupling);
        coupling.targets[0].bounds = [-0.004, 0.001];
        assert!(resolve_baseline_and_validate(&coupling).is_err());

        let mut joint = directional_bending_input(TargetKind::BendingWarp);
        joint.targets.push(TargetParameter {
            parameter: TargetKind::WarpStiffness,
            bounds: [600.0, 1400.0],
            branch_id: None,
        });
        joint.experiments[0].observations[0].torque_nm = Some(Channel {
            value: 0.0,
            scale: 1.0,
        });
        let baseline = resolve_baseline_and_validate(&joint).unwrap();
        let mut published = publish(
            &joint,
            &baseline,
            &sha256_hex(b"mixed-panel-receipt"),
            &[0.006, 900.0],
            [[-0.5, 0.5]; 3],
        )
        .unwrap();
        for key in [
            "warp_stiffness",
            "weft_stiffness",
            "poisson_warp_weft",
            "shear_stiffness",
        ] {
            published
                .properties
                .get_mut(key)
                .unwrap()
                .conditions
                .insert(
                    "fitted_green_strain_range".into(),
                    "[[-0.1,0.1],[-0.1,0.1],[-0.1,0.1]]".into(),
                );
        }
        assert!(
            fitted_domain(&published)
                .unwrap_err()
                .message
                .contains("one receipt")
        );
    }

    #[test]
    fn directional_bending_preserves_kinematics_sources_and_public_forward_replay() {
        for normal in [false, true] {
            let mut input = directional_bending_input(TargetKind::BendingWarp);
            if normal {
                input.material.structure.insert(
                    "bending_model".into(),
                    ftx_pattern::material_bending::NORMAL_MODEL.into(),
                );
                for (key, value) in ftx_pattern::material_bending::PREFERRED_CURVATURE_PROPERTIES
                    .into_iter()
                    .zip([2.0, -1.0, 0.3])
                {
                    input
                        .material
                        .properties
                        .insert(key.into(), reference_quantity(value, "1/m"));
                }
            }
            let original = input.material.clone();
            let baseline = resolve_baseline_and_validate(&input).unwrap();
            let candidate = baseline.apply(&input.targets, &[0.006]).unwrap();
            let selected = candidate.panel_bending.unwrap();
            assert_eq!(
                selected.matrix(),
                [
                    [0.006, 0.0004, 0.0],
                    [0.0004, 0.005, 0.0],
                    [0.0, 0.0, 0.002]
                ]
            );
            assert_eq!(selected.uses_normal(), normal);
            assert_eq!(
                selected.preferred_curvature(),
                if normal { [2.0, -1.0, 0.3] } else { [0.0; 3] }
            );
            let material = publish(
                &input,
                &baseline,
                &sha256_hex(b"directional-bending-test"),
                &[0.006],
                [[-0.5, 0.5]; 3],
            )
            .unwrap();
            assert_eq!(material.structure, original.structure);
            for (key, quantity) in &original.properties {
                if key != "bending_warp" {
                    assert_eq!(
                        serde_json::to_value(&material.properties[key]).unwrap(),
                        serde_json::to_value(quantity).unwrap()
                    );
                }
            }
            assert_eq!(
                material.properties["bending_warp"].evidence,
                Evidence::Estimate
            );
            assert_eq!(
                fitted_domain(&material).unwrap().unwrap().ranges(),
                [[-0.5, 0.5]; 3]
            );
            for field in [
                "fitted_green_strain_range",
                "cylinder_panel_bending_fit_sha256",
                "held_out_checks",
            ] {
                let mut incomplete = material.clone();
                incomplete
                    .properties
                    .get_mut("bending_warp")
                    .unwrap()
                    .conditions
                    .remove(field);
                assert!(fitted_domain(&incomplete).is_err(), "{field}");
            }
            let mut mismatched = material.clone();
            let mut second = mismatched.properties["bending_warp"].clone();
            second.conditions.insert(
                "fitted_green_strain_range".into(),
                "[[-0.1,0.1],[-0.1,0.1],[-0.1,0.1]]".into(),
            );
            mismatched.properties.insert("bending_weft".into(), second);
            assert!(fitted_domain(&mismatched).is_err());
            assert_eq!(
                serde_json::to_value(&input.material).unwrap(),
                serde_json::to_value(&original).unwrap()
            );
            let experiment = &input.experiments[0];
            let mut budget = Budget {
                used: 0,
                adjoint_solves: 0,
                limit: 8,
                inherited_domain: None,
                baseline,
                input: &input,
                recovery: SearchRecovery::default(),
            };
            let fit = budget
                .solve(experiment, &experiment.fixture, &[0.006])
                .unwrap();
            let public = cylinder::evaluate(&cylinder::Request {
                schema: cylinder::REQUEST_SCHEMA.into(),
                geometry_output: cylinder::GeometryOutput::EveryStep,
                material: Selection {
                    id: material.id.clone(),
                    record: Some(material),
                    allow_estimates: true,
                    ..Selection::default()
                },
                fixture: experiment.fixture.clone(),
                loading: experiment.loading.clone(),
                nominal_protocol: None,
                controls: input.controls.clone(),
            })
            .unwrap();
            assert_eq!(
                fit.waypoint_states[0].tare_adjusted_force_n,
                public.states[0].tare_adjusted_force_n
            );
            assert_eq!(
                fit.waypoint_states[0].tare_adjusted_torque_nm,
                public.states[0].tare_adjusted_torque_nm
            );
            assert_eq!(
                fit.waypoint_states[0].stored_bending_energy_j,
                public.states[0].stored_bending_energy_j
            );
        }
    }

    #[test]
    fn directional_bending_recovers_twist_from_independent_small_angle_torque() {
        let mut input = directional_bending_input(TargetKind::BendingTwist);
        for (key, value, unit) in [
            ("warp_stiffness", 1.0e5, "N/m"),
            ("weft_stiffness", 1.0e5, "N/m"),
            ("poisson_warp_weft", 0.0, "1"),
            ("shear_stiffness", 10.0, "N/m"),
            ("bending_warp", 1.0e-4, "N*m"),
            ("bending_weft", 2.0e-4, "N*m"),
            ("bending_coupling", 0.0, "N*m"),
            ("bending_twist", 0.0032, "N*m"),
        ] {
            input
                .material
                .properties
                .insert(key.into(), reference_quantity(value, unit));
        }
        input.targets[0].bounds = [0.002, 0.006];
        input.method =
            "Synthetic independent small-angle shell torque; no empirical calibration".into();
        input.controls.static_tolerance_m = 1e-10;
        input.controls.velocity_tolerance_m_s = 1e-10;
        let fit = input.experiments[0].clone();
        let mut check = input.experiments[1].clone();
        check.loading[0].rotation_deg = 0.025;
        input.experiments = [
            ("warp-negative", [0.0, 1.0], -0.05),
            ("warp-zero", [0.0, 1.0], 0.0),
            ("warp-positive", [0.0, 1.0], 0.05),
            ("weft-negative", [1.0, 0.0], -0.05),
            ("weft-zero", [1.0, 0.0], 0.0),
            ("weft-positive", [1.0, 0.0], 0.05),
        ]
        .into_iter()
        .map(|(id, axis, angle)| {
            let mut experiment = fit.clone();
            experiment.id = id.into();
            experiment.observations[0].id = format!("{id}-torque");
            experiment.fixture.warp_axis = axis;
            experiment.loading[0].rotation_deg = angle;
            experiment
        })
        .collect();
        input.experiments.push(check);
        for experiment in &mut input.experiments {
            experiment.fixture.cells = [16, 4];
            experiment.fixture.pretension_displacement_m = 0.0;
            experiment.fixture.tare_force_n = 0.0;
            experiment.fixture.tare_torque_nm = 0.0;
            let angle = experiment.loading[0].rotation_deg;
            experiment.loading[0].axial_displacement_m = 0.0;
            let r = experiment.fixture.holder_radius_m;
            let length = experiment.fixture.nominal_free_height_m;
            let a = angle.to_radians();
            // Continuum shell x(s,z) = [R cos(s/R+a*z/L), R sin(...), z].
            // Hessians x_ss=-n/R, x_sz=-a*n/L and x_zz=-R*(a/L)^2*n yield
            // T = 2*pi*R/L * [G*R^2 + 2*D12 + 4*D66]*a + O(a^3).
            // Independent D66=0.004 N*m supplies half the linear torque. Finite shear
            // stiffness suppresses free nonuniform relaxation. Signed and unloaded FIT
            // states expose mesh torque bias and cover the held-out strain path in both
            // grain orientations; no simulated tare is subtracted from the analytic data.
            let slope = 2.0 * std::f64::consts::PI * r / length * (10.0 * r * r + 4.0 * 0.004);
            experiment.observations[0].force_n = None;
            experiment.observations[0].torque_nm = Some(Channel {
                value: slope * a,
                scale: slope * 0.05_f64.to_radians(),
            });
        }
        let report = calibrate(&input).unwrap();
        assert!(
            report.accepted,
            "{:?}; parameters={:?}",
            report.reasons, report.parameters
        );
        assert_eq!(report.schema, PANEL_BENDING_REPORT_SCHEMA);
        assert!(
            (report.parameters[0] / 0.004 - 1.0).abs() < 0.01,
            "{:?}",
            report.parameters
        );
        assert!(report.fit.peak_scaled < 0.04);
        assert!(report.check.as_ref().unwrap().peak_scaled < 0.04);
        assert!(report.domain_replay_verified);
        assert!(report.selection.is_some());
        assert_eq!(report.adjoint_solves, 0);
    }

    fn static_coupon_input(
        material: Material,
        target: TargetParameter,
        allow_estimated_observations: bool,
    ) -> Input {
        let mut fixture = base_fixture([0.0, 1.0]);
        fixture.cells = [8, 4];
        fixture.pretension_displacement_m = 0.0;
        let experiment = |id: &str, partition, extension, rotation| Experiment {
            id: id.into(),
            fixture: fixture.clone(),
            loading: vec![Waypoint {
                time_s: 0.0,
                axial_displacement_m: extension,
                rotation_deg: rotation,
                clamp_slip_m: 0.0,
            }],
            nominal_protocol: None,
            source: if partition == Partition::Fit {
                "fit_acq"
            } else {
                "check_acq"
            }
            .into(),
            evidence: Evidence::Measured,
            partition,
            observations: vec![Observation {
                id: format!("{id}-force"),
                waypoint_index: 0,
                force_n: Some(Channel {
                    value: 0.0,
                    scale: 1.0,
                }),
                torque_nm: None,
                mean_mid_radius_m: None,
            }],
        };
        Input {
            schema: INPUT_SCHEMA.into(),
            material,
            method: "Synthetic independent fixed-law integration check".into(),
            conditions: BTreeMap::new(),
            fitted_on: "2026-11-12".into(),
            targets: vec![target],
            experiments: vec![
                experiment("fit", Partition::Fit, 0.002, 3.0),
                experiment("check", Partition::Check, 0.001, 1.0),
            ],
            admit_cylindrical_shell_model: true,
            allow_estimated_observations,
            replace_existing: true,
            allow_estimates: true,
            controls: Controls {
                static_tolerance_m: 1e-9,
                velocity_tolerance_m_s: 1e-8,
                ..Controls::default()
            },
            policy: Policy {
                max_rms_scaled: 0.2,
                max_peak_scaled: 0.3,
                max_mesh_scaled: 0.3,
                max_time_scaled: None,
                min_excitation_pivot: 1e-4,
                max_iterations: 40,
                max_forward_solves: 2048,
                sensitivity: SensitivityMode::FiniteDifference,
            },
        }
    }

    #[test]
    fn fixed_constitutive_laws_match_public_forward_and_published_replay() {
        for nonlinear in [false, true] {
            let input = fixed_law_input(nonlinear);
            let baseline = resolve_baseline_and_validate(&input).unwrap();
            let values = [if nonlinear { 0.0025 } else { 900.0 }];
            let domain = StrainDomain::new([[-0.25, 0.4]; 3]).unwrap();
            let published = publish(
                &input,
                &baseline,
                "synthetic-fixed-law",
                &values,
                domain.ranges(),
            )
            .unwrap();
            assert_eq!(
                serde_json::to_value(&published.membrane_response).unwrap(),
                serde_json::to_value(&input.material.membrane_response).unwrap(),
            );
            assert_eq!(published.structure, input.material.structure);
            for key in [
                "bending_warp",
                "bending_weft",
                "bending_coupling",
                "bending_twist",
            ] {
                assert_eq!(
                    serde_json::to_value(published.properties.get(key)).unwrap(),
                    serde_json::to_value(input.material.properties.get(key)).unwrap(),
                );
            }
            let mut budget = Budget {
                used: 0,
                adjoint_solves: 0,
                limit: 100,
                inherited_domain: None,
                baseline,
                input: &input,
                recovery: SearchRecovery::default(),
            };
            for experiment in &input.experiments {
                for factor in [1, 2] {
                    let mut fixture = experiment.fixture.clone();
                    fixture.cells = fixture.cells.map(|n| n * factor);
                    let fitted = budget.solve(experiment, &fixture, &values).unwrap();
                    let replayed = budget
                        .replay(experiment, &fixture, &values, domain)
                        .unwrap();
                    let forward = cylinder::evaluate(&cylinder::Request {
                        schema: cylinder::REQUEST_SCHEMA.into(),
                        geometry_output: cylinder::GeometryOutput::EveryStep,
                        material: Selection {
                            id: published.id.clone(),
                            record: Some(published.clone()),
                            allow_estimates: true,
                            ..Selection::default()
                        },
                        fixture,
                        loading: experiment.loading.clone(),
                        nominal_protocol: None,
                        controls: input.controls.clone(),
                    })
                    .unwrap();
                    for candidate in [&fitted.waypoint_states[0], &replayed.waypoint_states[0]] {
                        let expected = &forward.states[0];
                        assert!(
                            (candidate.tare_adjusted_force_n - expected.tare_adjusted_force_n)
                                .abs()
                                < 1e-9,
                            "nonlinear={nonlinear}, factor={factor}: force changed on publication"
                        );
                        assert!(
                            (candidate.stored_membrane_energy_j
                                - expected.stored_membrane_energy_j)
                                .abs()
                                < 1e-11
                        );
                        assert!(
                            (candidate.stored_bending_energy_j - expected.stored_bending_energy_j)
                                .abs()
                                < 1e-11
                        );
                        for (a, b) in candidate.positions_m.iter().zip(&expected.positions_m) {
                            for (a, b) in a.iter().zip(b) {
                                assert!((a - b).abs() < 1e-10);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fixed_laws_keep_evidence_domains_and_target_overwrite_refusals() {
        let mut nonlinear = fixed_law_input(true);
        nonlinear.allow_estimated_observations = false;
        assert!(
            resolve_baseline_and_validate(&nonlinear)
                .err()
                .unwrap()
                .message
                .contains("estimate consent")
        );
        nonlinear.allow_estimated_observations = true;
        nonlinear.targets[0] = TargetParameter {
            parameter: TargetKind::WarpStiffness,
            bounds: [600.0, 1400.0],
            branch_id: None,
        };
        assert!(
            resolve_baseline_and_validate(&nonlinear)
                .err()
                .unwrap()
                .message
                .contains("cannot discard an existing nonlinear")
        );

        let mut narrow = fixed_law_input(true);
        let law = narrow.material.membrane_response.as_mut().unwrap();
        for (curve, stress) in [
            (&mut law.warp, 0.09),
            (&mut law.weft, 0.062),
            (&mut law.shear, 0.018),
        ] {
            curve.points = vec![[-1e-4, -stress], [0.0, 0.0], [1e-4, stress]];
        }
        let baseline = resolve_baseline_and_validate(&narrow).unwrap();
        let mut budget = Budget {
            used: 0,
            adjoint_solves: 0,
            limit: 100,
            inherited_domain: None,
            baseline,
            input: &narrow,
            recovery: SearchRecovery::default(),
        };
        let experiment = &narrow.experiments[0];
        assert!(
            budget
                .solve(experiment, &experiment.fixture, &[0.0025])
                .is_err(),
            "a fixed nonlinear law's source domain cannot disappear during a bending fit"
        );

        let mut directional = fixed_law_input(false);
        directional
            .material
            .properties
            .get_mut("bending_warp")
            .unwrap()
            .evidence = Evidence::Estimate;
        assert!(resolve_baseline_and_validate(&directional).is_err());
        directional.allow_estimated_observations = true;
        assert!(resolve_baseline_and_validate(&directional).is_ok());
        directional
            .material
            .properties
            .get_mut("bending_warp")
            .unwrap()
            .source = "absent".into();
        assert!(resolve_baseline_and_validate(&directional).is_err());
        directional
            .material
            .properties
            .get_mut("bending_warp")
            .unwrap()
            .source = "spec".into();
        directional.targets[0] = TargetParameter {
            parameter: TargetKind::BendingRigidity,
            bounds: [0.001, 0.005],
            branch_id: None,
        };
        assert!(
            resolve_baseline_and_validate(&directional)
                .err()
                .unwrap()
                .message
                .contains("cannot discard an existing directional")
        );
    }

    fn generate_truth_state(
        fixture: &Fixture,
        loading: &[Waypoint],
        truth: [f64; 4],
        bending_nm: f64,
    ) -> Vec<State> {
        let mut refined = fixture.clone();
        refined.cells = refined.cells.map(|n| n * 2);
        let mat: Material = serde_json::from_value(json!({
            "id": "synthetic/truth",
            "name": "Synthetic truth",
            "form": "woven",
            "sources": {
                "s": {
                    "reference": "synthetic:truth",
                    "accessed_on": "2026-11-11",
                    "note": "Synthetic truth parameters"
                }
            },
            "properties": {
                "areal_density": {"value": 0.21, "unit": "kg/m2", "evidence": "measured", "source": "s", "method": "synthetic-truth"},
                "warp_stiffness": {"value": truth[0], "unit": "N/m", "evidence": "measured", "source": "s", "method": "synthetic-truth"},
                "weft_stiffness": {"value": truth[1], "unit": "N/m", "evidence": "measured", "source": "s", "method": "synthetic-truth"},
                "poisson_warp_weft": {"value": truth[2], "unit": "1", "evidence": "measured", "source": "s", "method": "synthetic-truth"},
                "shear_stiffness": {"value": truth[3], "unit": "N/m", "evidence": "measured", "source": "s", "method": "synthetic-truth"},
                "bending_rigidity": {"value": bending_nm, "unit": "N*m", "evidence": "measured", "source": "s", "method": "synthetic-truth"}
            }
        }))
        .unwrap();
        let req = cylinder::Request {
            schema: cylinder::REQUEST_SCHEMA.into(),
            geometry_output: cylinder::GeometryOutput::EveryStep,
            material: Selection {
                id: mat.id.clone(),
                record: Some(mat),
                ..Selection::default()
            },
            fixture: refined,
            loading: loading.to_vec(),
            nominal_protocol: None,
            controls: Controls {
                max_step_s: 0.25,
                static_tolerance_m: 1e-9,
                velocity_tolerance_m_s: 1e-8,
                ..Controls::default()
            },
        };
        cylinder::evaluate(&req).unwrap().states
    }

    fn build_synthetic_calibration(include_unloaded_thickness: bool) -> (Input, [f64; 4]) {
        // Truth: E_warp = 900 N/m, E_weft = 620 N/m, nu = 0.25 (fixed baseline), G_12 = 180 N/m, B = 2.5e-3 N*m
        let truth_mem = [900.0, 620.0, 0.25, 180.0];
        let truth_bend = 2.5e-3;

        // Exp 1 (FIT): axial warp [0, 1], +/- twist + extension + axial compression barreling
        let f_warp = base_fixture([0.0, 1.0]);
        let load_warp = vec![
            Waypoint {
                time_s: 0.0,
                axial_displacement_m: 0.0,
                rotation_deg: 0.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.15,
                axial_displacement_m: 0.0015,
                rotation_deg: 6.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.30,
                axial_displacement_m: 0.0020,
                rotation_deg: 8.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.50,
                axial_displacement_m: 0.0020,
                rotation_deg: -6.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.65,
                axial_displacement_m: 0.0020,
                rotation_deg: -8.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.80,
                axial_displacement_m: -0.0018,
                rotation_deg: 2.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.92,
                axial_displacement_m: -0.0028,
                rotation_deg: 3.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 1.05,
                axial_displacement_m: -0.0035,
                rotation_deg: 4.0,
                clamp_slip_m: 0.0,
            },
        ];
        let states_warp = generate_truth_state(&f_warp, &load_warp, truth_mem, truth_bend);

        // Exp 2 (FIT): axial weft [1, 0], extension + compression + twist
        let f_weft = base_fixture([1.0, 0.0]);
        let load_weft = vec![
            Waypoint {
                time_s: 0.0,
                axial_displacement_m: 0.0,
                rotation_deg: 0.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.15,
                axial_displacement_m: 0.0014,
                rotation_deg: 4.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.30,
                axial_displacement_m: 0.0018,
                rotation_deg: 5.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.48,
                axial_displacement_m: -0.0014,
                rotation_deg: -2.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.62,
                axial_displacement_m: -0.0023,
                rotation_deg: -3.5,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.75,
                axial_displacement_m: -0.0028,
                rotation_deg: -4.0,
                clamp_slip_m: 0.0,
            },
        ];
        let states_weft = generate_truth_state(&f_weft, &load_weft, truth_mem, truth_bend);

        // Exp 3 (CHECK): 45-degree bias [1/sqrt(2), 1/sqrt(2)], strictly interior strain state
        let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
        let f_bias = base_fixture([inv_sqrt2, inv_sqrt2]);
        let load_bias = vec![
            Waypoint {
                time_s: 0.0,
                axial_displacement_m: 0.0,
                rotation_deg: 0.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 0.25,
                axial_displacement_m: 0.0008,
                rotation_deg: 3.0,
                clamp_slip_m: 0.0,
            },
        ];
        let states_bias = generate_truth_state(&f_bias, &load_bias, truth_mem, truth_bend);

        let input = Input {
            schema: INPUT_SCHEMA.into(),
            material: synthetic_base_material(include_unloaded_thickness),
            method:
                "Synthetic 3D cylindrical-holder warp/weft/bias twist-tension-compression recovery"
                    .into(),
            conditions: BTreeMap::from([("temperature_c".into(), "21".into())]),
            fitted_on: "2026-11-11".into(),
            targets: vec![
                TargetParameter {
                    parameter: TargetKind::WarpStiffness,
                    bounds: [400.0, 1500.0],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::WeftStiffness,
                    bounds: [300.0, 1200.0],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::ShearStiffness,
                    bounds: [60.0, 400.0],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::BendingRigidity,
                    bounds: [1.0e-3, 5.0e-3],
                    branch_id: None,
                },
            ],
            experiments: vec![
                Experiment {
                    id: "fit-warp".into(),
                    fixture: f_warp,
                    loading: load_warp,
                    nominal_protocol: None,
                    source: "fit_acq".into(),
                    evidence: Evidence::Measured,
                    partition: Partition::Fit,
                    observations: vec![
                        Observation {
                            id: "warp-ext-pos-twist".into(),
                            waypoint_index: 2,
                            force_n: Some(Channel {
                                value: states_warp[2].tare_adjusted_force_n,
                                scale: 1.0,
                            }),
                            torque_nm: Some(Channel {
                                value: states_warp[2].tare_adjusted_torque_nm,
                                scale: 0.03,
                            }),
                            mean_mid_radius_m: None,
                        },
                        Observation {
                            id: "warp-ext-neg-twist".into(),
                            waypoint_index: 4,
                            force_n: Some(Channel {
                                value: states_warp[4].tare_adjusted_force_n,
                                scale: 1.0,
                            }),
                            torque_nm: Some(Channel {
                                value: states_warp[4].tare_adjusted_torque_nm,
                                scale: 0.03,
                            }),
                            mean_mid_radius_m: None,
                        },
                        Observation {
                            id: "warp-comp".into(),
                            waypoint_index: 7,
                            force_n: Some(Channel {
                                value: states_warp[7].tare_adjusted_force_n,
                                scale: 0.10,
                            }),
                            torque_nm: Some(Channel {
                                value: states_warp[7].tare_adjusted_torque_nm,
                                scale: 0.03,
                            }),
                            mean_mid_radius_m: None,
                        },
                    ],
                },
                Experiment {
                    id: "fit-weft".into(),
                    fixture: f_weft,
                    loading: load_weft,
                    nominal_protocol: None,
                    source: "fit_acq".into(),
                    evidence: Evidence::Measured,
                    partition: Partition::Fit,
                    observations: vec![
                        Observation {
                            id: "weft-ext-twist".into(),
                            waypoint_index: 2,
                            force_n: Some(Channel {
                                value: states_weft[2].tare_adjusted_force_n,
                                scale: 1.0,
                            }),
                            torque_nm: Some(Channel {
                                value: states_weft[2].tare_adjusted_torque_nm,
                                scale: 0.03,
                            }),
                            mean_mid_radius_m: None,
                        },
                        Observation {
                            id: "weft-comp".into(),
                            waypoint_index: 5,
                            force_n: Some(Channel {
                                value: states_weft[5].tare_adjusted_force_n,
                                scale: 0.15,
                            }),
                            torque_nm: Some(Channel {
                                value: states_weft[5].tare_adjusted_torque_nm,
                                scale: 0.03,
                            }),
                            mean_mid_radius_m: None,
                        },
                    ],
                },
                Experiment {
                    id: "check-bias".into(),
                    fixture: f_bias,
                    loading: load_bias,
                    nominal_protocol: None,
                    source: "check_acq".into(),
                    evidence: Evidence::Measured,
                    partition: Partition::Check,
                    observations: vec![Observation {
                        id: "bias-holdout".into(),
                        waypoint_index: 1,
                        force_n: Some(Channel {
                            value: states_bias[1].tare_adjusted_force_n,
                            scale: 1.0,
                        }),
                        torque_nm: Some(Channel {
                            value: states_bias[1].tare_adjusted_torque_nm,
                            scale: 0.03,
                        }),
                        mean_mid_radius_m: None,
                    }],
                },
            ],
            admit_cylindrical_shell_model: true,
            allow_estimated_observations: false,
            replace_existing: false,
            allow_estimates: true,
            controls: Controls {
                max_step_s: 0.25,
                static_tolerance_m: 1e-9,
                velocity_tolerance_m_s: 1e-8,
                ..Controls::default()
            },
            policy: Policy {
                max_rms_scaled: 0.35,
                max_peak_scaled: 0.6,
                max_mesh_scaled: 0.6,
                max_time_scaled: None,
                min_excitation_pivot: 1e-4,
                max_iterations: 40,
                max_forward_solves: 8192,
                sensitivity: SensitivityMode::FiniteDifference,
            },
        };
        (
            input,
            [truth_mem[0], truth_mem[1], truth_mem[3], truth_bend],
        )
    }

    #[test]
    fn refined_search_shares_the_coarse_forward_solve_budget() {
        let mut input = fixed_law_input(false);
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        let first_start_force = {
            let mut budget = Budget {
                used: 0,
                adjoint_solves: 0,
                limit: 2,
                inherited_domain: None,
                baseline: baseline.clone(),
                input: &input,
                recovery: SearchRecovery::default(),
            };
            let experiment = &input.experiments[0];
            budget
                .solve(experiment, &experiment.fixture, &[800.0])
                .unwrap()
                .waypoint_states[0]
                .tare_adjusted_force_n
        };
        input.experiments[0].observations[0]
            .force_n
            .as_mut()
            .unwrap()
            .value = first_start_force;
        input.policy.max_forward_solves = 2;

        let mut budget = Budget {
            used: 0,
            adjoint_solves: 0,
            limit: input.policy.max_forward_solves,
            inherited_domain: None,
            baseline,
            input: &input,
            recovery: SearchRecovery::default(),
        };
        let (coarse, _, _, _) = search(&input, 0.25, [0.25], 1, &mut budget).unwrap();
        assert!(coarse.converged);
        assert_eq!(coarse.fit_sse, 0.0);
        assert_eq!(budget.used, 2);

        // The exact coarse objective and its sensitivity consume the allowance. Refinement
        // must refuse instead of resetting the counter or publishing the coarse coefficients.
        assert_eq!(
            calibrate(&input).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
    }

    #[test]
    fn timed_calibration_forward_matches_public_truth_on_the_same_mesh() {
        let (input, parameters) = build_synthetic_calibration(false);
        let baseline = resolve_baseline_and_validate(&input).unwrap();
        let mut budget = Budget {
            used: 0,
            adjoint_solves: 0,
            limit: input.policy.max_forward_solves,
            inherited_domain: None,
            baseline,
            input: &input,
            recovery: SearchRecovery::default(),
        };
        let mut residuals = Vec::new();
        for experiment in &input.experiments {
            let mut fixture = experiment.fixture.clone();
            fixture.cells = fixture.cells.map(|n| n * 2);
            let run = budget.solve(experiment, &fixture, &parameters).unwrap();
            for obs in &experiment.observations {
                append_observation_residuals(
                    obs,
                    &run.waypoint_states[obs.waypoint_index],
                    &mut residuals,
                );
            }
        }
        // The public truth has no fitted-domain initial guess. Its reactions must still agree
        // through timed twist reversal and compression at the declared Newton tolerances.
        assert!(
            quality(&residuals).peak_scaled < 1e-4,
            "same-mesh forward residuals: {residuals:?}"
        );
    }

    #[test]
    fn recovers_known_orthotropic_and_bending_parameters_without_fabricating_thickness() {
        let (input, expected) = build_synthetic_calibration(false);
        let report = calibrate(&input).expect("calibration succeeds");
        assert!(
            report.accepted,
            "unexpected rejection: {:?}",
            report.reasons
        );
        assert!(report.domain_replay_verified);
        assert_eq!(report.starts.len(), 3);
        assert!(report.starts.iter().all(|s| s.converged));
        assert!(
            report
                .starts
                .iter()
                .all(|s| s.iterations <= input.policy.max_iterations)
        );
        let best_sse = report
            .starts
            .iter()
            .map(|s| s.fit_sse)
            .min_by(f64::total_cmp)
            .unwrap();
        let reported_sse = report.fit.rms_scaled.powi(2) * report.fit.components as f64;
        assert!(
            (best_sse - reported_sse).abs() < 1e-12,
            "the stationary objective {best_sse} must equal the reported FIT objective {reported_sse}"
        );
        for (i, (&got, &want)) in report.parameters.iter().zip(&expected).enumerate() {
            let rel = (got - want).abs() / want;
            let tol = if i < 3 { 0.03 } else { 0.08 };
            assert!(
                rel < tol,
                "parameter {i} ({got}) differs from truth ({want}) by {:.2}% (tol {:.0}%)",
                rel * 100.0,
                tol * 100.0
            );
        }
        let published = report.material.as_ref().expect("published material");
        // Reported presser-foot thickness stays untouched; unloaded contact thickness is NOT fabricated!
        assert!(!published.properties.contains_key("thickness"));
        assert!(published.properties.contains_key("reported_thickness"));
        let sel = report.selection.as_ref().expect("frozen selection");
        assert!(sel.allow_estimates);
        let resolved = textile_import::catalog().unwrap().resolve(sel).unwrap();
        assert!(
            resolved.mechanics().is_err(),
            "missing unloaded thickness and friction_skin must keep mechanics() unready"
        );
    }

    #[test]
    fn rejects_missing_check_unexcited_target_corrupted_check_and_respects_estimate_gate() {
        let (base, _) = build_synthetic_calibration(true);

        // 1. Active body contact still requires explicit consent for identified estimates.
        let mut gated = base.clone();
        gated.allow_estimates = false;
        let rep_gated = calibrate(&gated).unwrap();
        assert!(rep_gated.accepted);
        let sel_gated = rep_gated.selection.as_ref().unwrap();
        assert!(!sel_gated.allow_estimates);
        let snap_gated = textile_import::catalog()
            .unwrap()
            .resolve(sel_gated)
            .unwrap();
        assert!(snap_gated.mechanics_for_contacts(false).is_err());

        // The fixture has no self-contact; missing same-sheet friction must stay unavailable.
        let rep_ready = calibrate(&base).unwrap();
        assert!(rep_ready.accepted);
        let snap_ready = textile_import::catalog()
            .unwrap()
            .resolve(rep_ready.selection.as_ref().unwrap())
            .unwrap();
        let ready = snap_ready.mechanics_for_contacts(false).unwrap();
        assert_eq!(ready.friction_self, None);
        assert!(snap_ready.mechanics().is_err());

        // 2. Missing CHECK experiment -> accepted == false, no selection published
        let mut no_check = base.clone();
        no_check
            .experiments
            .retain(|e| e.partition == Partition::Fit);
        let rep_no_check = calibrate(&no_check).unwrap();
        assert!(!rep_no_check.accepted);
        assert!(rep_no_check.selection.is_none());
        assert!(
            rep_no_check
                .reasons
                .iter()
                .any(|r| r.contains("held-out CHECK"))
        );

        // 3. Corrupted CHECK observation -> accepted == false
        let mut bad_check = base.clone();
        bad_check.experiments[2].observations[0]
            .force_n
            .as_mut()
            .unwrap()
            .value += 50.0;
        let rep_bad_check = calibrate(&bad_check).unwrap();
        assert!(!rep_bad_check.accepted);
        assert!(rep_bad_check.selection.is_none());
        assert!(
            rep_bad_check
                .reasons
                .iter()
                .any(|r| r.contains("CHECK cylinder"))
        );

        // 4. Unexcited target (twist-only FIT cannot excite weft_stiffness independently of warp/shear)
        let mut unexcited = base.clone();
        unexcited.experiments.retain(|e| e.id != "fit-weft");
        unexcited.experiments[0].loading = vec![
            Waypoint {
                time_s: 0.0,
                axial_displacement_m: 0.0,
                rotation_deg: 0.0,
                clamp_slip_m: 0.0,
            },
            Waypoint {
                time_s: 1.0,
                axial_displacement_m: 0.0,
                rotation_deg: 2.0,
                clamp_slip_m: 0.0,
            },
        ];
        unexcited.experiments[0].observations = vec![
            Observation {
                id: "twist-0".into(),
                waypoint_index: 0,
                force_n: Some(Channel {
                    value: 0.0,
                    scale: 1.0,
                }),
                torque_nm: Some(Channel {
                    value: 0.0,
                    scale: 0.02,
                }),
                mean_mid_radius_m: None,
            },
            Observation {
                id: "twist-1".into(),
                waypoint_index: 1,
                force_n: Some(Channel {
                    value: 1.0,
                    scale: 1.0,
                }),
                torque_nm: Some(Channel {
                    value: 0.05,
                    scale: 0.02,
                }),
                mean_mid_radius_m: None,
            },
        ];
        unexcited.policy.min_excitation_pivot = 0.05;
        let rep_unexcited = calibrate(&unexcited).unwrap();
        assert!(!rep_unexcited.accepted);
        assert!(rep_unexcited.selection.is_none());

        // 5. Forward solve budget exhaustion -> structured BudgetExceeded refusal
        let mut tiny_budget = base;
        tiny_budget.policy.max_forward_solves = 3;
        let err = calibrate(&tiny_budget).unwrap_err();
        assert_eq!(err.code, RefusalCode::BudgetExceeded);
    }

    #[test]
    fn lower_ring_adjoint_and_finite_difference_recover_shear_from_torsion() {
        let mut material = synthetic_base_material(false);
        for (key, value, unit) in [
            ("warp_stiffness", 1200.0, "N/m"),
            ("weft_stiffness", 900.0, "N/m"),
            ("poisson_warp_weft", 0.0, "1"),
            ("bending_rigidity", 0.0, "N*m"),
        ] {
            material
                .properties
                .insert(key.into(), reference_quantity(value, unit));
        }
        let target = TargetParameter {
            parameter: TargetKind::ShearStiffness,
            bounds: [200.0, 650.0],
            branch_id: None,
        };
        let mut input = static_coupon_input(material, target, false);
        input.controls = Controls::default();
        // Characterize normal strain in both material directions. An axial-warp-only
        // acquisition leaves the positive transverse strain domain effectively zero.
        let mut weft = input.experiments[0].clone();
        weft.id = "fit-weft".into();
        weft.observations[0].id = "weft-torque".into();
        weft.fixture.warp_axis = [1.0, 0.0];
        input.experiments.push(weft);
        for e in &mut input.experiments {
            e.fixture.rotating_holder = cylinder::RotatingHolder::Lower;
            let fit = e.partition == Partition::Fit;
            let w = &mut e.loading[0];
            w.rotation_deg = if fit { 0.02 } else { 0.01 };
            w.axial_displacement_m = if fit { 0.0005 } else { 0.00025 };
            // Small-angle torque of the tensioned polygonal cylinder on the prediction mesh.
            // The transverse shear term and axial prestress both resist driven-ring rotation.
            let mut refined = e.fixture.clone();
            refined.cells = refined.cells.map(|n| 2 * n);
            let extension = w.axial_displacement_m / refined.nominal_free_height_m;
            let axial_strain = extension + 0.5 * extension * extension;
            let axial_modulus = if refined.warp_axis == [0.0, 1.0] {
                1200.0
            } else {
                900.0
            };
            let torque = (refined.wrapped_circumference_m() / refined.nominal_free_height_m)
                * (400.0 * refined.isometric_apothem_m().powi(2)
                    + axial_modulus * axial_strain * refined.isometric_mesh_radius_m().powi(2))
                * w.rotation_deg.to_radians();
            let obs = &mut e.observations[0];
            obs.force_n = None;
            obs.torque_nm = Some(Channel {
                value: torque - refined.tare_torque_nm,
                scale: torque,
            });
        }
        for mode in [SensitivityMode::FiniteDifference, SensitivityMode::Adjoint] {
            input.policy.sensitivity = mode;
            let report = calibrate(&input).unwrap();
            assert!(report.accepted, "{mode:?}: {:?}", report.reasons);
            assert!(report.domain_replay_verified && report.selection.is_some());
            assert!((report.parameters[0] - 400.0).abs() < 0.05);
            assert_eq!(report.adjoint_solves > 0, mode == SensitivityMode::Adjoint);
            for prediction in &report.predictions {
                assert!(prediction.state.lower_torque_nm > 0.0);
                assert!(prediction.state.upper_torque_nm < 0.0);
            }
        }
    }

    #[test]
    fn adjoint_static_calibration_matches_finite_difference_across_all_five_targets_and_channels() {
        let truth_mem = [900.0, 620.0, 0.25, 180.0];
        let truth_bend = 2.5e-3;
        let expected = [
            truth_mem[0],
            truth_mem[1],
            truth_mem[2],
            truth_mem[3],
            truth_bend,
        ];

        let make_static_exp = |id: &str,
                               warp_axis: [f64; 2],
                               axial_m: f64,
                               rot_deg: f64,
                               partition: Partition,
                               with_torque: bool|
         -> Experiment {
            let mut fixture = base_fixture(warp_axis);
            fixture.cells = [16, 6];
            let loading = vec![Waypoint {
                time_s: 0.0,
                axial_displacement_m: axial_m,
                rotation_deg: rot_deg,
                clamp_slip_m: 0.0,
            }];
            let states = generate_truth_state(&fixture, &loading, truth_mem, truth_bend);
            let s = &states[0];
            Experiment {
                id: id.into(),
                fixture,
                loading,
                nominal_protocol: None,
                source: if partition == Partition::Fit {
                    "fit_acq"
                } else {
                    "check_acq"
                }
                .into(),
                evidence: Evidence::Measured,
                partition,
                observations: vec![Observation {
                    id: format!("{id}-obs"),
                    waypoint_index: 0,
                    force_n: Some(Channel {
                        value: s.tare_adjusted_force_n,
                        scale: 1.0,
                    }),
                    torque_nm: with_torque.then_some(Channel {
                        value: s.tare_adjusted_torque_nm,
                        scale: 0.03,
                    }),
                    mean_mid_radius_m: Some(Channel {
                        value: s.mid_radius_range_m[2],
                        scale: 1e-3,
                    }),
                }],
            }
        };

        let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
        let fd_input = Input {
            schema: INPUT_SCHEMA.into(),
            material: synthetic_base_material(false),
            method: "Synthetic static 5-target cylindrical-holder FD vs IFT adjoint parity".into(),
            conditions: BTreeMap::from([("temperature_c".into(), "21".into())]),
            fitted_on: "2026-11-20".into(),
            targets: vec![
                TargetParameter {
                    parameter: TargetKind::WarpStiffness,
                    bounds: [500.0, 1400.0],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::WeftStiffness,
                    bounds: [350.0, 1100.0],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::PoissonWarpWeft,
                    bounds: [0.05, 0.45],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::ShearStiffness,
                    bounds: [80.0, 360.0],
                    branch_id: None,
                },
                TargetParameter {
                    parameter: TargetKind::BendingRigidity,
                    bounds: [1.0e-3, 5.0e-3],
                    branch_id: None,
                },
            ],
            experiments: vec![
                make_static_exp(
                    "fit-warp-ext",
                    [0.0, 1.0],
                    0.0020,
                    8.0,
                    Partition::Fit,
                    true,
                ),
                make_static_exp(
                    "fit-warp-comp",
                    [0.0, 1.0],
                    -0.0018,
                    -6.0,
                    Partition::Fit,
                    true,
                ),
                make_static_exp(
                    "fit-weft-ext",
                    [1.0, 0.0],
                    0.0020,
                    8.0,
                    Partition::Fit,
                    true,
                ),
                make_static_exp(
                    "fit-weft-comp",
                    [1.0, 0.0],
                    -0.0018,
                    -6.0,
                    Partition::Fit,
                    false,
                ),
                make_static_exp(
                    "check-bias",
                    [inv_sqrt2, inv_sqrt2],
                    0.0004,
                    2.0,
                    Partition::Check,
                    true,
                ),
            ],
            admit_cylindrical_shell_model: true,
            allow_estimated_observations: false,
            replace_existing: true,
            allow_estimates: true,
            controls: Controls {
                static_tolerance_m: 1e-10,
                velocity_tolerance_m_s: 1e-9,
                ..Controls::default()
            },
            policy: Policy {
                max_rms_scaled: 0.35,
                max_peak_scaled: 0.6,
                max_mesh_scaled: 0.6,
                max_time_scaled: None,
                min_excitation_pivot: 1e-4,
                max_iterations: 40,
                max_forward_solves: 8192,
                sensitivity: SensitivityMode::FiniteDifference,
            },
        };

        let mut adj_input = fd_input.clone();
        adj_input.policy.sensitivity = SensitivityMode::Adjoint;

        // Direct entrywise 11x5 Jacobian check (force_n, torque_nm, mean_mid_radius_m vs
        // E_warp, E_weft, nu, G_12, B) against central finite differences on the coarse mesh.
        {
            let baseline = resolve_baseline_and_validate(&adj_input).unwrap();
            let p_probe = [0.44, 0.36, 0.50, 0.36, 0.375];
            let mut adj_budget = Budget {
                used: 0,
                adjoint_solves: 0,
                limit: 100,
                inherited_domain: None,
                baseline: baseline.clone(),
                input: &adj_input,
                recovery: SearchRecovery::default(),
            };
            let mut eval = evaluate_fit(&adj_input, p_probe, &mut adj_budget)
                .map_err(ForwardFailure::refusal)
                .unwrap();
            let j_adj = adjoint_jacobian(&adj_input, p_probe, &mut adj_budget, &mut eval).unwrap();
            let mut fd_budget = Budget {
                used: 0,
                adjoint_solves: 0,
                limit: 100,
                inherited_domain: None,
                baseline,
                input: &fd_input,
                recovery: SearchRecovery::default(),
            };
            let j_fd = jacobian(&fd_input, p_probe, &mut fd_budget, None).unwrap();
            assert_eq!(j_adj.len(), 11);
            assert_eq!(j_fd.len(), 11);
            for (r, (row_a, row_f)) in j_adj.iter().zip(&j_fd).enumerate() {
                for (c, (&va, &vf)) in row_a.iter().zip(row_f).enumerate() {
                    let denom = va.abs().max(vf.abs()).max(1e-6);
                    let err = (va - vf).abs() / denom;
                    assert!(
                        err < 1e-4,
                        "Jacobian mismatch at ({r},{c}): adjoint={va:.8e} vs central_fd={vf:.8e} (rel={err:.3e})"
                    );
                }
            }
        }

        // Default finite_difference omits the wire field; opt-in adjoint serializes explicitly.
        let fd_policy_json = serde_json::to_value(&fd_input.policy).unwrap();
        assert!(fd_policy_json.get("sensitivity").is_none());
        let adj_policy_json = serde_json::to_value(&adj_input.policy).unwrap();
        assert_eq!(adj_policy_json["sensitivity"], "adjoint");

        let fd_report = calibrate(&fd_input).expect("FD static cylinder calibration succeeds");
        let adj_report =
            calibrate(&adj_input).expect("Adjoint static cylinder calibration succeeds");

        assert!(fd_report.accepted, "FD rejected: {:?}", fd_report.reasons);
        assert!(
            adj_report.accepted,
            "Adjoint rejected: {:?}",
            adj_report.reasons
        );
        assert!(fd_report.domain_replay_verified);
        assert!(adj_report.domain_replay_verified);

        assert_eq!(fd_report.adjoint_solves, 0);
        let fd_report_json = serde_json::to_value(&fd_report).unwrap();
        assert!(fd_report_json.get("adjoint_solves").is_none());

        let fit_channels: usize = adj_input
            .experiments
            .iter()
            .filter(|e| e.partition == Partition::Fit)
            .flat_map(|e| &e.observations)
            .map(Observation::channel_count)
            .sum();
        let total_iters: usize = adj_report.starts.iter().map(|s| s.iterations).sum();
        assert_eq!(fit_channels, 11);
        assert!(adj_report.adjoint_solves > 0);
        assert_eq!(
            adj_report.adjoint_solves,
            total_iters * fit_channels,
            "final refined excitation must reuse the cached adjoint Jacobian with zero extra solves"
        );
        assert!(
            adj_report.forward_solves < fd_report.forward_solves,
            "adjoint should use strictly fewer forward solves than 5-target FD ({} vs {})",
            adj_report.forward_solves,
            fd_report.forward_solves
        );
        let adj_report_json = serde_json::to_value(&adj_report).unwrap();
        assert_eq!(
            adj_report_json["adjoint_solves"].as_u64(),
            Some(adj_report.adjoint_solves as u64)
        );

        for (i, ((&fd_val, &adj_val), &want)) in fd_report
            .parameters
            .iter()
            .zip(&adj_report.parameters)
            .zip(&expected)
            .enumerate()
        {
            let rel_truth = (adj_val - want).abs() / want;
            let tol_truth = if i == 4 { 0.08 } else { 0.03 };
            assert!(
                rel_truth < tol_truth,
                "adjoint parameter {i} ({adj_val}) differs from truth ({want}) by {:.3}%",
                rel_truth * 100.0
            );
            let rel_fd = (adj_val - fd_val).abs() / want;
            assert!(
                rel_fd < 1e-4,
                "adjoint parameter {i} ({adj_val}) differs from FD ({fd_val}) by {:.3e}",
                rel_fd
            );
        }

        let pivot_rel = (adj_report.excitation_pivot - fd_report.excitation_pivot).abs()
            / fd_report.excitation_pivot.max(1e-12);
        assert!(
            pivot_rel < 1e-3,
            "excitation pivot mismatch: adjoint={} vs fd={}",
            adj_report.excitation_pivot,
            fd_report.excitation_pivot
        );
    }

    #[test]
    fn adjoint_mode_refuses_dynamic_self_contact_and_fixed_non_scalar_laws() {
        // 1. Multi-waypoint dynamic FIT trajectory
        let (mut dynamic, _) = build_synthetic_calibration(false);
        dynamic.policy.sensitivity = SensitivityMode::Adjoint;
        let err = calibrate(&dynamic).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(
            err.message.contains("static single-waypoint"),
            "unexpected message: {}",
            err.message
        );

        // 2. Self-contact FIT fixture
        let mut sc_input = fixed_law_input(false);
        sc_input.material = synthetic_base_material(true);
        sc_input
            .material
            .properties
            .get_mut("thickness")
            .unwrap()
            .conditions
            .clear();
        for (key, value, unit) in [
            ("weft_stiffness", 620.0, "N/m"),
            ("shear_stiffness", 180.0, "N/m"),
            ("bending_rigidity", 2.5e-3, "N*m"),
            ("friction_self", 0.25, "1"),
        ] {
            sc_input.material.properties.insert(
                key.into(),
                serde_json::from_value(json!({
                    "value": value,
                    "unit": unit,
                    "evidence": "measured",
                    "source": "spec",
                    "method": "synthetic-baseline"
                }))
                .unwrap(),
            );
        }
        sc_input.targets = vec![TargetParameter {
            parameter: TargetKind::WarpStiffness,
            bounds: [600.0, 1200.0],
            branch_id: None,
        }];
        sc_input.experiments[0].fixture.self_contact = true;
        sc_input.policy.sensitivity = SensitivityMode::Adjoint;
        let err = calibrate(&sc_input).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(
            err.message.contains("self-contact"),
            "unexpected message: {}",
            err.message
        );

        // 3. Fixed nonlinear membrane_response
        let mut nonlinear = fixed_law_input(true);
        nonlinear.policy.sensitivity = SensitivityMode::Adjoint;
        let err = calibrate(&nonlinear).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(
            err.message.contains("homogeneous scalar orthotropic"),
            "unexpected message: {}",
            err.message
        );

        // 4. Fixed directional panel_bending
        let mut directional = fixed_law_input(false);
        directional.policy.sensitivity = SensitivityMode::Adjoint;
        let err = calibrate(&directional).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(
            err.message.contains("homogeneous scalar orthotropic"),
            "unexpected message: {}",
            err.message
        );
    }

    #[test]
    fn max_or_nan_propagates_nan_in_cylinder_fit_norms() {
        assert_eq!(max_or_nan([]), 0.0);
        assert_eq!(max_or_nan([1.5, 4.0, 2.0]), 4.0);
        assert!(max_or_nan([f64::NAN, 1.0]).is_nan());
        assert!(max_or_nan([1.0, f64::NAN]).is_nan());
        assert!(quality(&[1.0, f64::NAN]).peak_scaled.is_nan());
    }
}
