//! Stages 3–4 linear radiometric CIE XYZ stitch immersion, 16-D Sobol Karhunen–Loève Brownian
//! sine-mode drift sampling, smoothed Rockafellar–Uryasev CVaR epigraph optimization via pure-Rust
//! Bertsekas Two-Metric Projected L-BFGS, coherent open-loop horizons, and 5-Regime Pareto ranking
//! (`FTX-K14`, `FTX-K15`).

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode, TargetRaster, det};
use ftx_pattern::dye::{
    DYE_PROGRAM_SCHEMA, DressedAppearanceSummary, DyeDriftLedger, DyeFeatureFloorSummary,
    DyeMachineProfile, DyePlanUncertaintyInput, DyePlanUncertaintyReceipt, DyeSegment,
    DyeingRegime, OpticalMeasurementBasis, Regime3IntakeTimeline, YarnDyeProgram,
    YarnDyeingQualification,
};
use ftx_pattern::knit::{Bed, DrapeUncertaintyReceipt, KnitDoc, WearerAgeClass, YarnRun};
use ftx_pattern::materials::Evidence;
use serde::{Deserialize, Serialize};

use super::lifted_immersion::{
    BertsekasLbfgsConfig, FtxDetMath as ImmersionDetMath, ImmersionError,
    brownian_sine_basis as lifted_brownian_sine_basis, minimize_bertsekas_lbfgs,
    softplus_and_deriv as lifted_softplus_and_deriv,
};
use super::lifted_transport::{
    TransportOutput, run_yarn_porous_transport, vjp_yarn_porous_transport,
};
use super::optics::{
    CieLab, CieXyz, DyeOpticsModel, ciede2000_exact, ciede2000_sq_smooth_grad, linear_xyz_to_lab,
    srgb_u8_to_xyz_d65,
};
use super::transport::{
    CapillaryTransportConfig, forward_capillary_transport, vjp_capillary_transport,
};

/// One stitch's mapping between 1D yarn arc-length `[s_start_m, s_end_m]` and target 2D image UV.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StitchArcMapping {
    /// Stitch course index.
    pub course: u32,
    /// Stitch wale index.
    pub wale: i32,
    /// Undeformed start arc-length along yarn, in metres.
    pub s_start_m: f64,
    /// Undeformed end arc-length along yarn, in metres (`> s_start_m`).
    pub s_end_m: f64,
    /// Normalized target raster horizontal coordinate `u in [0, 1]`.
    pub target_u: f64,
    /// Normalized target raster vertical coordinate `v in [0, 1]`.
    pub target_v: f64,
    /// Draped open-pore grin-through fraction `alpha_pore in [0, 0.95]` at this stitch.
    pub pore_open_fraction: f64,
}

/// Complete 1D-to-2D garment immersion map for one contiguous [`ftx_pattern::knit::YarnRun`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnitStitchMap {
    /// Bound yarn run identifier.
    pub run_id: u32,
    /// True for circular tubular knitting; false for flatbed boustrophedon back-and-forth knitting.
    pub is_circular: bool,
    /// Number of knitted courses.
    pub courses: u32,
    /// Nominal stitches per course.
    pub stitches_per_course: u32,
    /// Total undeformed yarn arc length in metres.
    pub total_yarn_length_m: f64,
    /// Ordered per-stitch arc mappings.
    pub stitches: Vec<StitchArcMapping>,
}

impl KnitStitchMap {
    /// Constructs a canonical rectangular flatbed or circular tubular stitch immersion map.
    #[must_use]
    pub fn regular_grid(
        run_id: u32,
        courses: u32,
        wales: u32,
        loop_length_m: f64,
        is_circular: bool,
        pore_open_fraction: f64,
    ) -> Self {
        let cap = (courses as usize).saturating_mul(wales as usize);
        let mut stitches = Vec::with_capacity(cap);
        let mut s = 0.0_f64;
        for c in 0..courses {
            let reverse = !is_circular && (c % 2 == 1);
            for step in 0..wales {
                let w = if reverse { wales - 1 - step } else { step };
                let s0 = s;
                let s1 = s + loop_length_m;
                s = s1;
                let target_u = (f64::from(w) + 0.5) / f64::from(wales.max(1));
                let target_v = 1.0 - (f64::from(c) + 0.5) / f64::from(courses.max(1));
                stitches.push(StitchArcMapping {
                    course: c,
                    wale: i32::try_from(w).unwrap_or(i32::MAX),
                    s_start_m: s0,
                    s_end_m: s1,
                    target_u,
                    target_v,
                    pore_open_fraction: pore_open_fraction.clamp(0.0, 0.95),
                });
            }
        }
        Self {
            run_id,
            is_circular,
            courses,
            stitches_per_course: wales,
            total_yarn_length_m: s,
            stitches,
        }
    }
}

/// Bounding grid budget enforced when converting a [`KnitDoc`] into a [`KnitStitchMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StitchMapBudget {
    /// Maximum bounding wale span (`w_max - w_min + 1`).
    pub max_wales: u32,
    /// Maximum bounding course span (`c_max - c_min + 1`).
    pub max_courses: u32,
    /// Maximum bounding cells (`wales * courses`).
    pub max_cells: u64,
}

impl StitchMapBudget {
    /// Native CLI / export preview budget (2048 wales x 4096 courses, max 4,000,000 cells).
    pub const CLI: Self = Self {
        max_wales: 2_048,
        max_courses: 4_096,
        max_cells: 4_000_000,
    };

    /// Interactive browser optimizer budget (40 wales x 40 courses, max 1,600 cells).
    pub const BROWSER: Self = Self {
        max_wales: 40,
        max_courses: 40,
        max_cells: 1_600,
    };
}

/// Result of projecting one contiguous [`YarnRun`] of a [`KnitDoc`] onto 1D yarn arc length and
/// normalized 2D target raster coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct MappedKnitDyeRun {
    /// Ordered 1D-to-2D stitch immersion map for the selected yarn run.
    pub stitch_map: KnitStitchMap,
    /// Minimum wale index among selected stitches (offset for projecting onto `0..wales`).
    pub w_min: i32,
    /// Selected source yarn run metadata.
    pub yarn_run: YarnRun,
}

/// Select the single contiguous [`YarnRun`] to plan yarn dyeing for.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] if the requested run ID does not exist, no yarn runs are
/// declared, or multiple yarn runs exist without an explicit `run_id`.
pub fn select_dye_yarn_run(doc: &KnitDoc, run_id: Option<u32>) -> Result<&YarnRun, Refusal> {
    if let Some(id) = run_id {
        return doc
            .yarn_runs
            .iter()
            .find(|run| run.run_id == id)
            .ok_or_else(|| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("knit document has no yarn run {id}"),
                )
            });
    }
    match doc.yarn_runs.as_slice() {
        [run] => Ok(run),
        [] => Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "dye planning requires an explicit source yarn run",
        )),
        _ => Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "this garment has multiple independent yarn paths; select one with an explicit yarn_run_id / --yarn-run",
        )),
    }
}

/// Project one contiguous yarn run of a validated [`KnitDoc`] into a [`KnitStitchMap`] using the
/// document's explicit formation passes (or canonical flatbed/circular order when no passes exist).
///
/// # Errors
/// Validation, [`RefusalCode::UnqualifiedProcess`] for plated/multi-carrier runs without explicit
/// passes, [`RefusalCode::BudgetExceeded`] when dimensions exceed `budget`, or
/// [`RefusalCode::NonFinite`] / [`RefusalCode::InvalidDocument`] on degenerate yarn lengths.
pub fn knit_doc_to_stitch_map(
    doc: &KnitDoc,
    run_id: Option<u32>,
    force_circular: bool,
    pore_open_fraction: f64,
    budget: StitchMapBudget,
) -> Result<MappedKnitDyeRun, Refusal> {
    doc.validate()?;
    Refusal::finite("pore_open_fraction", pore_open_fraction)?;
    if !(0.0..=0.95).contains(&pore_open_fraction) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "pore_open_fraction must be within 0..=0.95",
        ));
    }
    let run = select_dye_yarn_run(doc, run_id)?;
    let selected: Vec<_> = doc
        .stitches
        .iter()
        .filter(|node| {
            (run.start_course..=run.end_course).contains(&node.course)
                && node.carrier_ids.contains(&run.carrier_id)
        })
        .collect();
    if selected.is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "yarn run {} has no stitches for its declared carrier and course range",
                run.run_id
            ),
        ));
    }
    for node in &selected {
        if node.carrier_ids.len() != 1 || node.yarn_id != run.yarn_id {
            return Err(Refusal::new(
                RefusalCode::UnqualifiedProcess,
                "dye planning requires one unplated yarn identity per selected run",
            ));
        }
        if doc.yarn_runs.iter().any(|other| {
            other.run_id != run.run_id
                && other.carrier_id == run.carrier_id
                && (other.start_course..=other.end_course).contains(&node.course)
        }) {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "overlapping yarn runs assign the same carrier stitch to multiple paths",
            ));
        }
    }
    if doc.passes.is_empty()
        && doc
            .stitches
            .iter()
            .any(|node| node.carrier_ids.as_slice() != std::slice::from_ref(&run.carrier_id))
    {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "multi-carrier dye planning requires explicit knitting passes to preserve each yarn path",
        )
        .repair("retain the drafting program's complete passes or supply a separately scheduled panel"));
    }
    let mut c_min = u32::MAX;
    let mut c_max = u32::MIN;
    let mut w_min = i32::MAX;
    let mut w_max = i32::MIN;
    let mut front_cells = BTreeSet::new();
    for st in &selected {
        c_min = c_min.min(st.course);
        c_max = c_max.max(st.course);
        w_min = w_min.min(st.wale);
        w_max = w_max.max(st.wale);
        if matches!(st.bed, Bed::Front | Bed::FrontSlider) {
            front_cells.insert((st.course, st.wale));
        }
    }
    let has_tubular_overlap = selected.iter().any(|st| {
        matches!(st.bed, Bed::Back | Bed::BackSlider) && front_cells.contains(&(st.course, st.wale))
    });
    let courses = c_max.saturating_sub(c_min).saturating_add(1);
    let wales_i64 = i64::from(w_max) - i64::from(w_min) + 1;
    if wales_i64 <= 0
        || wales_i64 > i64::from(budget.max_wales)
        || courses > budget.max_courses
        || (wales_i64 as u64).saturating_mul(u64::from(courses)) > budget.max_cells
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "knit dye stitch map {wales_i64} wales x {courses} courses exceeds budget (max {} wales, {} courses, {} cells)",
                budget.max_wales, budget.max_courses, budget.max_cells
            ),
        ));
    }
    let wales = wales_i64 as u32;
    // Interleaved flat rib is not a tube. Explicit passes remain the authority for
    // formation order, including half-gauge rib, held shoulders and short rows.
    // Drafters built on `HalfGaugeRounds` keep their logical front/back sides on
    // disjoint even/odd wales (whether ribbed or plain). Their declared pathway,
    // half-gauge layout, and explicit passes establish circular topology; multiple
    // passes alone do not identify a tube.
    let declared_half_gauge_tube = !doc.passes.is_empty()
        && matches!(
            (
                doc.metadata.get("pathway").map(String::as_str),
                doc.metadata.get("tube_structure").map(String::as_str),
            ),
            (
                Some("top_down_shaped_torso_tube" | "body_sized_tubular_beanie"),
                Some(
                    "half_gauge_1x1_rib"
                        | "half_gauge_rib_2x2"
                        | "half_gauge_garter"
                        | "half_gauge_seed",
                ),
            ) | (
                Some("bottom_up_three_tube_raglan" | "bottom_up_two_leg_trousers"),
                Some("interleaved_half_gauge"),
            )
        );
    let is_circular = force_circular || has_tubular_overlap || declared_half_gauge_tube;
    let default_loop_m = (2.6 * doc.gauge.blocked_wale_pitch_mm()) * 0.001;
    let mut ordered = selected;
    if doc.passes.is_empty() {
        let course_order: BTreeMap<_, _> = doc
            .stitches
            .iter()
            .map(|node| node.course)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .enumerate()
            .map(|(index, course)| (course, index))
            .collect();
        ordered.sort_by_key(|node| {
            let is_back = matches!(node.bed, Bed::Back | Bed::BackSlider);
            let reverse = if is_circular {
                is_back
            } else {
                course_order.get(&node.course).copied().unwrap_or(0) % 2 == 1
            };
            let wale = if reverse {
                -i64::from(node.wale)
            } else {
                i64::from(node.wale)
            };
            let bed_pass = if is_circular { u8::from(is_back) } else { 0 };
            (node.course, bed_pass, wale, is_back, node.id)
        });
    } else {
        let execution_order: BTreeMap<_, _> = doc
            .passes
            .iter()
            .flat_map(|pass| &pass.stitch_ids)
            .enumerate()
            .map(|(index, &id)| (id, index))
            .collect();
        for node in &ordered {
            if !execution_order.contains_key(&node.id) {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!(
                        "stitch {} is missing from explicit knitting passes required for dye mapping",
                        node.id
                    ),
                ));
            }
        }
        ordered.sort_by_key(|node| execution_order[&node.id]);
    }
    let mut stitches = Vec::with_capacity(ordered.len());
    let mut arc = 0.0_f64;
    for node in ordered {
        let length = node.yarn_length_mm.map_or(default_loop_m, |mm| mm * 0.001);
        if !length.is_finite() || length <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "stitch {} needs a positive finite yarn length for dye mapping",
                    node.id
                ),
            ));
        }
        let start = arc;
        arc += length;
        let wale_offset = (i64::from(node.wale) - i64::from(w_min)) as f64;
        stitches.push(StitchArcMapping {
            course: node.course - c_min,
            wale: node.wale,
            s_start_m: start,
            s_end_m: arc,
            target_u: (wale_offset + 0.5) / f64::from(wales),
            target_v: 1.0 - (f64::from(node.course - c_min) + 0.5) / f64::from(courses),
            pore_open_fraction,
        });
    }
    Refusal::finite("selected run mapped yarn length", arc)?;
    Ok(MappedKnitDyeRun {
        stitch_map: KnitStitchMap {
            run_id: run.run_id,
            is_circular,
            courses,
            stitches_per_course: wales,
            total_yarn_length_m: arc,
            stitches,
        },
        w_min,
        yarn_run: run.clone(),
    })
}

/// Verify a sealed [`DrapeUncertaintyReceipt`] (and optional `expected_pattern_sha256` binding)
/// and derive `(aspect_ratio_stretch_bound, pore_open_fraction)` for stretch-coupled dye planning.
///
/// # Errors
/// [`RefusalCode::VerificationMismatch`] if the seal fails or pattern SHA-256 disagrees, or
/// [`RefusalCode::NonFinite`] / [`RefusalCode::OutOfRange`] on malformed strain ratio.
pub fn stretch_and_pore_from_drape_receipt(
    receipt: &DrapeUncertaintyReceipt,
    expected_pattern_sha256: Option<&str>,
) -> Result<(f64, f64), Refusal> {
    receipt.verify_seal()?;
    if let Some(expected) = expected_pattern_sha256
        && receipt.pattern_sha256 != expected
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "drape uncertainty receipt pattern_sha256 '{}' does not match supplied knit pattern '{expected}'",
                receipt.pattern_sha256
            ),
        )
        .repair("pass the drape_uncertainty_receipt.json generated from this exact knit pattern"));
    }
    Refusal::finite("drape receipt max_strain_ratio", receipt.max_strain_ratio)?;
    if receipt.max_strain_ratio <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "drape uncertainty receipt max_strain_ratio must be positive",
        ));
    }
    let stretch = receipt.max_strain_ratio.max(1.0);
    let pore = (0.05 + 0.35 * (stretch - 1.0)).clamp(0.0, 0.95);
    Ok((stretch, pore))
}

/// Stochastic yarn-intake drift model measured from `Exp-3` calibration swatch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriftParameters {
    /// Systematic proportional stretch/slip bias `epsilon` (dimensionless, e.g. `0.002` = 0.2%).
    pub systematic_eps: f64,
    /// Per-stitch Brownian random-walk standard deviation `sigma_eta` (in stitches, e.g. `0.015`).
    pub stochastic_sigma_eta: f64,
}

/// Computes exact coherent open-loop horizons `(n_max_circular, n_max_flatbed)` in stitches before
/// RMS phase drift reaches half a stitch (`0.5` st -> variance `<= 0.25`):
/// - Circular: `(N * eps)^2 + N * sigma_eta^2 <= 0.25`
/// - Flatbed boustrophedon (adjacent reversed rows double BOTH systematic & shared-prefix random walk!):
///   `(2 * N * eps)^2 + 4 * N * sigma_eta^2 <= 0.25`.
///
/// Delegates directly to lifted `fs-fab::kernel::immersion_inverse::horizons` (`FTX-K15`).
#[must_use]
pub fn coherent_open_loop_horizons(drift: DriftParameters) -> (usize, usize) {
    super::lifted_immersion::coherent_open_loop_horizons::<super::lifted_immersion::FtxDetMath>(
        drift.systematic_eps,
        drift.stochastic_sigma_eta,
    )
}

/// Solver configuration for CVaR-robust inverse yarn dyeing optimization (`FTX-K15`).
#[derive(Clone, Debug)]
pub struct DyeInverseConfig {
    /// Program name.
    pub name: String,
    /// Catalog yarn identifier.
    pub yarn_id: String,
    /// Required wearer age class.
    pub wearer_age_class: WearerAgeClass,
    /// Target dyeing regime.
    pub regime: DyeingRegime,
    /// Number of discrete yarn control cells along `total_yarn_length_m`.
    pub n_cells: usize,
    /// Number of deterministic 16-D Sobol drift scenarios (`16..=32`).
    pub n_sobol_scenarios: usize,
    /// CVaR tail level `alpha in (0, 1)` (default `0.90`).
    pub cvar_alpha: f64,
    /// Softplus epigraph smoothing parameter `tau > 0` (default `0.5`).
    pub cvar_tau: f64,
    /// Sobolev `H^1` smoothness regularization weight `lambda_smooth >= 0`.
    pub lambda_smooth: f64,
    /// Huberized changeover penalty weight `lambda_switch >= 0`.
    pub lambda_switch: f64,
    /// Maximum Bertsekas Two-Metric Projected L-BFGS iterations.
    pub max_iters: usize,
    /// Skin/underlayer background CIE XYZ seen through open pores (`alpha_pore`).
    pub skin_underlayer_xyz: CieXyz,
    /// Neutral-gray CIEDE2000 smoothing epsilon (`1e-4`).
    pub ciede_eps_c: f64,
    /// Yarn drift parameters (`Exp-3`).
    pub drift: DriftParameters,
}

impl DyeInverseConfig {
    /// Drift ensemble used by the native and browser planners, including the nominal preview.
    pub const DEFAULT_SOBOL_SCENARIOS: usize = 16;
}

/// Stage 1 capillary/fixation transport backend for the 4-stage inverse yarn dyeing pipeline
/// (`FTX-K14`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "model", rename_all = "snake_case")]
pub enum Stage1TransportModel {
    /// Fast closed-form zero-flux Neumann Gaussian wicking surrogate (`transport.rs`).
    #[default]
    GaussianCapillary,
    /// Lifted `fs-transport::kernel` coupled porous capillary, competitive sorption, and drying
    /// shrinkage PDE solver (`lifted_transport`).
    PorousYarnPde {
        /// Implicit time steps over `total_time_s` (`1..=64`).
        n_steps: usize,
        /// Total wet dwell / fixation duration in seconds (`> 0`).
        total_time_s: f64,
    },
}

impl Stage1TransportModel {
    /// Default calibrated 4-step, 1.0 s lifted `fs-transport::kernel` porous yarn PDE configuration.
    #[must_use]
    pub const fn porous_default() -> Self {
        Self::PorousYarnPde {
            n_steps: 4,
            total_time_s: 1.0,
        }
    }

    /// Canonical program metadata tag for this Stage 1 transport model.
    #[must_use]
    pub const fn metadata_tag(&self) -> &'static str {
        match self {
            Self::GaussianCapillary => "gaussian_capillary_surrogate",
            Self::PorousYarnPde { .. } => "lifted_fs_transport_porous_pde",
        }
    }

    /// Validates transport-model discretization parameters fail-closed.
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] or [`RefusalCode::NonFinite`].
    pub fn validate(&self) -> Result<(), Refusal> {
        if let Self::PorousYarnPde {
            n_steps,
            total_time_s,
        } = *self
        {
            Refusal::finite("transport_model.total_time_s", total_time_s)?;
            if !(1..=64).contains(&n_steps) || total_time_s <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "PorousYarnPde requires n_steps in 1..=64 and total_time_s > 0 (got n_steps={n_steps}, total_time_s={total_time_s})"
                    ),
                ));
            }
        }
        Ok(())
    }
}

enum Stage1Forward {
    Gaussian(Vec<f64>),
    Porous(Box<TransportOutput>),
}

impl Stage1Forward {
    fn fixed_conc(&self) -> &[f64] {
        match self {
            Self::Gaussian(conc) => conc,
            Self::Porous(out) => &out.c_dry_fix,
        }
    }
}

/// Context supplying calibration provenance, dressed stretch bounds, and optional Regime III
/// intake timeline when sealing [`DyePlanUncertaintyReceipt`] alongside inverse optimization (`FTX-K13`).
#[derive(Clone, Debug, PartialEq)]
pub struct DyeUncertaintyContext {
    /// Optical measurement basis behind the Kubelka–Munk colorimetry curve.
    pub optical_measurement_basis: OpticalMeasurementBasis,
    /// Optional canonical SHA-256 of the bound [`YarnDyeingQualification`].
    pub qualification_sha256: Option<String>,
    /// Evidence basis of the dye optics and transport parameters.
    pub evidence: Evidence,
    /// Upper bound on dressed stitch aspect-ratio stretch distortion (`> 0`, default `1.0`).
    pub aspect_ratio_stretch_bound: f64,
    /// Axial shrinkage fraction threshold above which differential shrinkage stretch perturbation is flagged (`> 0`, default `0.03`).
    pub differential_shrinkage_threshold_frac: f64,
    /// Explicit Knitout-derived intake timeline required when `cfg.regime == DyeingRegime::Regime3InlineDancer`.
    pub regime3_intake_timeline: Option<Regime3IntakeTimeline>,
}

impl Default for DyeUncertaintyContext {
    fn default() -> Self {
        Self {
            optical_measurement_basis: OpticalMeasurementBasis::UnqualifiedUncalibrated,
            qualification_sha256: None,
            evidence: Evidence::Estimate,
            aspect_ratio_stretch_bound: 1.0,
            differential_shrinkage_threshold_frac: 0.03,
            regime3_intake_timeline: None,
        }
    }
}

impl DyeUncertaintyContext {
    /// Derives [`DyeUncertaintyContext`] from a [`YarnDyeingQualification`] record.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] or [`RefusalCode::NonFinite`] if canonical hashing fails.
    pub fn from_qualification(qual: &YarnDyeingQualification) -> Result<Self, Refusal> {
        Ok(Self {
            optical_measurement_basis: qual.optical_measurement_basis,
            qualification_sha256: Some(qual.canonical_sha256()?),
            evidence: qual.evidence,
            aspect_ratio_stretch_bound: 1.0,
            differential_shrinkage_threshold_frac: 0.03,
            regime3_intake_timeline: None,
        })
    }
}

/// Complete 4-stage radiometric forward objective and exact analytical gradient evaluation
/// (`FTX-K14`, `FTX-K15`).
#[derive(Clone, Debug)]
pub struct DyeObjectiveEval {
    /// Smoothed Rockafellar–Uryasev CVaR + Sobolev `H^1` + Huber changeover objective value.
    pub objective: f64,
    /// Exact analytical reverse-mode gradient `d(objective) / d(u)` (length `n_cells * n_primaries`).
    pub grad_u: Vec<f64>,
    /// Per-scenario mean squared smooth CIEDE2000 loss across the Sobol drift ensemble.
    pub scenario_losses: Vec<f64>,
    /// Per-stitch nominal zero-drift linear radiometric CIE XYZ (after pore grin-through).
    pub nominal_stitch_xyz: Vec<CieXyz>,
}

/// Complete output of the inverse continuous yarn dyeing optimizer.
#[derive(Clone, Debug)]
pub struct DyeInverseResult {
    /// Optimized, validated `ftx-dye-program/1` ready for physical hazard verification & emission.
    pub program: YarnDyeProgram,
    /// Sealed Seam-4 uncertainty and Four-Claims receipt for downstream `ftx-export` verification.
    pub uncertainty_receipt: DyePlanUncertaintyReceipt,
    /// Median predicted perceptual CIEDE2000 error across all foreground stitches & drift scenarios.
    pub delta_e00_p50: f64,
    /// 95th-percentile worst-case drift CIEDE2000 error.
    pub delta_e00_p95: f64,
    /// Irreducible dye-gamut floor CIEDE2000 (best achievable without transport blur or drift).
    pub gamut_floor_delta_e00: f64,
    /// Fraction of target spatial-frequency energy exceeding applicator transport bandwidth.
    pub unreproducible_energy_fraction: f64,
    /// Coherent open-loop horizon `(circular_stitches, flatbed_stitches)`.
    pub coherent_horizons: (usize, usize),
    /// Per-stitch predicted sRGB preview (`nominal` zero-drift scenario).
    pub predicted_stitch_srgb: Vec<[u8; 3]>,
    /// Final smoothed CVaR objective value and iteration count.
    pub final_objective: f64,
    /// Iterations executed.
    pub iterations: usize,
}

/// One candidate in the five-regime comparison (`FTX-K15`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DyeRegimeScore {
    /// Candidate regime.
    pub regime: DyeingRegime,
    /// True if hardware & physical horizon prerequisites are satisfied.
    pub feasible: bool,
    /// Blocking reason if `!feasible`.
    pub refusal_reason: Option<String>,
    /// Predicted p95 CIEDE2000 error for this regime.
    pub expected_delta_e00_p95: f64,
    /// Estimated hardware & operational complexity score (`1` = simplest, `5` = highest).
    pub complexity_rank: u8,
    /// Feasible regimes no worse on predicted p95 color error and complexity, strictly better
    /// on at least one. An empty list marks the two-objective frontier. Absent for an unranked
    /// row, including older reports, unavailable hardware or a target with no sampled foreground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fidelity_complexity_dominated_by: Option<Vec<DyeingRegime>>,
    /// Human-readable recommendation summary.
    pub rationale: String,
}

/// Gray-code direction vectors in units of 1/64. The solver admits at most 64
/// scenarios, so only the first six columns of the Joe–Kuo D6 construction
/// (new-joe-kuo-6.21201, dimensions 1..=16) enter any point.
#[rustfmt::skip]
const SOBOL_DIRECTIONS: [[u8; 16]; 6] = [
    [32; 16],
    [16, 48, 48, 48, 16, 16, 48, 16, 16, 16, 16, 16, 48, 48, 16, 48],
    [8, 40, 24, 8, 8, 24, 40, 40, 40, 56, 40, 8, 40, 24, 8, 8],
    [4, 60, 36, 20, 44, 12, 52, 20, 20, 44, 4, 12, 20, 36, 60, 52],
    [2, 34, 58, 62, 62, 50, 22, 34, 10, 38, 2, 22, 62, 14, 42, 54],
    [1, 51, 23, 29, 55, 9, 37, 9, 53, 37, 27, 43, 35, 49, 21, 49],
];

fn sobol_point(index: usize) -> [f64; 16] {
    debug_assert!(index < 64);
    let gray = index ^ (index >> 1);
    let mut point = [0_u8; 16];
    for (bit, direction) in SOBOL_DIRECTIONS.iter().enumerate() {
        if gray & (1 << bit) != 0 {
            for (coordinate, &digit) in point.iter_mut().zip(direction) {
                *coordinate ^= digit;
            }
        }
    }
    point.map(|digit| f64::from(digit) / 64.0)
}

/// The odd fifteenth normal uses its own uniform coordinate. Reusing an angle
/// from a Box–Muller pair would correlate independent modes. All nonzero Sobol
/// coordinates here lie in [1/64, 63/64], inside the normal CDF at ±3.
fn last_mode_normal(uniform: f64) -> f64 {
    if uniform == 0.5 {
        return 0.0;
    }
    let (mut lo, mut hi) = (-3.0, 3.0);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if 0.5 * det::erfc(-mid / std::f64::consts::SQRT_2) < uniform {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Scenario zero remains the nominal preview. The first Sobol coordinate bounds
/// systematic slip, independent of the fifteen standard-normal Brownian modes.
fn drift_scenario(index: usize, max_bias: f64) -> (f64, [f64; 15]) {
    let mut modes = [0.0; 15];
    if index == 0 {
        return (0.0, modes);
    }
    let point = sobol_point(index);
    let (uniforms, _) = point[1..15].as_chunks::<2>();
    for (pair, uv) in modes[..14].as_chunks_mut::<2>().0.iter_mut().zip(uniforms) {
        let radius = det::sqrt(-2.0 * det::ln(uv[0]));
        let (sin, cos) = det::sin_cos(std::f64::consts::TAU * uv[1]);
        pair[0] = radius * cos;
        pair[1] = radius * sin;
    }
    modes[14] = last_mode_normal(point[15]);
    ((2.0 * point[0] - 1.0) * max_bias.abs(), modes)
}

fn brownian_basis(t: f64) -> [f64; 15] {
    lifted_brownian_sine_basis::<ImmersionDetMath>(t)
}

/// Computes exact piecewise-linear box-kernel cell weights for an arc interval `[a, b]` on grid `ds`.
fn box_kernel_weights(a: f64, b: f64, ds: f64, n_cells: usize) -> Vec<(usize, f64)> {
    let len = (b - a).max(1e-9);
    let c_lo = ((a / ds).floor() as isize).clamp(0, (n_cells - 1) as isize) as usize;
    let c_hi = ((b / ds).floor() as isize).clamp(0, (n_cells - 1) as isize) as usize;
    let mut weights = Vec::with_capacity(c_hi - c_lo + 1);
    let mut sum = 0.0;
    for c in c_lo..=c_hi {
        let lo = (c as f64) * ds;
        let hi = lo + ds;
        let overlap = (b.min(hi) - a.max(lo)).max(0.0);
        if overlap > 0.0 {
            let w = overlap / len;
            weights.push((c, w));
            sum += w;
        }
    }
    if weights.is_empty() || sum <= 1e-12 {
        let c = (((0.5 * (a + b)) / ds).floor() as isize).clamp(0, (n_cells - 1) as isize) as usize;
        return vec![(c, 1.0)];
    }
    for (_, w) in &mut weights {
        *w /= sum;
    }
    weights
}

/// Overflow-safe smooth positive part `psi_tau(z) = tau * ln(1 + exp(z / tau))` and derivative
/// `sigmoid(z / tau)`, delegated directly to lifted `fs-fab::kernel::immersion_inverse` (`FTX-K15`).
fn softplus_and_deriv(z: f64, tau: f64) -> (f64, f64) {
    lifted_softplus_and_deriv::<ImmersionDetMath>(z, tau)
}

/// Solves the strictly convex 1D Rockafellar–Uryasev smoothed CVaR inner minimization
/// `min_eta [ eta + (1 / ((1 - alpha) * K)) * sum_k psi_tau(L_k - eta) ]` to machine precision,
/// returning `(cvar_value, weights)` where `weights[k] = sigmoid((L_k - eta*) / tau) / ((1-alpha)*K)`
/// satisfies `sum_k weights[k] == 1` and gives the exact Envelope-Theorem gradient `sum_k w_k dL_k/du`.
fn solve_smooth_cvar(losses: &[f64], alpha: f64, tau: f64) -> (f64, Vec<f64>) {
    let k_n = losses.len();
    debug_assert!(k_n > 0);
    let tail_prob = (1.0 - alpha).clamp(0.01, 0.999);
    let tau = tau.max(1e-4);
    let inv_tail = 1.0 / (tail_prob * (k_n as f64));
    let mut l_min = f64::INFINITY;
    let mut l_max = f64::NEG_INFINITY;
    for &l in losses {
        l_min = l_min.min(l);
        l_max = l_max.max(l);
    }
    // Exact closed bracket where F'(eta) = 1 - inv_tail * sum sigmoid((L_k - eta)/tau) crosses 0:
    // sigmoid(-shift / tau) == tail_prob => shift = tau * ln((1 - tail_prob) / tail_prob).
    let shift = tau * det::ln((1.0 - tail_prob) / tail_prob);
    let mut lo = l_min + shift;
    let mut hi = l_max + shift;
    let mut eta = 0.5 * (lo + hi);
    if hi - lo > 1e-13 * (1.0 + hi.abs() + lo.abs()) {
        for _ in 0..48 {
            let mut sum_sig = 0.0;
            let mut sum_dsig = 0.0;
            for &l in losses {
                let (_, sig) = softplus_and_deriv(l - eta, tau);
                sum_sig += sig;
                sum_dsig += sig * (1.0 - sig);
            }
            let f_prime = 1.0 - inv_tail * sum_sig;
            if f_prime.abs() < 1e-13 {
                break;
            }
            if f_prime < 0.0 {
                lo = eta;
            } else {
                hi = eta;
            }
            let f_second = (inv_tail / tau) * sum_dsig;
            let newton = if f_second > 1e-18 {
                eta - f_prime / f_second
            } else {
                f64::NAN
            };
            eta = if newton.is_finite() && newton > lo && newton < hi {
                newton
            } else {
                0.5 * (lo + hi)
            };
            if hi - lo <= 1e-13 * (1.0 + hi.abs() + lo.abs()) {
                break;
            }
        }
    }
    let (cvar, _d_eta, weights) = super::lifted_immersion::smooth_cvar_epigraph_and_grad::<
        super::lifted_immersion::FtxDetMath,
    >(losses, eta, 1.0 - tail_prob, tau);
    (cvar, weights)
}

struct PreparedDyeProblem {
    n_cells: usize,
    n_p: usize,
    mean_loop_m: f64,
    target_lab: Vec<CieLab>,
    target_alpha: Vec<f64>,
    alpha_sum: f64,
    scenario_weights: Vec<Vec<Vec<(usize, f64)>>>,
    u_max: Vec<f64>,
}

impl PreparedDyeProblem {
    fn prepare(
        target: &TargetRaster,
        stitch_map: &KnitStitchMap,
        machine: &DyeMachineProfile,
        optics: &DyeOpticsModel,
        transport_cfg: &CapillaryTransportConfig,
        cfg: &DyeInverseConfig,
    ) -> Result<Self, Refusal> {
        machine.validate()?;
        optics.validate()?;
        transport_cfg.validate()?;
        let n_p = optics.primaries.len();
        if n_p == 0 || machine.primaries.len() != n_p || transport_cfg.rf_retardations.len() != n_p
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "optics, transport, and dye machine primary counts must agree",
            ));
        }
        if cfg.n_cells < 4 || stitch_map.stitches.is_empty() {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "inverse dye solver requires >= 4 yarn cells and >= 1 stitch mapping",
            ));
        }
        if cfg.n_sobol_scenarios == 0 || cfg.n_sobol_scenarios > 64 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "n_sobol_scenarios must lie in 1..=64 (got {})",
                    cfg.n_sobol_scenarios
                ),
            ));
        }
        Refusal::finite("total_yarn_length_m", stitch_map.total_yarn_length_m)?;
        if stitch_map.total_yarn_length_m <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "stitch_map total_yarn_length_m must be strictly positive",
            ));
        }
        for (si, st) in stitch_map.stitches.iter().enumerate() {
            for (name, val) in [
                ("s_start_m", st.s_start_m),
                ("s_end_m", st.s_end_m),
                ("target_u", st.target_u),
                ("target_v", st.target_v),
                ("pore_open_fraction", st.pore_open_fraction),
            ] {
                Refusal::finite(name, val)?;
            }
            if st.s_start_m < 0.0
                || st.s_end_m <= st.s_start_m
                || st.s_end_m > stitch_map.total_yarn_length_m + 1e-9
                || !(0.0..=1.0).contains(&st.target_u)
                || !(0.0..=1.0).contains(&st.target_v)
                || !(0.0..=0.95).contains(&st.pore_open_fraction)
            {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "stitch_map stitch[{si}] has invalid arc range, UV, or pore_open_fraction"
                    ),
                ));
            }
        }
        for (name, val) in [
            ("cvar_alpha", cfg.cvar_alpha),
            ("cvar_tau", cfg.cvar_tau),
            ("lambda_smooth", cfg.lambda_smooth),
            ("lambda_switch", cfg.lambda_switch),
            ("ciede_eps_c", cfg.ciede_eps_c),
            ("drift.systematic_eps", cfg.drift.systematic_eps),
            ("drift.stochastic_sigma_eta", cfg.drift.stochastic_sigma_eta),
            ("skin_underlayer_xyz.x", cfg.skin_underlayer_xyz.x),
            ("skin_underlayer_xyz.y", cfg.skin_underlayer_xyz.y),
            ("skin_underlayer_xyz.z", cfg.skin_underlayer_xyz.z),
        ] {
            Refusal::finite(name, val)?;
        }
        if !(0.0 < cfg.cvar_alpha && cfg.cvar_alpha < 1.0)
            || cfg.cvar_tau <= 0.0
            || cfg.lambda_smooth < 0.0
            || cfg.lambda_switch < 0.0
            || cfg.ciede_eps_c <= 0.0
            || cfg.drift.stochastic_sigma_eta < 0.0
            || cfg.skin_underlayer_xyz.x < 0.0
            || cfg.skin_underlayer_xyz.y < 0.0
            || cfg.skin_underlayer_xyz.z < 0.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "invalid inverse dye solver CVaR, regularization, drift, or underlayer parameters",
            ));
        }
        if cfg.name.trim().is_empty() || cfg.yarn_id.trim().is_empty() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "inverse dye solver requires non-empty program name and yarn_id",
            ));
        }

        let mut target_lab = Vec::with_capacity(stitch_map.stitches.len());
        let mut target_alpha = Vec::with_capacity(stitch_map.stitches.len());
        let mut alpha_sum = 0.0;
        for st in &stitch_map.stitches {
            let px = ((st.target_u * f64::from(target.width)).floor() as u32)
                .min(target.width.saturating_sub(1));
            let py = ((st.target_v * f64::from(target.height)).floor() as u32)
                .min(target.height.saturating_sub(1));
            let (rgb, a_w) = target.pixel(px, py).unwrap_or(([255, 255, 255], 0.0));
            let xyz = srgb_u8_to_xyz_d65(rgb);
            let (lab, _) = linear_xyz_to_lab(xyz);
            target_lab.push(lab);
            let w = f64::from(a_w);
            target_alpha.push(w);
            alpha_sum += w;
        }
        if alpha_sum <= 1e-9 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "target raster has zero foreground alpha weight over the stitch map",
            ));
        }

        let n_cells = cfg.n_cells;
        let ds_dry = transport_cfg.ds_m * (1.0 - transport_cfg.shrinkage_axial_frac);
        let mean_loop_m = stitch_map.total_yarn_length_m / (stitch_map.stitches.len() as f64);
        let scenarios: Vec<_> = (0..cfg.n_sobol_scenarios)
            .map(|index| drift_scenario(index, cfg.drift.systematic_eps))
            .collect();
        let walk_scale = cfg.drift.stochastic_sigma_eta
            * det::sqrt(stitch_map.stitches.len() as f64)
            * mean_loop_m;
        let mut scenario_weights: Vec<_> = (0..scenarios.len())
            .map(|_| Vec::with_capacity(stitch_map.stitches.len()))
            .collect();
        for st in &stitch_map.stitches {
            // Use the same material-coordinate field at both endpoints. Adjacent
            // intervals then share an endpoint even on a variable-length run.
            let start_basis = brownian_basis(st.s_start_m / stitch_map.total_yarn_length_m);
            let end_basis = brownian_basis(st.s_end_m / stitch_map.total_yarn_length_m);
            for ((bias, modes), weights) in scenarios.iter().zip(&mut scenario_weights) {
                let warp = |s: f64, basis: &[f64; 15]| {
                    let walk: f64 = basis.iter().zip(modes).map(|(phi, z)| phi * z).sum();
                    s * (1.0 + bias) + walk_scale * walk
                };
                let start = warp(st.s_start_m, &start_basis);
                let end = warp(st.s_end_m, &end_basis);
                if !start.is_finite() || !end.is_finite() || end <= start {
                    return Err(Refusal::new(
                        RefusalCode::DegenerateGeometry,
                        "yarn drift folds a stitch interval or gives it a non-finite endpoint",
                    ));
                }
                weights.push(box_kernel_weights(start, end, ds_dry, n_cells));
            }
        }
        let u_max: Vec<f64> = machine.primaries.iter().map(|p| p.max_dose_per_m).collect();
        Ok(Self {
            n_cells,
            n_p,
            mean_loop_m,
            target_lab,
            target_alpha,
            alpha_sum,
            scenario_weights,
            u_max,
        })
    }

    fn eval(
        &self,
        u: &[f64],
        stitch_map: &KnitStitchMap,
        optics: &DyeOpticsModel,
        transport_cfg: &CapillaryTransportConfig,
        transport_model: Stage1TransportModel,
        cfg: &DyeInverseConfig,
    ) -> Result<DyeObjectiveEval, Refusal> {
        let n_cells = self.n_cells;
        let n_p = self.n_p;
        let n_u = n_cells * n_p;
        let n_scen = self.scenario_weights.len();

        // Stage 1 factored OUTSIDE the K-scenario drift loop!
        let stage1 = match transport_model {
            Stage1TransportModel::GaussianCapillary => {
                let tr = forward_capillary_transport(u, n_cells, transport_cfg)?;
                Stage1Forward::Gaussian(tr.fixed_conc)
            }
            Stage1TransportModel::PorousYarnPde {
                n_steps,
                total_time_s,
            } => {
                let tr =
                    run_yarn_porous_transport(u, n_cells, transport_cfg, n_steps, total_time_s)?;
                Stage1Forward::Porous(Box::new(tr))
            }
        };
        let fixed_conc = stage1.fixed_conc();

        // Stage 2: per-cell linear CIE XYZ + Jacobian dXYZ/dc (also factored outside K-loop!)
        let mut cell_xyz = Vec::with_capacity(n_cells);
        let mut cell_jac = Vec::with_capacity(n_cells);
        for c in 0..n_cells {
            let (xyz, jac) =
                optics.concentrations_to_xyz_and_jac(&fixed_conc[c * n_p..(c + 1) * n_p])?;
            cell_xyz.push(xyz);
            cell_jac.push(jac);
        }

        // Stages 3 & 4 over K drift scenarios (linear XYZ mixing -> pore grin-through -> Lab -> CIEDE2000!)
        let mut scen_losses = vec![0.0_f64; n_scen];
        let mut scen_adj_xyz = vec![vec![[0.0_f64; 3]; n_cells]; n_scen];
        let mut nominal_stitch_xyz = Vec::with_capacity(stitch_map.stitches.len());

        for k in 0..n_scen {
            let mut loss_k = 0.0;
            for (si, st) in stitch_map.stitches.iter().enumerate() {
                let w_alpha = self.target_alpha[si] / self.alpha_sum;
                let mut mix = CieXyz::default();
                for &(ci, w_cell) in &self.scenario_weights[k][si] {
                    mix.x += w_cell * cell_xyz[ci].x;
                    mix.y += w_cell * cell_xyz[ci].y;
                    mix.z += w_cell * cell_xyz[ci].z;
                }
                let ap = st.pore_open_fraction;
                let obs = CieXyz {
                    x: (1.0 - ap) * mix.x + ap * cfg.skin_underlayer_xyz.x,
                    y: (1.0 - ap) * mix.y + ap * cfg.skin_underlayer_xyz.y,
                    z: (1.0 - ap) * mix.z + ap * cfg.skin_underlayer_xyz.z,
                };
                if k == 0 {
                    nominal_stitch_xyz.push(obs);
                }
                if w_alpha <= 0.0 {
                    continue;
                }
                let (lab, j_lab_xyz) = linear_xyz_to_lab(obs);
                let (de_sq, g_lab) =
                    ciede2000_sq_smooth_grad(lab, self.target_lab[si], cfg.ciede_eps_c);
                loss_k += w_alpha * de_sq;

                // Chain rule: dL/d(obs_xyz) = w_alpha * (J_lab_xyz^T * g_lab)
                let mut g_obs = [0.0; 3];
                for j in 0..3 {
                    g_obs[j] = w_alpha
                        * (j_lab_xyz[0][j] * g_lab[0]
                            + j_lab_xyz[1][j] * g_lab[1]
                            + j_lab_xyz[2][j] * g_lab[2]);
                }
                let factor = 1.0 - ap;
                for &(ci, w_cell) in &self.scenario_weights[k][si] {
                    let s = factor * w_cell;
                    scen_adj_xyz[k][ci][0] += s * g_obs[0];
                    scen_adj_xyz[k][ci][1] += s * g_obs[1];
                    scen_adj_xyz[k][ci][2] += s * g_obs[2];
                }
            }
            scen_losses[k] = loss_k;
        }

        // Exact inner Rockafellar-Uryasev CVaR epigraph minimization + Envelope-Theorem weights
        let (mut obj, scen_weights) = solve_smooth_cvar(&scen_losses, cfg.cvar_alpha, cfg.cvar_tau);
        let mut adj_cell_xyz = vec![[0.0_f64; 3]; n_cells];
        for (k, &wk) in scen_weights.iter().enumerate() {
            for c in 0..n_cells {
                adj_cell_xyz[c][0] += wk * scen_adj_xyz[k][c][0];
                adj_cell_xyz[c][1] += wk * scen_adj_xyz[k][c][1];
                adj_cell_xyz[c][2] += wk * scen_adj_xyz[k][c][2];
            }
        }

        // Backprop Stage 2 (optics) -> Stage 1 (transport VJP)
        let mut adj_conc = vec![0.0_f64; n_u];
        for c in 0..n_cells {
            for p in 0..n_p {
                let j = cell_jac[c][p];
                adj_conc[c * n_p + p] = j[0] * adj_cell_xyz[c][0]
                    + j[1] * adj_cell_xyz[c][1]
                    + j[2] * adj_cell_xyz[c][2];
            }
        }
        let mut grad_u = match (&stage1, transport_model) {
            (Stage1Forward::Gaussian(_), Stage1TransportModel::GaussianCapillary) => {
                vjp_capillary_transport(&adj_conc, n_cells, transport_cfg)?
            }
            (
                Stage1Forward::Porous(tr),
                Stage1TransportModel::PorousYarnPde {
                    n_steps,
                    total_time_s,
                },
            ) => vjp_yarn_porous_transport(
                u,
                &adj_conc,
                n_cells,
                transport_cfg,
                n_steps,
                total_time_s,
                tr,
            )?,
            _ => unreachable!("Stage1Forward variant always matches transport_model"),
        };

        // Add Sobolev H^1 smoothness + smooth Huberized changeover penalty via lifted
        // `fs-fab::kernel::immersion_inverse::cvar_epigraph::add_control_regularizers` (`FTX-K15`).
        obj += super::lifted_immersion::add_control_regularizers::<
            super::lifted_immersion::FtxDetMath,
        >(
            u,
            n_cells,
            n_p,
            0.5 * cfg.lambda_smooth,
            cfg.lambda_switch,
            0.05,
            &mut grad_u,
        );

        Ok(DyeObjectiveEval {
            objective: obj,
            grad_u,
            scenario_losses: scen_losses,
            nominal_stitch_xyz,
        })
    }

    /// Evaluates exact Sharma (2005) CIEDE2000 across ALL foreground stitches AND all `K` Sobol
    /// drift scenarios (plus nominal `k = 0` sRGB preview) so reported `delta_e00_mean/p50/p95`
    /// never hide drift-induced color error behind the zero-drift baseline.
    fn eval_drift_ensemble_diagnostics(
        &self,
        u: &[f64],
        stitch_map: &KnitStitchMap,
        optics: &DyeOpticsModel,
        transport_cfg: &CapillaryTransportConfig,
        transport_model: Stage1TransportModel,
        cfg: &DyeInverseConfig,
    ) -> Result<(Vec<f64>, Vec<[u8; 3]>), Refusal> {
        let n_cells = self.n_cells;
        let n_p = self.n_p;
        let n_scen = self.scenario_weights.len();
        let stage1 = match transport_model {
            Stage1TransportModel::GaussianCapillary => {
                let tr = forward_capillary_transport(u, n_cells, transport_cfg)?;
                Stage1Forward::Gaussian(tr.fixed_conc)
            }
            Stage1TransportModel::PorousYarnPde {
                n_steps,
                total_time_s,
            } => {
                let tr =
                    run_yarn_porous_transport(u, n_cells, transport_cfg, n_steps, total_time_s)?;
                Stage1Forward::Porous(Box::new(tr))
            }
        };
        let fixed_conc = stage1.fixed_conc();
        let mut cell_xyz = Vec::with_capacity(n_cells);
        for c in 0..n_cells {
            let (xyz, _) =
                optics.concentrations_to_xyz_and_jac(&fixed_conc[c * n_p..(c + 1) * n_p])?;
            cell_xyz.push(xyz);
        }
        let mut de_list = Vec::with_capacity(n_scen * stitch_map.stitches.len());
        let mut predicted_stitch_srgb = Vec::with_capacity(stitch_map.stitches.len());
        for k in 0..n_scen {
            for (si, st) in stitch_map.stitches.iter().enumerate() {
                let mut mix = CieXyz::default();
                for &(ci, w_cell) in &self.scenario_weights[k][si] {
                    mix.x += w_cell * cell_xyz[ci].x;
                    mix.y += w_cell * cell_xyz[ci].y;
                    mix.z += w_cell * cell_xyz[ci].z;
                }
                let ap = st.pore_open_fraction;
                let obs = CieXyz {
                    x: (1.0 - ap) * mix.x + ap * cfg.skin_underlayer_xyz.x,
                    y: (1.0 - ap) * mix.y + ap * cfg.skin_underlayer_xyz.y,
                    z: (1.0 - ap) * mix.z + ap * cfg.skin_underlayer_xyz.z,
                };
                if k == 0 {
                    predicted_stitch_srgb.push(super::optics::xyz_d65_to_srgb_u8(obs));
                }
                if self.target_alpha[si] > 0.0 {
                    let (lab, _) = linear_xyz_to_lab(obs);
                    de_list.push(ciede2000_exact(lab, self.target_lab[si]));
                }
            }
        }
        Ok((de_list, predicted_stitch_srgb))
    }
}

/// Evaluates the full 4-stage radiometric dye forward objective and exact reverse-mode analytical
/// gradient `d(objective) / d(doses)` at arbitrary non-negative yarn doses `doses` (including
/// undyed white yarn `doses == 0`, `FTX-K14`).
///
/// # Errors
/// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], [`RefusalCode::OutOfRange`], or
/// [`RefusalCode::DegenerateGeometry`] on invalid inputs.
pub fn evaluate_dye_objective_and_grad(
    doses: &[f64],
    target: &TargetRaster,
    stitch_map: &KnitStitchMap,
    machine: &DyeMachineProfile,
    optics: &DyeOpticsModel,
    transport_cfg: &CapillaryTransportConfig,
    cfg: &DyeInverseConfig,
) -> Result<DyeObjectiveEval, Refusal> {
    evaluate_dye_objective_and_grad_with_transport(
        doses,
        target,
        stitch_map,
        machine,
        optics,
        transport_cfg,
        Stage1TransportModel::GaussianCapillary,
        cfg,
    )
}

/// Evaluates the full 4-stage radiometric dye forward objective and exact reverse-mode analytical
/// gradient `d(objective) / d(doses)` using an explicit [`Stage1TransportModel`] (either the
/// Gaussian capillary surrogate or the lifted `fs-transport::kernel` porous yarn PDE, `FTX-K14`).
///
/// # Errors
/// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], [`RefusalCode::OutOfRange`], or
/// [`RefusalCode::DegenerateGeometry`] on invalid inputs.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_dye_objective_and_grad_with_transport(
    doses: &[f64],
    target: &TargetRaster,
    stitch_map: &KnitStitchMap,
    machine: &DyeMachineProfile,
    optics: &DyeOpticsModel,
    transport_cfg: &CapillaryTransportConfig,
    transport_model: Stage1TransportModel,
    cfg: &DyeInverseConfig,
) -> Result<DyeObjectiveEval, Refusal> {
    transport_model.validate()?;
    let prepared =
        PreparedDyeProblem::prepare(target, stitch_map, machine, optics, transport_cfg, cfg)?;
    prepared.eval(
        doses,
        stitch_map,
        optics,
        transport_cfg,
        transport_model,
        cfg,
    )
}

/// Runs CVaR-robust inverse yarn dyeing optimization (`FTX-K15`) via pure-Rust Bertsekas Two-Metric
/// Projected L-BFGS over `(u, eta) in [0, u_max]^M x R`, factoring Stage 1 capillary transport
/// outside the `K`-scenario Sobol drift loop and sealing a [`DyePlanUncertaintyReceipt`] under
/// uncalibrated/estimate default provenance.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] or [`RefusalCode::OutOfRange`] on malformed inputs.
pub fn optimize_yarn_dye_program(
    target: &TargetRaster,
    stitch_map: &KnitStitchMap,
    machine: &DyeMachineProfile,
    optics: &DyeOpticsModel,
    transport_cfg: &CapillaryTransportConfig,
    cfg: &DyeInverseConfig,
) -> Result<DyeInverseResult, Refusal> {
    optimize_yarn_dye_program_with_context(
        target,
        stitch_map,
        machine,
        optics,
        transport_cfg,
        cfg,
        &DyeUncertaintyContext::default(),
    )
}

/// Runs CVaR-robust inverse yarn dyeing optimization (`FTX-K15`) with explicit calibration and
/// dressed-stretch context, sealing a standalone Seam-4 [`DyePlanUncertaintyReceipt`] (`FTX-K13`).
///
/// # Errors
/// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], [`RefusalCode::OutOfRange`],
/// [`RefusalCode::MachineStateInfeasible`], or [`RefusalCode::MaterialProcessHazard`] on malformed
/// inputs, unsupported regime hardware, or open-loop flatbed comb-tearing beyond `N_max^flat`.
pub fn optimize_yarn_dye_program_with_context(
    target: &TargetRaster,
    stitch_map: &KnitStitchMap,
    machine: &DyeMachineProfile,
    optics: &DyeOpticsModel,
    transport_cfg: &CapillaryTransportConfig,
    cfg: &DyeInverseConfig,
    uncertainty_ctx: &DyeUncertaintyContext,
) -> Result<DyeInverseResult, Refusal> {
    optimize_yarn_dye_program_with_transport(
        target,
        stitch_map,
        machine,
        optics,
        transport_cfg,
        cfg,
        uncertainty_ctx,
        Stage1TransportModel::GaussianCapillary,
    )
}

/// Runs CVaR-robust inverse yarn dyeing optimization (`FTX-K14`, `FTX-K15`) with explicit
/// calibration context and Stage 1 transport backend (`GaussianCapillary` surrogate or lifted
/// `fs-transport::kernel` `PorousYarnPde`), sealing a standalone Seam-4
/// [`DyePlanUncertaintyReceipt`].
///
/// # Errors
/// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], [`RefusalCode::OutOfRange`],
/// [`RefusalCode::MachineStateInfeasible`], or [`RefusalCode::MaterialProcessHazard`] on malformed
/// inputs, unsupported regime hardware, or open-loop flatbed comb-tearing beyond `N_max^flat`.
#[allow(clippy::too_many_arguments)]
pub fn optimize_yarn_dye_program_with_transport(
    target: &TargetRaster,
    stitch_map: &KnitStitchMap,
    machine: &DyeMachineProfile,
    optics: &DyeOpticsModel,
    transport_cfg: &CapillaryTransportConfig,
    cfg: &DyeInverseConfig,
    uncertainty_ctx: &DyeUncertaintyContext,
    transport_model: Stage1TransportModel,
) -> Result<DyeInverseResult, Refusal> {
    transport_model.validate()?;
    Refusal::finite(
        "uncertainty_ctx.aspect_ratio_stretch_bound",
        uncertainty_ctx.aspect_ratio_stretch_bound,
    )?;
    Refusal::finite(
        "uncertainty_ctx.differential_shrinkage_threshold_frac",
        uncertainty_ctx.differential_shrinkage_threshold_frac,
    )?;
    if uncertainty_ctx.aspect_ratio_stretch_bound <= 0.0
        || uncertainty_ctx.differential_shrinkage_threshold_frac <= 0.0
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "uncertainty context aspect_ratio_stretch_bound and differential_shrinkage_threshold_frac must be positive",
        ));
    }

    let prepared =
        PreparedDyeProblem::prepare(target, stitch_map, machine, optics, transport_cfg, cfg)?;

    if cfg.regime == DyeingRegime::Regime2FiducialSynced && !machine.has_optical_fiducial_sensor {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "Regime II fiducial-synced dyeing refused: machine profile lacks optical fiducial sensor",
        ));
    }
    if cfg.regime == DyeingRegime::Regime3InlineDancer {
        if machine.accumulator.is_none() {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "Regime III inline dyeing refused: machine profile lacks dancer-arm accumulator",
            ));
        }
        if uncertainty_ctx.regime3_intake_timeline.is_none() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "Regime III inline dancer dyeing requires explicit regime3_intake_timeline",
            ));
        }
    }
    let coherent_horizons = coherent_open_loop_horizons(cfg.drift);
    if cfg.regime == DyeingRegime::Regime1BCircularPooling
        && !stitch_map.is_circular
        && stitch_map.stitches.len() > coherent_horizons.1
    {
        return Err(Refusal::new(
            RefusalCode::MaterialProcessHazard,
            format!(
                "open-loop flatbed 2D dyeing refused: {} stitches exceed coherent flatbed boustrophedon horizon ({} stitches), causing comb-tearing phase failure",
                stitch_map.stitches.len(),
                coherent_horizons.1
            ),
        )
        .repair("switch to Regime III inline dancer (`--regime inline --knitout PROGRAM.k`)")
        .repair("switch to Regime IV multi-carrier jacquard/intarsia (`--regime jacquard`)")
        .repair("knit circular (`--circular`) or switch to drift-invariant 1D stripes/ombre (`--regime stripes`)"));
    }

    let n_cells = prepared.n_cells;
    let n_p = prepared.n_p;
    let mean_loop_m = prepared.mean_loop_m;
    let n_scen = prepared.scenario_weights.len();
    let u_max = &prepared.u_max;
    let target_lab = &prepared.target_lab;
    let target_alpha = &prepared.target_alpha;
    let n_u = n_cells * n_p;

    let eval_obj_grad = |u: &[f64]| -> Result<DyeObjectiveEval, Refusal> {
        prepared.eval(u, stitch_map, optics, transport_cfg, transport_model, cfg)
    };

    // Pure-Rust Bertsekas Two-Metric Projected L-BFGS delegated to lifted
    // `fs-fab::kernel::immersion_inverse` (`FTX-K15`), initialized at neutral undyed yarn (`u = 0`).
    // Scale the squared-CIEDE2000 objective by a positive constant `1 / obj_scale` so the
    // initial `gamma = 1` step stays in-box (`<= 0.25 * u_max[i]`) for any dose scale instead of
    // saturating to `u_max` before L-BFGS curvature history forms. Positive constant scaling leaves
    // every minimizer, active set, and L-BFGS secant direction invariant.
    let x0 = vec![0.0_f64; n_u];
    let lower = vec![0.0_f64; n_u];
    let mut upper = Vec::with_capacity(n_u);
    for _c in 0..n_cells {
        for &u_hi in u_max.iter().take(n_p) {
            upper.push(u_hi);
        }
    }
    let init_eval = eval_obj_grad(&x0)?;
    Refusal::finite("initial objective", init_eval.objective)?;
    for &g in &init_eval.grad_u {
        Refusal::finite("initial dye gradient", g)?;
    }
    let init_step_ratio = init_eval
        .grad_u
        .iter()
        .enumerate()
        .filter(|(i, g)| **g < 0.0 && upper[*i] > 0.0)
        .map(|(i, g)| g.abs() / upper[i])
        .fold(0.0_f64, f64::max);
    let obj_scale = (4.0 * init_step_ratio).max(1.0);
    Refusal::finite("initial objective scale", obj_scale)?;
    let inv_scale = 1.0 / obj_scale;
    let lbfgs_cfg = BertsekasLbfgsConfig {
        max_iters: cfg.max_iters,
        memory: 7,
        grad_tol: 1e-5 * inv_scale,
        active_eps_bar: 1e-4,
        armijo_c1: 1e-4,
        max_line_search_steps: 24,
    };
    let mut eval_refusal: Option<Refusal> = None;
    let mut cached_init = Some(init_eval);
    let opt_res =
        minimize_bertsekas_lbfgs::<ImmersionDetMath, _>(&x0, &lower, &upper, &lbfgs_cfg, |u_try| {
            let ev = if let Some(init) = cached_init.take() {
                if u_try == x0.as_slice() {
                    Ok(init)
                } else {
                    eval_obj_grad(u_try)
                }
            } else {
                eval_obj_grad(u_try)
            };
            match ev {
                Ok(ev) => Ok((
                    ev.objective * inv_scale,
                    ev.grad_u.into_iter().map(|g| g * inv_scale).collect(),
                )),
                Err(refusal) => {
                    if eval_refusal.is_none() {
                        eval_refusal = Some(refusal);
                    }
                    Err(ImmersionError::InvalidParameter {
                        detail: "dye objective evaluation refused",
                    })
                }
            }
        })
        .map_err(|err| {
            eval_refusal
                .take()
                .unwrap_or_else(|| super::lifted_immersion::immersion_error_to_refusal(err))
        })?;
    let x = opt_res.x;
    let f_val = opt_res.objective * obj_scale;
    let iters_done = opt_res.iterations;

    // Final forward diagnostics: exact Sharma CIEDE2000 percentiles across ALL foreground stitches
    // and ALL Sobol drift scenarios (nominal k=0 supplies the sRGB preview), gamut floor, bandwidth.
    let (mut de_list, predicted_stitch_srgb) = prepared.eval_drift_ensemble_diagnostics(
        &x,
        stitch_map,
        optics,
        transport_cfg,
        transport_model,
        cfg,
    )?;
    de_list.sort_by(f64::total_cmp);
    let pct = |p: f64| -> f64 {
        if de_list.is_empty() {
            0.0
        } else {
            let idx = ((p * (de_list.len() - 1) as f64).round() as usize).min(de_list.len() - 1);
            de_list[idx]
        }
    };
    let delta_e00_mean = if de_list.is_empty() {
        0.0
    } else {
        de_list.iter().sum::<f64>() / (de_list.len() as f64)
    };
    let delta_e00_p50 = pct(0.50);
    let delta_e00_p95 = pct(0.95);

    // Estimate irreducible gamut floor by nearest discrete corner/mid sample across all primaries
    // at physically reachable dry fixed concentrations `u_max * fixation_efficiency / (1 - shrink)`
    // (including 4th black primary in CMYK and full-dose samples for any additional spot primaries).
    let densify = 1.0 / (1.0 - transport_cfg.shrinkage_axial_frac);
    let c_dry_max: Vec<f64> = (0..n_p)
        .map(|p| {
            // `solve_competitive_fixation_cell` uses exact warped-time exponential integration
            // over `total_time_s` with `k_fix = -ln(1 - min(eta, 0.999999)) / total_time_s`,
            // so dilute-limit total uptake over `n_steps` matches `min(eta, 0.999999)` exactly.
            let eta_eff = match transport_model {
                Stage1TransportModel::GaussianCapillary => transport_cfg.fixation_efficiency[p],
                Stage1TransportModel::PorousYarnPde { .. } => {
                    transport_cfg.fixation_efficiency[p].min(0.999_999)
                }
            };
            u_max[p] * eta_eff * densify
        })
        .collect();
    let mut gamut_samples = Vec::new();
    let c1_grid: &[f64] = if n_p >= 2 { &[0.0, 0.35, 1.0] } else { &[0.0] };
    let c2_grid: &[f64] = if n_p >= 3 { &[0.0, 0.35, 1.0] } else { &[0.0] };
    let c3_grid: &[f64] = if n_p >= 4 { &[0.0, 0.35, 1.0] } else { &[0.0] };
    for &c0 in &[0.0, 0.35, 1.0] {
        for &c1 in c1_grid {
            for &c2 in c2_grid {
                for &c3 in c3_grid {
                    let mut vec_c = vec![0.0; n_p];
                    if n_p >= 1 {
                        vec_c[0] = c0 * c_dry_max[0];
                    }
                    if n_p >= 2 {
                        vec_c[1] = c1 * c_dry_max[1];
                    }
                    if n_p >= 3 {
                        vec_c[2] = c2 * c_dry_max[2];
                    }
                    if n_p >= 4 {
                        vec_c[3] = c3 * c_dry_max[3];
                    }
                    if let Ok((xyz, _)) = optics.concentrations_to_xyz_and_jac(&vec_c) {
                        gamut_samples.push(linear_xyz_to_lab(xyz).0);
                    }
                }
            }
        }
    }
    for (p, &c_hi) in c_dry_max.iter().enumerate().skip(4) {
        for &frac in &[0.35, 1.0] {
            let mut vec_c = vec![0.0; n_p];
            vec_c[p] = frac * c_hi;
            if let Ok((xyz, _)) = optics.concentrations_to_xyz_and_jac(&vec_c) {
                gamut_samples.push(linear_xyz_to_lab(xyz).0);
            }
            vec_c[3] = 0.35 * c_dry_max[3];
            if let Ok((xyz, _)) = optics.concentrations_to_xyz_and_jac(&vec_c) {
                gamut_samples.push(linear_xyz_to_lab(xyz).0);
            }
        }
    }
    let mut gamut_sum = 0.0;
    let mut gamut_cnt = 0usize;
    for (si, &tlab) in target_lab.iter().enumerate() {
        if target_alpha[si] > 0.0 {
            let best = gamut_samples
                .iter()
                .map(|&gl| ciede2000_exact(gl, tlab))
                .fold(f64::INFINITY, f64::min);
            gamut_sum += best;
            gamut_cnt += 1;
        }
    }
    let gamut_floor_delta_e00 = if gamut_cnt > 0 {
        gamut_sum / (gamut_cnt as f64)
    } else {
        0.0
    };

    // High-frequency spatial energy above applicator blur cutoff (`sigma_wick / mean_loop_m`)
    // restricted strictly to foreground stitches (`target_alpha > 0`).
    let mut total_var = 0.0;
    let mut hi_freq_var = 0.0;
    for i in 1..target_lab.len() {
        if target_alpha[i] <= 0.0 || target_alpha[i - 1] <= 0.0 {
            continue;
        }
        let dl = target_lab[i].l - target_lab[i - 1].l;
        let da = target_lab[i].a - target_lab[i - 1].a;
        let db = target_lab[i].b - target_lab[i - 1].b;
        let e = dl * dl + da * da + db * db;
        total_var += e;
        if transport_cfg.sigma_wick_m > 0.5 * mean_loop_m {
            hi_freq_var += e * (1.0 - det::exp(-transport_cfg.sigma_wick_m / mean_loop_m));
        }
    }
    let unreproducible_energy_fraction = if total_var > 1e-9 {
        (hi_freq_var / total_var).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // Emit contiguous `YarnDyeProgram` segments
    let nominal_speed = 0.5 * (machine.min_line_speed_m_s + machine.max_line_speed_m_s);
    let mut segments = Vec::with_capacity(n_cells);
    for c in 0..n_cells {
        let s0 = (c as f64) * transport_cfg.ds_m;
        let s1 = ((c + 1) as f64) * transport_cfg.ds_m;
        let doses: Vec<f64> = (0..n_p).map(|p| x[c * n_p + p]).collect();
        segments.push(DyeSegment {
            s_start_m: s0,
            s_end_m: s1,
            target_speed_m_s: nominal_speed,
            doses,
            fiducial_mark: cfg.regime == DyeingRegime::Regime2FiducialSynced && c % 16 == 0,
        });
    }
    let ramp_speed = if cfg.regime == DyeingRegime::Regime3InlineDancer {
        machine.max_line_speed_m_s
    } else {
        nominal_speed
    };
    let ramp_dist = (ramp_speed * ramp_speed) / (2.0 * machine.max_line_accel_m_s2);
    let leader = ramp_dist.max(machine.applicator_to_feeder_path_m) + 0.1;

    let mut metadata = BTreeMap::new();
    metadata.insert(
        "optimizer".to_string(),
        "bertsekas_two_metric_lbfgs_cvar".to_string(),
    );
    metadata.insert("sobol_scenarios".to_string(), n_scen.to_string());
    metadata.insert(
        "drift_sampler".to_string(),
        "joe_kuo_d6_16d_bounded_bias_kl15_arc_v1".to_string(),
    );
    let topology = if stitch_map.is_circular {
        "circular"
    } else {
        "flatbed"
    };
    metadata.insert("knit_topology".to_string(), topology.to_string());
    metadata.insert(
        "stage1_transport_model".to_string(),
        transport_model.metadata_tag().to_string(),
    );
    if let Stage1TransportModel::PorousYarnPde { n_steps, .. } = transport_model {
        metadata.insert("transport_pde_steps".to_string(), n_steps.to_string());
    }

    let machine_sha256 = machine.canonical_sha256()?;
    let program = YarnDyeProgram {
        schema: DYE_PROGRAM_SCHEMA.to_string(),
        name: cfg.name.clone(),
        run_id: stitch_map.run_id,
        yarn_id: cfg.yarn_id.clone(),
        wearer_age_class: cfg.wearer_age_class,
        regime: cfg.regime,
        machine_sha256: machine_sha256.clone(),
        qualification_sha256: uncertainty_ctx.qualification_sha256.clone(),
        startup_leader_m: leader,
        shutdown_trailer_m: ramp_dist + 0.1,
        segments,
        regime3_intake_timeline: uncertainty_ctx.regime3_intake_timeline.clone(),
        expected_delta_e00_p50: Some(delta_e00_p50),
        expected_delta_e00_p95: Some(delta_e00_p95),
        gamut_floor_delta_e00: Some(gamut_floor_delta_e00),
        unreproducible_energy_fraction: Some(unreproducible_energy_fraction),
        not_for_garment_wear: cfg.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly,
        metadata,
    };
    program.validate()?;
    let program_sha256 = program.canonical_sha256()?;
    let topology_multiplier = if stitch_map.is_circular { 1.0 } else { 2.0 };
    let n_st_f = stitch_map.stitches.len() as f64;
    let max_stitch_phase_shift = topology_multiplier
        * (n_st_f * cfg.drift.systematic_eps.abs()
            + 2.0 * n_st_f.sqrt() * cfg.drift.stochastic_sigma_eta);
    let active_horizon = if stitch_map.is_circular {
        coherent_horizons.0
    } else {
        coherent_horizons.1
    };
    let coherent_course_horizon = active_horizon / (stitch_map.stitches_per_course.max(1) as usize);
    let sigma_wick_mm = transport_cfg.sigma_wick_m * 1000.0;
    let mean_loop_mm = mean_loop_m * 1000.0;
    let sigma_wick_stitches = if mean_loop_mm > 1e-9 {
        sigma_wick_mm / mean_loop_mm
    } else {
        0.0
    };
    let rf_min = transport_cfg
        .rf_retardations
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let rf_max = transport_cfg
        .rf_retardations
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let delta_rf = if rf_min.is_finite() && rf_max.is_finite() {
        (rf_max - rf_min).max(0.0)
    } else {
        0.0
    };
    let chromatographic_halo_mm = sigma_wick_mm * delta_rf;
    let min_reproducible_feature_mm = 2.0 * sigma_wick_mm + chromatographic_halo_mm;
    let differential_shrinkage_stretch_perturbation_flagged =
        transport_cfg.shrinkage_axial_frac > uncertainty_ctx.differential_shrinkage_threshold_frac;
    let pore_zones: BTreeSet<String> = stitch_map
        .stitches
        .iter()
        .filter(|st| st.pore_open_fraction > 0.20)
        .map(|st| format!("course_{:04}_pore_gt_0.20", st.course))
        .collect();
    let mut gating_flags = Vec::new();
    if stitch_map.stitches.len() > active_horizon
        && matches!(
            cfg.regime,
            DyeingRegime::Regime1AStripes | DyeingRegime::Regime1BCircularPooling
        )
    {
        gating_flags.push("exceeds_open_loop_horizon".to_string());
    }
    let uncertainty_receipt = DyePlanUncertaintyReceipt::seal(DyePlanUncertaintyInput {
        program_sha256,
        machine_sha256,
        qualification_sha256: uncertainty_ctx.qualification_sha256.clone(),
        regime: cfg.regime,
        optical_measurement_basis: uncertainty_ctx.optical_measurement_basis,
        drift_ledger: DyeDriftLedger {
            topology_multiplier,
            drift_epsilon: cfg.drift.systematic_eps,
            drift_sigma_eta: cfg.drift.stochastic_sigma_eta,
            max_stitch_phase_shift,
            coherent_course_horizon,
            coherent_horizon_circular_stitches: coherent_horizons.0,
            coherent_horizon_flatbed_stitches: coherent_horizons.1,
        },
        feature_floor: DyeFeatureFloorSummary {
            sigma_wick_mm,
            sigma_wick_stitches,
            min_reproducible_feature_mm,
            chromatographic_halo_mm,
            unreproducible_energy_fraction,
        },
        dressed_appearance: DressedAppearanceSummary {
            delta_e00_mean,
            delta_e00_p50,
            delta_e00_p95,
            gamut_floor_delta_e00,
            aspect_ratio_stretch_bound: uncertainty_ctx.aspect_ratio_stretch_bound,
            differential_shrinkage_stretch_perturbation_flagged,
            pore_grin_through_alert_zones: pore_zones.into_iter().collect(),
        },
        evidence: uncertainty_ctx.evidence,
        gating_flags,
    })?;

    Ok(DyeInverseResult {
        program,
        uncertainty_receipt,
        delta_e00_p50,
        delta_e00_p95,
        gamut_floor_delta_e00,
        unreproducible_energy_fraction,
        coherent_horizons,
        predicted_stitch_srgb,
        final_objective: f_val,
        iterations: iters_done,
    })
}

/// Evaluates all 5 dyeing regimes on the exact same garment/motif/machine/drift profile using
/// target-driven perceptual error models, including within-course stripe projection (Regime I-A),
/// open-loop and re-synced phase-shift mismatch (Regimes I-B/II/III), and deterministic CIELAB
/// `k`-medoids palette quantization for Regime IV multi-carrier jacquard (`FTX-K15`).
#[must_use]
pub fn rank_five_regime_pareto(
    target: &TargetRaster,
    stitch_map: &KnitStitchMap,
    machine: &DyeMachineProfile,
    drift: DriftParameters,
    available_carriers: usize,
) -> Vec<DyeRegimeScore> {
    let n_st = stitch_map.stitches.len();
    let (h_circ, h_flat) = coherent_open_loop_horizons(drift);
    let active_horizon = if stitch_map.is_circular {
        h_circ
    } else {
        h_flat
    };
    let topology_mult = if stitch_map.is_circular { 1.0 } else { 2.0 };
    let mean_loop_m = (stitch_map.total_yarn_length_m / (n_st.max(1) as f64)).max(1e-4);

    // Sample non-transparent target linear CIE XYZ & CIELAB per stitch in yarn order, plus per-course aggregates.
    let mut stitch_samples: Vec<(u32, CieXyz, CieLab)> = Vec::with_capacity(n_st);
    let mut course_xyz_sums: BTreeMap<u32, ([f64; 3], usize)> = BTreeMap::new();
    for st in &stitch_map.stitches {
        let px = ((st.target_u * f64::from(target.width)).floor() as u32)
            .min(target.width.saturating_sub(1));
        let py = ((st.target_v * f64::from(target.height)).floor() as u32)
            .min(target.height.saturating_sub(1));
        let (rgb, a) = target.pixel(px, py).unwrap_or(([255, 255, 255], 0.0));
        if a > 0.0 {
            let xyz = srgb_u8_to_xyz_d65(rgb);
            let lab = linear_xyz_to_lab(xyz).0;
            stitch_samples.push((st.course, xyz, lab));
            let entry = course_xyz_sums.entry(st.course).or_insert(([0.0; 3], 0));
            entry.0[0] += xyz.x;
            entry.0[1] += xyz.y;
            entry.0[2] += xyz.z;
            entry.1 += 1;
        }
    }
    let xyzs: Vec<CieXyz> = stitch_samples.iter().map(|&(_, xyz, _)| xyz).collect();
    let labs: Vec<CieLab> = stitch_samples.iter().map(|&(_, _, lab)| lab).collect();
    let p95 = |vals: &mut Vec<f64>| -> f64 {
        if vals.is_empty() {
            return 0.0;
        }
        vals.sort_by(f64::total_cmp);
        let idx = ((0.95 * (vals.len() - 1) as f64).round() as usize).min(vals.len() - 1);
        vals[idx]
    };

    // Applicator bath-contact spatial blur contribution mixed in linear radiometric CIE XYZ.
    let blur_frac = (machine.bath_contact_length_m / (4.0 * mean_loop_m)).clamp(0.0, 0.5);
    let mut adj_blur_errs = Vec::with_capacity(labs.len());
    for i in 0..labs.len() {
        let prev = xyzs[i.saturating_sub(1)];
        let next = xyzs[(i + 1).min(xyzs.len().saturating_sub(1))];
        let avg_xyz = CieXyz {
            x: (1.0 - blur_frac) * xyzs[i].x + 0.5 * blur_frac * (prev.x + next.x),
            y: (1.0 - blur_frac) * xyzs[i].y + 0.5 * blur_frac * (prev.y + next.y),
            z: (1.0 - blur_frac) * xyzs[i].z + 0.5 * blur_frac * (prev.z + next.z),
        };
        let avg_lab = linear_xyz_to_lab(avg_xyz).0;
        adj_blur_errs.push(ciede2000_exact(labs[i], avg_lab));
    }
    let blur_de95 = p95(&mut adj_blur_errs);

    // Regime I-A: 1D horizontal stripe/ombre projects every stitch onto its linear-XYZ course mean.
    let mut reg1a_errs: Vec<f64> = stitch_samples
        .iter()
        .map(|&(course, _, lab)| {
            let (s, cnt) = course_xyz_sums[&course];
            let inv = 1.0 / (cnt as f64);
            let mean_xyz = CieXyz {
                x: s[0] * inv,
                y: s[1] * inv,
                z: s[2] * inv,
            };
            ciede2000_exact(lab, linear_xyz_to_lab(mean_xyz).0)
        })
        .collect();
    let reg1a_de95 = p95(&mut reg1a_errs) + 0.25 * blur_de95;

    // Worst-case phase-shift evaluator along yarn order for Regimes I-B, II, and III (linear XYZ).
    let phase_shift_de95 = |eps: f64, sigma: f64, resync_period: Option<usize>| -> f64 {
        if labs.len() <= 1 {
            return 0.0;
        }
        let mut errs = Vec::with_capacity(labs.len());
        let last = labs.len() - 1;
        for (i, &lab) in labs.iter().enumerate() {
            let local_n = match resync_period {
                Some(p) if p > 0 => (i % p) as f64,
                _ => i as f64,
            };
            let shift_f =
                topology_mult * (local_n * eps.abs() + 2.0 * local_n.sqrt() * sigma.max(0.0));
            let shift_lo = (shift_f.floor() as usize).min(last);
            let shift_hi = (shift_f.ceil() as usize).min(last);
            let frac = (shift_f - shift_f.floor()).clamp(0.0, 1.0);
            let sample = |dir_pos: bool| -> CieLab {
                let idx_lo = if dir_pos {
                    (i + shift_lo).min(last)
                } else {
                    i.saturating_sub(shift_lo)
                };
                let idx_hi = if dir_pos {
                    (i + shift_hi).min(last)
                } else {
                    i.saturating_sub(shift_hi)
                };
                let mix_xyz = CieXyz {
                    x: (1.0 - frac) * xyzs[idx_lo].x + frac * xyzs[idx_hi].x,
                    y: (1.0 - frac) * xyzs[idx_lo].y + frac * xyzs[idx_hi].y,
                    z: (1.0 - frac) * xyzs[idx_lo].z + frac * xyzs[idx_hi].z,
                };
                linear_xyz_to_lab(mix_xyz).0
            };
            let err_pos = ciede2000_exact(lab, sample(true));
            let err_neg = ciede2000_exact(lab, sample(false));
            errs.push(err_pos.max(err_neg));
        }
        p95(&mut errs)
    };

    let within_horizon = n_st <= active_horizon;
    let reg1b_de95 =
        phase_shift_de95(drift.systematic_eps, drift.stochastic_sigma_eta, None) + blur_de95;
    let fiducial_period = (stitch_map.stitches_per_course.max(1) as usize).saturating_mul(2);
    let reg2_de95 = phase_shift_de95(
        drift.systematic_eps,
        drift.stochastic_sigma_eta,
        Some(fiducial_period),
    ) + blur_de95;
    let reg3_de95 = phase_shift_de95(
        0.0,
        0.25 * drift.stochastic_sigma_eta,
        Some(stitch_map.stitches_per_course.max(1) as usize),
    ) + blur_de95;
    let reg4_de = deterministic_k_medoids_de95(&labs, available_carriers.clamp(1, 6));

    let mut scores = vec![
        DyeRegimeScore {
            regime: DyeingRegime::Regime1AStripes,
            feasible: true,
            refusal_reason: None,
            expected_delta_e00_p95: reg1a_de95,
            complexity_rank: 1,
            fidelity_complexity_dominated_by: None,
            rationale: format!(
                "Open-loop 1D stripes/ombre: horizontally drift-invariant (within-course p95 dE00={reg1a_de95:.2})."
            ),
        },
        DyeRegimeScore {
            regime: DyeingRegime::Regime1BCircularPooling,
            feasible: within_horizon,
            refusal_reason: (!within_horizon).then(|| {
                format!("garment has {n_st} stitches exceeding coherent open-loop horizon ({active_horizon} stitches)")
            }),
            expected_delta_e00_p95: reg1b_de95,
            complexity_rank: 2,
            fidelity_complexity_dominated_by: None,
            rationale: format!(
                "Open-loop planned pooling (horizon {active_horizon} st vs {n_st} st, drifted p95 dE00={reg1b_de95:.2})."
            ),
        },
        DyeRegimeScore {
            regime: DyeingRegime::Regime2FiducialSynced,
            feasible: machine.has_optical_fiducial_sensor,
            refusal_reason: (!machine.has_optical_fiducial_sensor)
                .then(|| "machine profile lacks an optical fiducial registration sensor".to_string()),
            expected_delta_e00_p95: reg2_de95,
            complexity_rank: 4,
            fidelity_complexity_dominated_by: None,
            rationale: format!(
                "Closed-loop optical fiducial re-sync every {fiducial_period} st (p95 dE00={reg2_de95:.2})."
            ),
        },
        DyeRegimeScore {
            regime: DyeingRegime::Regime3InlineDancer,
            feasible: machine.accumulator.is_some(),
            refusal_reason: machine
                .accumulator
                .is_none()
                .then(|| "dye machine profile lacks an inline dancer-arm accumulator".to_string()),
            expected_delta_e00_p95: reg3_de95,
            complexity_rank: 5,
            fidelity_complexity_dominated_by: None,
            rationale: format!(
                "Inline dye-to-knit via P-trimmed dancer arm eliminates spool re-winding drift (p95 dE00={reg3_de95:.2})."
            ),
        },
        DyeRegimeScore {
            regime: DyeingRegime::Regime4MultiCarrierJacquard,
            feasible: available_carriers >= 2,
            refusal_reason: (available_carriers < 2)
                .then(|| "multi-carrier jacquard requires >= 2 yarn carriers".to_string()),
            expected_delta_e00_p95: reg4_de,
            complexity_rank: 3,
            fidelity_complexity_dominated_by: None,
            rationale: format!(
                "Deterministic CIELAB {available_carriers}-medoid jacquard/intarsia (zero phase drift, p95 dE00={reg4_de:.2})."
            ),
        },
    ];
    if !labs.is_empty() {
        for i in 0..scores.len() {
            let row = &scores[i];
            if row.feasible && row.expected_delta_e00_p95.is_finite() {
                let dominated_by = scores
                    .iter()
                    .filter(|other| {
                        other.feasible
                            && other.expected_delta_e00_p95.is_finite()
                            && other.complexity_rank <= row.complexity_rank
                            && other.expected_delta_e00_p95 <= row.expected_delta_e00_p95
                            && (other.complexity_rank < row.complexity_rank
                                || other.expected_delta_e00_p95 < row.expected_delta_e00_p95)
                    })
                    .map(|other| other.regime)
                    .collect();
                scores[i].fidelity_complexity_dominated_by = Some(dominated_by);
            }
        }
    }
    scores
}

fn deterministic_k_medoids_de95(labs: &[CieLab], k: usize) -> f64 {
    if labs.is_empty() {
        return 0.0;
    }
    let k = k.max(1);
    // Deduplicate bit-identical CIELAB swatches with exact multiplicity weights so dominant colors
    // anchor the k-medoids seed and PAM updates rather than a single outlier at `labs[0]`.
    let mut palette: Vec<(CieLab, usize)> = Vec::new();
    for &c in labs {
        if let Some((_, cnt)) = palette.iter_mut().find(|(p, _)| {
            p.l.to_bits() == c.l.to_bits()
                && p.a.to_bits() == c.a.to_bits()
                && p.b.to_bits() == c.b.to_bits()
        }) {
            *cnt += 1;
        } else {
            palette.push((c, 1));
        }
    }
    if palette.len() <= k {
        return 0.0;
    }

    // Seed medoid 0 at the highest-multiplicity swatch (deterministic lowest-index tie-break),
    // then greedily add up to `k` medoids maximizing weighted distance `count * min_dE00`.
    let mut seed0 = 0usize;
    for i in 1..palette.len() {
        if palette[i].1 > palette[seed0].1 {
            seed0 = i;
        }
    }
    let mut medoids = vec![palette[seed0].0];
    while medoids.len() < k {
        let mut best_idx = 0usize;
        let mut best_score = -1.0_f64;
        for (i, &(c, cnt)) in palette.iter().enumerate() {
            let d = medoids
                .iter()
                .map(|&m| ciede2000_exact(c, m))
                .fold(f64::INFINITY, f64::min);
            let score = (cnt as f64) * d;
            if score > best_score {
                best_score = score;
                best_idx = i;
            }
        }
        medoids.push(palette[best_idx].0);
    }

    // Deterministic weighted centroid-medoid refinement (O(palette.len() * k) per pass, up to 8 passes).
    let mut assign = vec![0usize; palette.len()];
    for _ in 0..8 {
        let mut changed = false;
        for (pi, &(c, _)) in palette.iter().enumerate() {
            let mut best_m = 0usize;
            let mut best_d = f64::INFINITY;
            for (mi, &m) in medoids.iter().enumerate() {
                let d = ciede2000_exact(c, m);
                if d < best_d {
                    best_d = d;
                    best_m = mi;
                }
            }
            if assign[pi] != best_m {
                assign[pi] = best_m;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        for (mi, medoid) in medoids.iter_mut().enumerate() {
            let mut sum_l = 0.0;
            let mut sum_a = 0.0;
            let mut sum_b = 0.0;
            let mut w_tot = 0usize;
            for (pi, &(c, cnt)) in palette.iter().enumerate() {
                if assign[pi] == mi {
                    let w = cnt as f64;
                    sum_l += w * c.l;
                    sum_a += w * c.a;
                    sum_b += w * c.b;
                    w_tot += cnt;
                }
            }
            if w_tot == 0 {
                continue;
            }
            let inv_w = 1.0 / (w_tot as f64);
            let centroid = CieLab {
                l: sum_l * inv_w,
                a: sum_a * inv_w,
                b: sum_b * inv_w,
            };
            let mut best_cand = None;
            let mut best_d = f64::INFINITY;
            for (pi, &(c, _)) in palette.iter().enumerate() {
                if assign[pi] == mi {
                    let d = ciede2000_exact(c, centroid);
                    if d < best_d {
                        best_d = d;
                        best_cand = Some(c);
                    }
                }
            }
            if let Some(c) = best_cand {
                *medoid = c;
            }
        }
    }

    let mut errs: Vec<f64> = labs
        .iter()
        .map(|&c| {
            medoids
                .iter()
                .map(|&m| ciede2000_exact(c, m))
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    errs.sort_by(f64::total_cmp);
    let idx = ((0.95 * (errs.len() - 1) as f64).round() as usize).min(errs.len() - 1);
    errs[idx]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_dye_optimizer_reduces_perceptual_error_from_undyed_yarn_and_ranks_regimes() {
        // 8x8 horizontal two-band stripe target (top cyan-ish, bottom warm gold)
        let mut pixels = Vec::with_capacity(64);
        for y in 0..8 {
            for _x in 0..8 {
                if y < 4 {
                    pixels.push([35, 130, 185]);
                } else {
                    pixels.push([215, 165, 45]);
                }
            }
        }
        let target = TargetRaster::from_opaque_srgb(8, 8, pixels).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 8, 8, 0.010, true, 0.05);
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / 16.0,
            sigma_wick_m: 0.002,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.95, 0.95, 0.95, 0.95],
            shrinkage_axial_frac: 0.02,
        };
        let cfg = DyeInverseConfig {
            name: "stripe-opt".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 16,
            n_sobol_scenarios: 8,
            cvar_alpha: 0.90,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 25,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
        };
        let res = optimize_yarn_dye_program(&target, &stitch_map, &machine, &optics, &tr_cfg, &cfg)
            .unwrap();
        assert!(
            res.delta_e00_p50 < 15.0,
            "expected strong color convergence, got p50={}",
            res.delta_e00_p50
        );
        assert!(res.coherent_horizons.0 > res.coherent_horizons.1);
        res.program.validate().unwrap();
        assert_eq!(res.program.metadata["sobol_scenarios"], "8");
        assert_eq!(res.program.metadata["knit_topology"], "circular");
        assert_eq!(
            res.program.metadata["drift_sampler"],
            "joe_kuo_d6_16d_bounded_bias_kl15_arc_v1"
        );
        res.uncertainty_receipt.verify_integrity().unwrap();
        assert!(!res.uncertainty_receipt.four_claims.color_fidelity_claimed);
        assert_eq!(
            res.uncertainty_receipt.drift_ledger.topology_multiplier,
            1.0
        );
        assert!(
            !res.uncertainty_receipt
                .dressed_appearance
                .differential_shrinkage_stretch_perturbation_flagged
        );

        // Flatbed topology + high pore grin-through + high shrinkage + calibrated scanner context
        let flatbed_map = KnitStitchMap::regular_grid(1, 4, 4, 0.010, false, 0.25);
        let mut high_shrink_tr = tr_cfg.clone();
        high_shrink_tr.ds_m = flatbed_map.total_yarn_length_m / 16.0;
        high_shrink_tr.shrinkage_axial_frac = 0.05;
        let cal_ctx = DyeUncertaintyContext {
            optical_measurement_basis: OpticalMeasurementBasis::CalibratedChartScanner,
            qualification_sha256: Some("qual-sha-flatbed".to_string()),
            evidence: Evidence::Measured,
            aspect_ratio_stretch_bound: 1.25,
            differential_shrinkage_threshold_frac: 0.03,
            regime3_intake_timeline: None,
        };
        let res_flat = optimize_yarn_dye_program_with_context(
            &target,
            &flatbed_map,
            &machine,
            &optics,
            &high_shrink_tr,
            &cfg,
            &cal_ctx,
        )
        .unwrap();
        res_flat.uncertainty_receipt.verify_integrity().unwrap();
        assert_eq!(res_flat.program.metadata["knit_topology"], "flatbed");
        assert_eq!(
            res_flat
                .uncertainty_receipt
                .drift_ledger
                .topology_multiplier,
            2.0
        );
        assert!(
            res_flat
                .uncertainty_receipt
                .four_claims
                .color_fidelity_claimed
        );
        assert!(
            !res_flat
                .uncertainty_receipt
                .four_claims
                .visual_realization_swatch_verified
        );
        assert!(
            res_flat
                .uncertainty_receipt
                .dressed_appearance
                .differential_shrinkage_stretch_perturbation_flagged
        );
        assert_eq!(
            res_flat
                .uncertainty_receipt
                .dressed_appearance
                .pore_grin_through_alert_zones,
            vec![
                "course_0000_pore_gt_0.20".to_string(),
                "course_0001_pore_gt_0.20".to_string(),
                "course_0002_pore_gt_0.20".to_string(),
                "course_0003_pore_gt_0.20".to_string(),
            ]
        );

        let pareto = rank_five_regime_pareto(&target, &stitch_map, &machine, cfg.drift, 4);
        assert_eq!(pareto.len(), 5);
        assert!(pareto[0].feasible);
        assert!(!pareto[2].feasible); // benchtop lacks optical fiducial sensor
        assert!(pareto[3].feasible); // benchtop has dancer accumulator
    }

    #[test]
    fn smooth_cvar_envelope_weights_sum_to_one_and_match_central_fd() {
        let losses = [12.0, 48.0, 105.0, 22.0, 91.0, 140.0, 65.0, 118.0];
        let alpha = 0.85;
        let tau = 0.75;
        let (val, weights) = solve_smooth_cvar(&losses, alpha, tau);
        assert!(val.is_finite());
        let w_sum: f64 = weights.iter().sum();
        assert!(
            (w_sum - 1.0).abs() < 1e-11,
            "CVaR envelope weights must sum to 1, got {w_sum}"
        );
        let h = 1e-5;
        for i in 0..losses.len() {
            let mut lp = losses;
            let mut lm = losses;
            lp[i] += h;
            lm[i] -= h;
            let (vp, _) = solve_smooth_cvar(&lp, alpha, tau);
            let (vm, _) = solve_smooth_cvar(&lm, alpha, tau);
            let fd = (vp - vm) / (2.0 * h);
            assert!(
                (weights[i] - fd).abs() < 1e-7,
                "CVaR weight[{i}] mismatch: analytic={} fd={fd}",
                weights[i]
            );
        }
    }

    #[test]
    fn inverse_dye_rejects_invalid_inputs_and_uses_fourth_primary_for_dark_gamut_floor() {
        let dark_pixels = vec![[15u8, 15, 15]; 16];
        let target = TargetRaster::from_opaque_srgb(4, 4, dark_pixels).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.010, true, 0.05);
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / (8.0 * 0.98),
            sigma_wick_m: 0.002,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.95, 0.95, 0.95, 0.95],
            shrinkage_axial_frac: 0.02,
        };
        let cfg = DyeInverseConfig {
            name: "dark-gamut".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 8,
            n_sobol_scenarios: 4,
            cvar_alpha: 0.90,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 8,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
        };

        // 4-primary CMYK gamut floor must include the 4th black primary (low dE00 on near-black).
        let res = optimize_yarn_dye_program(&target, &stitch_map, &machine, &optics, &tr_cfg, &cfg)
            .unwrap();
        assert!(
            res.gamut_floor_delta_e00 < 12.0,
            "4th black primary should achieve a tight dark gamut floor, got {}",
            res.gamut_floor_delta_e00
        );

        // Non-finite drift and out-of-range stitch_map / CVaR inputs must refuse fail-closed.
        let mut nan_drift = cfg.clone();
        nan_drift.drift.systematic_eps = f64::NAN;
        assert_eq!(
            optimize_yarn_dye_program(&target, &stitch_map, &machine, &optics, &tr_cfg, &nan_drift)
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );

        let mut bad_alpha = cfg.clone();
        bad_alpha.cvar_alpha = 1.0;
        assert_eq!(
            optimize_yarn_dye_program(&target, &stitch_map, &machine, &optics, &tr_cfg, &bad_alpha)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        let mut bad_map = stitch_map.clone();
        bad_map.stitches[0].s_end_m = bad_map.stitches[0].s_start_m;
        assert_eq!(
            optimize_yarn_dye_program(&target, &bad_map, &machine, &optics, &tr_cfg, &cfg)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        let mut r3_cfg = cfg;
        r3_cfg.regime = DyeingRegime::Regime3InlineDancer;
        assert_eq!(
            optimize_yarn_dye_program(&target, &stitch_map, &machine, &optics, &tr_cfg, &r3_cfg)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        let dip = DyeMachineProfile::multi_bath_dip_rig();
        let mut dip_optics = DyeOpticsModel::synthetic_cmyk_cotton();
        dip_optics.primaries.truncate(dip.primaries.len());
        let dip_tr = CapillaryTransportConfig {
            ds_m: tr_cfg.ds_m,
            sigma_wick_m: tr_cfg.sigma_wick_m,
            rf_retardations: vec![0.78, 0.75, 0.86],
            fixation_efficiency: vec![0.95, 0.95, 0.95],
            shrinkage_axial_frac: 0.02,
        };
        assert_eq!(
            optimize_yarn_dye_program(&target, &stitch_map, &dip, &dip_optics, &dip_tr, &r3_cfg)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    #[test]
    fn flatbed_checkerboard_refuses_open_loop_comb_tearing_and_pareto_prefers_regime4_on_crisp_logo()
     {
        // 3-color crisp 2D logo/checkerboard (12x12 = 144 stitches)
        let mut pixels = Vec::with_capacity(144);
        for y in 0..12 {
            for x in 0..12 {
                let rgb = if (x / 3 + y / 3) % 3 == 0 {
                    [20, 45, 165]
                } else if (x / 3 + y / 3) % 3 == 1 {
                    [225, 185, 35]
                } else {
                    [205, 35, 55]
                };
                pixels.push(rgb);
            }
        }
        let target = TargetRaster::from_opaque_srgb(12, 12, pixels).unwrap();
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let drift = DriftParameters {
            systematic_eps: 0.005,
            stochastic_sigma_eta: 0.03,
        };
        let (h_circ, h_flat) = coherent_open_loop_horizons(drift);
        assert!(h_flat < 144 && h_circ > h_flat);

        let flat_map = KnitStitchMap::regular_grid(0, 12, 12, 0.010, false, 0.05);
        let tr_cfg = CapillaryTransportConfig {
            ds_m: flat_map.total_yarn_length_m / (24.0 * 0.98),
            sigma_wick_m: 0.002,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.95, 0.95, 0.95, 0.95],
            shrinkage_axial_frac: 0.02,
        };
        let mut cfg = DyeInverseConfig {
            name: "checkerboard-r1b".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1BCircularPooling,
            n_cells: 24,
            n_sobol_scenarios: 4,
            cvar_alpha: 0.90,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 12,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift,
        };

        // 1. Flatbed open-loop 2D beyond N_max^flat must refuse with MaterialProcessHazard & repairs.
        let refusal =
            optimize_yarn_dye_program(&target, &flat_map, &machine, &optics, &tr_cfg, &cfg)
                .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
        assert!(refusal.repairs.len() >= 3);

        // 2. Circular planned pooling within horizon converges cleanly from undyed yarn (u = 0).
        let circ_map = KnitStitchMap::regular_grid(0, 6, 8, 0.010, true, 0.05);
        assert!(circ_map.stitches.len() <= h_circ);
        let mut circ_tr = tr_cfg.clone();
        circ_tr.ds_m = circ_map.total_yarn_length_m / (24.0 * 0.98);
        let circ_res =
            optimize_yarn_dye_program(&target, &circ_map, &machine, &optics, &circ_tr, &cfg)
                .unwrap();
        assert!(circ_res.iterations >= 1);

        // 3. 1D horizontal stripe/ombre on the same flatbed size converges cleanly.
        cfg.regime = DyeingRegime::Regime1AStripes;
        let stripe_res =
            optimize_yarn_dye_program(&target, &flat_map, &machine, &optics, &tr_cfg, &cfg)
                .unwrap();
        assert!(stripe_res.iterations >= 1);

        // 4. Pareto frontier prefers Regime IV (exact 3-color crisp logo -> ~0 dE00) over 1D stripes
        // and marks open-loop flatbed Regime I-B infeasible.
        let pareto_a = rank_five_regime_pareto(&target, &flat_map, &machine, drift, 4);
        let pareto_b = rank_five_regime_pareto(&target, &flat_map, &machine, drift, 4);
        assert_eq!(pareto_a, pareto_b, "Pareto scoring must be deterministic");
        let r1a = &pareto_a[0];
        let r1b = &pareto_a[1];
        let r4 = &pareto_a[4];
        assert_eq!(r1a.regime, DyeingRegime::Regime1AStripes);
        assert_eq!(r1b.regime, DyeingRegime::Regime1BCircularPooling);
        assert_eq!(r4.regime, DyeingRegime::Regime4MultiCarrierJacquard);
        assert!(!r1b.feasible);
        assert!(r4.feasible);
        assert!(
            r4.expected_delta_e00_p95 < 1e-6,
            "3-color crisp logo with 4 carriers must have ~0 k-medoids error, got {}",
            r4.expected_delta_e00_p95
        );
        assert!(
            r1a.expected_delta_e00_p95 > 15.0,
            "1D horizontal stripes must report large real error on 2D checkerboard, got {}",
            r1a.expected_delta_e00_p95
        );
        assert!(r4.expected_delta_e00_p95 < r1a.expected_delta_e00_p95);
        assert_eq!(r1a.fidelity_complexity_dominated_by, Some(vec![]));
        assert_eq!(r4.fidelity_complexity_dominated_by, Some(vec![]));
        assert_eq!(r1b.fidelity_complexity_dominated_by, None);

        // Black is exactly zero in linear XYZ. Every feasible regime has the same error,
        // so the simpler stripe process dominates every other feasible option.
        let black = TargetRaster::from_opaque_srgb(12, 12, vec![[0; 3]; 144]).unwrap();
        let tied = rank_five_regime_pareto(&black, &flat_map, &machine, drift, 4);
        for row in &tied {
            if !row.feasible {
                assert!(row.fidelity_complexity_dominated_by.is_none());
                continue;
            }
            let dominators = row.fidelity_complexity_dominated_by.as_ref().unwrap();
            assert_eq!(
                dominators.is_empty(),
                row.regime == DyeingRegime::Regime1AStripes
            );
            if row.regime != DyeingRegime::Regime1AStripes {
                assert!(dominators.contains(&DyeingRegime::Regime1AStripes));
            }
            assert!(!dominators.contains(&DyeingRegime::Regime1BCircularPooling));
        }
        let mut masked = black;
        masked.alpha_weight.fill(0.0);
        let unranked = rank_five_regime_pareto(&masked, &flat_map, &machine, drift, 4);
        assert!(
            unranked
                .iter()
                .all(|row| row.fidelity_complexity_dominated_by.is_none())
        );
    }

    #[test]
    fn full_four_stage_radiometric_adjoint_matches_fd_from_zero_and_interior_with_mask_and_pores() {
        let mut rgba = Vec::with_capacity(16);
        let mut alpha = Vec::with_capacity(16);
        for y in 0..4 {
            for x in 0..4 {
                if y == 0 {
                    rgba.push([255, 0, 255]); // transparent background must be ignored
                    alpha.push(0.0_f32);
                } else if (x + y) % 2 == 0 {
                    rgba.push([35, 130, 185]);
                    alpha.push(1.0_f32);
                } else {
                    rgba.push([215, 155, 45]);
                    alpha.push(0.75_f32);
                }
            }
        }
        let target = TargetRaster {
            width: 4,
            height: 4,
            srgb_u8: rgba,
            alpha_weight: alpha,
            source_sha256: [0u8; 32],
        };
        let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.010, true, 0.15);
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / (8.0 * 0.97),
            sigma_wick_m: 0.003,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.92, 0.94, 0.95, 0.90],
            shrinkage_axial_frac: 0.03,
        };
        let cfg = DyeInverseConfig {
            name: "fd-check".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 8,
            n_sobol_scenarios: 6,
            cvar_alpha: 0.85,
            cvar_tau: 0.5,
            lambda_smooth: 0.12,
            lambda_switch: 0.08,
            max_iters: 1,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
        };

        // Changing the segmentation on either side of an unchanged material
        // interval must preserve its forward and adjoint overlap weights.
        let resegment = |boundaries: [f64; 5]| {
            let mut map = KnitStitchMap::regular_grid(0, 1, 4, 0.04, true, 0.15);
            for (st, edge) in map.stitches.iter_mut().zip(boundaries.windows(2)) {
                st.s_start_m = edge[0] * map.total_yarn_length_m;
                st.s_end_m = edge[1] * map.total_yarn_length_m;
            }
            PreparedDyeProblem::prepare(&target, &map, &machine, &optics, &tr_cfg, &cfg).unwrap()
        };
        let split_before = resegment([0.0, 0.1, 0.3, 0.7, 1.0]);
        let split_after = resegment([0.0, 0.3, 0.7, 0.8, 1.0]);
        for (before, after) in split_before
            .scenario_weights
            .iter()
            .zip(&split_after.scenario_weights)
        {
            assert_eq!(before[2], after[1]);
        }

        // 1. Right-sided FD check starting AT exact undyed white yarn (u == 0)
        let u_zero = vec![0.0; 8 * 4];
        let ev0 = evaluate_dye_objective_and_grad(
            &u_zero,
            &target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            &cfg,
        )
        .unwrap();
        assert!(ev0.objective.is_finite());
        assert!(ev0.grad_u.iter().all(|g| g.is_finite()));
        let h_pos = 1e-7;
        for idx in [0, 5, 14, 27, 31] {
            let mut up = u_zero.clone();
            up[idx] += h_pos;
            let ep = evaluate_dye_objective_and_grad(
                &up,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                &cfg,
            )
            .unwrap();
            let fd = (ep.objective - ev0.objective) / h_pos;
            let scale = 1.0 + fd.abs();
            assert!(
                (ev0.grad_u[idx] - fd).abs() < 1e-4 * scale,
                "u=0 adjoint[{idx}] mismatch: analytic={} fd={fd}",
                ev0.grad_u[idx]
            );
        }

        // 2. Central FD check at interior nonzero doses (< 1e-6 relative error)
        let u_int: Vec<f64> = (0..32).map(|i| 0.08 + 0.02 * ((i % 7) as f64)).collect();
        let ev_int = evaluate_dye_objective_and_grad(
            &u_int,
            &target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            &cfg,
        )
        .unwrap();
        let h = 1e-6;
        for idx in [0, 7, 13, 21, 31] {
            let mut up = u_int.clone();
            let mut um = u_int.clone();
            up[idx] += h;
            um[idx] -= h;
            let ep = evaluate_dye_objective_and_grad(
                &up,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                &cfg,
            )
            .unwrap();
            let em = evaluate_dye_objective_and_grad(
                &um,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                &cfg,
            )
            .unwrap();
            let fd = (ep.objective - em.objective) / (2.0 * h);
            let scale = 1.0 + fd.abs();
            assert!(
                (ev_int.grad_u[idx] - fd).abs() < 1e-6 * scale,
                "interior adjoint[{idx}] mismatch: analytic={} fd={fd}",
                ev_int.grad_u[idx]
            );
        }

        // 3. Changing transparent-pixel RGB (alpha == 0) leaves objective and gradient bit-identical
        let mut target_bg_mut = target.clone();
        for px in target_bg_mut.srgb_u8.iter_mut().take(4) {
            *px = [10, 240, 15];
        }
        let ev_bg = evaluate_dye_objective_and_grad(
            &u_int,
            &target_bg_mut,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            &cfg,
        )
        .unwrap();
        assert_eq!(ev_int.objective.to_bits(), ev_bg.objective.to_bits());
        assert_eq!(ev_int.grad_u, ev_bg.grad_u);

        // 4. Out-of-bounds stitch arc range and zero Sobol scenarios refuse fail-closed
        let mut over_map = stitch_map.clone();
        over_map.stitches[0].s_end_m = over_map.total_yarn_length_m + 0.05;
        assert_eq!(
            evaluate_dye_objective_and_grad(
                &u_zero, &target, &over_map, &machine, &optics, &tr_cfg, &cfg
            )
            .unwrap_err()
            .code,
            RefusalCode::OutOfRange
        );
        let mut zero_scen = cfg;
        zero_scen.n_sobol_scenarios = 0;
        assert_eq!(
            evaluate_dye_objective_and_grad(
                &u_zero,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                &zero_scen
            )
            .unwrap_err()
            .code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn gamut_floor_accounts_for_fixation_and_unreproducible_energy_ignores_masked_background() {
        // Row 0 is transparent background (alpha = 0); rows 1..4 are solid dark foreground.
        let mut pixels_a = Vec::with_capacity(16);
        let mut alpha = Vec::with_capacity(16);
        for y in 0..4 {
            for _x in 0..4 {
                if y == 0 {
                    pixels_a.push([250, 10, 10]);
                    alpha.push(0.0);
                } else {
                    pixels_a.push([18, 18, 18]);
                    alpha.push(1.0);
                }
            }
        }
        let mut pixels_b = pixels_a.clone();
        for p in pixels_b.iter_mut().take(4) {
            *p = [10, 250, 240];
        }
        let target_a = TargetRaster::new(4, 4, pixels_a, alpha.clone(), [0u8; 32]).unwrap();
        let target_b = TargetRaster::new(4, 4, pixels_b, alpha, [0u8; 32]).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.010, true, 0.05);
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let tr_hi = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / 8.0,
            sigma_wick_m: 0.008,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.95, 0.95, 0.95, 0.95],
            shrinkage_axial_frac: 0.02,
        };
        let mut tr_lo = tr_hi.clone();
        tr_lo.fixation_efficiency = vec![0.15, 0.15, 0.15, 0.15];
        let cfg = DyeInverseConfig {
            name: "mask-fixation-test".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 8,
            n_sobol_scenarios: 4,
            cvar_alpha: 0.90,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 6,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
        };
        let res_a =
            optimize_yarn_dye_program(&target_a, &stitch_map, &machine, &optics, &tr_hi, &cfg)
                .unwrap();
        let res_b =
            optimize_yarn_dye_program(&target_b, &stitch_map, &machine, &optics, &tr_hi, &cfg)
                .unwrap();
        let res_lo =
            optimize_yarn_dye_program(&target_a, &stitch_map, &machine, &optics, &tr_lo, &cfg)
                .unwrap();

        // Masked background RGB changes must leave unreproducible_energy_fraction bit-identical (0.0 on uniform foreground).
        assert_eq!(
            res_a.unreproducible_energy_fraction.to_bits(),
            res_b.unreproducible_energy_fraction.to_bits()
        );
        assert_eq!(res_a.unreproducible_energy_fraction, 0.0);

        // Low fixation efficiency reduces reachable dry fixed concentration and must increase dark gamut floor.
        assert!(
            res_lo.gamut_floor_delta_e00 > res_a.gamut_floor_delta_e00 + 5.0,
            "expected low fixation gamut floor ({}) > high fixation ({})",
            res_lo.gamut_floor_delta_e00,
            res_a.gamut_floor_delta_e00
        );
    }

    #[test]
    fn sobol_drift_uses_a_bounded_bias_and_independent_normal_modes() {
        // Joe–Kuo D6 point 37, scaled by 64. This checks all six direction
        // columns via the stratification check and all sixteen coordinates here.
        let expected = [59, 41, 37, 59, 49, 19, 11, 51, 39, 11, 1, 5, 37, 55, 7, 31];
        assert_eq!(sobol_point(37), expected.map(|n| f64::from(n) / 64.0));
        let mut strata = [0_u64; 16];
        for index in 0..64 {
            let point = sobol_point(index);
            for (mask, u) in strata.iter_mut().zip(point) {
                *mask |= 1 << ((u * 64.0) as u32);
            }
            let (bias, modes) = drift_scenario(index, 0.125);
            assert!(bias.abs() <= 0.125);
            if index == 0 {
                assert_eq!((bias, modes), (0.0, [0.0; 15]));
            } else {
                assert_eq!(bias, (2.0 * point[0] - 1.0) * 0.125);
                let quantile = 0.5 * det::erfc(-modes[14] / std::f64::consts::SQRT_2);
                assert!((quantile - point[15]).abs() < 1e-13);
            }
        }
        assert_eq!(strata, [u64::MAX; 16]);
        assert_eq!(brownian_basis(0.0), [0.0; 15]);
    }

    #[test]
    fn coherent_horizons_include_only_whole_stitches_within_the_half_stitch_limit() {
        for (systematic_eps, stochastic_sigma_eta, expected) in [
            (0.0, 0.0, (usize::MAX, usize::MAX)),
            (0.5, 0.0, (1, 0)),
            (-0.25, 0.0, (2, 1)),
            (0.0, 0.25, (4, 1)),
            (0.0, 0.75, (0, 0)),
            (1.0 / 1_073_741_824.0, 0.0, (536_870_912, 268_435_456)),
            (0.0, -1.0, (0, 0)),
            (f64::INFINITY, 0.0, (0, 0)),
        ] {
            assert_eq!(
                coherent_open_loop_horizons(DriftParameters {
                    systematic_eps,
                    stochastic_sigma_eta,
                }),
                expected,
            );
        }
    }

    #[test]
    fn drift_ensemble_p95_reflects_drift_and_kmedoids_resists_leading_outlier_pixel() {
        // 1. Cancellation-free coherent_open_loop_horizons at tiny systematic_eps matches pure Brownian 0.25 / sigma^2.
        let (h_c_tiny, h_f_tiny) = coherent_open_loop_horizons(DriftParameters {
            systematic_eps: 1e-11,
            stochastic_sigma_eta: 0.015,
        });
        let (h_c_zero, h_f_zero) = coherent_open_loop_horizons(DriftParameters {
            systematic_eps: 0.0,
            stochastic_sigma_eta: 0.015,
        });
        assert_eq!(h_c_tiny, h_c_zero);
        assert_eq!(h_f_tiny, h_f_zero);

        // 2. Crisp 2-color vertical-stripe motif with 1 outlier pixel at stitch 0 (bottom-left row):
        //    weighted k-medoids with k=2 must select the two dominant colors (p95 dE00 == 0.0),
        //    never locking medoid 0 onto the single outlier pixel.
        let mut pixels = Vec::with_capacity(64);
        for y in 0..8 {
            for x in 0..8 {
                if y == 7 && x == 0 {
                    pixels.push([230, 30, 190]); // single outlier at course 0, wale 0 (target_v = 15/16 -> py=7)
                } else if x < 4 {
                    pixels.push([25, 95, 195]);
                } else {
                    pixels.push([230, 185, 35]);
                }
            }
        }
        let target = TargetRaster::from_opaque_srgb(8, 8, pixels).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 8, 8, 0.010, true, 0.05);
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let pareto = rank_five_regime_pareto(
            &target,
            &stitch_map,
            &machine,
            DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
            2,
        );
        assert!(
            pareto[4].expected_delta_e00_p95 < 1e-6,
            "weighted k-medoids with k=2 must ignore single outlier at stitch 0, got p95={}",
            pareto[4].expected_delta_e00_p95
        );

        // 3. Reported delta_e00_p95 aggregates across ALL Sobol drift scenarios, so strong drift on
        //    a sharp alternating motif produces strictly higher p95 than zero drift.
        let mut stripe_px = Vec::with_capacity(64);
        for _y in 0..8 {
            for x in 0..8 {
                stripe_px.push(if x % 2 == 0 {
                    [20, 60, 190]
                } else {
                    [235, 200, 35]
                });
            }
        }
        let sharp_target = TargetRaster::from_opaque_srgb(8, 8, stripe_px).unwrap();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / (32.0 * 0.98),
            sigma_wick_m: 0.001,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.95; 4],
            shrinkage_axial_frac: 0.02,
        };
        let mut cfg_zero = DyeInverseConfig {
            name: "drift-p95-zero".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1BCircularPooling,
            n_cells: 32,
            n_sobol_scenarios: 8,
            cvar_alpha: 0.90,
            cvar_tau: 0.5,
            lambda_smooth: 0.01,
            lambda_switch: 0.0,
            max_iters: 18,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.0,
                stochastic_sigma_eta: 0.0,
            },
        };
        let res_zero = optimize_yarn_dye_program(
            &sharp_target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            &cfg_zero,
        )
        .unwrap();
        cfg_zero.name = "drift-p95-high".to_string();
        cfg_zero.drift = DriftParameters {
            systematic_eps: 0.008,
            stochastic_sigma_eta: 0.04,
        };
        let res_drift = optimize_yarn_dye_program(
            &sharp_target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            &cfg_zero,
        )
        .unwrap();
        assert!(
            res_drift.delta_e00_p95 > res_zero.delta_e00_p95 + 1.0,
            "drift-ensemble p95 ({}) must exceed zero-drift p95 ({})",
            res_drift.delta_e00_p95,
            res_zero.delta_e00_p95
        );
    }

    #[test]
    fn lifted_porous_pde_four_stage_adjoint_matches_fd_and_converges_from_undyed_yarn() {
        let mut pixels = Vec::with_capacity(16);
        for y in 0..4 {
            for _x in 0..4 {
                pixels.push(if y < 2 {
                    [35, 130, 185]
                } else {
                    [215, 165, 45]
                });
            }
        }
        let target = TargetRaster::from_opaque_srgb(4, 4, pixels).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.010, true, 0.05);
        let machine = DyeMachineProfile::benchtop_piezo_cmyk();
        let optics = DyeOpticsModel::synthetic_cmyk_cotton();
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / (8.0 * 0.98),
            sigma_wick_m: 0.002,
            rf_retardations: vec![0.85, 0.80, 0.90, 0.72],
            fixation_efficiency: vec![0.92, 0.94, 0.95, 0.90],
            shrinkage_axial_frac: 0.02,
        };
        let cfg = DyeInverseConfig {
            name: "porous-pde-opt".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 8,
            n_sobol_scenarios: 4,
            cvar_alpha: 0.85,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 18,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
        };
        let porous = Stage1TransportModel::porous_default();

        // 1a. One-sided forward FD check at undyed yarn (u = 0) verifying nonzero right-hand
        // fixation gradient at m_star = 0^+.
        let u_zero = vec![0.0; 32];
        let ev_zero = evaluate_dye_objective_and_grad_with_transport(
            &u_zero,
            &target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            porous,
            &cfg,
        )
        .unwrap();
        let h_zero = 1e-7;
        for idx in [0, 9, 18, 31] {
            let mut up1 = u_zero.clone();
            let mut up2 = u_zero.clone();
            up1[idx] = h_zero;
            up2[idx] = 2.0 * h_zero;
            let ep1 = evaluate_dye_objective_and_grad_with_transport(
                &up1,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                porous,
                &cfg,
            )
            .unwrap();
            let ep2 = evaluate_dye_objective_and_grad_with_transport(
                &up2,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                porous,
                &cfg,
            )
            .unwrap();
            // 2nd-order one-sided forward FD cancels O(h) neutral-chroma curvature at u = 0.
            let fd =
                (-3.0 * ev_zero.objective + 4.0 * ep1.objective - ep2.objective) / (2.0 * h_zero);
            let scale = 1.0 + fd.abs();
            assert!(
                ev_zero.grad_u[idx].abs() > 1e-6,
                "expected nonzero lifted porous PDE right-hand gradient at u=0 for idx={idx}"
            );
            assert!(
                (ev_zero.grad_u[idx] - fd).abs() < 1e-5 * scale,
                "lifted porous PDE u=0 adjoint[{idx}] mismatch: analytic={} fd={fd}",
                ev_zero.grad_u[idx]
            );
        }

        // 1b. Central FD check at interior doses across the full lifted fs-transport::kernel -> KM -> Sobol -> CVaR adjoint.
        let u_int: Vec<f64> = (0..32).map(|i| 0.08 + 0.02 * ((i % 7) as f64)).collect();
        let ev_int = evaluate_dye_objective_and_grad_with_transport(
            &u_int,
            &target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            porous,
            &cfg,
        )
        .unwrap();
        let h = 1e-6;
        for idx in [0, 7, 13, 21, 31] {
            let mut up = u_int.clone();
            let mut um = u_int.clone();
            up[idx] += h;
            um[idx] -= h;
            let ep = evaluate_dye_objective_and_grad_with_transport(
                &up,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                porous,
                &cfg,
            )
            .unwrap();
            let em = evaluate_dye_objective_and_grad_with_transport(
                &um,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                porous,
                &cfg,
            )
            .unwrap();
            let fd = (ep.objective - em.objective) / (2.0 * h);
            let scale = 1.0 + fd.abs();
            assert!(
                (ev_int.grad_u[idx] - fd).abs() < 1e-6 * scale,
                "lifted porous PDE interior adjoint[{idx}] mismatch: analytic={} fd={fd}",
                ev_int.grad_u[idx]
            );
        }

        // 2. End-to-end Bertsekas L-BFGS convergence from undyed yarn (u = 0) through the lifted PDE.
        let res = optimize_yarn_dye_program_with_transport(
            &target,
            &stitch_map,
            &machine,
            &optics,
            &tr_cfg,
            &cfg,
            &DyeUncertaintyContext::default(),
            porous,
        )
        .unwrap();
        assert!(
            res.delta_e00_p50 < 15.0,
            "expected strong lifted-PDE color convergence, got p50={}",
            res.delta_e00_p50
        );
        assert_eq!(
            res.program.metadata["stage1_transport_model"],
            "lifted_fs_transport_porous_pde"
        );
        assert_eq!(res.program.metadata["transport_pde_steps"], "4");
        res.program.validate().unwrap();
        res.uncertainty_receipt.verify_integrity().unwrap();

        // 3. Invalid porous discretization parameters refuse fail-closed.
        assert_eq!(
            evaluate_dye_objective_and_grad_with_transport(
                &u_int,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                Stage1TransportModel::PorousYarnPde {
                    n_steps: 0,
                    total_time_s: 1.0,
                },
                &cfg,
            )
            .unwrap_err()
            .code,
            RefusalCode::OutOfRange
        );
        assert_eq!(
            evaluate_dye_objective_and_grad_with_transport(
                &u_int,
                &target,
                &stitch_map,
                &machine,
                &optics,
                &tr_cfg,
                Stage1TransportModel::PorousYarnPde {
                    n_steps: 4,
                    total_time_s: f64::NAN,
                },
                &cfg,
            )
            .unwrap_err()
            .code,
            RefusalCode::NonFinite
        );
    }

    #[test]
    fn optimize_five_primary_custom_ks_machine_converges_and_keeps_claims_false() {
        let base = DyeMachineProfile::benchtop_piezo_cmyk();
        let synth = DyeOpticsModel::synthetic_cmyk_cotton();
        let mut machine = base.clone();
        machine.id = "piezo-cmyk-orange-5ch".to_string();
        let mut orange = base.primaries[0].clone();
        orange.id = "orange".to_string();
        orange.rf_retardation = 0.88;
        machine.primaries.push(orange);
        for (idx, p) in machine.primaries.iter_mut().enumerate() {
            if idx < synth.primaries.len() {
                p.k_spectrum = synth.primaries[idx].k_unit.to_vec();
                p.s_spectrum = synth.primaries[idx].s_unit.to_vec();
            } else {
                p.k_spectrum = (0..super::super::optics::SPECTRAL_NODES)
                    .map(|i| if i <= 14 { 11.0 } else { 0.3 })
                    .collect();
                p.s_spectrum = vec![0.0; super::super::optics::SPECTRAL_NODES];
            }
        }
        let resolved = DyeOpticsModel::from_machine_profile(&machine).unwrap();
        assert!(resolved.uses_machine_spectra);
        assert_eq!(resolved.model.primaries.len(), 5);

        // Build an in-gamut two-band target directly from the 5th custom orange primary and cyan.
        let (orange_xyz, _) = resolved
            .model
            .concentrations_to_xyz_and_jac(&[0.0, 0.0, 0.0, 0.0, 0.25])
            .unwrap();
        let (cyan_xyz, _) = resolved
            .model
            .concentrations_to_xyz_and_jac(&[0.25, 0.0, 0.0, 0.0, 0.0])
            .unwrap();
        let orange_srgb = super::super::optics::xyz_d65_to_srgb_u8(orange_xyz);
        let cyan_srgb = super::super::optics::xyz_d65_to_srgb_u8(cyan_xyz);

        let mut pixels = Vec::with_capacity(16);
        for y in 0..4 {
            for _x in 0..4 {
                pixels.push(if y < 2 { orange_srgb } else { cyan_srgb });
            }
        }
        let target = TargetRaster::from_opaque_srgb(4, 4, pixels).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.010, true, 0.05);
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / (8.0 * 0.98),
            sigma_wick_m: 0.0015,
            rf_retardations: machine.primaries.iter().map(|p| p.rf_retardation).collect(),
            fixation_efficiency: vec![0.94; 5],
            shrinkage_axial_frac: 0.02,
        };
        let cfg = DyeInverseConfig {
            name: "five-primary-orange".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::CalibrationSwatchOnly,
            regime: DyeingRegime::Regime1AStripes,
            n_cells: 8,
            n_sobol_scenarios: 4,
            cvar_alpha: 0.90,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 25,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.01,
            },
        };
        let init_eval = evaluate_dye_objective_and_grad(
            &vec![0.0; cfg.n_cells * 5],
            &target,
            &stitch_map,
            &machine,
            &resolved.model,
            &tr_cfg,
            &cfg,
        )
        .unwrap();
        let res = optimize_yarn_dye_program(
            &target,
            &stitch_map,
            &machine,
            &resolved.model,
            &tr_cfg,
            &cfg,
        )
        .unwrap();
        assert_eq!(res.program.segments[0].doses.len(), 5);
        assert!(
            res.final_objective < 0.5 * init_eval.objective,
            "5-primary optimizer must reduce objective from undyed yarn ({} -> {})",
            init_eval.objective,
            res.final_objective
        );
        let max_orange_dose = res
            .program
            .segments
            .iter()
            .map(|seg| seg.doses[4])
            .fold(0.0_f64, f64::max);
        assert!(
            max_orange_dose > 0.01,
            "5th custom orange spectral primary must be activated (max_orange_dose={max_orange_dose})"
        );
        assert!(
            res.delta_e00_p50.is_finite() && res.delta_e00_p50 < 20.0,
            "expected 5-primary p50 < 20.0, got {}",
            res.delta_e00_p50
        );
        assert!(res.gamut_floor_delta_e00.is_finite() && res.gamut_floor_delta_e00 >= 0.0);
        assert!(!res.uncertainty_receipt.four_claims.color_fidelity_claimed);
        assert!(
            !res.uncertainty_receipt
                .four_claims
                .hardware_execution_authorized
        );
        assert!(!res.uncertainty_receipt.four_claims.fit_claimed);
    }

    #[test]
    fn regime3_optimizer_sizes_leaders_for_max_line_speed_surge() {
        let mut machine = DyeMachineProfile::benchtop_piezo_cmyk();
        machine.oven_length_m = 5.0;
        machine.min_line_speed_m_s = 0.2;
        machine.max_line_speed_m_s = 1.0;
        machine.max_line_accel_m_s2 = 0.5;
        machine.scorch_max_dwell_s = 30.0;
        machine.applicator_to_feeder_path_m = 0.2;
        machine.accumulator = Some(ftx_pattern::dye::DancerAccumulatorSpec {
            capacity_m: 3.0,
            min_fill_fraction: 0.1,
            max_fill_fraction: 0.9,
            initial_buffer_preload_m: 1.5,
            target_buffer_m: 1.5,
            dancer_kp_s_inv: 1.0,
        });
        let resolved = DyeOpticsModel::from_machine_profile(&machine).unwrap();
        let stitch_map = KnitStitchMap::regular_grid(0, 4, 4, 0.05, true, 0.05);
        let target = TargetRaster::from_opaque_srgb(2, 2, vec![[40, 120, 180]; 4]).unwrap();
        let tr_cfg = CapillaryTransportConfig {
            ds_m: stitch_map.total_yarn_length_m / 8.0,
            sigma_wick_m: 0.001,
            rf_retardations: vec![0.95; 4],
            fixation_efficiency: vec![0.94; 4],
            shrinkage_axial_frac: 0.02,
        };
        let cfg = DyeInverseConfig {
            name: "regime3-wide-speed-ramp".to_string(),
            yarn_id: "cotton-120tex".to_string(),
            wearer_age_class: WearerAgeClass::CalibrationSwatchOnly,
            regime: DyeingRegime::Regime3InlineDancer,
            n_cells: 8,
            n_sobol_scenarios: 8,
            cvar_alpha: 0.9,
            cvar_tau: 0.5,
            lambda_smooth: 0.05,
            lambda_switch: 0.02,
            max_iters: 4,
            skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
            ciede_eps_c: 1e-4,
            drift: DriftParameters {
                systematic_eps: 0.002,
                stochastic_sigma_eta: 0.015,
            },
        };
        let ctx = DyeUncertaintyContext {
            regime3_intake_timeline: Some(ftx_pattern::dye::Regime3IntakeTimeline {
                events: vec![ftx_pattern::dye::IntakeEvent {
                    duration_s: 1.0,
                    yarn_intake_speed_m_s: 0.8,
                    kind: ftx_pattern::dye::IntakeEventKind::KnitPass,
                }],
                dt_verify_s: 0.05,
            }),
            ..DyeUncertaintyContext::default()
        };
        let res = optimize_yarn_dye_program_with_context(
            &target,
            &stitch_map,
            &machine,
            &resolved.model,
            &tr_cfg,
            &cfg,
            &ctx,
        )
        .unwrap();
        // Nominal speed 0.6 m/s would only require 0.36 m ramp, whereas max_line_speed 1.0 m/s
        // requires 1.0 m braking/acceleration ramp; Regime III must size both leaders for 1.0 m/s.
        let max_ramp = (machine.max_line_speed_m_s * machine.max_line_speed_m_s)
            / (2.0 * machine.max_line_accel_m_s2);
        assert!(res.program.startup_leader_m >= max_ramp + 0.09);
        assert!(res.program.shutdown_trailer_m >= max_ramp + 0.09);
    }
}
