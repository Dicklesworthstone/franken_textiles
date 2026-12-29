//! One drape run end to end — what `ftx drape`, the examples and (later) the browser call: mesh the
//! pattern, place and start it on a body, sew and drape it, record the fold-up, and read the metrics and
//! flags into a `sim_report.json`-shaped report (spec 04 §6.11).

use std::sync::Arc;

use ftx_core::np::percentile;
use ftx_core::py::round;
use ftx_core::{Refusal, RefusalCode, Vec3, det, receipt::sha256_hex};
use ftx_pattern::{Pattern, Side, instance::physical_side};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::animation::{
    FOLD_FRAMES, FoldUp, ReplayContact, SEAM_COLORS, ViewerExtras, ZIP_FRAMES, board_layout,
    fold_frames, viewer_html, viewer_payload, zip_frames,
};
use crate::cloth::NewtonStrategy;
use crate::contact::{AdaptiveBarrierPolicy, Contact, ContactParams, StickSlipFriction};
use crate::damping::DampingOptions;
use crate::elements::{BendingModel, CompressionModel};
use crate::garment::{
    ConstructionMechanicsOptions, GarmentMesh, MeshOptions, build_garment,
    build_garment_with_options, mesh_quality, simulation_scope,
};
use crate::integrator::TimeIntegrator;
use crate::metrics::{MIN_FRAMES, MetricsInput, metrics};
use crate::nearest::NearestTree;
use crate::nedo::{NedoPolish, NedoWeights};
use crate::scene::{
    Fabric, PartFrames, PhaseAudit, PhaseReport, RefusedSubstep, RejectedEndpoint, Scene,
    SceneBuildOptions, casings_at_cut_length, elastic_casings, run_phase_audited,
    scale_barrier_to_cloth,
};
use crate::start::{MM, SelfRepulsionOptions, edge_strain, face_edges};
use crate::stepping::SubdivisionOptions;

/// Standard gravity (m/s²) of the drape phase.
pub const GRAVITY: f64 = 9.81;

/// Gating flag emitted whenever any accepted drape step used unpolished fixed-iteration NeDO
/// rollout (`NedoPolish::FixedIterations`), which never certifies Newton-tolerance equilibrium.
pub const NEDO_FIXED_BUDGET_FLAG: &str = "nedo_fixed_budget_not_newton_converged";

/// Explicit Four-Claims no-claim boundary published on fixed-budget NeDO rollout reports.
pub const NEDO_FIXED_BUDGET_NO_CLAIM: &str = "Fixed-iteration NeDO steps certify penetration-free DAT/ACCD and constitutive-domain admission only; they are not Newton-tolerance equilibrium certificates or physical fit claims.";

const SETTLE_SPEED_M_S: f64 = 1e-3;
const SETTLE_QUIET_STEPS: usize = 3;
/// The settling tail divides the friction smoothing speed by this, and its Newton tolerance is that speed divided by
/// this again. Cloth that friction holds creeps at up to the smoothing speed, and a corner hanging from it swings
/// several times faster: at the schedule's speed some boleros kept moving for hundreds of steps (`ftx-jn89`). A power
/// of two, so undoing it is exact.
const SETTLE_CREEP_DIVISOR: f64 = 8.0;
/// Minimum clearance (mm) above the ankle joint centre (`head("foot.R/L")`) for the bottom of an
/// ankle-anchored leg piece's wrap start (`ftx-nts7`), placing the cuff on the narrow lower shin
/// just above the malleoli so it clears the displayed foot instep before gravity slides it down.
const ANKLE_START_CLEAR_MM: f64 = 15.0;

/// Thin [`PartFrames`] wrapper that lifts only the `leg_R`/`leg_L` `"ankle"` wrap anchor when a
/// leg piece anchored at `"ankle"` would otherwise start with its lower edge below the malleoli
/// inside the displayed foot (`ftx-nts7`). Patterns without an ankle-anchored leg piece keep
/// zero lift and forward every query unchanged; body landmarks used by drape metrics are never
/// altered.
pub struct AnkleClearedFrames<'a> {
    inner: &'a dyn PartFrames,
    lift_r: f64,
    lift_l: f64,
}

impl<'a> AnkleClearedFrames<'a> {
    /// Computes the per-leg ankle lift needed so any ankle-anchored leg piece starts at least
    /// `ANKLE_START_CLEAR_MM` (capped at half the ankle-to-calf span) above the ankle joint.
    pub fn for_mesh(pattern: &Pattern, mesh: &GarmentMesh, inner: &'a dyn PartFrames) -> Self {
        let mut lift_r = 0.0_f64;
        let mut lift_l = 0.0_f64;
        for (k, id) in mesh.instances.iter().enumerate() {
            let Some(inst) = pattern.instance(id) else {
                continue;
            };
            let Some(piece) = pattern.raw()["pieces"].get(inst.piece_index) else {
                continue;
            };
            let pl = &piece["placement"];
            if pl.get("part").and_then(Value::as_str) != Some("leg")
                || pl.get("y0_landmark").and_then(Value::as_str) != Some("ankle")
                || pl.get("frame_offset_mm").is_some()
            {
                continue;
            }
            let Ok(physical) = physical_side(piece) else {
                continue;
            };
            let own_limb = inst.mirrored && physical.is_none() && inner.independent_limbs();
            let is_left = own_limb || physical == Some(Side::L);
            let key = if is_left { "leg_L" } else { "leg_R" };
            let Some(ankle_h) = inner.landmark_h(key, "ankle") else {
                continue;
            };
            let mut y0 = pl
                .get("y0")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(0.0);
            if let Some(sy) = piece
                .get("sim_scale")
                .and_then(Value::as_array)
                .and_then(|a| a.get(1))
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                y0 *= sy;
            }
            let (lo, hi) = mesh.inst_range[k];
            let y_min = mesh.verts2d[lo..hi]
                .iter()
                .map(|p| p.y)
                .fold(f64::INFINITY, f64::min);
            if !y_min.is_finite() {
                continue;
            }
            let unlifted_bottom = ankle_h - y0 + y_min;
            let clear_above = match inner.landmark_h(key, "calf") {
                Some(calf_h) if calf_h.is_finite() && calf_h > ankle_h => {
                    ANKLE_START_CLEAR_MM.min(0.5 * (calf_h - ankle_h))
                }
                _ => ANKLE_START_CLEAR_MM,
            };
            let need = ((ankle_h + clear_above) - unlifted_bottom).max(0.0);
            if is_left {
                lift_l = lift_l.max(need);
            } else {
                lift_r = lift_r.max(need);
            }
        }
        Self {
            inner,
            lift_r,
            lift_l,
        }
    }

    /// Maximum ankle lift (mm) applied across the right and left legs.
    pub fn max_lift(&self) -> f64 {
        self.lift_r.max(self.lift_l)
    }
}

impl PartFrames for AnkleClearedFrames<'_> {
    fn frame(&self, part: &str) -> Option<crate::start::PartFrame> {
        self.inner.frame(part)
    }

    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        let base = self.inner.landmark_h(part, name)?;
        if name == "ankle" {
            match part {
                "leg_R" if self.lift_r > 0.0 => return Some(base + self.lift_r),
                "leg_L" if self.lift_l > 0.0 => return Some(base + self.lift_l),
                _ => {}
            }
        }
        Some(base)
    }

    fn section_radius(&self, part: &str, h: f64) -> f64 {
        self.inner.section_radius(part, h)
    }

    fn section_middle(&self, part: &str, h: f64) -> Option<[f64; 2]> {
        self.inner.section_middle(part, h)
    }

    fn independent_limbs(&self) -> bool {
        self.inner.independent_limbs()
    }
}

/// An independent, frictionless static comparison from the final dynamic garment state.
/// It never changes the recorded trajectory, its elapsed time, metrics or subsequent motion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StaticEquilibriumOptions {
    /// Stop when the maximum free Newton correction is below this distance in metres.
    /// This is distinct from the dynamic solver's correction-per-time tolerance in m/s.
    pub correction_tolerance_m: f64,
    /// Maximum Newton iterations, in 1..=1000; a refused solve publishes no trial geometry.
    pub max_newton_iterations: usize,
}

impl Default for StaticEquilibriumOptions {
    fn default() -> Self {
        Self {
            correction_tolerance_m: 1e-6,
            max_newton_iterations: 300,
        }
    }
}

impl StaticEquilibriumOptions {
    /// Validate the independent solve's explicit distance tolerance and work cap.
    ///
    /// # Errors
    /// Non-finite/nonpositive tolerance or a Newton cap outside 1..=1000.
    pub fn validate(&self) -> Result<(), Refusal> {
        Refusal::finite(
            "static-equilibrium correction tolerance",
            self.correction_tolerance_m,
        )?;
        if self.correction_tolerance_m <= 0.0 || !(1..=1000).contains(&self.max_newton_iterations) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "static equilibrium needs a positive correction tolerance in metres and 1..=1000 Newton iterations",
            ));
        }
        Ok(())
    }

    /// Conservative point-frame reservation for retained geometry, copied state and bounded
    /// solves, using the ordinary solver's 300-iteration cap as one solve-equivalent.
    pub(crate) fn vertex_frames(&self) -> usize {
        8 + self.max_newton_iterations.div_ceil(300)
    }
}

/// The body a run drapes on.
pub struct DrapeBody<'a> {
    /// Part frames, landmarks and section radii.
    pub frames: &'a (dyn PartFrames + Sync),
    /// The surface the cloth collides with and the metrics measure against (vertices in m, triangles).
    pub collision: (&'a [Vec3], &'a [[usize; 3]]),
    /// The surface the viewer shows.
    pub display: (&'a [Vec3], &'a [[usize; 3]]),
    /// Common arm abduction (degrees), overridden by `arm_pose` when present.
    pub arm_deg: f64,
    /// Exact independently authored initial arm angles, when supplied.
    pub arm_pose: Option<ftx_body::drape::ArmPose>,
}

/// Run settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrapeOptions {
    /// Mesh spacing (mm).
    pub spacing: f64,
    /// Steps of the zero-gravity sewing phase.
    pub sew_steps: usize,
    /// Steps under gravity.
    pub drape_steps: usize,
    /// Optional additional gravity steps, at the same time step, until the existing numerical
    /// quiet window and completed body-contact offset are reached. Zero preserves the fixed schedule;
    /// history laws refuse this tail.
    pub max_settle_steps: usize,
    /// Report-only hold window: last N accepted gravity steps; zero means not requested.
    pub elastic_hold_steps: usize,
    /// Optional conservative equilibrium comparison after the dynamic schedule. Normal contact
    /// is retained; friction and time-dependent/irreversible laws are not a static equilibrium law.
    /// A numerical or material refusal is reported independently and preserves the dynamic run.
    pub static_equilibrium: Option<StaticEquilibriumOptions>,
    /// Time step (s).
    pub step: f64,
    /// Optional convergence-driven time bisection, with one attempted-step budget shared by sewing,
    /// gravity and settling. Output frames keep the nominal `step`; actual partitions are reported.
    pub time_subdivision: Option<SubdivisionOptions>,
    /// Newton tolerance on ‖Δx‖∞/h (m/s). The default, 1e-3 (each step converged to 42 µm), halves the
    /// work of 1e-4: tighter, Newton descends into the cloth's tiny buckling modes, where the exact Hessian is
    /// indefinite and the projected one converges linearly (the 92 cm bolero 374 → 180 iterations, the
    /// trousers 563 → 334; hems and bands within 0.3 mm, seam strains within 0.05 %, the casing's 1 %).
    pub tol: f64,
    /// Compression stiffness as a fraction of tension, outside gather zones (inside them it falls to
    /// [`crate::start::GATHER_COMPRESSION`] at the gathered seam).
    pub compression: f64,
    /// Friction lag rounds per step (re-solves with the normal forces and contacts of the step's end)
    /// while sewing and while draping.
    pub lag_rounds: [usize; 2],
    /// Axial stiffness EA of a drafted casing's elastic (N): the casing is simulated at its cut length,
    /// drawn up by a tension-only elastic ring. 0: no elastic, the casing at its finished size
    /// (`sim_scale`) as the reference simulates it.
    pub elastic_ea: f64,
    /// Body contact and friction.
    pub contact: ContactParams,
    /// Optional cloth–cloth contact: independent friction and the sum of both half-thicknesses.
    /// Starts with intersecting layers are refused. `None` preserves body-only draping and is
    /// explicitly reported as self-contact not simulated.
    pub self_contact: Option<ContactParams>,
    /// Inexact Newton ([`crate::cloth::Solver::pcg_iters`]): conjugate-gradient iterations preconditioned
    /// by the last factorization before factorizing anew; 0 factorizes every iteration. The default, 20,
    /// halves the 92 cm trousers' CPU time (164 → 83 s; 10: 116 s, 40: 87 s, 80: 91 s) and takes the
    /// bolero's from 18.7 to 11.4 s, every reading within 0.2 mm: a factorization costs about 250
    /// conjugate-gradient iterations.
    pub pcg_iters: usize,
    /// Nonlinear globalization and linear-solve strategy (default: [`NewtonStrategy::ProjectedNewton`]).
    pub newton_strategy: NewtonStrategy,
    /// Structural time-integration scheme (default: [`TimeIntegrator::ImplicitEuler`]).
    pub integrator: TimeIntegrator,
    /// Hinge bending formulation (default: legacy [`BendingModel::Quadratic`]).
    pub bending_model: BendingModel,
    /// Membrane compression-softening formulation (default: legacy [`CompressionModel::AxisAligned`]).
    pub compression_model: CompressionModel,
    /// Opt-in aerodynamic drag and SE(3)-invariant Rayleigh internal damping (default: disabled).
    pub damping: DampingOptions,
    /// Opt-in Li et al. (2020) adaptive IPC barrier stiffness scaling (`None` preserves legacy fixed `kappa`).
    pub adaptive_barrier: Option<AdaptiveBarrierPolicy>,
    /// Opt-in smooth static/kinetic stick-slip friction for cloth–body contact (`None` preserves legacy Coulomb `mu`).
    pub stick_slip: Option<StickSlipFriction>,
    /// Opt-in smooth static/kinetic stick-slip friction for cloth–cloth self-contact (`None` preserves legacy Coulomb `mu`).
    pub self_stick_slip: Option<StickSlipFriction>,
    /// Opt-in curvature/gather-adaptive meshing and bounded interior Lloyd CVT smoothing (default: uniform spacing, 0 CVT passes).
    pub mesh: MeshOptions,
    /// Opt-in folded-hem and sewn seam-allowance mass and bending multipliers (default: 1.0× everywhere, 0 mm bands).
    pub construction: ConstructionMechanicsOptions,
    /// Opt-in bounded cloth–cloth and body-feature start separation (`None` preserves legacy relaxation).
    pub start_self_repulsion: Option<SelfRepulsionOptions>,
}

impl Default for DrapeOptions {
    /// 12 mm mesh, 12 sewing and 36 draping steps of 1/24 s, Newton to 1e-3 m/s, compression as stiff
    /// as tension outside gather zones (the reference's `tension = compression = E_t·L`, spec 04 §5.3),
    /// three friction refreshes while sewing and one under gravity, a drafted casing's elastic at
    /// [`crate::scene::ELASTIC_EA`], ĝ 1 mm, the cloth's mid-surface 1.5 mm off the body, μ 0.4.
    fn default() -> Self {
        Self {
            spacing: 12.0,
            sew_steps: 12,
            drape_steps: 36,
            max_settle_steps: 0,
            elastic_hold_steps: 0,
            static_equilibrium: None,
            step: 1.0 / 24.0,
            time_subdivision: None,
            tol: 1e-3,
            compression: 1.0,
            lag_rounds: [3, 1],
            elastic_ea: crate::scene::ELASTIC_EA,
            contact: ContactParams {
                dhat: 1e-3,
                thickness: 1.5e-3,
                kappa: 100.0,
                mu: 0.4,
                eps_v: 1e-3,
            },
            self_contact: None,
            pcg_iters: 20,
            newton_strategy: NewtonStrategy::ProjectedNewton,
            integrator: TimeIntegrator::ImplicitEuler,
            bending_model: BendingModel::Quadratic,
            compression_model: CompressionModel::AxisAligned,
            damping: DampingOptions::default(),
            adaptive_barrier: None,
            stick_slip: None,
            self_stick_slip: None,
            mesh: MeshOptions::default(),
            construction: ConstructionMechanicsOptions::default(),
            start_self_repulsion: None,
        }
    }
}

impl DrapeOptions {
    /// Gravity steps a drape on the ordinary schedule may add while its cloth still moves: as many as
    /// [`Self::max_settle_steps`] allows. A garment already at rest takes three, which show that it is (`ftx-ghzk`).
    /// Two of some hundred trial boleros were still creeping after 150 and came to rest after 193 and 252
    /// (`ftx-jn89`).
    pub const SETTLE_AS_NEEDED_STEPS: usize = 256;

    /// The settling allowance when the caller named neither a drape length nor a limit. Zero for cloth with a
    /// material history ([`crate::material::MaterialInputs::keeps_history`]) or a fixed-budget solver, whose
    /// rest a speed cannot show.
    #[must_use]
    pub fn settle_as_needed(&self, keeps_history: bool) -> usize {
        let fixed_budget = matches!(
            self.newton_strategy,
            NewtonStrategy::Nedo {
                polish: NedoPolish::FixedIterations,
                ..
            } | NewtonStrategy::SubspaceVbd {
                polish: NedoPolish::FixedIterations,
                ..
            }
        );
        if keeps_history || fixed_budget {
            0
        } else {
            Self::SETTLE_AS_NEEDED_STEPS
        }
    }

    /// Validates the run before meshing or body fitting.
    ///
    /// # Errors
    /// Non-finite or out-of-range numerical settings, insufficient frames for metrics, or a frame
    /// count that overflows the animation budget.
    pub fn validate(&self) -> Result<(), Refusal> {
        self.newton_strategy.validate()?;
        self.integrator.validate()?;
        self.damping.validate()?;
        if let Some(policy) = &self.static_equilibrium {
            policy.validate()?;
        }
        if let Some(policy) = self.time_subdivision {
            policy.validate(self.step)?;
        }
        self.contact.validate()?;
        if let Some(p) = self.self_contact {
            p.validate()?;
        }
        if let Some(policy) = self.adaptive_barrier {
            policy.validate()?;
        }
        if let Some(friction) = self.stick_slip {
            friction.validate()?;
        }
        if let Some(friction) = self.self_stick_slip {
            friction.validate()?;
            if self.self_contact.is_none() {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "cloth-cloth stick-slip friction requires self-contact to be enabled",
                ));
            }
        }
        self.mesh.validate(self.spacing)?;
        self.construction.validate()?;
        if let Some(repulsion) = self.start_self_repulsion {
            repulsion.validate()?;
        }
        for (name, value) in [
            ("mesh spacing", self.spacing),
            ("time step", self.step),
            ("Newton tolerance", self.tol),
            ("compression factor", self.compression),
        ] {
            Refusal::finite(name, value)?;
            if value <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{name} must be positive"),
                ));
            }
        }
        if self.compression > 1.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "compression factor must be at most 1",
            ));
        }
        Refusal::finite("elastic stiffness", self.elastic_ea)?;
        if self.elastic_hold_steps > self.drape_steps {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "elastic hold window cannot exceed the declared gravity steps",
            ));
        }
        if self.elastic_ea < 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "the elastic stiffness EA must be 0 (no elastic) or positive",
            ));
        }
        if self.max_settle_steps > Self::SETTLE_AS_NEEDED_STEPS {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "the optional settling tail is limited to 256 additional gravity steps",
            ));
        }
        let total = self
            .sew_steps
            .checked_add(self.drape_steps)
            .filter(|n| {
                n.checked_add(self.max_settle_steps)
                    .and_then(|n| n.checked_add(FOLD_FRAMES + ZIP_FRAMES))
                    .is_some()
            })
            .ok_or_else(|| {
                Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "animation frame count overflows",
                )
            })?;
        if let Some(policy) = self.time_subdivision
            && policy.max_trials < total
        {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "time subdivision needs at least one trial per requested sewing and gravity interval",
            ));
        }
        if self.max_settle_steps > 0
            && !((self.drape_steps + self.max_settle_steps) as f64 * self.step).is_finite()
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "the declared gravity and settling duration must be finite",
            ));
        }
        if total < MIN_FRAMES {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "{} sewing and {} draping steps: the fit metrics need at least {MIN_FRAMES} in all \
                     (settledness compares the means of the last frames)",
                    self.sew_steps, self.drape_steps
                ),
            ).repair(format!("ask for at least {MIN_FRAMES} steps (--sew, --drape)")));
        }
        Ok(())
    }
}

/// A finished run.
pub struct DrapeRun {
    /// The scene at the end.
    pub scene: Scene,
    /// Every frame of the fold-up.
    pub fold: FoldUp,
    /// The report (metrics, flags and run fields).
    pub report: Value,
    /// The sewing phase.
    pub sew: PhaseReport,
    /// The draping phase.
    pub drape: PhaseReport,
    /// Default fabric; heterogeneous per-element laws live in `scene.solver.model` and the report.
    pub fabric: Fabric,
}

impl DrapeRun {
    /// The gating flags.
    #[must_use]
    pub fn gating(&self) -> Vec<String> {
        strings(&self.report["gating"])
    }

    /// The flags that are not gating.
    #[must_use]
    pub fn advisory(&self) -> Vec<String> {
        let gating = self.gating();
        strings(&self.report["flags"])
            .into_iter()
            .filter(|f| !gating.contains(f))
            .collect()
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

// Keep metric levels on the same physical frame as placement and flat fit. Absent side retains
// the reference's right-frame convention, including generated mirrored instances.
fn metric_level_y(
    pattern: &Pattern,
    frames: &dyn PartFrames,
    inst: &str,
    landmark: &str,
) -> Option<f64> {
    let i = pattern.instance(inst)?;
    let piece = &pattern.raw()["pieces"][i.piece_index];
    let pl = &piece["placement"];
    let part = pl["part"].as_str()?;
    let side = physical_side(piece).ok()?.unwrap_or(Side::R);
    let key = if part == "torso" {
        part.to_string()
    } else {
        format!("{part}_{}", side.as_str())
    };
    let anchor = pl["y0_landmark"].as_str().unwrap_or("waist");
    Some(
        frames.landmark_h(&key, landmark)? - frames.landmark_h(&key, anchor)?
            + pl["y0"].as_f64().unwrap_or(0.0),
    )
}

fn add_simulation_scope(report: &mut Value, scope: Value) {
    if scope["basis"] == "declared_subset" {
        let excluded = scope["excluded_instances"].as_array().map_or(0, Vec::len);
        let seams = scope["excluded_seams"].as_array().map_or(0, Vec::len);
        let message = format!(
            "Declared simulation subset: {excluded} instance(s) and {seams} seam(s) excluded; \
             see simulation_scope. Results describe only the simulated subset."
        );
        report["flags"]
            .as_array_mut()
            .expect("metrics flags are an array")
            .push(json!(message));
    }
    report["simulation_scope"] = scope;
}

/// The cloth state a refusal is about, enough to draw it: the last accepted state when sewing, draping or
/// settling refuses, the untangled start rejected by the self-contact audit, or the recorded
/// frame that crosses the displayed wearer. It is not a drape, a fit or a result.
#[derive(Clone, Debug)]
pub struct RefusedRun {
    /// The garment mesh (faces, instances, flat coordinates).
    pub mesh: GarmentMesh,
    /// The positions of that state, one per mesh vertex, metres.
    pub positions: Vec<Vec3>,
    /// The phase the state belongs to: `start`, `sew`, `drape` or `settle`.
    pub phase: &'static str,
    /// Nominal steps of that phase accepted when the state was reached.
    pub accepted_steps: usize,
    /// Present when the retained geometry lies inside the next nominal interval.
    pub substep: Option<RefusedSubstep>,
    /// The first rejected pair at start admission, as source garment face indices before welding.
    pub start_crossing_faces: Option<[usize; 2]>,
    /// Set when the run began from an earlier relaxation checkpoint because its fully relaxed start
    /// failed cloth contact or displayed-surface admission: the relaxation iterations of the checkpoint
    /// used, then of the start that was not admitted. The checkpoint is the more strained.
    pub start_fallback: Option<(usize, usize)>,
    /// Set when the start's relaxation ran its full [`crate::start::RELAX_MAX_ITERS`] iterations and the
    /// start's plain edges are still above [`crate::start::RELAX_TARGET_P95`]: their p95 absolute strain,
    /// the value the run's `start:` line prints. `None` for a start that reached the target, for an earlier
    /// checkpoint (`start_fallback`, above the target for its own reason) and for a start that reached the
    /// target before the cap and was then stretched past it by the leg-separation repair. That repair
    /// replaces the last recorded value, so after a relaxation that ran to the cap this is the repaired
    /// start's strain, not the relaxation's own last one.
    pub start_unrelaxed_p95: Option<f64>,
}

/// Arm angle (degrees) that opened the underarm of two broad babies whose boleros were refused at 35 (`ftx-r8cd`).
const RAISED_ARMS_DEG: f64 = 45.0;

/// What to try when a sleeve starts through the body of its garment. At the default angle a broad wearer's arm
/// lies against the chest, with no room between them for two layers of cloth.
fn raise_arms(pattern: &Pattern, crossing: &[&str], arm_deg: f64) -> Option<String> {
    let part = |id: &str| {
        let piece = pattern.instance(id)?.piece_index;
        pattern.raw()["pieces"][piece]["placement"]["part"].as_str()
    };
    let &[a, b] = crossing else { return None };
    let underarm = matches!(
        (part(a), part(b)),
        (Some("torso"), Some("arm")) | (Some("arm"), Some("torso"))
    );
    (underarm && arm_deg < RAISED_ARMS_DEG).then(|| {
        format!(
            "Raise the arms: {a} and {b} cross where the arm, held {arm_deg}° from vertical, may leave no room \
             beside the chest for two layers of cloth. Drape with --arm-deg {RAISED_ARMS_DEG} (the page's \"Drape \
             arm angle\")."
        )
    })
}

/// Hip angle per leg (degrees) at which the trousers of three adults whose thighs leave too little room settled. With
/// the legs straight two were refused and one rested short of the cloth's full offset (`ftx-jn89`).
const SPREAD_LEGS_DEG: f64 = 6.0;

/// What to try when a garment's two legs start through each other. Between thighs that touch there is no room for two
/// layers of cloth.
fn spread_legs(pattern: &Pattern, crossing: &[&str]) -> Option<String> {
    let left = |id: &str| {
        let instance = pattern.instance(id)?;
        let piece = &pattern.raw()["pieces"][instance.piece_index];
        let physical = physical_side(piece).ok()?;
        (piece["placement"]["part"] == "leg")
            .then_some((instance.mirrored && physical.is_none()) || physical == Some(Side::L))
    };
    let &[a, b] = crossing else { return None };
    (left(a)? != left(b)?).then(|| {
        format!(
            "Stand the legs apart: {a} and {b} cross between the legs, where thighs that touch leave no room for two \
             layers of cloth. Drape with --hip-abduction-deg {SPREAD_LEGS_DEG} (the page's \"Hip angle per leg\"). That \
             settled three of the six people it was tried on. If that is refused too, try 10: it settled a fourth, who \
             was refused at 3, 6, 8 and 12, but failed for one of the three. If the legs already stand that far apart, \
             compare the fitted body with the tape instead."
        )
    })
}

/// What to say when trousers come to rest with less than the cloth's full offset from the skin. One invented adult's
/// thighs left 2.92 mm at the crotch seam, less than the offset on both sides; at [`SPREAD_LEGS_DEG`] it was complete.
fn pinched_between_legs(pattern: &Pattern) -> Option<String> {
    pattern.raw()["pieces"]
        .as_array()?
        .iter()
        .any(|piece| piece["placement"]["part"] == "leg")
        .then(|| {
            format!(
                "cloth pinched somewhere rests closer to the skin than its full thickness, in trousers perhaps between \
                 thighs that nearly touch: if the legs stand straight, drape again with --hip-abduction-deg \
                 {SPREAD_LEGS_DEG} (the page's \"Hip angle per leg\")"
            )
        })
}

/// What to say when a garment with sleeves comes to rest with less than the cloth's full offset from the skin.
/// Raising the arms from 35° cleared it on both of the invented babies it was seen on.
fn pinched_under_arm(pattern: &Pattern, arm_deg: f64) -> Option<String> {
    let sleeved = pattern.raw()["pieces"]
        .as_array()?
        .iter()
        .any(|piece| piece["placement"]["part"] == "arm");
    (sleeved && arm_deg < RAISED_ARMS_DEG).then(|| {
        format!(
            "cloth pinched somewhere rests closer to the skin than its full thickness, usually under an arm held \
             {arm_deg}° from vertical: drape again with --arm-deg {RAISED_ARMS_DEG} (the page's \"Drape arm angle\")"
        )
    })
}

/// The `blouse_drop` (mm) at which drafted ankle-length trousers settled on the one child of 16 who was refused the
/// default 40, and on the 4 others tried (`ftx-y2sp`).
const ANKLE_BLOUSE_DROP_MM: f64 = -15.0;

/// What to try when drafted trousers with ankle cuffs are refused at the start. The cuff starts above the foot and
/// cannot move down to meet a leg cut to blouse over it, so the leg's extra length starts squeezed above it.
fn blouse_less(pattern: &Pattern) -> Option<String> {
    let style = &pattern.raw()["meta"]["style"];
    let drop = style["blouse_drop"].as_f64()?;
    (style["cuff_level"] == "ankle" && drop > ANKLE_BLOUSE_DROP_MM).then(|| {
        format!(
            "Draft these ankle-length trousers without blousing: \"blouse_drop\": {ANKLE_BLOUSE_DROP_MM} in the style, \
             now {drop}. Their cuffs sit just above the foot, where the drape has little room for the extra length. \
             That settled all 5 invented children it was tried on, one of them refused at the default 40. A calf cuff \
             settled every child tried."
        )
    })
}

fn start_unrelaxed_p95(scene: &Scene) -> Option<f64> {
    scene.start.block_p95.last().copied().filter(|&p95| {
        scene.start_backtracked_from.is_none()
            && scene.start.relax_iterations >= crate::start::RELAX_MAX_ITERS
            && p95 > crate::start::RELAX_TARGET_P95
    })
}

fn refused_run(
    scene: &Scene,
    positions: Vec<Vec3>,
    phase: &'static str,
    accepted_steps: usize,
    substep: Option<RefusedSubstep>,
) -> RefusedRun {
    RefusedRun {
        mesh: scene.mesh.clone(),
        positions,
        phase,
        accepted_steps,
        substep,
        start_crossing_faces: None,
        start_fallback: scene
            .start_backtracked_from
            .map(|rejected| (scene.start.relax_iterations, rejected)),
        start_unrelaxed_p95: start_unrelaxed_p95(scene),
    }
}

/// Drapes `pattern` on `body`, calling `progress` with a line per stage.
///
/// # Errors
/// [`RefusalCode::OutOfRange`] for fewer than [`MIN_FRAMES`] steps in all; refusals from meshing,
/// simulation scope, placement, the start state, the cloth model, contact or the solver.
pub fn drape(
    pattern: &Pattern,
    fit_spec: &Value,
    body: &DrapeBody,
    opts: &DrapeOptions,
    progress: impl FnMut(&str),
) -> Result<DrapeRun, Refusal> {
    drape_observed_with_nedo(pattern, fit_spec, body, opts, None, progress, &mut None)
}

/// [`drape`] with optional pre-loaded NeDO neural optimizer weights (required when
/// `opts.newton_strategy` is [`NewtonStrategy::Nedo`]).
///
/// # Errors
/// As [`drape`], plus fail-closed refusal if `NewtonStrategy::Nedo` is requested without weights.
pub fn drape_with_nedo(
    pattern: &Pattern,
    fit_spec: &Value,
    body: &DrapeBody,
    opts: &DrapeOptions,
    nedo_weights: Option<Arc<NedoWeights>>,
    progress: impl FnMut(&str),
) -> Result<DrapeRun, Refusal> {
    drape_observed_with_nedo(
        pattern,
        fit_spec,
        body,
        opts,
        nedo_weights,
        progress,
        &mut None,
    )
}

fn effective_arm_deg(body: &DrapeBody) -> Result<f64, Refusal> {
    if let Some(arms) = body.arm_pose {
        arms.validate()?;
        if arms.left_abduction_deg == arms.right_abduction_deg {
            Ok(arms.left_abduction_deg + 0.0)
        } else if body.arm_deg.is_finite() && (0.0..=180.0).contains(&body.arm_deg) {
            Ok(body.arm_deg + 0.0)
        } else {
            Ok(0.5 * (arms.left_abduction_deg + arms.right_abduction_deg) + 0.0)
        }
    } else {
        Refusal::finite("arm angle", body.arm_deg)?;
        Ok(body.arm_deg + 0.0)
    }
}

/// [`drape`], and when it refuses once the start state has been admitted, `refused` receives the mesh and
/// the positions the refusal is about so that the caller can show them: the last accepted state when
/// sewing, draping or settling refuses (the admitted start if the first sewing step does), or the frame
/// that crosses a surface in the replay. It also retains the exact untangled start for a
/// self-contact refusal at admission. Other early refusals leave `refused` empty.
///
/// # Errors
/// As [`drape`]. The refusal is the same with or without an observer.
pub fn drape_observed(
    pattern: &Pattern,
    fit_spec: &Value,
    body: &DrapeBody,
    opts: &DrapeOptions,
    progress: impl FnMut(&str),
    refused: &mut Option<RefusedRun>,
) -> Result<DrapeRun, Refusal> {
    drape_observed_with_nedo(pattern, fit_spec, body, opts, None, progress, refused)
}

/// [`drape_observed`] with optional pre-loaded NeDO weights.
///
/// # Errors
/// As [`drape_observed`], plus immediate refusal when `NewtonStrategy::Nedo` is requested without
/// weights.
pub fn drape_observed_with_nedo(
    pattern: &Pattern,
    fit_spec: &Value,
    body: &DrapeBody,
    opts: &DrapeOptions,
    nedo_weights: Option<Arc<NedoWeights>>,
    mut progress: impl FnMut(&str),
    refused: &mut Option<RefusedRun>,
) -> Result<DrapeRun, Refusal> {
    *refused = None;
    if matches!(opts.newton_strategy, NewtonStrategy::Nedo { .. }) && nedo_weights.is_none() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "NewtonStrategy::Nedo requires loaded NeDO weights",
        )
        .repair("Pass `--nedo-weights <path>` or set `FTX_NEDO_WEIGHTS` to a converted `.ftxnedo` file (see tools/nedo/PIN.md)."));
    }
    let arm_deg = effective_arm_deg(body)?;
    let scope = simulation_scope(pattern)?;
    let material = crate::material::resolve(pattern, opts)?;
    // an elastic casing is simulated at its cut length and drawn up by its elastic
    let elastics = elastic_casings(pattern, material.options.elastic_ea)?;
    if let Some(hint) = soft_elastic_hint(&elastics, body.collision.0) {
        progress(&hint);
    }
    let simulated;
    let pattern = if elastics.is_empty() {
        pattern
    } else {
        simulated = casings_at_cut_length(pattern, &elastics);
        &simulated
    };
    let (mut scene, display_contact) = start_scene(
        pattern,
        body,
        &material,
        &elastics,
        &mut progress,
        refused,
        None,
    )?;
    if let Some(weights) = nedo_weights {
        scene.solver.set_nedo_weights(weights);
        if let Some(ranges) = contiguous_outfit_component_ranges(&scene) {
            scene.solver.set_nedo_component_ranges(Some(ranges))?;
        }
    }
    drape_from_start(
        pattern,
        fit_spec,
        body,
        material,
        &elastics,
        scope,
        arm_deg,
        scene,
        display_contact,
        progress,
        refused,
    )
}

/// A draped scene's dynamic state at one instant: what [`resume`] needs, beside the inputs that built the
/// scene, to continue it. Positions and velocities are the welded solver's (m, m/s; z up).
#[derive(Clone, Debug, PartialEq)]
pub struct DrapeState {
    /// Welded cloth positions (m).
    pub x: Vec<Vec3>,
    /// Welded cloth velocities (m/s).
    pub v: Vec<Vec3>,
    /// Generalized-alpha accelerations (m/s²) once initialized, else `None`.
    pub a: Option<Vec<Vec3>>,
    /// The gravity the next step applies (m/s²).
    pub gravity: Vec3,
    /// Lagged-friction rounds per step.
    pub friction_rounds: usize,
    /// What a run changes in the contact, when the scene has contact.
    pub contact: Option<ContactState>,
}

/// The contact quantities a run changes: the cloth offset ramped up so far and the barrier stiffnesses
/// an adaptive barrier has reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactState {
    /// Cloth–body offset ξ (m).
    pub thickness: f64,
    /// Cloth–body barrier stiffness κ (N/m).
    pub kappa: f64,
    /// Cloth–cloth barrier stiffness κ (N/m), with cloth–cloth contact on.
    pub self_kappa: Option<f64>,
}

impl DrapeState {
    /// Captures `scene`'s state and drops the factor its next step would have reused, so that `scene`
    /// and a scene [`resume`]d from the result continue identically.
    pub fn checkpoint(scene: &mut Scene) -> Self {
        scene.solver.forget_reused_factor();
        let solver = &scene.solver;
        Self {
            x: solver.x.clone(),
            v: solver.v.clone(),
            a: solver.initialized_acceleration().map(<[Vec3]>::to_vec),
            gravity: solver.gravity,
            friction_rounds: solver.friction_rounds,
            contact: solver.contact.as_ref().map(|c| ContactState {
                thickness: c.params.thickness,
                kappa: c.params.kappa,
                self_kappa: c.self_contact_params().map(|p| p.kappa),
            }),
        }
    }
}

/// Builds the scene [`drape`] starts from with these inputs and puts `state` in it: the same mesh, welds,
/// start relaxation, contact set-up and solver settings, then the state's positions, velocities,
/// accelerations, gravity, friction rounds, cloth offset and barrier stiffnesses. With the inputs of the
/// run `state` was [checkpointed](DrapeState::checkpoint) from, and `body` posed as it was then, the
/// scene continues that run step for step. No phase runs and nothing is reported: the state's history
/// (and every claim about it) belongs to the run it came from.
///
/// # Errors
/// Every refusal of building the start, as [`drape`]. A material with history (relaxation, plasticity,
/// knit hysteresis), which positions and velocities cannot carry. A state that does not fit the scene: a
/// count or a contact set-up that differs, a non-finite value, more friction rounds than the options
/// allow, an offset outside (0, the scene's target] or a stiffness that is not positive or lies outside
/// the active adaptive barrier policy. Also refuses cloth through the body or within its offset of it,
/// or cloth–cloth contact that the self-contact audit refuses.
pub fn resume(
    pattern: &Pattern,
    body: &DrapeBody,
    opts: &DrapeOptions,
    state: &DrapeState,
) -> Result<Scene, Refusal> {
    let (scene, rounds) = restart_scene(pattern, body, opts)?;
    admit_state(scene, rounds, state)
}

/// Start a new motion at rest from the last gravity frame of a native fold-up.
/// PC2 stores unwelded f32 positions. It cannot restore velocity, accelerations or
/// barrier history. Use [`resume`] with a checkpoint for step-for-step continuation.
/// Pass the original pattern, body and options. The mesh map identifies sampled
/// edges and seams, but cannot identify the fabric, wearer or interior rest lengths.
///
/// # Errors
/// The same start, history and contact checks as [`resume`], plus a missing drape
/// phase, mismatched frame counts or mesh map, or a seam split by the recording.
pub fn restart_from_cache(
    pattern: &Pattern,
    body: &DrapeBody,
    opts: &DrapeOptions,
    cache: &crate::point_cache::PointCache<'_>,
    mesh_map: &Value,
) -> Result<Scene, Refusal> {
    let (scene, rounds) = cache_start(pattern, body, opts, cache, mesh_map)?;
    restore_cache_points(scene, rounds, &cache.frame(cache.frames() - 1)?)
}

fn cache_start(
    pattern: &Pattern,
    body: &DrapeBody,
    opts: &DrapeOptions,
    cache: &crate::point_cache::PointCache<'_>,
    mesh_map: &Value,
) -> Result<(Scene, [usize; 2]), Refusal> {
    check_cache_phases(cache, mesh_map)?;
    let (scene, rounds) = restart_scene(pattern, body, opts)?;
    check_cache_mesh(&scene, cache, mesh_map)?;
    Ok((scene, rounds))
}

fn check_cache_phases(
    cache: &crate::point_cache::PointCache<'_>,
    mesh_map: &Value,
) -> Result<(), Refusal> {
    let frames = &mesh_map["frames"];
    let count = ["fold", "zip", "sew", "drape"]
        .iter()
        .try_fold(0_u64, |n, &phase| n.checked_add(frames[phase].as_u64()?));
    if count != Some(cache.frames() as u64) || frames["drape"].as_u64() == Some(0) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "expected a PC2 with a matching final drape phase",
        ));
    }
    Ok(())
}

fn check_cache_mesh(
    scene: &Scene,
    cache: &crate::point_cache::PointCache<'_>,
    mesh_map: &Value,
) -> Result<(), Refusal> {
    let expected = crate::animation::pattern_mesh_map(&scene.mesh);
    if cache.points() != scene.weld.len()
        || expected
            .as_object()
            .unwrap()
            .iter()
            .any(|(key, value)| mesh_map.get(key) != Some(value))
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "PC2 or mesh map disagrees with the rebuilt garment",
        ));
    }
    Ok(())
}

fn restore_cache_points(
    mut scene: Scene,
    rounds: [usize; 2],
    points: &[Vec3],
) -> Result<Scene, Refusal> {
    let mut state = DrapeState::checkpoint(&mut scene);
    for (&w, &point) in scene.weld.iter().zip(points) {
        state.x[w] = point;
    }
    // Every copy of a welded vertex must agree exactly. Averaging could hide
    // a torn seam or introduce a new intersection across a narrow gap.
    if scene
        .weld
        .iter()
        .zip(points)
        .any(|(&w, &p)| state.x[w] != p)
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "PC2 final frame separates a welded seam",
        ));
    }
    state.v.fill(Vec3::ZERO);
    state.a = None;
    state.gravity = Vec3::new(0., 0., -GRAVITY);
    state.friction_rounds = rounds[1];
    if let Some(contact) = &mut state.contact {
        contact.thickness = scene.target_thickness;
    }
    admit_state(scene, rounds, &state)
}

/// Rebuild a recorded scene and independently refine one interior fan of the flat mesh.
/// Returns the admitted original, the refined restart at rest, and the unwelded field transfer.
/// Rebuilds mass, bending, contact and material ownership on the new triangles.
///
/// # Errors
/// As for [`restart_from_cache`]. Also refuses boundary vertices, unsupported levels,
/// construction weight changes and transfers that would need placement repair.
pub fn restart_refined_from_cache(
    pattern: &Pattern,
    body: &DrapeBody,
    opts: &DrapeOptions,
    cache: &crate::point_cache::PointCache<'_>,
    mesh_map: &Value,
    vertex: usize,
    levels: usize,
) -> Result<(Scene, Scene, crate::garment::FanRefinement), Refusal> {
    let start = refined_placement_from_cache(pattern, body, opts, cache, mesh_map, vertex, levels)?;
    let standing = start.patch.transfer(&start.original.positions())?;
    Ok((
        start.original,
        restore_cache_points(start.fine, start.rounds, &standing)?,
        start.patch,
    ))
}

/// A fine mesh bound at the same contact-clear placement as the original cut.
/// The coarse standing frame is a control, never a sewing initial condition.
pub struct RefinedPlacement<'a> {
    pattern: &'a Pattern,
    body: &'a DrapeBody<'a>,
    opts: &'a DrapeOptions,
    original: Scene,
    fine: Scene,
    patch: crate::garment::FanRefinement,
    rounds: [usize; 2],
}

/// Admit the original recording and split one fan **before** the first zero-gravity step.
///
/// # Errors
/// As for [`restart_refined_from_cache`], except that the coarse gravity endpoint
/// need not be transferable to the fine mesh.
pub fn refined_placement_from_cache<'a>(
    pattern: &'a Pattern,
    body: &'a DrapeBody<'a>,
    opts: &'a DrapeOptions,
    cache: &crate::point_cache::PointCache<'_>,
    mesh_map: &Value,
    vertex: usize,
    levels: usize,
) -> Result<RefinedPlacement<'a>, Refusal> {
    // Self-contact binds crease offsets once at the original pre-sewing placement.
    // Rebinding at the gravity frame can change even distant, unrefined contacts.
    let (initial, rounds) = cache_start(pattern, body, opts, cache, mesh_map)?;
    let placement = initial.positions();
    let original = restore_cache_points(initial, rounds, &cache.frame(cache.frames() - 1)?)?;
    let mut mesh = original.mesh.clone();
    let patch = mesh.refine_fan(vertex, levels)?;
    let start = crate::start::StartState {
        wrapped: patch.transfer(&original.start.wrapped)?,
        presewn: patch.transfer(&original.start.presewn)?,
        groups: crate::start::sewing_groups(mesh.verts2d.len(), &mesh.pairs),
        relaxed: patch.transfer(&placement)?,
        relax_iterations: 0,
        block_p95: Vec::new(),
        gather_weights: crate::start::gather_weights(&mesh),
    };
    let (fine, rounds) = restart_with_mesh(pattern, body, opts, Some((mesh, start)))?;
    let mass = |s: &Scene| s.solver.model.mass.iter().sum::<f64>();
    if fine.positions() != fine.start.relaxed
        || fine.target_thickness != original.target_thickness
        || (mass(&fine) - mass(&original)).abs() > 1e-10
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "local refinement changed the recorded positions, offset or total mass",
        ));
    }
    Ok(RefinedPlacement {
        pattern,
        body,
        opts,
        original,
        fine,
        patch,
        rounds,
    })
}

impl RefinedPlacement<'_> {
    /// The admitted unrefined endpoint, in the source recording's order.
    #[must_use]
    pub fn original(&self) -> &Scene {
        &self.original
    }

    /// Execute the ordinary audited sewing and gravity phases on the fine mesh.
    ///
    /// # Errors
    /// As for [`drape`]. No coarse velocities or fold history are interpolated.
    pub fn sew(self, fit_spec: &Value, progress: impl FnMut(&str)) -> Result<DrapeRun, Refusal> {
        if matches!(self.opts.newton_strategy, NewtonStrategy::Nedo { .. }) {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "refined sewing cannot load NeDO weights",
            ));
        }
        let material = crate::material::resolve(self.pattern, self.opts)?;
        let elastics = elastic_casings(self.pattern, material.options.elastic_ea)?;
        let simulated;
        let pattern = if elastics.is_empty() {
            self.pattern
        } else {
            simulated = casings_at_cut_length(self.pattern, &elastics);
            &simulated
        };
        let display = self
            .opts
            .self_contact
            .map(|_| ReplayContact::for_drape(self.body.display, self.body.collision))
            .transpose()?;
        let mut run = drape_from_start(
            pattern,
            fit_spec,
            self.body,
            material,
            &elastics,
            simulation_scope(self.pattern)?,
            effective_arm_deg(self.body)?,
            self.fine,
            display,
            progress,
            &mut None,
        )?;
        run.report["local_refinement"] = json!({"patch":self.patch,"before_sewing":true});
        Ok(run)
    }

    /// Restore a separately sewn fine recording at rest, preserving the contact
    /// geometry bound before sewing. The caller checks the source report and gates.
    ///
    /// # Errors
    /// Refuses a mismatched map, placement, phase count, split seam or invalid endpoint.
    pub fn restart_sewn(
        self,
        cache: &crate::point_cache::PointCache<'_>,
        mesh_map: &Value,
    ) -> Result<(Scene, Scene, crate::garment::FanRefinement), Refusal> {
        check_cache_phases(cache, mesh_map)?;
        check_cache_mesh(&self.fine, cache, mesh_map)?;
        let frames = &mesh_map["frames"];
        let gravity = frames["drape"].as_u64().unwrap_or(0);
        if frames["fold"] != FOLD_FRAMES
            || frames["zip"] != ZIP_FRAMES
            || frames["sew"] != self.opts.sew_steps
            || !(self.opts.drape_steps as u64
                ..=(self.opts.drape_steps + self.opts.max_settle_steps) as u64)
                .contains(&gravity)
            || self.opts.self_contact.is_none()
            || !matches_placement(cache, &self.fine.start.relaxed)?
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "expected a self-contact recording from this refined placement",
            ));
        }
        let final_frame = cache.frame(cache.frames() - 1)?;
        Ok((
            self.original,
            restore_cache_points(self.fine, self.rounds, &final_frame)?,
            self.patch,
        ))
    }
}

// For self-contact, the last zip frame is the exact admitted sewing start.
// Compare once at the PC2 wire precision. Ignore no vertices, including weld copies.
fn matches_placement(
    cache: &crate::point_cache::PointCache<'_>,
    placement: &[Vec3],
) -> Result<bool, Refusal> {
    let recorded = cache.frame(FOLD_FRAMES + ZIP_FRAMES - 1)?;
    Ok(recorded.len() == placement.len()
        && recorded
            .iter()
            .zip(placement)
            .all(|(a, b)| [a.x, a.y, a.z] == [b.x, b.y, b.z].map(|x| f64::from(x as f32))))
}

fn restart_scene(
    pattern: &Pattern,
    body: &DrapeBody,
    opts: &DrapeOptions,
) -> Result<(Scene, [usize; 2]), Refusal> {
    restart_with_mesh(pattern, body, opts, None)
}

fn restart_with_mesh(
    pattern: &Pattern,
    body: &DrapeBody,
    opts: &DrapeOptions,
    recorded: Option<(GarmentMesh, crate::start::StartState)>,
) -> Result<(Scene, [usize; 2]), Refusal> {
    effective_arm_deg(body)?;
    let material = crate::material::resolve(pattern, opts)?;
    let elastics = elastic_casings(pattern, material.options.elastic_ea)?;
    let simulated;
    let pattern = if elastics.is_empty() {
        pattern
    } else {
        simulated = casings_at_cut_length(pattern, &elastics);
        &simulated
    };
    let (scene, _) = start_scene(
        pattern,
        body,
        &material,
        &elastics,
        &mut |_: &str| {},
        &mut None,
        recorded,
    )?;
    if scene.solver.check_settling_history().is_err() {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "a drape whose material has history (relaxation, plasticity or knit hysteresis) cannot be \
             resumed from positions and velocities; sew and drape it from the start",
        ));
    }
    Ok((scene, material.options.lag_rounds))
}

fn admit_state(mut scene: Scene, rounds: [usize; 2], state: &DrapeState) -> Result<Scene, Refusal> {
    let invalid = |message: String| Refusal::new(RefusalCode::InvalidDocument, message);
    let n = scene.solver.x.len();
    if state.x.len() != n || state.v.len() != n || state.a.as_ref().is_some_and(|a| a.len() != n) {
        return Err(invalid(format!(
            "the state has {} positions, {} velocities and {} accelerations; this scene has {n} welded \
             vertices (a different pattern, mesh or body?)",
            state.x.len(),
            state.v.len(),
            state.a.as_ref().map_or(0, Vec::len)
        )));
    }
    let finite = |points: &[Vec3]| points.iter().all(|p| p.is_finite());
    if !finite(&state.x)
        || !finite(&state.v)
        || !state.a.as_deref().is_none_or(finite)
        || !state.gravity.is_finite()
    {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "the state holds a non-finite position, velocity, acceleration or gravity",
        ));
    }
    let most_rounds = rounds[0].max(rounds[1]);
    if state.friction_rounds > most_rounds {
        return Err(invalid(format!(
            "the state asks for {} friction rounds a step; the options allow at most {most_rounds}",
            state.friction_rounds
        )));
    }
    match (scene.solver.contact.as_mut(), state.contact) {
        (None, None) => {}
        (Some(contact), Some(c)) => {
            if contact.self_contact_params().is_some() != c.self_kappa.is_some() {
                return Err(invalid(
                    "the state and the scene differ in whether cloth–cloth contact is on".into(),
                ));
            }
            if !(c.thickness.is_finite()
                && c.thickness > 0.0
                && c.thickness <= scene.target_thickness)
            {
                return Err(invalid(format!(
                    "the state's cloth offset {} m is outside (0, {}] m",
                    c.thickness, scene.target_thickness
                )));
            }
            let stiff = |k: f64| k.is_finite() && k > 0.0;
            if !stiff(c.kappa) || !c.self_kappa.is_none_or(stiff) {
                return Err(invalid(
                    "the state's barrier stiffnesses must be finite and positive".into(),
                ));
            }
            if let Some(policy) = contact.adaptive_barrier() {
                let range = policy.kappa_min..=policy.kappa_max;
                if !range.contains(&c.kappa) || c.self_kappa.is_some_and(|k| !range.contains(&k)) {
                    return Err(invalid(format!(
                        "the state's body and self-contact stiffnesses must lie within the adaptive range {}..={} N/m",
                        policy.kappa_min, policy.kappa_max
                    )));
                }
            }
            contact.params.thickness = c.thickness;
            contact.restore_kappas(c.kappa, c.self_kappa);
        }
        _ => {
            return Err(invalid(
                "the state and the scene differ in whether the cloth has contact".into(),
            ));
        }
    }
    let solver = &mut scene.solver;
    solver.x.clone_from(&state.x);
    solver.v.clone_from(&state.v);
    match &state.a {
        Some(a) => solver.set_acceleration(a.clone())?,
        None => solver.reset_acceleration(),
    }
    solver.gravity = state.gravity;
    solver.friction_rounds = state.friction_rounds;
    if let Some(contact) = &solver.contact {
        if contact.first_intersection(&solver.x).is_some() {
            return Err(Refusal::new(
                RefusalCode::IntersectingStart,
                "the state's cloth crosses the body as this scene places it (a different pose or body?)",
            ));
        }
        if let Some(gap) = contact
            .min_gap(&solver.x, contact.params.dhat)
            .filter(|&g| g <= 0.0)
        {
            return Err(Refusal::new(
                RefusalCode::IntersectingStart,
                format!("the state's cloth lies within its offset of the body (gap {gap} m)"),
            ));
        }
        contact.audit_self_contact(&solver.x)?;
    }
    Ok(scene)
}

/// The welded, relaxed start every run begins from, with its solver set up from `material.options`: the
/// meshed `pattern` placed and relaxed on `body`, cloth–cloth contact enabled when asked for, then the contact
/// policies, tolerances, integrator, bending model and damping. [`drape_observed`] and [`resume`] both begin
/// here, so a resumed run is the same solver set up the same way. `pattern` is the simulated one (elastic
/// casings at their cut length); the replay contact is returned when cloth–cloth contact is on.
fn start_scene(
    pattern: &Pattern,
    body: &DrapeBody,
    material: &crate::material::MaterialInputs,
    elastics: &[crate::scene::ElasticCasing],
    progress: &mut impl FnMut(&str),
    refused: &mut Option<RefusedRun>,
    recorded: Option<(GarmentMesh, crate::start::StartState)>,
) -> Result<(Scene, Option<crate::animation::ReplayContact>), Refusal> {
    let opts = &material.options;
    let (mesh, start) = if let Some((mesh, start)) = recorded {
        (mesh, Some(start))
    } else if opts.mesh.is_default() {
        (build_garment(pattern, opts.spacing)?, None)
    } else {
        (
            build_garment_with_options(pattern, opts.spacing, opts.mesh)?,
            None,
        )
    };
    if mesh.verts2d.is_empty() {
        // a cone (fez) or a pattern whose pieces have no placement is judged flat, as `fab round` says
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "no piece has a fold-up placement: nothing to drape (the pattern is judged flat)",
        ));
    }
    let mut display_contact = opts
        .self_contact
        .map(|_| ReplayContact::for_drape(body.display, body.collision))
        .transpose()?;
    let cleared_frames = AnkleClearedFrames::for_mesh(pattern, &mesh, body.frames);
    if cleared_frames.max_lift() > 0.0 {
        progress(&format!(
            "start: lifted ankle-anchored leg piece placement +{:.1} mm above the ankle joint to clear the foot",
            cleared_frames.max_lift()
        ));
    }
    let recorded = start.is_some();
    let mut build = |mesh, start, start_self_repulsion| {
        crate::scene::build_scene_resolved_with_options(
            pattern,
            mesh,
            &cleared_frames,
            body.collision,
            material,
            elastics,
            display_contact.as_mut(),
            SceneBuildOptions {
                construction: opts.construction,
                start_self_repulsion,
            },
            start,
        )
    };
    let mut scene = build(mesh, start, opts.start_self_repulsion)?;
    if let Some(p) = opts.self_contact {
        let mut crossing = None;
        let mut enabled = scene.solver.enable_self_contact_observed(p, &mut crossing);
        // Every repair of the ordinary start failed. Relax once more with the layers held apart, as
        // `start_self_repulsion` does on request. Two garments, or a declared layer or lap that was
        // refused, stay refused: a start without crossings could have that cloth on the wrong side.
        let one_garment = {
            let garment = |id: &String| id.split_once("::").map(|(garment, _)| garment.to_owned());
            let first = scene.mesh.instances.first().and_then(garment);
            scene.mesh.instances.iter().all(|id| garment(id) == first)
        };
        if matches!(&enabled, Err(e) if e.code == RefusalCode::IntersectingStart)
            && one_garment
            && !recorded
            && opts.start_self_repulsion.is_none()
            && scene.start_repairs_refused.is_empty()
        {
            // The last retry there is may do twice the usual work: an ankle-length pair of trousers on a
            // 105 cm child starts with it, and not with the default.
            let mut repulsion = SelfRepulsionOptions {
                max_candidate_checks: 2 * crate::start::DEFAULT_SELF_REPULSION_CANDIDATE_CHECKS,
                ..SelfRepulsionOptions::default()
            };
            repulsion.min_separation_m = repulsion.min_separation_m.max(p.thickness + p.dhat);
            let apart_mm = repulsion.min_separation_m / MM;
            progress(&format!(
                "start: cloth layers cross; relaxing again with layers held {apart_mm:.1} mm apart"
            ));
            let again = build(scene.mesh.clone(), None, Some(repulsion)).and_then(|mut apart| {
                apart.solver.enable_self_contact_observed(p, &mut None)?;
                Ok(apart)
            });
            match again {
                Ok(mut apart) => {
                    apart.start_repulsion_repair = Some(repulsion.min_separation_m);
                    scene = apart;
                    enabled = Ok(());
                }
                Err(e) => scene.start_repairs_refused.push(format!(
                    "The start relaxed with its layers held {apart_mm:.1} mm apart was refused too: {}",
                    e.message
                )),
            }
        }
        // No repair put a layered outfit in order: it would drape to the end with one garment inside the other.
        if enabled.is_ok()
            && !recorded
            && let Some(reversed) = crate::scene::reversed_outfit_layer(&scene, pattern)
        {
            enabled = Err(reversed);
        }
        if let Err(mut refusal) = enabled {
            if refusal.code == RefusalCode::IntersectingStart {
                let crossing_faces = crossing.and_then(|[a, b]| {
                    // The solver retains the source face order after removing collapsed welds.
                    let source_faces: Vec<_> = scene
                        .mesh
                        .faces
                        .iter()
                        .enumerate()
                        .filter_map(|(face, vertices)| {
                            let [i, j, k] = vertices.map(|v| scene.weld[v]);
                            (i != j && j != k && k != i).then_some(face)
                        })
                        .collect();
                    Some([*source_faces.get(a)?, *source_faces.get(b)?])
                });
                if let Some(faces) = crossing_faces {
                    let mut owners = Vec::new();
                    for face in faces {
                        if let Some(name) = scene
                            .mesh
                            .faces
                            .get(face)
                            .and_then(|tri| scene.mesh.owner.get(tri[0]))
                            .and_then(|&idx| scene.mesh.instances.get(idx))
                            && !owners.contains(&name.as_str())
                        {
                            owners.push(name.as_str());
                        }
                    }
                    if !owners.is_empty() {
                        refusal.repairs.push(format!(
                            "The reported cloth pair belongs to piece instance(s): {}.",
                            owners.join(" and ")
                        ));
                    }
                    if let Some(repair) = effective_arm_deg(body)
                        .ok()
                        .and_then(|deg| raise_arms(pattern, &owners, deg))
                        .or_else(|| spread_legs(pattern, &owners))
                    {
                        refusal.repairs.insert(0, repair);
                    }
                }
                if let Some(repair) = blouse_less(pattern) {
                    refusal.repairs.insert(0, repair);
                }
                refusal
                    .repairs
                    .extend(scene.start_repairs_refused.iter().cloned());
                refusal
                    .repairs
                    .extend(scene.start_fold_refused.iter().map(|why| {
                        format!("The start with its local folds undone was refused too: {why}")
                    }));
                let start_fallback = scene
                    .start_backtracked_from
                    .map(|rejected| (scene.start.relax_iterations, rejected));
                let start_unrelaxed_p95 = start_unrelaxed_p95(&scene);
                *refused = Some(RefusedRun {
                    positions: scene.positions(),
                    mesh: scene.mesh,
                    phase: "start",
                    accepted_steps: 0,
                    substep: None,
                    start_crossing_faces: crossing_faces,
                    start_fallback,
                    start_unrelaxed_p95,
                });
            }
            return Err(refusal);
        }
        progress("self-contact: start audit passed; cloth–cloth contact enabled");
    }
    if let Some(policy) = opts.adaptive_barrier {
        let ref_gravity = if opts.drape_steps > 0 || opts.max_settle_steps > 0 {
            GRAVITY
        } else {
            0.0
        };
        scale_barrier_to_cloth(&mut scene.solver, policy, ref_gravity)?;
    }
    if let Some(contact) = scene.solver.contact.as_mut() {
        if let Some(friction) = opts.stick_slip {
            contact.set_stick_slip(friction)?;
        }
        if let Some(friction) = opts.self_stick_slip {
            contact.set_self_stick_slip(friction)?;
        }
    }
    scene.solver.tol = opts.tol;
    scene.solver.pcg_iters = opts.pcg_iters;
    scene.solver.newton_strategy = opts.newton_strategy;
    scene.solver.integrator = opts.integrator;
    scene.solver.model.bending_model = opts.bending_model;
    scene.solver.damping = opts.damping;
    scene.solver.check_constitutive_models()?;
    scene.solver.check_integrator_history()?;
    if opts.max_settle_steps > 0 {
        scene.solver.check_settling_history()?;
    }
    progress(&format!(
        "start: {} vertices ({} after welding), relaxed {} iterations to p95 strain {:.3}{}",
        scene.mesh.verts2d.len(),
        scene.solver.x.len(),
        scene.start.relax_iterations,
        scene.start.block_p95.last().copied().unwrap_or(f64::NAN),
        // Said here because a run that refuses never reaches the report that records it.
        scene
            .start_backtracked_from
            .map_or(String::new(), |rejected| format!(
                " (an earlier checkpoint: the start relaxed for {rejected} iterations failed cloth \
             contact or displayed-surface admission)"
            ))
    ));
    Ok((scene, display_contact))
}

/// When a multi-garment outfit pattern (`outfit.rs`, `"{garment_id}::{instance}"`) welds into
/// contiguous vertex ranges per garment, returns those ranges so NeDO assigns independent per-garment
/// `log_scale` and gradient RMS with shared weights and joint DAT (Paper Algorithm 1).
fn contiguous_outfit_component_ranges(scene: &Scene) -> Option<Vec<std::ops::Range<usize>>> {
    let mut garment_prefixes: Vec<&str> = Vec::new();
    let mut instance_group: Vec<usize> = Vec::with_capacity(scene.mesh.instances.len());
    for id in &scene.mesh.instances {
        let (prefix, _) = id.split_once("::")?;
        let idx = match garment_prefixes.iter().position(|&p| p == prefix) {
            Some(i) => i,
            None => {
                garment_prefixes.push(prefix);
                garment_prefixes.len() - 1
            }
        };
        instance_group.push(idx);
    }
    if garment_prefixes.len() < 2 {
        return None;
    }
    let nv = scene.solver.x.len();
    let mut welded_group = vec![None::<usize>; nv];
    for (v, &w) in scene.weld.iter().enumerate() {
        let g = instance_group[scene.mesh.owner[v]];
        if welded_group[w].is_some_and(|prev| prev != g) {
            return None;
        }
        welded_group[w] = Some(g);
    }
    contiguous_group_ranges(&welded_group, garment_prefixes.len())
}

fn contiguous_group_ranges(
    welded_group: &[Option<usize>],
    expected_groups: usize,
) -> Option<Vec<std::ops::Range<usize>>> {
    if expected_groups < 2 || welded_group.is_empty() {
        return None;
    }
    let nv = welded_group.len();
    let mut ranges = Vec::new();
    let mut start = 0usize;
    while start < nv {
        let g = welded_group[start]?;
        let mut end = start + 1;
        while end < nv && welded_group[end] == Some(g) {
            end += 1;
        }
        ranges.push(start..end);
        start = end;
    }
    (ranges.len() == expected_groups).then_some(ranges)
}

/// [`drape_observed`] from the started scene on: the fold-up record, the sewing, draping and settling
/// phases, and the report.
#[allow(clippy::too_many_arguments)]
fn drape_from_start(
    pattern: &Pattern,
    fit_spec: &Value,
    body: &DrapeBody,
    material: crate::material::MaterialInputs,
    elastics: &[crate::scene::ElasticCasing],
    scope: Value,
    arm_deg: f64,
    mut scene: Scene,
    mut display_contact: Option<crate::animation::ReplayContact>,
    mut progress: impl FnMut(&str),
    refused: &mut Option<RefusedRun>,
) -> Result<DrapeRun, Refusal> {
    let opts = &material.options;
    let fabric = material.fabric;
    let initial_positions = scene.positions();
    let first_sewn = FOLD_FRAMES + ZIP_FRAMES;
    if let Some(display) = &mut display_contact {
        // The collider may omit fingers or feet retained by the displayed wearer. Check the exact
        // welded start before spending any work on a trajectory that must already be refused.
        if let Err(refusal) = display.check(&initial_positions, &scene.mesh.faces, first_sewn - 1) {
            *refused = Some(refused_run(&scene, initial_positions, "sew", 0, None));
            return Err(refusal);
        }
    }
    let board = board_layout(&scene.mesh);
    let mut frames = fold_frames(&scene.mesh, &scene.placements, &board, FOLD_FRAMES);
    if opts.self_contact.is_some() {
        for frame in &mut frames {
            crate::animation::separate_panels(frame, &scene.mesh.inst_range);
        }
        let held = frames.last().expect("fold has a final frame").clone();
        frames.extend(std::iter::repeat_n(held, ZIP_FRAMES - 1));
        frames.push(initial_positions.clone());
    } else {
        frames.extend(zip_frames(&scene.start.wrapped, &initial_positions));
    }
    let initial_contact = scene
        .solver
        .contact
        .as_ref()
        .map(|c| c.accepted_sample(&scene.solver.x));
    let mut phases = Vec::new();
    let mut subdivision_trials = 0;
    let mut advance = |scene: &mut Scene, frames: &mut Vec<Vec<Vec3>>, name, steps, g, done| {
        let first_frame = frames.len();
        let mut audit = display_contact
            .as_mut()
            .map(|display| PhaseAudit::new(display, first_frame, scene.positions()));
        let report = run_phase_audited(
            scene,
            steps,
            opts.step,
            g,
            opts.time_subdivision,
            &mut subdivision_trials,
            audit.as_mut(),
            |_, x| frames.push(x.to_vec()),
        );
        if report.is_err() {
            let endpoint = audit
                .and_then(|a| a.rejected)
                .unwrap_or_else(|| RejectedEndpoint {
                    positions: frames.last().expect("admitted start").clone(),
                    steps: frames.len() - first_frame,
                    substep: None,
                });
            *refused = Some(refused_run(
                scene,
                endpoint.positions,
                name,
                done + endpoint.steps,
                endpoint.substep,
            ));
        }
        report
    };
    for (name, steps, g, lag) in [
        ("sew", opts.sew_steps, 0.0, opts.lag_rounds[0]),
        ("drape", opts.drape_steps, GRAVITY, opts.lag_rounds[1]),
    ] {
        scene.solver.friction_rounds = lag;
        let rep = advance(&mut scene, &mut frames, name, steps, g, 0)?;
        progress(&format!(
            "{name}: {} steps, {} Newton iterations ({} unconverged), max speed {:.4} m/s",
            rep.steps, rep.iterations, rep.unconverged, rep.max_speed
        ));
        phases.push(rep);
    }
    let (sew, mut drape) = (phases[0].clone(), phases[1].clone());
    let mut schedule_tol = None;
    if opts.max_settle_steps > 0 {
        // Newton accepts a step unmoved when it expects to move less than its tolerance. The schedule's is as large as
        // the friction smoothing speed, so there cloth can stay put under up to about twice the pull friction allows,
        // and its quiet steps show no rest (`ftx-ghzk`). Nor would a body offset that waits for such cloth to ease off
        // the skin ever finish (`ftx-jn89`). So the tail goes well below, and has to be quiet there.
        if let Some(contact) = &mut scene.solver.contact {
            contact.scale_smoothing(1.0 / SETTLE_CREEP_DIVISOR);
            let tol = contact.params.eps_v / SETTLE_CREEP_DIVISOR;
            schedule_tol = Some(scene.solver.tol);
            scene.solver.tol = scene.solver.tol.min(tol);
        }
        let least = schedule_tol.map_or(0, |_| SETTLE_QUIET_STEPS);
        for done in 0..opts.max_settle_steps {
            let offset_done = scene
                .solver
                .contact
                .as_ref()
                .is_none_or(|c| c.params.thickness >= scene.target_thickness);
            if done >= least
                && consecutive_quiet_steps(&drape) >= SETTLE_QUIET_STEPS
                && offset_done
                // The report compares means up to 30 frames apart, so it still sees movement that has just ended.
                && crate::metrics::drift_settled(&frames[first_sewn..])
            {
                break;
            }
            let step = advance(&mut scene, &mut frames, "settle", 1, GRAVITY, done)?;
            drape.append(step);
        }
        progress(&format!(
            "settling: {} additional gravity steps, {} consecutive quiet endpoints, max speed {:.4} m/s",
            drape.steps - opts.drape_steps,
            consecutive_quiet_steps(&drape),
            drape.max_speed
        ));
    }
    let fold = FoldUp {
        frames,
        fold: FOLD_FRAMES,
        zip: ZIP_FRAMES,
        sew: opts.sew_steps,
        drape: drape.steps,
    };
    let executed_options = DrapeOptions {
        drape_steps: drape.steps,
        ..*opts
    };

    // Metrics against the collision body, levels from the body's frames.
    let true_body = NearestTree::new(body.collision.0.to_vec(), body.collision.1.to_vec())?;
    let level_y = |inst: &str, landmark: &str| metric_level_y(pattern, body.frames, inst, landmark);
    let seq = &fold.frames[FOLD_FRAMES + ZIP_FRAMES..];
    let (sewing_frames, gravity_frames) = seq.split_at(fold.sew);
    let after_sew = sewing_frames.last().unwrap_or(&initial_positions);
    let input = MetricsInput {
        pattern,
        seq,
        start: &initial_positions,
        after_sew,
        wrapped: &scene.start.wrapped,
        body: &true_body,
        level_y: &level_y,
        fit_spec,
        spacing: opts.spacing,
        arm_deg,
        arm_pose: body.arm_pose,
    };
    let mut report = metrics(&scene.mesh, &input);
    let casing_mu: Vec<_> = elastics
        .iter()
        .map(|e| {
            (|| {
                let piece = pattern.instance(&e.instance)?.piece_index;
                let field = material.contact_materials.as_ref()?;
                Some(field.surfaces[field.piece_ids[piece]?].friction_body)
            })()
            .unwrap_or_else(|| opts.stick_slip.map_or(opts.contact.mu, |s| s.mu_s))
        })
        .collect();
    add_run_fields(
        &mut report,
        &scene,
        &fabric,
        &executed_options,
        &input,
        &casing_mu,
    );
    add_numerical_report(
        &mut report,
        Some(&scene),
        &sew,
        &drape,
        opts,
        scene.solver.contact.as_ref().map(|c| c.params.thickness),
        scene.target_thickness,
    );
    if drape.thickness < scene.target_thickness
        && scene.solver.contact.is_some()
        && let Some(advice) =
            pinched_under_arm(pattern, arm_deg).or_else(|| pinched_between_legs(pattern))
        && let Some(flags) = report["flags"].as_array_mut()
    {
        flags.push(json!(advice));
    }
    add_simulation_scope(&mut report, scope);
    report["material"] = material.report;
    add_casing_windows(
        &mut report,
        &scene,
        gravity_frames,
        after_sew,
        &drape,
        &executed_options,
    );
    if let Some(fabrics) = &material.piece_fabrics {
        report["fabric"] = json!({"basis":"per_piece", "see":"material.records"});
        let mut area = vec![0.0; scene.mesh.instances.len()];
        for (e, &owner) in scene
            .solver
            .model
            .membranes
            .iter()
            .zip(&scene.triangle_owner)
        {
            area[owner] += e.area;
        }
        let instances: Vec<Value> = scene
            .mesh
            .instances
            .iter()
            .enumerate()
            .map(|(i, id)| {
                // The mesh and the materials were resolved against this same source-piece numbering.
                let p = pattern
                    .instance(id)
                    .expect("scene instance exists")
                    .piece_index;
                json!({"instance":id, "piece_index":p,
                "record_sha256":report["material"]["pieces"][p]["record_sha256"],
                "rest_area_m2":area[i], "mass_kg":area[i]*fabrics[p].expect("retained instance has an active sheet").areal_kg_m2})
            })
            .collect();
        report["material"]["instances"] = json!(instances);
        report["material"]["triangle_instance"] = json!(scene.triangle_owner);
        if material.contact_materials.is_some() {
            report["cloth_offset_basis"] = json!(
                "maximum broad-phase envelope; see material.records for physical sheet thicknesses"
            );
            if !report["elastic"].is_null() {
                report["elastic"]["friction_mu"] = json!(casing_mu[0]);
                report["elastic"]["grip_basis"] = json!(
                    "ideal ring estimate using casing/body friction; not integrated heterogeneous contact traction"
                );
            }
        }
    }
    // Bind reactions to the complete material receipt, including retained per-piece ownership.
    add_contact_report(&mut report, &scene, &sew, &drape, initial_contact.as_ref());
    // Whoever goes on from this scene, such as a posing session, gets the schedule's own friction and tolerance.
    if let Some(tol) = schedule_tol {
        scene.solver.tol = tol;
        if let Some(contact) = &mut scene.solver.contact {
            contact.scale_smoothing(SETTLE_CREEP_DIVISOR);
        }
    }
    if let Some(attached) = scene.solver.model.attached_mass_report()? {
        // Preserve the existing simulated-cloth metric. Actual solver/elastic gravity and inertia
        // use the augmented mass vector; thermal surfaces retain only characterized sheet mass.
        report["mass_kg"] = json!(attached.cloth_mass_kg);
        report["attached_mass"] = serde_json::to_value(attached)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    } else {
        report["mass_kg"] = json!(scene.solver.model.mass.iter().sum::<f64>());
    }
    let model = &scene.solver.model;
    if !model.panel_bending_patches().is_empty() {
        let models: std::collections::BTreeSet<_> = model
            .panel_bending_patches()
            .iter()
            .enumerate()
            .map(|(i, patch)| {
                if model.panel_knit_bending(i).is_some() {
                    "asymmetric_knit"
                } else {
                    patch.model()
                }
            })
            .collect();
        report["panel_bending"] = json!({
            "model":if models.len() == 1 { *models.first().expect("nonempty patches") } else { "per_patch" },
            "models":models,
            "patch_count":model.panel_bending_patches().len(),
            "material_triangles":model.panel_bending_triangles(),
            "panel_energy_j":scene.solver.panel_bending_energy()?,
            "active_scalar_hinges":model.hinges.iter().enumerate().filter(|(i,_)| model.hinge_rigidity(*i)>0.0).count(),
            "scope":"flat-reference source-panel curvature with declared per-record kinematics; scalar seam approximation retained; not conforming-shell or empirical seam validation"
        });
    }
    if let Some(history) = scene.solver.relaxation_report()? {
        report["membrane_history"] = history;
        report["material_settledness_note"] = json!(
            "Geometric settledness does not establish relaxed stress; history time includes sewing and draping steps."
        );
    }
    if let Some(history) = scene.solver.bending_plasticity_report()? {
        report["bending_history"] = history;
        report["panel_bending"]["energy_basis"] =
            json!("accepted elastic and hardening storage; excludes dissipated plastic work");
        report["material_settledness_note"] = json!(
            "Geometric settledness does not establish stress equilibrium or a stress-free shape; accepted history includes sewing and draping steps."
        );
    }
    if let Some(history) = scene.solver.membrane_plasticity_report()? {
        report["membrane_plasticity_history"] = history;
        report["material_settledness_note"] = json!(
            "Geometric settledness does not establish a stress-free material state; permanent membrane history includes accepted sewing and draping steps."
        );
    }
    add_knit_material_report(&mut report, &scene.solver)?;
    // Missing thermal observations must not invalidate a supported mechanical drape. Legacy reports
    // stay byte-compatible; explicit materials carry a ready-to-evaluate exchange or a refusal.
    if report["material"]["basis"] != "legacy_uncertain" {
        report["thermal_surface"] = crate::thermal::surface::for_drape(&scene, &report["material"]);
        report["steady_thermal_surface"] =
            crate::thermal::steady::surface::for_drape(&scene, &report["material"]);
        report["vapor_surface"] = crate::thermal::vapor::for_drape(&scene, &report["material"]);
    }
    if let Some(policy) = &opts.static_equilibrium {
        let equilibrium = static_equilibrium(&scene, policy, &report["material"]);
        progress(&format!(
            "static equilibrium: {} (independent frictionless comparison; dynamic trajectory retained)",
            equilibrium["status"].as_str().unwrap_or("refused")
        ));
        report["static_equilibrium"] = equilibrium;
    }
    Ok(DrapeRun {
        scene,
        fold,
        report,
        sew,
        drape,
        fabric,
    })
}

// Keep this optional comparison downstream of all dynamic metrics and source-geometry receipts.
// The existing static solver omits friction, uses no duration and refuses material history laws.
fn static_equilibrium(scene: &Scene, policy: &StaticEquilibriumOptions, material: &Value) -> Value {
    let mut report = json!({
        "schema":"ftx-static-equilibrium/1", "request":policy,
        "basis":"independent_frictionless_equilibrium_from_dynamic_endpoint",
        "gravity_m_s2":scene.solver.gravity,
        "friction_included":false, "advances_simulated_time":false,
        "changes_dynamic_trajectory":false, "physical_validation_claim":false,
        "body_contact_simulated":scene.solver.contact.as_ref().is_some_and(|c| !c.body.triangles.is_empty()),
        "self_contact_simulated":scene.solver.contact.as_ref().is_some_and(|c| c.self_contact_params().is_some()),
        "no_claim":"A bounded conservative solve from one dynamic endpoint. Normal contact and elastic storage are retained; Coulomb friction, material history evolution and elapsed time are excluded. Dynamic geometry, velocities, frames, metrics, flags and subsequent motion remain authoritative. Convergence does not prove a unique equilibrium, friction-supported hold, physical garment fit or empirical validation."
    });
    let result = (|| -> Result<Value, Refusal> {
        policy.validate()?;
        if scene
            .solver
            .contact
            .as_ref()
            .is_some_and(|c| c.params.thickness < scene.target_thickness)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "static equilibrium requires the completed physical contact-thickness ramp",
            )
            .repair("run more explicit draping steps before requesting the static comparison"));
        }
        let mut trial = scene.solver.clone();
        trial.tol = policy.correction_tolerance_m;
        trial.max_newton = policy.max_newton_iterations;
        // Static equilibrium always requires certified second-order convergence, even when the
        // preceding dynamic rollout opted into fixed-budget neural steps.
        if let NewtonStrategy::Nedo {
            iterations,
            polish: NedoPolish::FixedIterations,
            truncation,
            inertial_predictor,
            monotone_guard,
        } = trial.newton_strategy
        {
            trial.newton_strategy = NewtonStrategy::Nedo {
                iterations,
                polish: NedoPolish::ProjectedNewton,
                truncation,
                inertial_predictor,
                monotone_guard,
            };
        } else if let NewtonStrategy::SubspaceVbd {
            cycles,
            vbd_sweeps,
            coarse_blocks,
            polish: NedoPolish::FixedIterations,
        } = trial.newton_strategy
        {
            trial.newton_strategy = NewtonStrategy::SubspaceVbd {
                cycles,
                vbd_sweeps,
                coarse_blocks,
                polish: NedoPolish::ProjectedNewton,
            };
        }
        let solve = trial.static_solve().map_err(|mut refusal| {
            if refusal.code == RefusalCode::NotConverged {
                refusal.repairs = vec![
                    "increase the explicit static Newton cap or review its distance tolerance".into(),
                    "check whether this garment has a supported frictionless equilibrium and remains in its material domain".into(),
                ];
            }
            refusal
        })?;
        let mut max_displacement_m = 0.0_f64;
        let mut sum_squared_displacement_m2 = 0.0;
        for (start, finish) in scene.solver.x.iter().zip(&trial.x) {
            let distance = (*finish - *start).norm();
            max_displacement_m = max_displacement_m.max(distance);
            sum_squared_displacement_m2 += distance * distance;
        }
        Refusal::finite(
            "static-equilibrium displacement",
            sum_squared_displacement_m2,
        )?;
        let digest = |value: &Value| {
            serde_json::to_vec(value)
                .map(|bytes| sha256_hex(&bytes))
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))
        };
        let body_geometry_sha256 = scene
            .solver
            .contact
            .as_ref()
            .map(|c| digest(&json!([c.body.vertices, c.body.triangles])))
            .transpose()?;
        Ok(json!({
            "solve":solve, "vertex_basis":"welded solver vertices in the unchanged body frame",
            "initial_positions_m":scene.solver.x, "positions_m":trial.x,
            "triangles":trial.model.membranes.iter().map(|t| t.v).collect::<Vec<_>>(),
            "mesh_vertex_to_solver":scene.weld,
            "instances":scene.mesh.instances, "triangle_instance":scene.triangle_owner,
            "material_sha256":digest(material)?, "body_geometry_sha256":body_geometry_sha256,
            "max_displacement_m":max_displacement_m,
            "rms_displacement_m":(sum_squared_displacement_m2 / trial.x.len() as f64).sqrt(),
            "contact_thickness_m":trial.contact.as_ref().map(|c| c.params.thickness),
        }))
    })();
    match result {
        Ok(result) => {
            report["status"] = json!("available");
            report["result"] = result;
        }
        Err(refusal) => {
            report["status"] = json!("refused");
            report["refusal"] = json!(refusal);
        }
    }
    report
}

// Report only triangles and patches that actually selected a knit law. A mixed woven/knit
// scene must not inherit one global knit card, nor turn missing optical/rib data into clean flags.
fn add_knit_material_report(
    report: &mut Value,
    solver: &crate::cloth::Solver,
) -> Result<(), Refusal> {
    let model = &solver.model;
    let mut triangles = Vec::new();
    let mut min_jamming_margin = 1.0_f64;
    let mut max_principal_stretch = 0.0_f64;
    for (i, element) in model.membranes.iter().enumerate() {
        let Some(law) = model.coupled_knit_membrane(i) else {
            continue;
        };
        let strain = element.strain(&solver.x);
        let evaluated = law.evaluate(strain)?;
        min_jamming_margin = min_jamming_margin.min(evaluated.jamming_margin);
        let c11 = 1.0 + 2.0 * strain[0];
        let c22 = 1.0 + 2.0 * strain[1];
        let largest = 0.5 * (c11 + c22 + det::hypot(c11 - c22, 2.0 * strain[2]));
        if !largest.is_finite() || largest <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "knit report requires a finite positive material stretch",
            ));
        }
        max_principal_stretch = max_principal_stretch.max(largest.sqrt());
        triangles.push(i);
    }
    if triangles.is_empty() {
        return Ok(());
    }
    let mut knit_patches = 0;
    let mut max_curvature_indicator_rad = 0.0_f64;
    for (i, patch) in model.panel_bending_patches().iter().enumerate() {
        if model.panel_knit_bending(i).is_none() {
            continue;
        }
        let curvature = patch.physical_curvature(&solver.x)?;
        let magnitude = (curvature[0] * curvature[0]
            + curvature[1] * curvature[1]
            + 0.5 * curvature[2] * curvature[2])
            .sqrt();
        let indicator = magnitude * patch.reference_area().sqrt();
        Refusal::finite("knit curvature indicator", indicator)?;
        max_curvature_indicator_rad = max_curvature_indicator_rad.max(indicator);
        knit_patches += 1;
    }
    let history = solver.knit_hysteresis_report()?;
    let mut flags = Vec::new();
    if min_jamming_margin < 0.05 {
        flags.push("knit_jamming");
    }
    if knit_patches > 0 && max_curvature_indicator_rad > 0.35 {
        flags.push("knit_edge_curl");
    }
    if history.is_some() && solver.knit_hysteresis_max_backstrain() > 0.02 {
        flags.push("knit_hysteresis_drift");
    }
    report["knit_shell"] = json!({
        "scope":"selected coupled-knit material triangles and asymmetric-knit patches only",
        "material_triangles":triangles,
        "asymmetric_bending_patches":knit_patches,
        "minimum_physical_jamming_margin":min_jamming_margin,
        "maximum_principal_stretch":max_principal_stretch,
        "maximum_curvature_indicator_rad":(knit_patches > 0).then_some(max_curvature_indicator_rad),
        "curvature_basis":"physical curvature norm times square root of patch reference area; local shell indicator, not a measured free-edge curl angle",
        "hysteresis":history,
        "flags":flags,
        "unavailable_assessments":["rib_transition_snap","pore_grin_through"],
        "complete_knit_assessment":false,
        "hardware_execution_authorized":false,
        "physical_knitting_validated":false,
        "fit_claimed":false,
    });
    for key in ["flags", "gating"] {
        if let Some(existing) = report[key].as_array_mut() {
            for flag in &flags {
                if !existing.iter().any(|value| value.as_str() == Some(*flag)) {
                    existing.push(json!(flag));
                }
            }
        }
    }
    if !report["knit_shell"]["hysteresis"].is_null() {
        report["material_settledness_note"] = json!(
            "Geometric settledness does not establish recovered yarn slip or relaxed stress; knit hysteresis includes only accepted sewing and draping steps."
        );
    }
    Ok(())
}

fn max_or_nan(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// Preserve reference metrics; native acceptance additionally requires a quiet instantaneous tail
/// with Newton-tolerance convergence (fixed-budget neural rollout never counts as Newton-settled).
fn consecutive_quiet_steps(phase: &PhaseReport) -> usize {
    phase
        .samples
        .iter()
        .rev()
        .take_while(|s| {
            s.solve.converged && !s.solve.nedo_fixed_budget && s.max_speed_m_s <= SETTLE_SPEED_M_S
        })
        .count()
}

fn add_numerical_report(
    report: &mut Value,
    scene: Option<&Scene>,
    sew: &PhaseReport,
    drape: &PhaseReport,
    opts: &DrapeOptions,
    body_thickness: Option<f64>,
    target_thickness: f64,
) {
    let quiet = consecutive_quiet_steps(drape);
    let gravity_simulated = drape.steps > 0;
    let mut fixed_budget_steps = 0usize;
    let mut nedo_summary: Option<Value> = None;
    if let NewtonStrategy::Nedo {
        polish, truncation, ..
    } = opts.newton_strategy
    {
        let mut nedo_iterations_total = 0usize;
        let mut max_final_residual_n = 0.0_f64;
        for sample in sew.samples.iter().chain(&drape.samples) {
            if let Some(partition) = &sample.time_subdivision {
                for sub in &partition.accepted {
                    nedo_iterations_total += sub.step.solve.nedo_iterations;
                    fixed_budget_steps += usize::from(sub.step.solve.nedo_fixed_budget);
                    max_final_residual_n = max_final_residual_n.max(sub.step.solve.residual);
                }
            } else {
                nedo_iterations_total += sample.solve.nedo_iterations;
                fixed_budget_steps += usize::from(sample.solve.nedo_fixed_budget);
                max_final_residual_n = max_final_residual_n.max(sample.solve.residual);
            }
        }
        let mut nedo_entry = json!({
            "polish": polish,
            "truncation": truncation,
            "nedo_iterations_total": nedo_iterations_total,
            "fixed_budget_steps": fixed_budget_steps,
            "max_final_residual_n": max_final_residual_n,
            "weights_sha256": scene
                .and_then(|s| s.solver.nedo_weights())
                .map(|w| w.payload_sha256()),
        });
        if fixed_budget_steps > 0 {
            nedo_entry["no_claim"] = json!(NEDO_FIXED_BUDGET_NO_CLAIM);
        }
        nedo_summary = Some(nedo_entry);
    }
    let settled =
        gravity_simulated.then_some(fixed_budget_steps == 0 && quiet >= SETTLE_QUIET_STEPS);
    let step_acceptance = if fixed_budget_steps > 0 {
        "fixed-iteration NeDO rollout (penetration-free DAT/ACCD and constitutive-domain admission only; Newton equilibrium tolerance not certified)"
    } else {
        "every Newton solve converged; stalled steps are refused without advancing the accepted state"
    };
    report["numerical"] = json!({
        "step_acceptance":step_acceptance,
        "newton_correction_speed_tolerance_m_s":opts.tol,
        "time_step_s":opts.step,
        "velocity_tolerance_m_s":SETTLE_SPEED_M_S,
        "required_quiet_steps":SETTLE_QUIET_STEPS,
        "consecutive_quiet_steps":quiet,
        "gravity_simulated":gravity_simulated,
        "settled":settled,
        "sew":sew,
        "drape":drape,
        "basis":"Newton correction/h and instantaneous speed; reference settled remains the legacy window-drift metric, not static stress equilibrium or real fit"
    });
    if !opts.newton_strategy.is_default() {
        report["numerical"]["newton_strategy"] = json!(opts.newton_strategy);
    }
    if let Some(nedo_entry) = nedo_summary {
        report["numerical"]["nedo"] = nedo_entry;
    }
    if !opts.integrator.is_default() {
        report["numerical"]["integrator"] = json!(opts.integrator);
    }
    if !opts.bending_model.is_default() {
        report["numerical"]["bending_model"] = json!(opts.bending_model);
    }
    if !opts.compression_model.is_default() {
        report["numerical"]["compression_model"] = json!(opts.compression_model);
    }
    if !opts.damping.is_default() {
        report["numerical"]["damping"] = json!(opts.damping);
    }
    if let Some(policy) = opts.adaptive_barrier {
        report["numerical"]["adaptive_barrier"] = json!(policy);
    }
    if let Some((phase, step)) = [("sew", sew), ("drape", drape)]
        .into_iter()
        .find_map(|(name, phase)| Some((name, phase.barrier_stiffened_at?)))
    {
        report["numerical"]["stiffened_contact"] = json!({
            "phase":phase,
            "from_step":step + 1,
            "policy":AdaptiveBarrierPolicy::default(),
            "basis":"contact at its fixed stiffness cut short every solver iteration of this step (counted from 1) and dividing the step did not help, so it was repeated with the adaptive barrier, which scales the stiffness to the cloth and raises it where contact is crushed, and the drape kept it from there on",
        });
    }
    if let Some(friction) = opts.stick_slip {
        report["numerical"]["stick_slip"] = json!(friction);
    }
    if let Some(friction) = opts.self_stick_slip {
        report["numerical"]["self_stick_slip"] = json!(friction);
    }
    if !opts.mesh.is_default() {
        let mut entry = json!({
            "options": opts.mesh,
        });
        if let Some(scene) = scene {
            entry["quality"] = json!(mesh_quality(&scene.mesh));
        }
        report["numerical"]["mesh"] = entry;
    }
    if !opts.construction.is_default() {
        let mut entry = json!({
            "options": opts.construction,
            "basis": "uncalibrated structural multipliers on flat hem and seam-allowance bands; not measured laminate or stitch-class properties and not a fit claim",
        });
        if let Some(field) = scene.and_then(|s| s.construction_field.as_ref()) {
            entry["hem_edges"] = json!(field.hem_edges);
            entry["hem_triangles"] = json!(field.hem_triangles);
            entry["seam_band_triangles"] = json!(field.seam_band_triangles);
            entry["seam_hinges"] = json!(field.seam_hinges);
        }
        report["numerical"]["construction"] = entry;
    }
    if let Some(repulsion) = opts.start_self_repulsion {
        report["numerical"]["start_self_repulsion"] = json!(repulsion);
    }
    if let Some(count) = scene.map(|s| s.authored_crease_hinges).filter(|&n| n > 0) {
        report["numerical"]["authored_crease_hinges"] = json!(count);
    }
    if let Some(policy) = opts.time_subdivision {
        let intervals: Vec<_> = sew
            .samples
            .iter()
            .chain(&drape.samples)
            .filter_map(|sample| sample.time_subdivision.as_ref())
            .collect();
        report["numerical"]["time_subdivision"] = json!({
            "policy":policy,
            "trials":intervals.iter().map(|s| s.trials).sum::<usize>(),
            "accepted_substeps":intervals.iter().map(|s| s.accepted.len()).sum::<usize>(),
            "subdivided_nominal_intervals":intervals.iter().filter(|s| s.accepted.len() > 1).count(),
            "nominal_intervals":sew.steps+drape.steps,
            "basis":"Convergence-driven bisection only; every complete nominal interval advances its original duration. One attempted-step allowance covers sewing, gravity and settling. Nominal output frames remain equally spaced; each sample retains its actual accepted partition. Quietness includes every accepted substep speed. Solve energies refer to individual physical steps, never their sum. No time-error, continuous-contact-minimum or physical-fit certificate."
        });
    } else {
        let repeated: Vec<_> = sew
            .samples
            .iter()
            .chain(&drape.samples)
            .filter_map(|sample| sample.time_subdivision.as_ref())
            .collect();
        if !repeated.is_empty() {
            report["numerical"]["shortened_steps"] = json!({
                "nominal_intervals":repeated.len(),
                "accepted_substeps":repeated.iter().map(|s| s.accepted.len()).sum::<usize>(),
                "trials":repeated.iter().map(|s| s.trials).sum::<usize>(),
                "basis":"these steps ended clear of the displayed body but the straight line to the end cut through it; each was repeated in shorter parts whose lines are clear",
            });
            let stalled = repeated.iter().filter(|s| s.stalled).count();
            if stalled > 0 {
                let entry = &mut report["numerical"]["shortened_steps"];
                entry["stalled_intervals"] = json!(stalled);
                entry["basis"] = json!(
                    "each of these steps either did not converge whole and was bisected until every part did (stalled_intervals), or ended clear of the displayed body with a straight line that cut through it and was repeated in shorter parts whose lines are clear; every one advances its original duration"
                );
            }
        }
    }
    if opts.max_settle_steps > 0 {
        let steps = drape.steps - opts.drape_steps;
        let complete = settled == Some(true)
            && body_thickness.is_none_or(|achieved| achieved >= target_thickness)
            && report["settled"] != json!(false);
        report["numerical"]["settling"] = json!({
            "max_steps":opts.max_settle_steps,"steps":steps,"duration_s":steps as f64 * opts.step,
            "gravity_steps":drape.steps,"gravity_duration_s":drape.steps as f64 * opts.step,
            "stop_reason":if complete { "quiet_window" } else { "step_limit" },
            "cap_exhausted":!complete && steps == opts.max_settle_steps,
        });
        if let Some(solver) = scene.map(|s| &s.solver)
            && let Some(contact) = &solver.contact
            && contact.params.eps_v < opts.contact.eps_v
        {
            let settling = &mut report["numerical"]["settling"];
            settling["friction_smoothing_speed_m_s"] = json!(contact.params.eps_v);
            settling["newton_correction_speed_tolerance_m_s"] = json!(solver.tol);
        }
    }
    if settled == Some(false) {
        // The fastest point over the steps that had to be quiet, not only the last step's: a step
        // whose Newton correction from the accepted state is already within tolerance ends exactly
        // at rest, so after a fast step the last speed alone can read 0 m/s.
        let window_speed = drape
            .samples
            .iter()
            .rev()
            .take(SETTLE_QUIET_STEPS)
            .map(|s| s.max_speed_m_s)
            .fold(drape.max_speed, max_or_nan);
        if fixed_budget_steps == 0 || !window_speed.is_finite() || window_speed > SETTLE_SPEED_M_S {
            let flag = format!(
                "not numerically settled (maximum speed over the last {SETTLE_QUIET_STEPS} steps {window_speed} m/s; need {SETTLE_QUIET_STEPS} consecutive steps <= {SETTLE_SPEED_M_S} m/s): rerun with more drape steps"
            );
            for key in ["flags", "gating"] {
                if let Some(flags) = report[key].as_array_mut() {
                    flags.push(json!(flag));
                }
            }
        }
    }
    if fixed_budget_steps > 0 {
        for key in ["flags", "gating"] {
            if let Some(flags) = report[key].as_array_mut()
                && !flags
                    .iter()
                    .any(|v| v.as_str() == Some(NEDO_FIXED_BUDGET_FLAG))
            {
                flags.push(json!(NEDO_FIXED_BUDGET_FLAG));
            }
        }
    }
    if body_thickness.is_some_and(|achieved| achieved < target_thickness) {
        for key in ["flags", "gating"] {
            if let Some(flags) = report[key].as_array_mut() {
                flags.push(json!("body thickness ramp did not reach its target"));
            }
        }
    }
}

/// The run fields of spec 04 §6.11 that a run knows (the CLI adds file hashes and timing).
fn add_contact_report(
    report: &mut Value,
    scene: &Scene,
    sew: &PhaseReport,
    drape: &PhaseReport,
    initial: Option<&crate::contact::ContactSample>,
) {
    let mut samples: Vec<_> = initial.into_iter().collect();
    let mut accepted_samples = 0;
    let mut subdivided = false;
    for sample in sew.samples.iter().chain(&drape.samples) {
        if let Some(partition) = &sample.time_subdivision {
            subdivided = true;
            accepted_samples += partition.accepted.len();
            samples.extend(partition.accepted.iter().filter_map(|s| s.contact.as_ref()));
        } else {
            accepted_samples += 1;
            samples.extend(sample.contact.iter());
        }
    }
    let minimum = |own: bool| {
        samples
            .iter()
            .filter_map(|s| {
                if own {
                    s.self_contact.as_ref()
                } else {
                    s.body.as_ref()
                }
            })
            .filter_map(|d| d.minimum_active_gap_m)
            .reduce(f64::min)
    };
    let reactions = scene
        .solver
        .contact
        .as_ref()
        .map(|c| match c.reaction_map(&scene.solver.x) {
            Ok(mut value) => {
                value["material_report_sha256"] = json!(ftx_core::receipt::sha256_hex(
                    &serde_json::to_vec(&report["material"]).expect("material report JSON")
                ));
                json!({"status":"available","result":value})
            }
            Err(e) => json!({"status":"refused","refusal":e}),
        });
    report["contact_diagnostics"] = json!({
        "basis":if subdivided {
            "initial and every accepted implicit substep endpoint; thickness-offset active-pair gaps, not an exact continuous-time minimum; no active pair means unavailable, not zero"
        } else {
            "initial and accepted phase endpoints only; thickness-offset active-pair gaps, not an exact continuous-time minimum; no active pair means unavailable, not zero"
        },
        "initial":initial,"accepted_samples":accepted_samples,
        "minimum_sampled_active_body_gap_m":minimum(false),
        "minimum_sampled_active_self_gap_m":minimum(true),
        "friction_basis":"counts describe the frozen lag state, not a measured sticking/sliding verdict",
        "final_reactions":reactions});
    if let Some(c) = scene.solver.contact.as_ref()
        && c.adaptive_barrier().is_some()
    {
        report["contact_diagnostics"]["final_body_kappa_n_m"] = json!(c.params.kappa);
        if let Some(sp) = c.self_contact_params() {
            report["contact_diagnostics"]["final_self_kappa_n_m"] = json!(sp.kappa);
        }
    }
}

fn band_window(initial: &[Vec3], frames: &[Vec<Vec3>], vertices: &[usize], step: f64) -> Value {
    if frames.is_empty() || vertices.is_empty() {
        return json!({"status":"not_simulated","basis":"no gravity observation window"});
    }
    let mean_z =
        |frame: &[Vec3]| vertices.iter().map(|&i| frame[i].z).sum::<f64>() / vertices.len() as f64;
    let start = mean_z(initial);
    let shifts: Vec<_> = frames.iter().map(|f| mean_z(f) - start).collect();
    json!({"status":"available","duration_s":frames.len() as f64*step,
        "samples":frames.len()+1,"signed_vertical_displacement_m":shifts.last(),
        "maximum_absolute_vertical_displacement_m":shifts.iter().map(|x| x.abs()).fold(0.,f64::max),
        "basis":"mean casing-vertex height relative to the static body over the declared gravity phase, including settling; sampled displacement, not contact-point slip, a stationary hold experiment, or physical fit"})
}

fn add_casing_windows(
    report: &mut Value,
    scene: &Scene,
    frames: &[Vec<Vec3>],
    initial: &[Vec3],
    phase: &PhaseReport,
    opts: &DrapeOptions,
) {
    let mut windows = Vec::new();
    for group in &scene.elastic_groups {
        // Fold frames use pattern mesh vertices, while elastic edges use welded solver vertices.
        let solver_vertices: std::collections::BTreeSet<_> = scene.elastic_rings
            [group.rings.clone()]
        .iter()
        .flat_map(|r| {
            scene.solver.model.elastics[r.clone()]
                .iter()
                .flat_map(|e| e.v)
        })
        .collect();
        let mut seen = std::collections::BTreeSet::new();
        let vertices: Vec<_> = scene
            .weld
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (solver_vertices.contains(&v) && seen.insert(v)).then_some(i))
            .collect();
        let hold = if opts.elastic_hold_steps == 0 {
            json!({"status":"not_requested"})
        } else {
            let offset = opts.drape_steps - opts.elastic_hold_steps;
            let anchor = if offset == 0 {
                initial
            } else {
                &frames[offset - 1]
            };
            let mut hold = band_window(anchor, &frames[offset..], &vertices, opts.step);
            hold["first_gravity_step"] = json!(offset + 1);
            hold["last_gravity_step"] = json!(opts.drape_steps);
            let samples = &phase.samples[offset..];
            hold["maximum_vertex_speed_m_s"] = json!(
                samples
                    .iter()
                    .map(|s| s.max_speed_m_s)
                    .fold(0.0, max_or_nan)
            );
            hold["quiet_at_1_mm_s"] = json!(
                samples
                    .iter()
                    .all(|s| s.solve.converged && s.max_speed_m_s <= 1e-3)
            );
            hold["basis"] = json!(
                "caller-declared last N accepted gravity steps on a static body; geometric mean-band displacement, not contact-point slip; quietness checks every cloth vertex and does not establish stress equilibrium, physical hold or fit"
            );
            hold
        };
        windows.push(json!({"instance":group.casing.instance,
            "window":band_window(initial,frames,&vertices,opts.step),"declared_hold":hold}));
    }
    report["elastic_hold_window"] = json!({"requested_steps":opts.elastic_hold_steps,
        "status":if opts.elastic_hold_steps == 0 {"not_requested"} else if windows.is_empty() {"unavailable_no_elastic_casings"} else {"available"}});
    report["elastic_observation_windows"] = json!(windows);
}

/// Record start-state repair receipts and advisory flags without clobbering an earlier repair when
/// both checkpoint backtracking and opposing-leg separation ran on the same start.
fn add_start_repair(
    report: &mut serde_json::Map<String, Value>,
    backtracked_from: Option<usize>,
    accepted_relax_iters: usize,
    leg_separation: Option<(usize, f64)>,
    lap_separation: Option<(usize, f64)>,
) {
    let backtrack_receipt = backtracked_from.map(|original| {
        json!({
            "basis": "earlier_contact_clear_relaxation",
            "rejected_relax_iters": original,
            "accepted_relax_iters": accepted_relax_iters,
        })
    });
    let leg_receipt = leg_separation.map(|(moved, max_mm)| {
        json!({
            "basis": "opposing_leg_placement",
            "moved_welded_vertices": moved,
            "maximum_displacement_mm": max_mm,
        })
    });
    let lap_receipt = lap_separation.map(|(moved, max_mm)| {
        json!({
            "basis": "lapped_torso_layer_separation",
            "moved_welded_vertices": moved,
            "maximum_displacement_mm": max_mm,
        })
    });
    match (backtrack_receipt, leg_receipt, lap_receipt) {
        (None, None, None) => {}
        (Some(receipt), None, None) | (None, Some(receipt), None) | (None, None, Some(receipt)) => {
            report.insert("start_repair".into(), receipt);
        }
        (Some(backtrack), Some(leg), None) => {
            let (Some(original), Some((moved, max_mm))) = (backtracked_from, leg_separation) else {
                unreachable!()
            };
            report.insert(
                "start_repair".into(),
                json!({
                    "basis": "earlier_contact_clear_relaxation_and_opposing_leg_placement",
                    "rejected_relax_iters": original,
                    "accepted_relax_iters": accepted_relax_iters,
                    "moved_welded_vertices": moved,
                    "maximum_displacement_mm": max_mm,
                    "steps": [backtrack, leg],
                }),
            );
        }
        (Some(backtrack), None, Some(lap)) => {
            let (Some(original), Some((moved, max_mm))) = (backtracked_from, lap_separation) else {
                unreachable!()
            };
            report.insert(
                "start_repair".into(),
                json!({
                    "basis": "earlier_contact_clear_relaxation_and_lapped_torso_layer_separation",
                    "rejected_relax_iters": original,
                    "accepted_relax_iters": accepted_relax_iters,
                    "moved_welded_vertices": moved,
                    "maximum_displacement_mm": max_mm,
                    "steps": [backtrack, lap],
                }),
            );
        }
        (backtrack, leg, lap) => {
            let steps: Vec<Value> = [backtrack, leg, lap].into_iter().flatten().collect();
            let (moved, max_mm) = [leg_separation, lap_separation]
                .into_iter()
                .flatten()
                .fold((0usize, 0.0_f64), |(m, d), (m2, d2)| (m + m2, d.max(d2)));
            let mut obj = serde_json::Map::new();
            obj.insert("basis".into(), json!("combined_start_repair"));
            if let Some(original) = backtracked_from {
                obj.insert("rejected_relax_iters".into(), json!(original));
                obj.insert("accepted_relax_iters".into(), json!(accepted_relax_iters));
            }
            obj.insert("moved_welded_vertices".into(), json!(moved));
            obj.insert("maximum_displacement_mm".into(), json!(max_mm));
            obj.insert("steps".into(), json!(steps));
            report.insert("start_repair".into(), Value::Object(obj));
        }
    }
    if backtracked_from.is_some() {
        report
            .get_mut("flags")
            .and_then(Value::as_array_mut)
            .expect("metrics flags exist")
            .push(json!(
                "start restored to an earlier contact-clear relaxation checkpoint"
            ));
    }
    if leg_separation.is_some() {
        report
            .get_mut("flags")
            .and_then(Value::as_array_mut)
            .expect("metrics flags exist")
            .push(json!(
                "opposing leg panels separated in the starting placement"
            ));
    }
    if lap_separation.is_some() {
        report
            .get_mut("flags")
            .and_then(Value::as_array_mut)
            .expect("metrics flags exist")
            .push(json!(
                "lapped torso panels separated into ordered layers in the starting placement"
            ));
    }
}

fn add_run_fields(
    report: &mut Value,
    scene: &Scene,
    fabric: &Fabric,
    opts: &DrapeOptions,
    input: &MetricsInput,
    casing_mu: &[f64],
) {
    let mesh = &scene.mesh;
    let area: f64 = mesh
        .faces
        .iter()
        .map(|f| {
            let (a, b, c) = (mesh.verts2d[f[0]], mesh.verts2d[f[1]], mesh.verts2d[f[2]]);
            0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs()
        })
        .sum::<f64>()
        * 1e-6;
    let w = &scene.start.gather_weights;
    let plain: Vec<(usize, usize)> = face_edges(&mesh.faces)
        .into_iter()
        .filter(|&(a, b)| w[a] >= 1.0 && w[b] >= 1.0)
        .collect();
    let init: Vec<f64> = edge_strain(input.start, &mesh.verts2d, &plain)
        .into_iter()
        .map(|e| e.abs() * 100.0)
        .collect();
    let style = input.pattern.raw()["style"].as_str().unwrap_or("");
    let family = |id: &str| id.rsplit_once('_').map_or(id, |(a, _)| a).to_string();
    let mut names: Vec<String> = mesh.seams.iter().map(|s| family(&s.id)).collect();
    names.sort();
    names.dedup();
    let legend: serde_json::Map<String, Value> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let c = SEAM_COLORS[i % SEAM_COLORS.len()];
            (n.clone(), json!(c.map(|v| round(v, 2))))
        })
        .collect();
    let o = report
        .as_object_mut()
        .expect("the metrics report is an object");
    o.insert("vertices".into(), json!(mesh.verts2d.len()));
    o.insert("faces".into(), json!(mesh.faces.len()));
    o.insert("sewing_pairs".into(), json!(mesh.pairs.len()));
    if mesh.closure_pairs > 0 {
        o.insert("closure_pairs".into(), json!(mesh.closure_pairs));
    }
    o.insert("area_m2".into(), json!(round(area, 4)));
    o.insert(
        "fabric".into(),
        json!({
            "areal_kg_m2": fabric.areal_kg_m2,
            "tensile_N_m": fabric.tensile_n_m,
            "bending_Nm": fabric.bending_nm,
        }),
    );
    o.insert(
        "initial_strain_pct".into(),
        json!({
            "p95": if init.is_empty() { 0.0 } else { round(percentile(&init, 95.0), 1) },
            "max": round(init.iter().copied().fold(0.0, f64::max), 1),
        }),
    );
    o.insert("presew".into(), json!(true));
    o.insert("arm_deg".into(), json!(input.arm_deg));
    if let Some(arms) = input.arm_pose {
        o.insert("arm_pose".into(), json!(arms));
    }
    o.insert(
        "gather_zone_vertices".into(),
        json!(w.iter().filter(|&&v| v < 1.0).count()),
    );
    // The reference's cloth resists compression as stiffly as tension (factor 1). A softer factor is a
    // different cloth model, in which cloth shorter than its pattern stands for folds finer than the
    // mesh, so a report made with one names it. Reports at the reference's factor are unchanged.
    if opts.compression < 1.0 {
        o.insert("compression_factor".into(), json!(opts.compression));
    }
    // A seam's declared band of pleats is likewise an authored model of folds the mesh does not resolve.
    let bands: Vec<Value> = mesh
        .seams
        .iter()
        .filter_map(|s| {
            s.gather_relief.map(|band| {
                json!({"seam": s.id, "relief_mm": band.relief_mm, "compression": band.compression})
            })
        })
        .collect();
    if !bands.is_empty() {
        o.insert("gather_relief".into(), json!(bands));
    }
    o.insert("relax_iters".into(), json!(scene.start.relax_iterations));
    add_start_repair(
        o,
        scene.start_backtracked_from,
        scene.start.relax_iterations,
        scene.start_leg_separation,
        scene.start_lap_separation,
    );
    if let Some((moved, max_mm)) = scene.start_local_repair {
        o.insert(
            "start_local_repair".into(),
            json!({
                "basis": "local_fold_and_display_clearance",
                "welded_vertices_moved": moved,
                "maximum_displacement_mm": max_mm,
            }),
        );
        o.get_mut("flags")
            .and_then(Value::as_array_mut)
            .expect("metrics flags exist")
            .push(json!(
                "local folds, layers too close or display clearance required a repaired starting placement"
            ));
    }
    if let Some(separation_m) = scene.start_repulsion_repair {
        o.insert(
            "start_repulsion_repair".into(),
            json!({
                "basis": "layers_held_apart_during_relaxation",
                "minimum_separation_mm": separation_m / MM,
            }),
        );
        o.get_mut("flags")
            .and_then(Value::as_array_mut)
            .expect("metrics flags exist")
            .push(json!(
                "crossing layers required a starting placement relaxed with the layers held apart"
            ));
    }
    if let Some((moves, max_mm)) = scene.start_layer_separation {
        // Only a layered outfit request reaches this repair; it is recorded beside any other start repair.
        o.insert(
            "start_layer_repair".into(),
            json!({
                "basis": "declared_outfit_layer_separation",
                "welded_vertex_moves": moves,
                "maximum_displacement_mm": max_mm,
            }),
        );
        o.get_mut("flags")
            .and_then(Value::as_array_mut)
            .expect("metrics flags exist")
            .push(json!(
                "outfit garments separated into their declared layers in the starting placement"
            ));
    }
    o.insert(
        "frames".into(),
        json!({"sew": opts.sew_steps, "drape": opts.drape_steps}),
    );
    o.insert(
        "animation".into(),
        json!({
            "pc2": "fold.pc2",
            "frames": FOLD_FRAMES + ZIP_FRAMES + opts.sew_steps + opts.drape_steps,
            "fold_frames": FOLD_FRAMES,
            "seam_legend": legend,
        }),
    );
    if opts.self_contact.is_some() {
        o["animation"]["first_physical_frame"] = json!(FOLD_FRAMES + ZIP_FRAMES - 1);
    }
    // FrankenTextiles: no collider inset; the cloth's mid-surface keeps this offset from the body.
    o.insert(
        "cloth_offset_mm".into(),
        json!(round(opts.contact.thickness * 1000.0, 2)),
    );
    o.insert("style".into(), json!(style));
    o.insert(
        "self_contact".into(),
        self_contact_report(scene.solver.contact.as_ref(), &scene.solver.x),
    );
    let elastics = &scene.solver.model.elastics;
    let mut casing_reports = Vec::new();
    let explicit = input.pattern.raw()["meta"]["solved"]
        .get("elastic_casings")
        .is_some();
    for (group, &mu) in scene.elastic_groups.iter().zip(casing_mu) {
        // FrankenTextiles: the casing's elastic at the end (the reference has none). Its rings (fold and
        // seam line) pull in parallel: the elastic's tension is their sum and it lies between them.
        let x = &scene.solver.x;
        let rings: Vec<(f64, f64, f64)> = scene.elastic_rings[group.rings.clone()]
            .iter()
            .map(|r| {
                let seg = &elastics[r.clone()];
                let rest: f64 = seg.iter().map(|e| e.rest).sum();
                let now: f64 = seg.iter().map(|e| (x[e.v[1]] - x[e.v[0]]).norm()).sum();
                let tension = seg.iter().map(|e| e.tension(x)).sum::<f64>() / seg.len() as f64;
                (rest, now, tension)
            })
            .collect();
        let n = rings.len() as f64;
        let relaxed = rings[0].0;
        let length = rings.iter().map(|r| r.1).sum::<f64>() / n;
        let tension: f64 = rings.iter().map(|r| r.2).sum();
        let stretch = (length / relaxed - 1.0) * 100.0;
        // KAT 4's ideal-ring estimate, compared with the declared source mass, not all mass on
        // shared seam degrees of freedom. This does not solve actual inter-panel load transfer.
        let grip = 2.0 * std::f64::consts::PI * mu * tension;
        let weight = group.loaded_mass_kg * GRAVITY;
        let mut row = json!({
            "relaxed_mm": round(relaxed * 1000.0, 1),
            "length_mm": round(length * 1000.0, 1),
            "rings_mm": rings.iter().map(|r| round(r.1 * 1000.0, 1)).collect::<Vec<_>>(),
            "stretch_pct": round(stretch, 1),
            "tension_n": round(tension, 3),
            "grip_n": round(grip, 3),
            "weight_n": round(weight, 3),
            "holds": grip >= weight,
            "ea_n": elastics[scene.elastic_rings[group.rings.start].start].ea * n,
        });
        if let Some(band) = &group.casing.material {
            row["band_material"] = json!(band);
            row["ea_basis"] = json!(
                "source-qualified finished band; split across casing rings, not multiplied by ring count"
            );
        }
        if explicit {
            row["instance"] = json!(group.casing.instance);
            row["load_instances"] = json!(group.casing.load_instances);
            row["load_mass"] = json!({
                "cloth_kg":group.loaded_cloth_mass_kg,
                "attached_kg":group.loaded_attached_mass_kg,
                "inertial_kg":group.loaded_mass_kg,
                "basis":"retained source-triangle nodal shares and source-target accessory allocations; no borrowing across seam welds"
            });
            row["friction_mu"] = json!(mu);
            row["grip_basis"] = json!(
                "independent ideal ring estimate using this casing/body friction and declared garment's simulated inertia; not integrated contact traction or combined support capacity"
            );
            casing_reports.push(row);
        } else {
            o.insert("elastic".into(), row);
        }
        if grip < weight {
            // advisory, as the flat `elastic_hold` row already judges the elastic
            if let Some(flags) = o.get_mut("flags").and_then(Value::as_array_mut) {
                let message = format!(
                    "the elastic does not grip: {} % against its relaxed length on the body, its friction \
                     holds {} N of the garment's {} N, so the waistband rests on the body instead (shorten \
                     the elastic)",
                    ftx_core::py::fixed(stretch, 1),
                    ftx_core::py::fixed(grip, 2),
                    ftx_core::py::fixed(weight, 2)
                );
                flags.push(json!(if explicit {
                    format!("{}: {message}", group.casing.instance)
                } else {
                    message
                }));
            }
        } else if group.casing.material.is_none()
            && let Some(advice) =
                firmer_elastic_advice(&o["gating"], &group.casing.instance, group.casing.ea)
            && let Some(flags) = o.get_mut("flags").and_then(Value::as_array_mut)
        {
            flags.push(json!(advice));
        }
    }
    if explicit && !casing_reports.is_empty() {
        o.insert("elastics".into(), json!(casing_reports));
    }
}

/// Names the assumed elastic when its waistband slid although the ideal-ring estimate says it grips: that
/// estimate counts both rings as pressing on the body, and the gate's own text only suspects the cut. With
/// the default 15 N the trousers of synthetic wearers of 1400 and 1650 mm slid 29 and 40 mm; with 45 N
/// both held.
fn firmer_elastic_advice(gating: &Value, instance: &str, ea: f64) -> Option<String> {
    let slid = format!("{instance} slid ");
    gating
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .any(|flag| flag.starts_with(&slid))
        .then(|| {
            format!(
                "{instance}: its elastic is assumed, not measured ({} N of stiffness; the default is a soft \
                 band chosen for a small child): before changing the cut, drape again with the firmer \
                 elastic you will sew in (--elastic-ea, or Elastic stiffness in the browser) or a shorter one",
                ftx_core::py::repr_f64(ea)
            )
        })
}

/// Tallest collision body (m) on which the drafted trousers' default elastic is trusted without a word: it held on
/// every synthetic wearer up to 1280 mm. Above, it slid 29 mm at 1400 mm and 26 and 40 mm at 1650 mm, and held at
/// 1780 mm (18 mm mesh); 45 N held on all four wearers tried.
const SOFT_ELASTIC_TRIED_M: f64 = 1.30;

/// Names an assumed soft elastic before a tall wearer's drape is solved, not only after its waistband slid
/// ([`firmer_elastic_advice`]). It rests on the synthetic wearers' drapes alone: the report's grip estimate says
/// "holds" on the ones that slid. `None` for a measured band, a firmer elastic, or a body no taller than those
/// it held on (a seated one included).
fn soft_elastic_hint(elastics: &[crate::scene::ElasticCasing], surface: &[Vec3]) -> Option<String> {
    let casing = elastics
        .iter()
        .find(|c| c.material.is_none() && c.ea <= crate::scene::ELASTIC_EA)?;
    let (low, high) = surface
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), p| {
            (low.min(p.z), high.max(p.z))
        });
    let tall = high - low;
    (tall > SOFT_ELASTIC_TRIED_M).then(|| {
        format!(
            "{}: an elastic of {} N is a soft band for a small child and may let this garment slide. On drafted \
             trousers the default 15 N held on test bodies up to 1.28 m tall, but slid 26 to 40 mm on two of three \
             taller ones; this body is {} m. 45 N held on every taller one: set --elastic-ea 45 (Elastic stiffness \
             in the browser), or the elastic you will sew in",
            casing.instance,
            ftx_core::py::repr_f64(casing.ea),
            ftx_core::py::fixed(tall, 2)
        )
    })
}

fn self_contact_report(contact: Option<&Contact>, x: &[Vec3]) -> Value {
    let mut report = match contact.and_then(|c| c.self_contact_params().map(|p| (c, p))) {
        Some((c, p)) => json!({
            "enabled": true,
            "audit": "passed",
            "scope": "welded solver mesh, sewing and draping states (not the fold-up animation)",
            "thickness_mm": p.thickness * 1000.0,
            "friction_mu": p.mu,
            "activation_mm": p.dhat * 1000.0,
            "nearby_min_final_gap_mm": c.min_self_gap(x, p.dhat).map(|g| g * 1000.0),
            "gap_query_range_mm": p.dhat * 1000.0,
            "start_creases": c.start_creases().0,
            "start_crease_min_offset_mm": c.start_creases().1.map(|o| o * 1000.0),
        }),
        None => json!({"enabled": false, "audit": "not_simulated"}),
    };
    if contact.is_some_and(Contact::has_surface_materials) && report["enabled"] == true {
        report["coefficient_basis"] = json!(
            "thickness/friction fields are broad-phase upper envelopes; per-pair coefficients come from source-bound material interfaces"
        );
    }
    report
}

/// The fold-up viewer page of a run (`template` is `assets/fold_viewer_template.html`).
///
/// # Errors
/// When the template has no data placeholder.
pub fn viewer(
    run: &DrapeRun,
    pattern: &Pattern,
    body: &DrapeBody,
    template: &str,
) -> Result<String, String> {
    let raw = pattern.raw();
    let style = raw["style"].as_str().unwrap_or("");
    let title = raw["meta"]["title"].as_str().unwrap_or(style);
    let mut payload = viewer_payload(
        &run.scene.mesh,
        &run.fold,
        &ViewerExtras {
            contact_replay: run.report["self_contact"]["enabled"].as_bool() == Some(true),
            title: if title.is_empty() { "fold-up" } else { title },
            style,
            body: body.display,
            gating: run.gating(),
            advisory: run.advisory(),
            settled: run.report["settled"].as_bool().unwrap_or(false),
            arm_deg: run.report["arm_deg"].as_f64().unwrap_or(body.arm_deg),
        },
        150,
    );
    if let Some(board) = run.fold.frames.first()
        && let Some(panels) = crate::animation::viewer_panels(
            pattern,
            &crate::animation::pattern_mesh_map(&run.scene.mesh),
            board,
        )
    {
        payload["panels"] = panels;
    }
    // The legacy window means can be stationary even while individual vertices move.
    payload["report"]["numerically_settled"] = json!(run.report["numerical"]["settled"].as_bool());
    if let Some(arms) = body.arm_pose {
        payload["report"]["arm_pose"] = json!(arms);
    }
    viewer_html(template, &payload)
}

#[cfg(test)]
mod self_contact_tests {
    use super::*;
    use crate::cloth::SolveReport;
    use crate::contact::Body;
    use crate::scene::PhaseStep;

    fn scope_pattern() -> Value {
        json!({
            "schema":"fabric-pattern/1", "units":"mm",
            "pieces":[{
                "id":"panel", "cut":{"qty":1},
                "vertices":{"a":[0,0],"b":[100,0],"c":[100,200],"d":[0,200]},
                "edges":[
                    {"id":"bottom","from":"a","to":"b"},
                    {"id":"right","from":"b","to":"c"},
                    {"id":"top","from":"c","to":"d"},
                    {"id":"left","from":"d","to":"a"}
                ],
                "placement":{"part":"arm","y0_landmark":"anchor","y0":7}
            }],
            "seams":[]
        })
    }

    struct LevelFrames;
    impl PartFrames for LevelFrames {
        fn frame(&self, _: &str) -> Option<crate::start::PartFrame> {
            panic!("scope and level checks do not place geometry")
        }
        fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
            match (part, name) {
                ("arm_R" | "leg_R", "anchor") => Some(10.0),
                ("arm_R" | "leg_R", "cuff") => Some(30.0),
                ("arm_L" | "leg_L", "anchor") => Some(100.0),
                ("arm_L" | "leg_L", "cuff") => Some(220.0),
                _ => None,
            }
        }
        fn section_radius(&self, _: &str, _: f64) -> f64 {
            panic!("scope and level checks do not sample the body")
        }
    }

    #[test]
    fn metric_levels_follow_explicit_physical_limb_side() {
        let mut raw = scope_pattern();
        assert_eq!(
            metric_level_y(&Pattern::new(raw.clone()), &LevelFrames, "panel", "cuff"),
            Some(27.0)
        );
        for part in ["arm", "leg"] {
            for (side, expected) in [("R", 27.0), ("L", 127.0)] {
                raw["pieces"][0]["placement"]["part"] = json!(part);
                raw["pieces"][0]["placement"]["side"] = json!(side);
                let pattern = Pattern::new(raw.clone());
                assert!(pattern.structure_errors().is_empty());
                assert_eq!(
                    metric_level_y(&pattern, &LevelFrames, "panel", "cuff"),
                    Some(expected)
                );
                assert_eq!(
                    metric_level_y(&pattern, &LevelFrames, "panel", "unknown"),
                    None
                );
            }
        }
    }

    #[test]
    fn production_drape_refuses_missing_panels_before_body_or_solver_work() {
        let mut raw = scope_pattern();
        let mut missing = raw["pieces"][0].clone();
        missing["id"] = json!("unplaced");
        missing["placement"] = Value::Null;
        raw["pieces"].as_array_mut().unwrap().push(missing);
        raw["seams"] = json!([{"id":"attachment","a":"panel/right","b":"unplaced/left"}]);
        let pattern = Pattern::new(raw);
        let body = DrapeBody {
            frames: &LevelFrames,
            collision: (&[], &[]),
            display: (&[], &[]),
            arm_deg: 0.0,
            arm_pose: None,
        };
        let refusal = drape(
            &pattern,
            &json!({}),
            &body,
            &DrapeOptions::default(),
            |_| panic!("incomplete garments must refuse before progress"),
        )
        .err()
        .expect("incomplete garment must refuse");
        assert_eq!(refusal.code, RefusalCode::InvalidDocument);
        assert!(refusal.message.contains("unplaced"));
        assert!(refusal.message.contains("attachment"));
    }

    #[test]
    fn only_an_elastic_whose_own_band_slid_is_named_as_too_soft() {
        let slid = json!([
            "waistband slid 40 mm down after gravity: nothing is holding it up (too big at the shoulders/waist?)"
        ]);
        let advice = firmer_elastic_advice(&slid, "waistband", 15.0).unwrap();
        assert!(advice.starts_with("waistband: its elastic is assumed, not measured (15.0 N"));
        assert!(advice.contains("(--elastic-ea, or Elastic stiffness in the browser)"));
        assert_eq!(firmer_elastic_advice(&slid, "waist", 15.0), None);
        assert_eq!(firmer_elastic_advice(&json!([]), "waistband", 15.0), None);
    }

    #[test]
    fn a_soft_elastic_is_named_before_the_drape_only_on_a_body_taller_than_it_held_on() {
        let casing = |ea| crate::scene::ElasticCasing {
            instance: "waistband".into(),
            length: 0.7,
            ea,
            material: None,
            load_instances: vec!["waistband".into()],
        };
        // Bodies need not stand on z = 0.
        let body = |tall: f64| [Vec3::new(0.0, 0.0, -0.8), Vec3::new(0.1, 0.0, tall - 0.8)];
        let default = [casing(crate::scene::ELASTIC_EA)];
        let hint = soft_elastic_hint(&default, &body(1.65)).unwrap();
        assert!(hint.starts_with("waistband: an elastic of 15.0 N is a soft band"));
        assert!(hint.contains("this body is 1.65 m") && hint.contains("--elastic-ea 45"));
        assert_eq!(soft_elastic_hint(&default, &body(1.28)), None);
        assert_eq!(soft_elastic_hint(&[casing(45.0)], &body(1.65)), None);
        assert_eq!(soft_elastic_hint(&[], &body(1.65)), None);
    }

    #[test]
    fn declared_subset_is_visible_without_erasing_existing_gates() {
        let mut raw = scope_pattern();
        let mut excluded = raw["pieces"][0].clone();
        excluded["id"] = json!("lining");
        excluded["sim"] = json!(false);
        raw["pieces"].as_array_mut().unwrap().push(excluded);
        raw["seams"] = json!([{"id":"lining_join","a":"panel/right","b":"lining/left"}]);
        let scope = simulation_scope(&Pattern::new(raw)).unwrap();
        let mut report = json!({"flags":["existing gate"],"gating":["existing gate"]});
        add_simulation_scope(&mut report, scope.clone());
        assert_eq!(report["simulation_scope"], scope);
        assert_eq!(report["flags"].as_array().unwrap().len(), 2);
        assert_eq!(report["gating"], json!(["existing gate"]));
        assert!(
            report["flags"][1]
                .as_str()
                .unwrap()
                .contains("1 instance(s) and 1 seam(s)")
        );
        let scope = simulation_scope(&Pattern::new(scope_pattern())).unwrap();
        let mut complete = json!({"flags":[],"gating":[]});
        add_simulation_scope(&mut complete, scope);
        assert_eq!(complete["simulation_scope"]["basis"], "complete_pattern");
        assert_eq!(complete["flags"], json!([]));
    }

    #[test]
    fn casing_window_retains_duration_signed_drift_and_sampled_peak() {
        let frame = |z| vec![Vec3::new(0., 0., z), Vec3::new(1., 0., z)];
        for (heights, end, peak) in [
            ([0., 0.00001, 0.], 0., 0.00001),
            ([0., -0.002, -0.01], -0.01, 0.01),
        ] {
            let frames: Vec<_> = heights.into_iter().map(frame).collect();
            let result = band_window(&frames[0], &frames[1..], &[0, 1], 0.01);
            assert_eq!(result["duration_s"], 0.02);
            assert_eq!(result["signed_vertical_displacement_m"], end);
            assert_eq!(result["maximum_absolute_vertical_displacement_m"], peak);
        }
        assert_eq!(
            band_window(&frame(0.), &[], &[0, 1], 0.01)["status"],
            "not_simulated"
        );
    }

    #[test]
    fn numerical_settledness_rejects_motion_hidden_by_window_means() {
        let options = DrapeOptions::default();
        let frames = [0.0_f64, 0.001, 0.0, 0.001, 0.0, 0.001, 0.0];
        assert_eq!(
            frames[..2].iter().sum::<f64>(),
            frames[4..6].iter().sum::<f64>()
        );
        let mut phase = PhaseReport::default();
        for pair in frames.windows(2) {
            let speed = (pair[1] - pair[0]).abs() / options.step;
            phase.samples.push(PhaseStep {
                solve: SolveReport {
                    converged: true,
                    ..SolveReport::default()
                },
                max_speed_m_s: speed,
                contact: None,
                time_subdivision: None,
            });
            phase.steps += 1;
            phase.max_speed = speed;
        }
        let mut report = json!({"settled":true,"flags":[],"gating":[]});
        add_numerical_report(
            &mut report,
            None,
            &PhaseReport::default(),
            &phase,
            &options,
            None,
            0.0,
        );
        assert_eq!(report["settled"], true, "reference metric is preserved");
        assert_eq!(report["numerical"]["settled"], false);
        assert_eq!(report["numerical"]["consecutive_quiet_steps"], 0);
        assert_eq!(report["gating"].as_array().unwrap().len(), 1);
        assert_eq!(report["flags"], report["gating"]);
        assert_eq!(
            report["numerical"]["drape"]["samples"]
                .as_array()
                .unwrap()
                .len(),
            6
        );

        for _ in 0..3 {
            phase.samples.push(PhaseStep {
                solve: SolveReport {
                    converged: true,
                    ..SolveReport::default()
                },
                max_speed_m_s: 0.0,
                contact: None,
                time_subdivision: None,
            });
            phase.steps += 1;
        }
        phase.max_speed = 0.0;
        let mut quiet = json!({"settled":true,"flags":[],"gating":[]});
        add_numerical_report(
            &mut quiet,
            None,
            &PhaseReport::default(),
            &phase,
            &options,
            None,
            0.0,
        );
        assert_eq!(quiet["numerical"]["settled"], true);
        assert_eq!(quiet["numerical"]["consecutive_quiet_steps"], 3);
        assert_eq!(quiet["gating"], json!([]));

        for (achieved, incomplete) in [
            (Some(0.0007366308626266741), true),
            (Some(options.contact.thickness), false),
            (Some(2e-3), false),
            (None, false),
        ] {
            let mut offset = json!({"settled":true,"flags":[],"gating":[]});
            add_numerical_report(
                &mut offset,
                None,
                &PhaseReport::default(),
                &phase,
                &options,
                achieved,
                options.contact.thickness,
            );
            assert_eq!(offset["numerical"]["settled"], true);
            assert_eq!(
                offset["gating"].as_array().unwrap().len(),
                usize::from(incomplete)
            );
            assert_eq!(offset["flags"], offset["gating"]);
        }
    }

    #[test]
    fn unsettled_flag_quotes_the_fastest_step_of_the_quiet_window_not_the_last() {
        // A creeping step, a fast one, then a step that ends exactly at rest (its Newton correction
        // from the accepted state was within tolerance): the last speed alone would read 0 m/s.
        let mut phase = PhaseReport::default();
        for speed in [0.0011, 0.0038, 0.0] {
            phase.samples.push(PhaseStep {
                solve: SolveReport {
                    converged: true,
                    ..SolveReport::default()
                },
                max_speed_m_s: speed,
                contact: None,
                time_subdivision: None,
            });
            phase.steps += 1;
            phase.max_speed = speed;
        }
        let mut report = json!({"settled":true,"flags":[],"gating":[]});
        add_numerical_report(
            &mut report,
            None,
            &PhaseReport::default(),
            &phase,
            &DrapeOptions::default(),
            None,
            0.0,
        );
        assert_eq!(report["numerical"]["settled"], false);
        assert_eq!(report["numerical"]["consecutive_quiet_steps"], 1);
        assert_eq!(
            report["gating"],
            json!([
                "not numerically settled (maximum speed over the last 3 steps 0.0038 m/s; need 3 consecutive steps <= 0.001 m/s): rerun with more drape steps"
            ])
        );
        assert_eq!(report["flags"], report["gating"]);
    }

    #[test]
    fn sewing_only_qualification_does_not_claim_gravity_settling() {
        let mut report = json!({"settled":true,"flags":[],"gating":[]});
        add_numerical_report(
            &mut report,
            None,
            &PhaseReport::default(),
            &PhaseReport::default(),
            &DrapeOptions::default(),
            None,
            0.0,
        );
        assert_eq!(report["numerical"]["gravity_simulated"], false);
        assert!(report["numerical"]["settled"].is_null());
        assert_eq!(report["gating"], json!([]));
    }

    #[test]
    fn options_validate_before_geometry_work() {
        let default = DrapeOptions::default();
        default.validate().unwrap();
        assert!(default.self_contact.is_none());
        for opts in [
            DrapeOptions {
                spacing: f64::NAN,
                ..default
            },
            DrapeOptions {
                step: 0.0,
                ..default
            },
            DrapeOptions {
                compression: 1.1,
                ..default
            },
            DrapeOptions {
                sew_steps: 0,
                drape_steps: 0,
                ..default
            },
            DrapeOptions {
                sew_steps: usize::MAX,
                ..default
            },
            DrapeOptions {
                max_settle_steps: 257,
                ..default
            },
            DrapeOptions {
                time_subdivision: Some(SubdivisionOptions {
                    max_halvings: 17,
                    max_trials: 128,
                }),
                ..default
            },
            DrapeOptions {
                time_subdivision: Some(SubdivisionOptions {
                    max_halvings: 4,
                    max_trials: 47,
                }),
                ..default
            },
            DrapeOptions {
                time_subdivision: Some(SubdivisionOptions::default()),
                step: f64::MIN_POSITIVE,
                ..default
            },
            DrapeOptions {
                step: f64::MAX,
                max_settle_steps: 1,
                ..default
            },
            DrapeOptions {
                self_contact: Some(ContactParams {
                    mu: -0.1,
                    ..default.contact
                }),
                ..default
            },
            DrapeOptions {
                adaptive_barrier: Some(AdaptiveBarrierPolicy {
                    target_gap_fraction: 1.0,
                    ..AdaptiveBarrierPolicy::default()
                }),
                ..default
            },
            DrapeOptions {
                stick_slip: Some(StickSlipFriction {
                    mu_s: 0.2,
                    mu_k: 0.4,
                    transition_v_m_s: 0.02,
                }),
                ..default
            },
            DrapeOptions {
                self_stick_slip: Some(StickSlipFriction {
                    mu_s: 0.5,
                    mu_k: 0.3,
                    transition_v_m_s: 0.02,
                }),
                ..default
            },
        ] {
            assert!(opts.validate().is_err(), "{opts:?}");
        }
        for policy in [
            StaticEquilibriumOptions {
                correction_tolerance_m: f64::NAN,
                ..Default::default()
            },
            StaticEquilibriumOptions {
                correction_tolerance_m: 0.0,
                ..Default::default()
            },
            StaticEquilibriumOptions {
                max_newton_iterations: 0,
                ..Default::default()
            },
            StaticEquilibriumOptions {
                max_newton_iterations: 1001,
                ..Default::default()
            },
        ] {
            assert!(
                DrapeOptions {
                    static_equilibrium: Some(policy),
                    ..default
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn report_distinguishes_unchecked_from_enabled_self_contact() {
        assert_eq!(
            self_contact_report(None, &[]),
            json!({"enabled": false, "audit": "not_simulated"})
        );
        let x = vec![
            Vec3::ZERO,
            Vec3::new(0.02, 0.0, 0.0),
            Vec3::new(0.0, 0.02, 0.0),
        ];
        let p = DrapeOptions::default().contact;
        let c = Contact::new(Body::empty(), p, vec![[0, 1, 2]], |a, b| {
            (x[a] - x[b]).norm()
        });
        assert_eq!(self_contact_report(Some(&c), &x)["audit"], "not_simulated");
        let c = c.with_self_contact(&x, p).unwrap();
        let report = self_contact_report(Some(&c), &x);
        assert_eq!(report["enabled"], true);
        assert_eq!(report["audit"], "passed");
        assert_eq!(report["thickness_mm"], 1.5);
        assert!(report["nearby_min_final_gap_mm"].is_null());
    }

    #[test]
    fn drape_options_wire_newton_strategy_and_generalized_alpha_end_to_end() {
        let mut opts = DrapeOptions::default();
        assert!(opts.validate().is_ok());

        // Invalid solver strategy and integrator parameters refuse up front.
        opts.newton_strategy = NewtonStrategy::AdaptiveIlu {
            pcg_iters: 0,
            max_shifts: 4,
        };
        assert!(opts.validate().is_err());
        opts.newton_strategy = NewtonStrategy::TrustRegionSteihaug {
            initial_radius: 0.5,
            max_radius: 0.1,
            min_radius: 1e-12,
            cg_iters: 0,
        };
        assert!(opts.validate().is_err());
        opts.newton_strategy = NewtonStrategy::ProjectedNewton;
        opts.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 1.2 };
        assert!(opts.validate().is_err());

        // Valid opt-in configurations pass validation cleanly.
        opts.newton_strategy = NewtonStrategy::adaptive_ilu_default();
        opts.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.8 };
        assert!(opts.validate().is_ok());
        opts.newton_strategy = NewtonStrategy::trust_region_default();
        assert!(opts.validate().is_ok());
    }

    fn sewn_band(check: impl FnOnce(Pattern, DrapeBody<'_>)) {
        struct Form;
        impl PartFrames for Form {
            fn frame(&self, _: &str) -> Option<crate::start::PartFrame> {
                Some(crate::start::PartFrame {
                    origin: Vec3::ZERO,
                    up: Vec3::new(0., 0., 1.),
                    front: Vec3::new(0., -1., 0.),
                    lat: Vec3::new(1., 0., 0.),
                })
            }
            fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
                Some(10.0)
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                30.0
            }
        }
        let mut verts = Vec::new();
        for z in [-0.04, 0.08] {
            for i in 0..16 {
                let (s, c) = ftx_core::det::sin_cos(i as f64 * std::f64::consts::TAU / 16.0);
                verts.push(Vec3::new(0.03 * c, 0.03 * s, z));
            }
        }
        let mut tris = Vec::new();
        for i in 0..16 {
            let j = (i + 1) % 16;
            tris.extend([[i, j, j + 16], [i, j + 16, i + 16]]);
        }
        let form = Form;
        let body = DrapeBody {
            frames: &form,
            collision: (&verts, &tris),
            display: (&verts, &tris),
            arm_deg: 35.0,
            arm_pose: None,
        };
        let w = (0.98 * 0.06 * std::f64::consts::PI * 1000.0).round();
        let pat = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [{
                "id": "band",
                "cut": {"qty": 1},
                "vertices": {"a": [0, 0], "b": [w, 0], "c": [w, 20], "d": [0, 20]},
                "edges": [
                    {"id": "bottom", "from": "a", "to": "b"},
                    {"id": "right", "from": "b", "to": "c"},
                    {"id": "top", "from": "c", "to": "d"},
                    {"id": "left", "from": "d", "to": "a"}
                ],
                "notches": [],
                "grain": [[0, 0], [0, 20]],
                "placement": {"part": "torso", "radius_mm": 35, "x0": w / 2.0}
            }],
            "seams": [{"id": "join", "a": "band/right", "b": "band/left"}]
        }));

        check(pat, body);
    }

    #[test]
    fn resumed_contact_respects_both_adaptive_stiffness_limits() {
        sewn_band(|pat, body| {
            let policy = AdaptiveBarrierPolicy {
                kappa_min: 10.,
                kappa_max: 200.,
                ..AdaptiveBarrierPolicy::default()
            };
            let opts = DrapeOptions {
                self_contact: Some(DrapeOptions::default().contact),
                adaptive_barrier: Some(policy),
                ..DrapeOptions::default()
            };
            let (mut scene, _) = restart_scene(&pat, &body, &opts).unwrap();
            let mut state = DrapeState::checkpoint(&mut scene);
            let mut continued = resume(&pat, &body, &opts, &state).unwrap();
            scene.solver.step(0.001).unwrap();
            continued.solver.step(0.001).unwrap();
            assert_eq!(
                DrapeState::checkpoint(&mut scene),
                DrapeState::checkpoint(&mut continued)
            );
            for (a, b) in [(10., 200.), (200., 10.)] {
                let contact = state.contact.as_mut().unwrap();
                contact.kappa = a;
                contact.self_kappa = Some(b);
                let mut restored = resume(&pat, &body, &opts, &state).unwrap();
                assert_eq!(DrapeState::checkpoint(&mut restored), state);
            }
            for (a, b) in [(9., 100.), (201., 100.), (100., 9.), (100., 201.)] {
                let contact = state.contact.as_mut().unwrap();
                contact.kappa = a;
                contact.self_kappa = Some(b);
                let err = resume(&pat, &body, &opts, &state).err().unwrap();
                assert_eq!(err.code, RefusalCode::InvalidDocument);
                assert!(err.message.contains("adaptive range"));
            }
        });
    }

    #[test]
    fn refined_cache_restart_rebuilds_mass_and_preserves_the_standing_surface() {
        sewn_band(|pat, body| {
            let opts = DrapeOptions {
                spacing: 7.,
                sew_steps: 4,
                drape_steps: 6,
                step: 0.001,
                ..DrapeOptions::default()
            };
            let run = drape(&pat, &json!({}), &body, &opts, |_| {}).unwrap();
            let mesh = &run.scene.mesh;
            let map = crate::animation::mesh_map(mesh, &run.fold);
            let bytes = crate::animation::pc2(&run.fold.frames);
            let cache = crate::point_cache::PointCache::read(&bytes).unwrap();
            let centre = (0..mesh.owner.len())
                .find(|i| !mesh.index.values().any(|edge| edge.contains(i)))
                .unwrap();
            let (coarse, fine, patch) =
                restart_refined_from_cache(&pat, &body, &opts, &cache, &map, centre, 2).unwrap();
            assert_eq!(coarse.mesh.faces, mesh.faces);
            let (initial, _) = restart_scene(&pat, &body, &opts).unwrap();
            assert_eq!(
                fine.start.relaxed,
                patch.transfer(&initial.positions()).unwrap()
            );
            assert_ne!(fine.start.relaxed, fine.positions());
            assert_eq!(
                patch.transfer(&coarse.positions()).unwrap(),
                fine.positions()
            );
            assert_eq!(coarse.solver.gravity, fine.solver.gravity);
            assert!(fine.solver.model.mass.len() > coarse.solver.model.mass.len());
            assert!(
                fine.mesh
                    .pairs
                    .iter()
                    .all(|&(a, b)| fine.weld[a] == fine.weld[b])
            );
            assert_eq!(fine.start.relax_iterations, 0);
        });
    }

    #[test]
    fn refined_cache_sews_from_the_original_placement_and_reloads_its_own_endpoint() {
        use crate::animation::{mesh_map, pc2};
        use crate::point_cache::PointCache;

        sewn_band(|pat, body| {
            let opts = DrapeOptions {
                spacing: 7.,
                sew_steps: 4,
                drape_steps: 6,
                step: 0.001,
                self_contact: Some(ContactParams {
                    thickness: 0.0002,
                    ..DrapeOptions::default().contact
                }),
                ..DrapeOptions::default()
            };
            let coarse = drape(&pat, &json!({}), &body, &opts, |_| {}).unwrap();
            let mesh = &coarse.scene.mesh;
            let centre = (0..mesh.owner.len())
                .find(|i| !mesh.index.values().any(|edge| edge.contains(i)))
                .unwrap();
            let map = mesh_map(mesh, &coarse.fold);
            let bytes = pc2(&coarse.fold.frames);
            let cache = PointCache::read(&bytes).unwrap();
            let prepare = || {
                refined_placement_from_cache(&pat, &body, &opts, &cache, &map, centre, 2).unwrap()
            };
            let start = prepare();
            let first = FOLD_FRAMES + ZIP_FRAMES - 1;
            let placement = start.patch.transfer(&coarse.fold.frames[first]).unwrap();
            let transferred = start.patch.transfer(&start.original().positions()).unwrap();
            let run = start.sew(&json!({}), |_| {}).unwrap();
            assert_eq!(run.fold.frames[first], placement);
            assert_ne!(run.scene.positions(), transferred);
            assert_eq!((run.sew.steps, run.drape.steps), (4, 6));
            assert_eq!(run.report["self_contact"]["audit"], "passed");
            assert_eq!(run.report["local_refinement"]["before_sewing"], true);
            let fine_map = mesh_map(&run.scene.mesh, &run.fold);
            let mut frames = run.fold.frames;
            let reload = |frames: &[Vec<Vec3>]| {
                let bytes = pc2(frames);
                prepare().restart_sewn(&PointCache::read(&bytes).unwrap(), &fine_map)
            };
            let (_, fine, _) = reload(&frames).unwrap();
            assert_eq!(pc2(&[fine.positions()]), pc2(&[run.scene.positions()]));
            assert!(fine.solver.v.iter().all(|v| *v == Vec3::ZERO));
            for frame in &frames[first..] {
                assert!(fine.mesh.pairs.iter().all(|&(i, j)| frame[i] == frame[j]));
            }
            frames[first][centre].z += 0.001;
            assert!(reload(&frames).is_err());
            frames[first] = placement;
            frames.last_mut().unwrap()[fine.mesh.pairs[0].0].x += 0.001;
            assert!(reload(&frames).is_err());
        });
    }

    #[test]
    fn cache_restart_checks_welds_mesh_phase_and_contact() {
        use crate::animation::{mesh_map, pc2};
        use crate::point_cache::PointCache;

        sewn_band(|pat, body| {
            let opts = DrapeOptions {
                sew_steps: 4,
                drape_steps: 6,
                step: 0.001,
                ..DrapeOptions::default()
            };
            let run = drape(&pat, &json!({}), &body, &opts, |_| {}).unwrap();
            let map = mesh_map(&run.scene.mesh, &run.fold);
            let mut frames = run.fold.frames;
            let restart = |frames: &[Vec<Vec3>], map: &Value| {
                let bytes = pc2(frames);
                let cache = PointCache::read(&bytes).unwrap();
                restart_from_cache(&pat, &body, &opts, &cache, map)
            };
            let scene = restart(&frames, &map).unwrap();
            let bytes = pc2(&frames);
            let cache = PointCache::read(&bytes).unwrap();
            assert_eq!(scene.positions(), cache.frame(cache.frames() - 1).unwrap());
            assert!(scene.solver.v.iter().all(|v| *v == Vec3::ZERO));
            assert_eq!(scene.solver.gravity.z, -GRAVITY);
            assert_eq!(scene.solver.friction_rounds, opts.lag_rounds[1]);
            assert_eq!(
                scene.solver.contact.as_ref().unwrap().params.thickness,
                scene.target_thickness
            );

            let mut wrong = map.clone();
            wrong["edges"] = json!({});
            assert!(restart(&frames, &wrong).is_err());
            wrong = map.clone();
            wrong["frames"]["drape"] = json!(0);
            wrong["frames"]["sew"] = json!(10);
            assert!(restart(&frames, &wrong).is_err());
            assert!(restart(&frames[1..], &map).is_err());
            let (a, b) = scene.mesh.pairs[0];
            frames.last_mut().unwrap()[a].z += 0.0001;
            let err = restart(&frames, &map).err().unwrap();
            assert!(err.message.contains("welded seam"));
            let last = frames.last_mut().unwrap();
            last[a] = last[b];
            for p in last {
                p.x += 0.005;
            }
            assert_eq!(
                restart(&frames, &map).err().unwrap().code,
                RefusalCode::IntersectingStart
            );
        });
    }

    #[test]
    fn xd85_sewn_band_qualifies_generalized_alpha_rho08_operating_domain() {
        sewn_band(check_rho08);
    }

    fn check_rho08(pat: Pattern, body: DrapeBody<'_>) {
        // 1. Coarse 10 ms step at rho_inf=0.8 retains its honest structured refusal and offers a
        // targeted repair pointing to smaller time steps or lower rho_inf.
        let coarse_err = drape(
            &pat,
            &json!({}),
            &body,
            &DrapeOptions {
                sew_steps: 4,
                drape_steps: 6,
                step: 0.01,
                newton_strategy: NewtonStrategy::adaptive_ilu_default(),
                integrator: TimeIntegrator::GeneralizedAlpha { rho_inf: 0.8 },
                ..DrapeOptions::default()
            },
            |_| {},
        )
        .err()
        .expect("coarse 10 ms rho_inf=0.8 run should refuse");
        assert_eq!(coarse_err.code, RefusalCode::NotConverged);
        assert!(
            coarse_err
                .repairs
                .iter()
                .any(|r| r.contains("rho_inf") && r.contains("time step")),
            "{:?}",
            coarse_err.repairs
        );

        // 2. Resolving the exact same 40 ms sew + 60 ms drape schedule at 1 ms with rho_inf=0.8
        // converges, settles with zero gating flags, agrees between AdaptiveIlu and
        // ProjectedNewton, and passes an independent ReplayContact audit on every physical frame.
        let resolved_ilu = drape(
            &pat,
            &json!({}),
            &body,
            &DrapeOptions {
                sew_steps: 40,
                drape_steps: 60,
                step: 0.001,
                newton_strategy: NewtonStrategy::adaptive_ilu_default(),
                integrator: TimeIntegrator::GeneralizedAlpha { rho_inf: 0.8 },
                ..DrapeOptions::default()
            },
            |_| {},
        )
        .expect("1 ms resolved 40 ms + 60 ms schedule at rho_inf=0.8 must converge (AdaptiveIlu)");
        assert_eq!(resolved_ilu.report["numerical"]["settled"], json!(true));
        assert_eq!(resolved_ilu.report["gating"], json!([]));
        assert!(
            resolved_ilu.drape.max_speed <= SETTLE_SPEED_M_S,
            "max_speed={}",
            resolved_ilu.drape.max_speed
        );

        let mut replay = crate::animation::ReplayContact::new(body.display.0, body.display.1)
            .expect("cylinder display mesh");
        let first_sewn = resolved_ilu.fold.fold + resolved_ilu.fold.zip;
        for (idx, frame) in resolved_ilu
            .fold
            .frames
            .iter()
            .enumerate()
            .skip(first_sewn - 1)
        {
            replay
                .check(frame, &resolved_ilu.scene.mesh.faces, idx)
                .expect("every physical frame must remain crossing-free");
        }

        let resolved_pn = drape(
            &pat,
            &json!({}),
            &body,
            &DrapeOptions {
                sew_steps: 40,
                drape_steps: 60,
                step: 0.001,
                pcg_iters: 0,
                newton_strategy: NewtonStrategy::ProjectedNewton,
                integrator: TimeIntegrator::GeneralizedAlpha { rho_inf: 0.8 },
                ..DrapeOptions::default()
            },
            |_| {},
        )
        .expect("1 ms resolved schedule at rho_inf=0.8 must converge (ProjectedNewton)");
        let max_diff = resolved_ilu
            .scene
            .solver
            .x
            .iter()
            .zip(&resolved_pn.scene.solver.x)
            .map(|(a, b)| (*a - *b).norm())
            .fold(0.0_f64, f64::max);
        assert!(
            max_diff < 1e-4,
            "AdaptiveIlu and exact ProjectedNewton diverged at 1 ms rho_inf=0.8: max_diff={max_diff}"
        );
    }

    #[test]
    fn start_repair_preserves_single_schemas_and_retains_both_when_combined() {
        let mut none = json!({"flags": []});
        add_start_repair(none.as_object_mut().unwrap(), None, 200, None, None);
        assert!(none.get("start_repair").is_none());
        assert_eq!(none["flags"], json!([]));

        let mut backtrack_only = json!({"flags": []});
        add_start_repair(
            backtrack_only.as_object_mut().unwrap(),
            Some(600),
            400,
            None,
            None,
        );
        assert_eq!(
            backtrack_only["start_repair"],
            json!({
                "basis": "earlier_contact_clear_relaxation",
                "rejected_relax_iters": 600,
                "accepted_relax_iters": 400,
            })
        );
        assert_eq!(
            backtrack_only["flags"],
            json!(["start restored to an earlier contact-clear relaxation checkpoint"])
        );

        let mut leg_only = json!({"flags": []});
        add_start_repair(
            leg_only.as_object_mut().unwrap(),
            None,
            200,
            Some((14, 3.25)),
            None,
        );
        assert_eq!(
            leg_only["start_repair"],
            json!({
                "basis": "opposing_leg_placement",
                "moved_welded_vertices": 14,
                "maximum_displacement_mm": 3.25,
            })
        );
        assert_eq!(
            leg_only["flags"],
            json!(["opposing leg panels separated in the starting placement"])
        );

        let mut lap_only = json!({"flags": []});
        add_start_repair(
            lap_only.as_object_mut().unwrap(),
            None,
            200,
            None,
            Some((22, 11.5)),
        );
        assert_eq!(
            lap_only["start_repair"],
            json!({
                "basis": "lapped_torso_layer_separation",
                "moved_welded_vertices": 22,
                "maximum_displacement_mm": 11.5,
            })
        );
        assert_eq!(
            lap_only["flags"],
            json!(["lapped torso panels separated into ordered layers in the starting placement"])
        );

        let mut combined = json!({"flags": []});
        add_start_repair(
            combined.as_object_mut().unwrap(),
            Some(600),
            400,
            Some((14, 3.25)),
            None,
        );
        assert_eq!(
            combined["start_repair"]["basis"],
            "earlier_contact_clear_relaxation_and_opposing_leg_placement"
        );
        assert_eq!(combined["start_repair"]["rejected_relax_iters"], 600);
        assert_eq!(combined["start_repair"]["accepted_relax_iters"], 400);
        assert_eq!(combined["start_repair"]["moved_welded_vertices"], 14);
        assert_eq!(combined["start_repair"]["maximum_displacement_mm"], 3.25);
        assert_eq!(
            combined["start_repair"]["steps"],
            json!([backtrack_only["start_repair"], leg_only["start_repair"],])
        );
        assert_eq!(
            combined["flags"],
            json!([
                "start restored to an earlier contact-clear relaxation checkpoint",
                "opposing leg panels separated in the starting placement",
            ])
        );
    }

    #[test]
    fn a_sleeve_that_starts_through_the_body_piece_is_told_to_raise_the_arms() {
        let mut doc = scope_pattern();
        let mut back = doc["pieces"][0].clone();
        back["id"] = json!("back");
        back["placement"]["part"] = json!("torso");
        doc["pieces"].as_array_mut().unwrap().push(back);
        let pattern = Pattern::new(doc);
        let said = raise_arms(&pattern, &["back", "panel"], 35.0).unwrap();
        assert!(
            said.contains("--arm-deg 45") && said.contains("35°"),
            "{said}"
        );
        assert!(raise_arms(&pattern, &["panel", "back"], 35.0).is_some());
        // Arms already raised, one piece folded on itself, or a piece the pattern does not have.
        assert_eq!(raise_arms(&pattern, &["back", "panel"], 45.0), None);
        assert_eq!(raise_arms(&pattern, &["panel"], 35.0), None);
        assert_eq!(raise_arms(&pattern, &["back", "gusset"], 35.0), None);

        // The same advice for a sleeved garment whose cloth rests pinched, and none without sleeves.
        let pinched = pinched_under_arm(&pattern, 35.0).unwrap();
        assert!(
            pinched.contains("--arm-deg 45") && pinched.contains("35°"),
            "{pinched}"
        );
        assert_eq!(pinched_under_arm(&pattern, 45.0), None);
        let mut trousers = pattern.raw().clone();
        for piece in trousers["pieces"].as_array_mut().unwrap() {
            piece["placement"]["part"] = json!("leg");
        }
        assert_eq!(pinched_under_arm(&Pattern::new(trousers), 35.0), None);
    }

    #[test]
    fn trouser_legs_that_start_through_each_other_are_told_to_stand_apart() {
        let mut doc = scope_pattern();
        doc["pieces"][0]["cut"] = json!({"qty": 2});
        let sleeves = Pattern::new(doc.clone());
        doc["pieces"][0]["placement"]["part"] = json!("leg");
        let mut back = doc["pieces"][0].clone();
        back["id"] = json!("back");
        doc["pieces"].as_array_mut().unwrap().push(back);
        let pattern = Pattern::new(doc);
        let said = spread_legs(&pattern, &["panel.R", "panel.L"]).unwrap();
        assert!(
            said.contains("--hip-abduction-deg 6")
                && said.contains("panel.R and panel.L")
                && said.contains("If that is refused too, try 10")
                && said.contains("already stand that far apart"),
            "{said}"
        );
        assert!(spread_legs(&pattern, &["panel.L", "back.R"]).is_some());
        // Two pieces of one leg, one piece folded on itself, sleeves, or a piece the pattern does not have.
        assert_eq!(spread_legs(&pattern, &["panel.R", "back.R"]), None);
        assert_eq!(spread_legs(&pattern, &["panel.R"]), None);
        assert_eq!(spread_legs(&sleeves, &["panel.R", "panel.L"]), None);
        assert_eq!(spread_legs(&pattern, &["panel.R", "gusset"]), None);

        // The same advice for trousers whose cloth rests pinched, and none for a garment without legs.
        let pinched = pinched_between_legs(&pattern).unwrap();
        assert!(pinched.contains("--hip-abduction-deg 6"), "{pinched}");
        assert_eq!(pinched_between_legs(&sleeves), None);
    }

    #[test]
    fn refused_ankle_length_trousers_are_told_to_drop_the_blousing() {
        let said = |style: Value| {
            let mut doc = scope_pattern();
            doc["meta"]["style"] = style;
            blouse_less(&Pattern::new(doc))
        };
        let full = said(json!({"cuff_level": "ankle", "blouse_drop": 40.0})).unwrap();
        assert!(
            full.contains("\"blouse_drop\": -15 ") && full.contains("now 40."),
            "{full}"
        );
        // Already without blousing, another cuff, or a pattern that is not a trousers draft.
        assert_eq!(
            said(json!({"cuff_level": "ankle", "blouse_drop": -15.0})),
            None
        );
        assert_eq!(
            said(json!({"cuff_level": "calf", "blouse_drop": 40.0})),
            None
        );
        assert_eq!(said(Value::Null), None);
    }

    #[test]
    fn drape_validates_arm_deg_and_resolves_symmetric_and_fallback_arm_pose() {
        let make_body = |arm_deg: f64, arm_pose: Option<ftx_body::drape::ArmPose>| DrapeBody {
            frames: &LevelFrames,
            collision: (&[], &[]),
            display: (&[], &[]),
            arm_deg,
            arm_pose,
        };
        let pattern = Pattern::new(scope_pattern());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let body = make_body(bad, None);
            let err = drape(
                &pattern,
                &json!({}),
                &body,
                &DrapeOptions::default(),
                |_| panic!("non-finite arm_deg must refuse before progress or meshing"),
            )
            .err()
            .expect("non-finite arm_deg without arm_pose must refuse");
            assert_eq!(err.code, RefusalCode::NonFinite);
            assert!(err.message.contains("arm angle"));
        }

        // Canonicalizes -0.0 to +0.0 when arm_pose is absent.
        let zero = effective_arm_deg(&make_body(-0.0, None)).unwrap();
        assert_eq!(zero.to_bits(), 0.0_f64.to_bits());

        // Symmetric arm_pose overrides fallback arm_deg (even if stale or non-finite).
        let sym = ftx_body::drape::ArmPose {
            left_abduction_deg: 35.0,
            right_abduction_deg: 35.0,
        };
        assert_eq!(
            effective_arm_deg(&make_body(50.0, Some(sym))).unwrap(),
            35.0
        );
        assert_eq!(
            effective_arm_deg(&make_body(f64::NAN, Some(sym))).unwrap(),
            35.0
        );

        // Asymmetric arm_pose keeps a valid fallback arm_deg and falls back to midpoint otherwise.
        let asym = ftx_body::drape::ArmPose {
            left_abduction_deg: 20.0,
            right_abduction_deg: 80.0,
        };
        assert_eq!(
            effective_arm_deg(&make_body(35.0, Some(asym))).unwrap(),
            35.0
        );
        assert_eq!(
            effective_arm_deg(&make_body(f64::NAN, Some(asym))).unwrap(),
            50.0
        );
        assert_eq!(
            effective_arm_deg(&make_body(240.0, Some(asym))).unwrap(),
            50.0
        );

        // Invalid arm_pose still refuses regardless of fallback arm_deg.
        let invalid = ftx_body::drape::ArmPose {
            left_abduction_deg: -5.0,
            right_abduction_deg: 35.0,
        };
        assert!(effective_arm_deg(&make_body(35.0, Some(invalid))).is_err());
    }
}

#[cfg(test)]
mod knit_material_report_tests {
    use super::*;
    use crate::cloth::{ClothModel, Solver};
    use crate::elements::Membrane;
    use crate::knit::CoupledKnitMembrane;
    use ftx_core::Vec2;

    fn two_triangles() -> Solver {
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.1, 0.0),
            Vec2::new(0.0, 0.1),
            Vec2::new(0.2, 0.0),
            Vec2::new(0.3, 0.0),
            Vec2::new(0.2, 0.1),
        ];
        let x = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2], [3, 4, 5]],
            Membrane::orthotropic(120.0, 80.0, 0.25, 40.0, 1.0),
            1e-5,
            0.22,
        )
        .unwrap();
        Solver::new(model, x, &[[true; 3]; 6], Vec3::ZERO)
    }

    #[test]
    fn ordinary_material_reports_do_not_gain_knit_claims() {
        let solver = two_triangles();
        let mut report = json!({"flags":[], "gating":[]});
        let before = report.clone();
        add_knit_material_report(&mut report, &solver).unwrap();
        assert_eq!(report, before);
    }

    #[test]
    fn knit_report_uses_selected_triangles_and_preserves_missing_observations() {
        let mut solver = two_triangles();
        let law = CoupledKnitMembrane::reference_stockinette_estimate();
        solver
            .model
            .set_coupled_knit_membranes(&[Some(law), None])
            .unwrap();
        let stretch = (1.0 + 2.0 * law.e1_jam * 0.99).sqrt();
        solver.x[1].x *= stretch;
        // A different material's large stretch must not enter knit-specific metrics.
        solver.x[4].x = 20.0;
        let mut report = json!({"flags":[], "gating":[]});
        add_knit_material_report(&mut report, &solver).unwrap();
        assert_eq!(report["knit_shell"]["material_triangles"], json!([0]));
        assert!(
            (report["knit_shell"]["minimum_physical_jamming_margin"]
                .as_f64()
                .unwrap()
                - 0.0199)
                .abs()
                < 1e-12
        );
        assert!(
            (report["knit_shell"]["maximum_principal_stretch"]
                .as_f64()
                .unwrap()
                - stretch)
                .abs()
                < 1e-12
        );
        assert_eq!(report["gating"], json!(["knit_jamming"]));
        assert_eq!(report["knit_shell"]["complete_knit_assessment"], false);
        assert!(report["knit_shell"]["hysteresis"].is_null());
        assert!(report["knit_shell"]["maximum_curvature_indicator_rad"].is_null());
        assert_eq!(
            report["knit_shell"]["unavailable_assessments"],
            json!(["rib_transition_snap", "pore_grin_through"])
        );
    }

    #[test]
    fn numerical_window_speed_propagates_nan_instead_of_collapsing_to_finite() {
        assert_eq!(max_or_nan(0.0, 0.02), 0.02);
        assert!(max_or_nan(0.0, f64::NAN).is_nan());
        assert!(max_or_nan(f64::NAN, 0.02).is_nan());
        let step = crate::scene::PhaseStep {
            solve: crate::SolveReport {
                converged: true,
                ..crate::SolveReport::default()
            },
            max_speed_m_s: f64::NAN,
            contact: None,
            time_subdivision: None,
        };
        let drape = PhaseReport {
            steps: 1,
            max_speed: 0.0,
            samples: vec![step],
            ..PhaseReport::default()
        };
        let mut report = json!({"flags": [], "gating": []});
        add_numerical_report(
            &mut report,
            None,
            &PhaseReport::default(),
            &drape,
            &DrapeOptions::default(),
            None,
            0.0,
        );
        assert_eq!(report["numerical"]["settled"], json!(false));
        assert!(
            report["gating"][0]
                .as_str()
                .is_some_and(|flag| flag.contains("NaN m/s")),
            "expected NaN speed in gating flag, got {:?}",
            report["gating"]
        );
    }

    #[test]
    fn nedo_numerical_report_is_opt_in_and_carries_honest_no_claim_for_fixed_budget() {
        let mut default_report = json!({"flags": [], "gating": []});
        let step_default = crate::scene::PhaseStep {
            solve: crate::SolveReport {
                converged: true,
                iterations: 3,
                ..crate::SolveReport::default()
            },
            max_speed_m_s: 0.01,
            contact: None,
            time_subdivision: None,
        };
        let phase_default = PhaseReport {
            steps: 1,
            samples: vec![step_default],
            ..PhaseReport::default()
        };
        add_numerical_report(
            &mut default_report,
            None,
            &PhaseReport::default(),
            &phase_default,
            &DrapeOptions::default(),
            None,
            0.0,
        );
        assert!(default_report["numerical"].get("nedo").is_none());
        assert!(default_report["numerical"].get("newton_strategy").is_none());

        let step_nedo_polished = crate::scene::PhaseStep {
            solve: crate::SolveReport {
                converged: true,
                iterations: 2,
                nedo_iterations: 4,
                nedo_fixed_budget: false,
                residual: 1e-6,
                ..crate::SolveReport::default()
            },
            max_speed_m_s: 0.005,
            contact: None,
            time_subdivision: None,
        };
        let opts_polished = DrapeOptions {
            newton_strategy: NewtonStrategy::nedo_default(),
            ..DrapeOptions::default()
        };
        assert!(opts_polished.validate().is_ok());
        let mut polished_report = json!({"flags": [], "gating": []});
        add_numerical_report(
            &mut polished_report,
            None,
            &PhaseReport::default(),
            &PhaseReport {
                steps: 1,
                samples: vec![step_nedo_polished],
                ..PhaseReport::default()
            },
            &opts_polished,
            None,
            0.0,
        );
        assert_eq!(
            polished_report["numerical"]["nedo"]["nedo_iterations_total"],
            4
        );
        assert_eq!(
            polished_report["numerical"]["nedo"]["fixed_budget_steps"],
            0
        );
        assert!(
            polished_report["numerical"]["nedo"]
                .get("no_claim")
                .is_none()
        );
        assert!(
            !polished_report["gating"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f.as_str() == Some(NEDO_FIXED_BUDGET_FLAG))
        );

        let step_nedo_fixed = crate::scene::PhaseStep {
            solve: crate::SolveReport {
                converged: true,
                iterations: 0,
                nedo_iterations: 4,
                nedo_fixed_budget: true,
                residual: 0.02,
                ..crate::SolveReport::default()
            },
            max_speed_m_s: 0.0005,
            contact: None,
            time_subdivision: None,
        };
        let opts_fixed = DrapeOptions {
            newton_strategy: NewtonStrategy::nedo_fixed_default(),
            ..DrapeOptions::default()
        };
        assert!(opts_fixed.validate().is_ok());
        let mut fixed_report = json!({"flags": [], "gating": []});
        add_numerical_report(
            &mut fixed_report,
            None,
            &PhaseReport::default(),
            &PhaseReport {
                steps: 3,
                samples: vec![
                    step_nedo_fixed.clone(),
                    step_nedo_fixed.clone(),
                    step_nedo_fixed,
                ],
                max_speed: 0.0005,
                ..PhaseReport::default()
            },
            &opts_fixed,
            None,
            0.0,
        );
        assert_eq!(fixed_report["numerical"]["nedo"]["fixed_budget_steps"], 3);
        assert_eq!(fixed_report["numerical"]["consecutive_quiet_steps"], 0);
        assert_eq!(fixed_report["numerical"]["settled"], false);
        assert!(
            fixed_report["numerical"]["step_acceptance"]
                .as_str()
                .unwrap()
                .contains("fixed-iteration NeDO")
        );
        assert!(fixed_report["numerical"]["nedo"]["no_claim"].is_string());
        assert_eq!(
            fixed_report["gating"],
            json!([NEDO_FIXED_BUDGET_FLAG]),
            "quiet-speed fixed-budget rollout must still gate on non-Newton convergence without misleading speed flag"
        );
        assert_eq!(fixed_report["flags"], fixed_report["gating"]);

        // Sew-only fixed-budget rollout (drape.steps == 0) must keep settled == null while still
        // emitting the fixed-budget gating flag and honest step_acceptance.
        let mut sew_only_fixed = json!({"flags": [], "gating": []});
        add_numerical_report(
            &mut sew_only_fixed,
            None,
            &PhaseReport {
                steps: 1,
                samples: vec![crate::scene::PhaseStep {
                    solve: crate::SolveReport {
                        converged: true,
                        iterations: 0,
                        nedo_iterations: 4,
                        nedo_fixed_budget: true,
                        residual: 0.02,
                        ..crate::SolveReport::default()
                    },
                    max_speed_m_s: 0.0005,
                    contact: None,
                    time_subdivision: None,
                }],
                max_speed: 0.0005,
                ..PhaseReport::default()
            },
            &PhaseReport::default(),
            &opts_fixed,
            None,
            0.0,
        );
        assert_eq!(sew_only_fixed["numerical"]["gravity_simulated"], false);
        assert!(sew_only_fixed["numerical"]["settled"].is_null());
        assert_eq!(sew_only_fixed["gating"], json!([NEDO_FIXED_BUDGET_FLAG]));

        // Mixed sew-fixed + drape-quiet with max_settle_steps must agree between settled and stop_reason.
        let quiet_converged = crate::scene::PhaseStep {
            solve: crate::SolveReport {
                converged: true,
                iterations: 0,
                nedo_iterations: 0,
                nedo_fixed_budget: false,
                residual: 0.0,
                ..crate::SolveReport::default()
            },
            max_speed_m_s: 0.0,
            contact: None,
            time_subdivision: None,
        };
        let opts_fixed_settle = DrapeOptions {
            newton_strategy: NewtonStrategy::nedo_fixed_default(),
            drape_steps: 2,
            max_settle_steps: 1,
            ..DrapeOptions::default()
        };
        let mut mixed_report = json!({"flags": [], "gating": []});
        add_numerical_report(
            &mut mixed_report,
            None,
            &PhaseReport {
                steps: 1,
                samples: vec![crate::scene::PhaseStep {
                    solve: crate::SolveReport {
                        converged: true,
                        iterations: 0,
                        nedo_iterations: 4,
                        nedo_fixed_budget: true,
                        residual: 0.02,
                        ..crate::SolveReport::default()
                    },
                    max_speed_m_s: 0.0,
                    contact: None,
                    time_subdivision: None,
                }],
                ..PhaseReport::default()
            },
            &PhaseReport {
                steps: 3,
                samples: vec![
                    quiet_converged.clone(),
                    quiet_converged.clone(),
                    quiet_converged,
                ],
                max_speed: 0.0,
                ..PhaseReport::default()
            },
            &opts_fixed_settle,
            None,
            0.0,
        );
        assert_eq!(mixed_report["numerical"]["settled"], false);
        assert_eq!(
            mixed_report["numerical"]["settling"]["stop_reason"],
            "step_limit"
        );
        assert_eq!(mixed_report["gating"], json!([NEDO_FIXED_BUDGET_FLAG]));

        let bad_opts = DrapeOptions {
            newton_strategy: NewtonStrategy::Nedo {
                iterations: 0,
                polish: crate::NedoPolish::ProjectedNewton,
                truncation: crate::NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
            ..DrapeOptions::default()
        };
        assert!(bad_opts.validate().is_err());

        // Outfit contiguous component ranges: single garment -> None, multi-garment -> ranges.
        assert_eq!(
            contiguous_group_ranges(&[Some(0), Some(0), Some(0)], 1),
            None
        );
        assert_eq!(
            contiguous_group_ranges(&[Some(0), Some(0), Some(1), Some(1), Some(1)], 2),
            Some(vec![0..2, 2..5])
        );
        assert_eq!(
            contiguous_group_ranges(&[Some(0), Some(1), Some(0)], 2),
            None
        );
    }

    #[test]
    fn ankle_cleared_frames_lifts_only_ankle_leg_pieces_above_malleoli() {
        struct LegFrames;
        impl PartFrames for LegFrames {
            fn frame(&self, _: &str) -> Option<crate::start::PartFrame> {
                Some(crate::start::PartFrame {
                    origin: Vec3::new(-0.055, 0.0, 350.0),
                    up: Vec3::new(0.0, 0.0, 1.0),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(1.0, 0.0, 0.0),
                })
            }
            fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
                match (part, name) {
                    ("torso", "ankle") => Some(45.0),
                    ("leg_R" | "leg_L", "ankle") => Some(-305.0),
                    ("leg_R" | "leg_L", "calf") => Some(-200.0),
                    ("leg_R" | "leg_L", "waist") => Some(150.0),
                    _ => None,
                }
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                30.0
            }
        }
        let cuff_doc = |landmark: &str| {
            Pattern::new(json!({
                "schema": "fabric-pattern/1",
                "units": "mm",
                "pieces": [{
                    "id": "cuff",
                    "cut": {"qty": 2},
                    "sim_scale": [1.0, 0.5],
                    "vertices": {"b0": [0, 0], "b1": [200, 0], "t1": [200, 60], "t0": [0, 60]},
                    "edges": [
                        {"id": "bottom", "from": "b0", "to": "b1"},
                        {"id": "end_r", "from": "b1", "to": "t1"},
                        {"id": "top", "from": "t1", "to": "t0"},
                        {"id": "end_l", "from": "t0", "to": "b0"}
                    ],
                    "placement": {
                        "part": "leg",
                        "theta_deg": -90.0,
                        "x0": 0.0,
                        "y0_landmark": landmark,
                        "y0": 30.0,
                        "radius_mm": 34.0
                    }
                }],
                "seams": []
            }))
        };
        // Ankle cuff: simulated y0 = 15 mm, y_min = 0 -> bottom was ankle - 15 mm; lifted by 30 mm
        // so bottom starts at ankle + 15 mm cleanly above the malleoli, while torso/calf stay fixed.
        let ankle_pat = cuff_doc("ankle");
        let ankle_mesh = build_garment(&ankle_pat, 15.0).unwrap();
        let lifted = AnkleClearedFrames::for_mesh(&ankle_pat, &ankle_mesh, &LegFrames);
        assert!((lifted.max_lift() - 30.0).abs() < 1e-12);
        assert_eq!(lifted.landmark_h("leg_R", "ankle"), Some(-275.0));
        assert_eq!(lifted.landmark_h("leg_R", "calf"), Some(-200.0));
        assert_eq!(lifted.landmark_h("torso", "ankle"), Some(45.0));
        let placed = crate::scene::placements(&ankle_pat, &ankle_mesh, &lifted).unwrap();
        assert!((placed[0].h0 - (-305.0 + 15.0)).abs() < 1e-12);

        // Calf cuff: zero lift, every landmark bit-identical.
        let calf_pat = cuff_doc("calf");
        let calf_mesh = build_garment(&calf_pat, 15.0).unwrap();
        let unchanged = AnkleClearedFrames::for_mesh(&calf_pat, &calf_mesh, &LegFrames);
        assert_eq!(unchanged.max_lift(), 0.0);
        assert_eq!(unchanged.landmark_h("leg_R", "ankle"), Some(-305.0));
    }

    #[test]
    fn ankle_cuff_drapes_clear_of_protruding_displayed_foot_on_every_physical_frame() {
        struct ShinFootFrames;
        impl PartFrames for ShinFootFrames {
            fn frame(&self, _: &str) -> Option<crate::start::PartFrame> {
                Some(crate::start::PartFrame {
                    origin: Vec3::new(0.0, 0.0, 250.0),
                    up: Vec3::new(0.0, 0.0, 1.0),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(1.0, 0.0, 0.0),
                })
            }
            fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
                match (part, name) {
                    ("leg_R" | "leg_L", "ankle") => Some(-205.0),
                    ("leg_R" | "leg_L", "calf") => Some(-100.0),
                    _ => None,
                }
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                28.0
            }
        }
        // Closed watertight leg + protruding forward foot below ankle z = 0.045 m
        // (forefoot reaches y = -0.090 m, far outside the 36 mm ankle-cuff wrap radius).
        let rings: &[(f64, f64, f64, f64)] = &[
            (0.000, 0.030, 0.055, -0.035),
            (0.035, 0.030, 0.055, -0.035),
            (0.045, 0.028, 0.028, 0.000),
            (0.060, 0.028, 0.028, 0.000),
            (0.250, 0.028, 0.028, 0.000),
        ];
        const N: usize = 16;
        let mut verts = Vec::with_capacity(rings.len() * N + 2);
        for &(z, rx, ry, cy) in rings {
            for i in 0..N {
                let (s, c) = det::sin_cos(i as f64 * std::f64::consts::TAU / N as f64);
                verts.push(Vec3::new(rx * c, cy + ry * s, z));
            }
        }
        let bot_c = verts.len();
        verts.push(Vec3::new(0.0, -0.035, 0.000));
        let top_c = verts.len();
        verts.push(Vec3::new(0.0, 0.0, 0.250));
        let mut tris = Vec::new();
        for r in 0..rings.len() - 1 {
            let a0 = r * N;
            let b0 = (r + 1) * N;
            for i in 0..N {
                let j = (i + 1) % N;
                tris.push([a0 + i, a0 + j, b0 + j]);
                tris.push([a0 + i, b0 + j, b0 + i]);
            }
        }
        let last = (rings.len() - 1) * N;
        for i in 0..N {
            let j = (i + 1) % N;
            tris.push([bot_c, j, i]);
            tris.push([top_c, last + i, last + j]);
        }

        let frames = ShinFootFrames;
        let body = DrapeBody {
            frames: &frames,
            collision: (&verts, &tris),
            display: (&verts, &tris),
            arm_deg: 35.0,
            arm_pose: None,
        };
        let pat = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [{
                "id": "cuff",
                "cut": {"qty": 1},
                "sim_scale": [1.0, 0.5],
                "vertices": {"b0": [0, 0], "b1": [220, 0], "t1": [220, 60], "t0": [0, 60]},
                "edges": [
                    {"id": "bottom", "from": "b0", "to": "b1"},
                    {"id": "end_r", "from": "b1", "to": "t1"},
                    {"id": "top", "from": "t1", "to": "t0"},
                    {"id": "end_l", "from": "t0", "to": "b0"}
                ],
                "notches": [],
                "grain": [[20, 10], [200, 10]],
                "placement": {
                    "part": "leg",
                    "theta_deg": -90.0,
                    "x0": 0.0,
                    "y0_landmark": "ankle",
                    "y0": 30.0,
                    "radius_mm": 36.0
                }
            }],
            "seams": [{"id": "cuff_join", "a": "cuff/end_r", "b": "cuff/end_l"}]
        }));

        let run = drape(
            &pat,
            &json!({}),
            &body,
            &DrapeOptions {
                sew_steps: 4,
                drape_steps: 6,
                spacing: 15.0,
                ..DrapeOptions::default()
            },
            |_| {},
        )
        .expect("ankle-anchored cuff must start clear of protruding foot and drape cleanly");

        let mut replay = crate::animation::ReplayContact::new(body.display.0, body.display.1)
            .expect("leg+foot display mesh");
        let first_physical = run.fold.fold + run.fold.zip - 1;
        for (idx, frame) in run.fold.frames.iter().enumerate().skip(first_physical) {
            replay
                .check(frame, &run.scene.mesh.faces, idx)
                .unwrap_or_else(|e| panic!("physical frame {idx} crossed displayed foot: {e}"));
        }
    }
}
