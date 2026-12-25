//! Fresh-state drape and thermal evaluations for fixed-body material studies (plan §25.10).
//!
//! Manufacturing composition belongs to `ftx-export::material_study`, not to this numerical crate.
//! A session borrows one immutable body/pose, charges aggregate work before starting each drape,
//! and never uses the previous alternative's mesh, solver history or heat fields as its start.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ftx_core::{
    Refusal, RefusalCode, Vec2, curve::EDGE_DENSE, polyline::polyline_length, receipt::sha256_hex,
};
use ftx_pattern::{Pattern, truthy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    animation::{FOLD_FRAMES, ZIP_FRAMES},
    nedo::NedoWeights,
    run::{DrapeBody, DrapeOptions, drape_with_nedo},
    scene::{casings_at_cut_length, elastic_casings},
    thermal::{
        steady::{coverage::request as coverage, request::SurfaceConditions},
        surface::projection::Settings,
    },
};

pub mod contact_loads;
pub mod fitted;
pub mod heat;
pub mod matrix;
pub mod motion;
mod options;
pub mod strain;

/// Coverage is anchored to triangle IDs on this session's collision body, never a saved old pose.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    /// Nonempty, unique collision-body triangle indices, in boundary-condition order.
    pub body_triangle_ids: Vec<usize>,
    /// Explicit physical layer identity for every retained drape instance.
    pub instance_layers: BTreeMap<String, String>,
    /// The existing normal-closure, interface and optional source-qualified gas-gap policy.
    pub settings: Settings,
    /// Existing prescribed reservoirs or qualified exterior exchange; never inferred weather.
    pub conditions: coverage::Conditions,
    /// Source-qualified steady seam/closure excess, recomputed on each actual covered pose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_bridges: Option<crate::thermal::steady::coverage::bridges::Request>,
}

/// Independent potential vapor transfer through layers on the newly draped body domain and
/// each requested motion endpoint. Every endpoint reprojects the actual body and sewn cloth.
/// Its geometric closure and pressure boundaries do not require dry-heat or storage properties.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaporCoverage {
    /// Nonempty, unique collision-body triangle indices, in pressure-boundary order.
    pub body_triangle_ids: Vec<usize>,
    /// Explicit physical layer identity for every retained drape instance.
    pub instance_layers: BTreeMap<String, String>,
    /// Local-normal projection controls and explicit interlayer vapor resistances.
    pub settings: crate::vapor::coverage::Settings,
    /// Prescribed vapor pressures, films, latent heat and source-observation filters.
    pub conditions: crate::vapor::coverage::Conditions,
}

/// One numerical and environmental scenario shared by all material alternatives.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Must be `ftx-drape-scenario/1`.
    pub schema: String,
    /// Existing production drape settings. Omitted individual fields use their documented defaults.
    pub options: DrapeOptions,
    /// Existing flat fit contract used to interpret drape metrics; not an empirical fit claim.
    pub fit_spec: Value,
    /// Conservative mesh-point/lattice bound per alternative, in 3..32768.
    pub max_mesh_points: usize,
    /// Aggregate point × recorded-frame budget, in 1..64000000, applied independently to static
    /// draping and motion. Admitted attempts stay charged after refusal; no wall-time promise.
    pub max_vertex_frames: usize,
    /// Reserved motion trials across alternatives, in 1..32768; defaults to 4096.
    #[serde(
        default = "default_motion_trials",
        skip_serializing_if = "is_default_motion_trials"
    )]
    pub max_motion_trials: usize,
    /// Independent sheet-column heat exchange. Missing storage does not block steady transport.
    #[serde(default)]
    pub surface: Option<SurfaceConditions>,
    /// Optional source-qualified vapor-transfer potential on independent current cloth sheets.
    /// Does not require dry heat data or infer covered-body evaporation or latent heat feedback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vapor_surface: Option<crate::thermal::vapor::Conditions>,
    /// Optional actual body/layer overlap and series transport on the newly draped geometry.
    #[serde(default)]
    pub coverage: Option<Coverage>,
    /// Optional geometry-derived layered vapor potential; independent of dry heat and sweat supply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vapor_coverage: Option<VaporCoverage>,
    /// Optional source-model motion, continuing the same sewn cloth and material history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<motion::Request>,
    /// Raw material-frame strain on selected retained instances; independent of other consumers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_strain: Option<strain::Request>,
    /// Source-bound body barrier forces on a selected union of retained welded vertices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_loads: Option<contact_loads::Request>,
}

fn default_motion_trials() -> usize {
    4096
}
fn is_default_motion_trials(value: &usize) -> bool {
    *value == default_motion_trials()
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}
fn budget(message: &str) -> Refusal {
    Refusal::new(RefusalCode::BudgetExceeded, message)
}
fn hash<T: Serialize>(value: &T) -> Result<String, Refusal> {
    Ok(sha256_hex(
        &serde_json::to_vec(value).map_err(|e| invalid(e.to_string()))?,
    ))
}

// Flat coordinates precede grain rotation, wrapping and welding. Retain every surviving source
// face so regional consumers and comparison can reconstruct membership without changing topology.
fn retained_flat_triangles(run: &crate::run::DrapeRun) -> Result<Vec<[Vec2; 3]>, Refusal> {
    let scene = &run.scene;
    let elements = &scene.solver.model.membranes;
    let mut triangles = Vec::with_capacity(elements.len());
    for face in &scene.mesh.faces {
        let welded = face.map(|vertex| scene.weld[vertex]);
        if welded[0] == welded[1] || welded[1] == welded[2] || welded[0] == welded[2] {
            continue;
        }
        let index = triangles.len();
        let element = elements
            .get(index)
            .ok_or_else(|| invalid("regional flat source exceeds retained cloth topology"))?;
        if element.v != welded
            || scene.triangle_owner.get(index) != Some(&scene.mesh.owner[face[0]])
        {
            return Err(invalid(
                "regional flat source differs from retained cloth ownership",
            ));
        }
        let triangle = face.map(|vertex| scene.mesh.verts2d[vertex]);
        ftx_pattern::material_compression::regions::triangle_centroid_mm(triangle)?;
        let [a, b, c] = triangle;
        let area = 0.5 * (b - a).cross(c - a).abs() * 1e-6;
        if !area.is_finite()
            || area <= 0.
            || !element.area.is_finite()
            || element.area <= 0.
            || (area - element.area).abs() > 1e-10 * area.max(element.area)
        {
            return Err(invalid(
                "regional flat area differs from retained material reference area",
            ));
        }
        triangles.push(triangle);
    }
    if triangles.len() != elements.len() {
        return Err(invalid("regional scope needs every retained flat triangle"));
    }
    Ok(triangles)
}

fn outcome(result: Result<Value, Refusal>) -> Value {
    match result {
        Ok(result) => json!({"status":"available","result":result}),
        Err(refusal) => json!({"status":"refused","refusal":refusal}),
    }
}
fn omitted() -> Value {
    json!({"status":"not_requested"})
}

impl Scenario {
    /// Validate numerical bounds before meshing, body fitting or starting any solver.
    /// Thermal validation stays in its independent consumer and cannot erase a valid drape.
    ///
    /// # Errors
    /// Unknown schema, invalid production options or an excessive per-run/aggregate budget.
    pub fn validate(&self) -> Result<(), Refusal> {
        self.options.validate()?;
        if let Some(motion) = &self.motion {
            motion.validate_damping(&self.options.damping)?;
        }
        if self.schema != "ftx-drape-scenario/1" {
            return Err(invalid("expected ftx-drape-scenario/1"));
        }
        let strategy_within_budget = match self.options.newton_strategy {
            crate::NewtonStrategy::ProjectedNewton => true,
            crate::NewtonStrategy::AdaptiveIlu {
                pcg_iters,
                max_shifts,
            } => pcg_iters <= 256 && max_shifts <= 16,
            crate::NewtonStrategy::TrustRegionSteihaug { cg_iters, .. } => cg_iters <= 4096,
            crate::NewtonStrategy::Nedo { iterations, .. } => (1..=128).contains(&iterations),
            crate::NewtonStrategy::SubspaceVbd {
                cycles,
                vbd_sweeps,
                coarse_blocks,
                ..
            } => {
                (1..=32).contains(&cycles)
                    && (1..=16).contains(&vbd_sweeps)
                    && (1..=32).contains(&coarse_blocks)
            }
        };
        if !(3..=32_768).contains(&self.max_mesh_points)
            || !(1..=64_000_000).contains(&self.max_vertex_frames)
            || !(1..=32_768).contains(&self.max_motion_trials)
            || self
                .options
                .sew_steps
                .saturating_add(self.options.drape_steps)
                .saturating_add(self.options.max_settle_steps)
                > 256
            || self.options.lag_rounds.iter().any(|&n| n > 4)
            || self.options.pcg_iters > 128
            || !strategy_within_budget
        {
            return Err(budget("scenario exceeds mesh/frame/solver work limits"));
        }
        Ok(())
    }
}

/// A single fixed body and scenario with an aggregate admission budget. No solver state is retained.
pub struct Session<'a, 'body> {
    scenario: &'a Scenario,
    body: &'a DrapeBody<'body>,
    body_sha256: String,
    scenario_sha256: String,
    charged_vertex_frames: usize,
    charged_motion_frames: usize,
    charged_motion_trials: usize,
    charged_motion_vertices: usize,
    motion_path: Option<Result<motion::Path, Refusal>>,
    nedo_weights: Option<Arc<NedoWeights>>,
    heat_budget: heat::Budget,
    strain_budget: strain::Budget,
    contact_load_budget: contact_loads::Budget,
}

impl<'a, 'body> Session<'a, 'body> {
    /// Bind one immutable posed body; material edits cannot change it inside this session.
    ///
    /// # Errors
    /// Invalid scenario, malformed or excessive body geometry, or invalid authored arm angles.
    pub fn new(scenario: &'a Scenario, body: &'a DrapeBody<'body>) -> Result<Self, Refusal> {
        scenario.validate()?;
        for (vertices, triangles) in [body.collision, body.display] {
            if vertices.is_empty()
                || vertices.len() > 196_608
                || triangles.is_empty()
                || triangles.len() > 65_536
            {
                return Err(budget("scenario body exceeds geometry limits"));
            }
            ftx_core::intersection::validate_mesh(vertices, triangles)?;
        }
        let body_sha256 = match body.arm_pose {
            Some(arms) => {
                arms.validate()?;
                if arms.left_abduction_deg == arms.right_abduction_deg {
                    // Equal independent arms produce the exact same symmetric posed body as
                    // `arm_deg`; preserve the matching legacy digest independent of any overridden
                    // fallback angle.
                    hash(&(body.collision, body.display, arms.left_abduction_deg + 0.0))?
                } else {
                    // Asymmetric independent arms override `body.arm_deg`; bind the actual pair
                    // rather than the ignored fallback angle, canonicalizing signed zero.
                    let canonical = ftx_body::drape::ArmPose {
                        left_abduction_deg: arms.left_abduction_deg + 0.0,
                        right_abduction_deg: arms.right_abduction_deg + 0.0,
                    };
                    hash(&(body.collision, body.display, canonical))?
                }
            }
            None => {
                Refusal::finite("scenario arm angle", body.arm_deg)?;
                // Preserve the established body/scenario identity when independent arms are omitted.
                hash(&(body.collision, body.display, body.arm_deg + 0.0))?
            }
        };
        let scenario_sha256 = hash(&(scenario, &body_sha256))?;
        Ok(Self {
            scenario,
            body,
            body_sha256,
            scenario_sha256,
            charged_vertex_frames: 0,
            charged_motion_frames: 0,
            charged_motion_trials: 0,
            charged_motion_vertices: 0,
            motion_path: None,
            nedo_weights: None,
            heat_budget: heat::Budget::default(),
            strain_budget: strain::Budget::default(),
            contact_load_budget: contact_loads::Budget::default(),
        })
    }

    /// Retained scenario and body identities for the application-level study request.
    #[must_use]
    pub fn descriptor(&self) -> Value {
        let mut descriptor = json!({"scenario":self.scenario,"body_geometry_sha256":self.body_sha256,
            "scenario_sha256":self.scenario_sha256,
            "body_policy":"one fixed caller-supplied posed body; no material-dependent refitting"});
        if self.scenario.contact_loads.is_some() {
            descriptor["contact_body"] = json!({
                "collision_sha256":hash(&self.body.collision).expect("admitted collision body"),
                "vertex_count":self.body.collision.0.len(),
                "triangles_sha256":hash(&self.body.collision.1).expect("admitted body triangles")});
        }
        for (field, ids) in [
            (
                "coverage_body_mesh_sha256",
                self.scenario
                    .coverage
                    .as_ref()
                    .map(|p| &p.body_triangle_ids),
            ),
            (
                "vapor_coverage_body_mesh_sha256",
                self.scenario
                    .vapor_coverage
                    .as_ref()
                    .map(|p| &p.body_triangle_ids),
            ),
        ] {
            let Some(ids) = ids else {
                continue;
            };
            let faces: Option<Vec<_>> = ids
                .iter()
                .map(|&i| self.body.collision.1.get(i).copied())
                .collect();
            if let Some(faces) = faces
                && let Ok(identity) = hash(&json!({"positions_m":self.body.collision.0,
                    "triangles":faces}))
            {
                descriptor[field] = json!(identity);
            }
        }
        if let Some(path) = &self.motion_path {
            descriptor["motion_path"] = match path {
                Ok(path) => json!({"sha256":path.sha256()}),
                Err(refusal) => json!({"refusal":refusal}),
            };
        }
        if let Some(weights) = &self.nedo_weights {
            descriptor["nedo_weights_sha256"] = json!(weights.payload_sha256());
        }
        descriptor
    }

    /// Attach validated NeDO neural optimizer weights once, before any alternative runs, when the
    /// scenario's `options.newton_strategy` uses [`crate::NewtonStrategy::Nedo`].
    ///
    /// # Errors
    /// If the scenario does not use `NewtonStrategy::Nedo`, if weights are already attached, or if
    /// evaluation has already started.
    pub fn set_nedo_weights(&mut self, weights: Arc<NedoWeights>) -> Result<(), Refusal> {
        if !matches!(
            self.scenario.options.newton_strategy,
            crate::NewtonStrategy::Nedo { .. }
        ) {
            return Err(invalid(
                "NeDO weights require scenario.options.newton_strategy to be NewtonStrategy::Nedo",
            ));
        }
        if self.charged_vertex_frames != 0 || self.nedo_weights.is_some() {
            return Err(invalid(
                "NeDO weights are immutable once attached or evaluation starts",
            ));
        }
        self.nedo_weights = Some(weights);
        self.scenario_sha256 = self.compute_scenario_sha256()?;
        Ok(())
    }

    fn compute_scenario_sha256(&self) -> Result<String, Refusal> {
        let desc = self.descriptor();
        match (
            self.motion_path.is_some(),
            desc.get("nedo_weights_sha256").cloned(),
        ) {
            (false, None) => hash(&(self.scenario, &self.body_sha256)),
            (true, None) => hash(&(
                self.scenario,
                &self.body_sha256,
                desc["motion_path"].clone(),
            )),
            (_, Some(weights_sha)) => hash(&(
                self.scenario,
                &self.body_sha256,
                desc["motion_path"].clone(),
                weights_sha,
            )),
        }
    }

    /// Attach endpoint geometry once, before any alternative runs. A setup refusal belongs only
    /// to motion, preserving independent static drape, heat and manufacturing results.
    ///
    /// # Errors
    /// No requested motion, a second attachment or an already-started session.
    pub fn set_motion_path(&mut self, path: Result<motion::Path, Refusal>) -> Result<(), Refusal> {
        let request = self
            .scenario
            .motion
            .as_ref()
            .ok_or_else(|| invalid("no motion requested"))?;
        if self.charged_vertex_frames != 0 || self.motion_path.is_some() {
            return Err(invalid(
                "motion path is immutable once attached or evaluation starts",
            ));
        }
        self.motion_path = Some(path.and_then(|p| {
            p.validate_for(request, self.body)?;
            Ok(p)
        }));
        self.scenario_sha256 = self.compute_scenario_sha256()?;
        Ok(())
    }

    /// Run actual draping, then evaluate each requested heat consumer independently on its new result.
    /// Gating flags are retained: producing numerical output does not mean a settled or qualified fit.
    ///
    /// # Errors
    /// Invalid/budget-exceeding geometry or a production drape refusal. A failed drape produces no
    /// thermal output; independent manufacturing outcomes remain with the composing study.
    pub fn evaluate(
        &mut self,
        pattern: &Pattern,
        mut progress: impl FnMut(&str),
    ) -> Result<Value, Refusal> {
        if matches!(
            self.scenario.options.newton_strategy,
            crate::NewtonStrategy::Nedo { .. }
        ) && self.nedo_weights.is_none()
        {
            return Err(invalid(
                "scenario selected NewtonStrategy::Nedo without calling Session::set_nedo_weights",
            ));
        }
        crate::garment::simulation_scope(pattern)?;
        let casings = elastic_casings(pattern, self.scenario.options.elastic_ea)?;
        let simulated = (!casings.is_empty()).then(|| casings_at_cut_length(pattern, &casings));
        let points = mesh_bound(
            simulated.as_ref().unwrap_or(pattern),
            self.scenario
                .options
                .mesh
                .min_spacing_mm
                .unwrap_or(self.scenario.options.spacing),
            self.scenario.max_mesh_points,
        )?;
        let nominal_frames = self.scenario.options.sew_steps
            + self.scenario.options.drape_steps
            + self.scenario.options.max_settle_steps;
        // A requested retry can run the full production solve. Reserve its complete allowance
        // before the first alternative; nominal animation frame count cannot hide finer work.
        let frames = self
            .scenario
            .options
            .time_subdivision
            .map_or(nominal_frames, |policy| policy.max_trials)
            + FOLD_FRAMES
            + ZIP_FRAMES
            + 4
            + self
                .scenario
                .options
                .static_equilibrium
                .as_ref()
                .map_or(0, crate::run::StaticEquilibriumOptions::vertex_frames);
        let charge = points
            .checked_mul(frames)
            .ok_or_else(|| budget("scenario work overflow"))?;
        self.charged_vertex_frames = self.charged_vertex_frames.saturating_add(charge);
        if self.charged_vertex_frames > self.scenario.max_vertex_frames {
            return Err(budget(
                "aggregate scenario vertex-frame budget exhausted; no drape started",
            ));
        }
        // Motion cannot spend the allowance needed by a later alternative's independent static
        // drape. Reserve its samples, endpoint geometry and trials separately before continuation.
        let motion_admission = self.scenario.motion.as_ref().map(|request| {
            // A planar material mesh has fewer than twice its expanded mesh points in triangles.
            // Optional per-triangle dissipation samples are charged as vertex equivalents too.
            let plastic_capture = request.transient_surface.as_ref()
                .is_some_and(|h| h.plastic_dissipation_heat.is_some())
                || request.transient_coverage.as_ref()
                    .is_some_and(|h| h.plastic_dissipation_heat.is_some());
            let relaxation_capture = request.transient_surface.as_ref()
                .is_some_and(|h| h.relaxation_dissipation_heat.is_some())
                || request.transient_coverage.as_ref()
                    .is_some_and(|h| h.relaxation_dissipation_heat.is_some());
            let bending_capture = request.transient_surface.as_ref()
                .is_some_and(|h| h.bending_plastic_dissipation_heat.is_some())
                || request.transient_coverage.as_ref()
                    .is_some_and(|h| h.bending_plastic_dissipation_heat.is_some());
            let channels = usize::from(plastic_capture) + usize::from(relaxation_capture)
                + usize::from(bending_capture);
            let history_points = points.saturating_mul(2).saturating_mul(channels);
            let geometry_count = self.body.collision.0.len().saturating_add(points);
            // History points bound a mesh not yet triangulated. Reserve their upper bound here,
            // but let the retained sewn topology admit its exact sample budget in motion::evaluate.
            if geometry_count > request.max_sample_vertices {
                return Err(budget("motion cannot retain its initial body and cloth sample"));
            }
            let count = geometry_count.saturating_add(history_points);
            let samples = count.saturating_mul(request.max_trials + 1)
                .min(request.max_sample_vertices);
            let mut endpoint_copies = if self.scenario.surface.is_some() || self.scenario.coverage.is_some() {
                7 * request.keyframes.len()
            } else {
                0
            };
            if self.scenario.vapor_surface.is_some() {
                endpoint_copies += 4 * request.keyframes.len();
            }
            if self.scenario.vapor_coverage.is_some() {
                // Source/body arrays appear in both the frozen request and replay text;
                // reserve additional copies for their retained projection and source geometry.
                endpoint_copies += 4 * request.keyframes.len();
            }
            // Endpoint heat receipts duplicate geometry; final velocities retain one more array.
            let history_copies = if request.vapor_coverage_history.is_some() { 4 } else { 0 };
            let retained = samples.saturating_mul(1 + history_copies)
                .saturating_add(count.saturating_mul(endpoint_copies + 1));
            let work = samples.saturating_mul(8).max(retained);
            let total_work = self.charged_motion_frames.saturating_add(work);
            let total_trials = self.charged_motion_trials.saturating_add(request.max_trials);
            let total_retained = self.charged_motion_vertices.saturating_add(retained);
            if total_work > self.scenario.max_vertex_frames
                || total_trials > self.scenario.max_motion_trials
                || total_retained > motion::MAX_RETAINED_VERTICES
            {
                return Err(budget("aggregate motion trial, work or retained-geometry budget exhausted; no motion started"));
            }
            self.charged_motion_frames = total_work;
            self.charged_motion_trials = total_trials;
            self.charged_motion_vertices = total_retained;
            Ok((work, retained))
        });
        let strain_admission = self
            .scenario
            .material_strain
            .as_ref()
            .map(|request| self.strain_budget.reserve(request));
        let contact_load_admission = self
            .scenario
            .contact_loads
            .as_ref()
            .map(|request| self.contact_load_budget.reserve(request));
        let mut run = drape_with_nedo(
            pattern,
            &self.scenario.fit_spec,
            self.body,
            &self.scenario.options,
            self.nedo_weights.clone(),
            &mut progress,
        )?;
        let mut material_strain = self.scenario.material_strain.as_ref().map(|request| {
            strain_admission.expect("requested strain consumer has admission")?;
            strain::History::new(request, &run)
        });
        let mut contact_loads = self.scenario.contact_loads.as_ref().map(|request| {
            contact_load_admission.expect("requested contact loads have admission")?;
            contact_loads::History::new(request, &run)
        });
        let surface = self
            .scenario
            .surface
            .as_ref()
            .map_or_else(omitted, |conditions| {
                outcome(conditions.evaluate(&run.report))
            });
        let coverage = self
            .scenario
            .coverage
            .as_ref()
            .map_or_else(omitted, |policy| {
                outcome(coverage_at(policy, &run.report, self.body.collision))
            });
        let vapor = self
            .scenario
            .vapor_surface
            .as_ref()
            .map(|conditions| outcome(conditions.evaluate(&run.report)));
        let positions_sha256 = hash(&run.scene.solver.x)?;
        // Exact resolved placement data disambiguates callers with equal skins but different frames.
        let placements: Vec<_> = run.scene.placements.iter().map(|p| {
            let mut placement = json!({
                "frame":{"origin":p.frame.origin,"up":p.frame.up,"front":p.frame.front,"lat":p.frame.lat},
                "h0":p.h0,"radius":p.radius,"theta_deg":p.theta_deg,"x0":p.x0,
                "mirrored":p.mirrored,"own_side":p.own_side});
            if p.own_side_left {
                placement["own_side_left"] = json!(true);
            }
            if let Some(n) = p.flutes {
                placement["flutes"] = json!(n);
            }
            if let Some(s) = p.hem_lift {
                placement["hem_lift"] = json!({"crotch_y":s.crotch_y,"hem_y":s.hem_y,"lift":s.lift});
            }
            placement
        }).collect();
        let mut result = json!({"schema":"ftx-drape-scenario-result/1", "pattern_sha256":hash(pattern.raw())?,
            "scenario_sha256":self.scenario_sha256,"body_geometry_sha256":self.body_sha256,
            "placements_sha256":hash(&placements)?,"placements":placements,
            "positions_sha256":positions_sha256,"positions_m":run.scene.solver.x,
            "triangles":run.scene.solver.model.membranes.iter().map(|t| t.v).collect::<Vec<_>>(),
            "metrics":{"cloth_mass_kg":run.report["mass_kg"],
                "simulation_gating_clear":run.gating().is_empty(),
                "independent_surface_power_w":surface["result"]["steady"]["power_w"],
                "body_coverage_power_w":coverage["result"]["steady"]["power_w"]},
            "drape":run.report,"surface":surface,"coverage":coverage,
            "charged_vertex_frames":charge,"physical_validation_claim":false,
            "comfort_claim":false,"hardware_execution_authorized":false,
            "note":"Heat is evaluated on this final computed frame even when drape flags require review. No scalar ranking or empirical fit/whole-wearer claim is made."});
        if let Some(history) = &material_strain {
            result["material_strain_ownership"] = json!({
                "instances":run.scene.mesh.instances,
                "triangle_instance":run.scene.triangle_owner});
            if let Ok(history) = history
                && let Some(triangles) = history.rest_triangles_mm()
            {
                result["material_strain_ownership"]["rest_triangles_mm"] = json!(triangles);
            }
            result["material_strain"] = outcome(
                history
                    .as_ref()
                    .map(|history| history.report(false))
                    .map_err(Clone::clone),
            );
        }
        if let Some(history) = &contact_loads {
            result["contact_load_ownership"] = json!({"instances":run.scene.mesh.instances,
                "triangle_instance":run.scene.triangle_owner});
            if let Ok(history) = history
                && let Some(triangles) = history.rest_triangles_mm()
            {
                result["contact_load_ownership"]["rest_triangles_mm"] = json!(triangles);
            }
            result["contact_loads"] = outcome(
                history
                    .as_ref()
                    .map(|history| history.report(false))
                    .map_err(Clone::clone),
            );
        }
        if let Some(policy) = &self.scenario.vapor_coverage {
            result["vapor_coverage"] =
                outcome(vapor_coverage_at(policy, &run, self.body.collision));
        }
        if let Some(vapor) = vapor {
            result["metrics"]["independent_vapor_potential_heat_flow_w"] =
                vapor["result"]["potential_heat_flow_w"].clone();
            result["metrics"]["independent_vapor_potential_mass_flow_kg_s"] =
                vapor["result"]["potential_mass_flow_kg_s"].clone();
            result["vapor_surface"] = vapor;
        }
        if let Some(request) = &self.scenario.motion {
            result["motion"] = outcome((|| {
                let (work, retained) = motion_admission.expect("requested motion has admission")?;
                let mut moved = match &self.motion_path {
                    Some(Ok(path)) => motion::evaluate(
                        request,
                        path,
                        self.scenario,
                        self.body,
                        &mut run,
                        &mut self.heat_budget,
                        material_strain.take(),
                        contact_loads.take(),
                        progress,
                    ),
                    Some(Err(refusal)) => Err(refusal.clone()),
                    None => Err(invalid(
                        "motion needs prepared endpoint meshes from the same body shape",
                    )),
                }?;
                moved["reserved_vertex_frames"] = json!(work);
                moved["reserved_retained_vertices"] = json!(retained);
                moved["reserved_trials"] = json!(request.max_trials);
                Ok(moved)
            })());
        }
        Ok(result)
    }
}

fn vapor_coverage_at(
    policy: &VaporCoverage,
    run: &crate::run::DrapeRun,
    body: (&[ftx_core::Vec3], &[[usize; 3]]),
) -> Result<Value, Refusal> {
    vapor_coverage_request(policy, run, body)?.evaluate()
}

fn vapor_coverage_request(
    policy: &VaporCoverage,
    run: &crate::run::DrapeRun,
    body: (&[ftx_core::Vec3], &[[usize; 3]]),
) -> Result<crate::vapor::coverage::Request, Refusal> {
    use crate::vapor::coverage::{Map, Request, Source};
    let mut seen = BTreeSet::new();
    if policy.body_triangle_ids.is_empty()
        || policy.body_triangle_ids.len() > 4096
        || policy
            .body_triangle_ids
            .iter()
            .any(|&i| i >= body.1.len() || !seen.insert(i))
    {
        return Err(invalid(
            "vapor coverage needs 1..4096 unique current collision-body triangle IDs",
        ));
    }
    Ok(Request {
        schema: "ftx-vapor-coverage/1".into(),
        source: Source::from_scene(&run.scene, &run.report["material"])?,
        map: Map {
            body_positions_m: body.0.to_vec(),
            body_triangles: policy
                .body_triangle_ids
                .iter()
                .map(|&i| body.1[i])
                .collect(),
            instance_layers: policy.instance_layers.clone(),
            settings: policy.settings.clone(),
        },
        conditions: policy.conditions.clone(),
    })
}

fn coverage_at(
    policy: &Coverage,
    report: &Value,
    body: (&[ftx_core::Vec3], &[[usize; 3]]),
) -> Result<Value, Refusal> {
    let mut seen = BTreeSet::new();
    if policy.body_triangle_ids.is_empty()
        || policy.body_triangle_ids.len() > 4096
        || policy
            .body_triangle_ids
            .iter()
            .any(|&i| i >= body.1.len() || !seen.insert(i))
    {
        return Err(invalid(
            "coverage needs 1..4096 unique current collision-body triangle IDs",
        ));
    }
    coverage::Request {
        schema: "ftx-steady-coverage-request/1".into(),
        report: report.clone(),
        map: coverage::Map {
            body_positions_m: body.0.to_vec(),
            body_triangles: policy
                .body_triangle_ids
                .iter()
                .map(|&i| body.1[i])
                .collect(),
            instance_layers: policy.instance_layers.clone(),
            settings: policy.settings.clone(),
        },
        conditions: policy.conditions.clone(),
        thermal_bridges: policy.thermal_bridges.clone(),
    }
    .evaluate()
}

// Conservative admission bound BEFORE the reference mesher allocates its spacing-dependent arrays.
// Count all lattice candidates, not only interior hits. Seam subdivision is bounded by both side
// lengths plus junction/notch breaks; charge the full seam count to every participating edge.
fn mesh_bound(pattern: &Pattern, spacing: f64, limit: usize) -> Result<usize, Refusal> {
    let mut bounds = BTreeMap::new();
    let mut boundary = 0.0;
    let mut lattice = 0.0;
    let mut edge_count = 0usize;
    for inst in &pattern.instances {
        let piece = &pattern.raw()["pieces"][inst.piece_index];
        if piece["sim"] == false || !piece.get("placement").is_some_and(truthy) {
            continue;
        }
        edge_count = edge_count.saturating_add(inst.edges.len());
        if edge_count > 4096 || bounds.len() >= 128 {
            return Err(budget("scenario outline budget exceeded"));
        }
        let mut lo = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut hi = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for edge in &inst.edges {
            let pts = inst
                .edge_dense(&edge.id, EDGE_DENSE)
                .map_err(|e| invalid(e.to_string()))?;
            for p in &pts {
                if !p.is_finite() {
                    return Err(invalid("nonfinite scenario outline"));
                }
                lo.x = lo.x.min(p.x);
                lo.y = lo.y.min(p.y);
                hi.x = hi.x.max(p.x);
                hi.y = hi.y.max(p.y);
            }
            boundary += (polyline_length(&pts) / spacing).ceil().max(1.0) + 1.0;
        }
        // Resampled boundary points lie within these dense-polyline bounds.
        lattice += (((hi.x - lo.x) / spacing).ceil() + 2.0)
            * (((hi.y - lo.y) / (spacing * 0.866)).ceil() + 2.0);
        bounds.insert(inst.id.as_str(), inst.edges.len());
    }
    for seam in pattern.seams() {
        let (Some(a), Some(b)) = (seam.side_ref("a"), seam.side_ref("b")) else {
            continue;
        };
        let active = |s: &str| bounds.contains_key(s.split('/').next().unwrap_or(s));
        if !active(a) || !active(b) {
            continue;
        }
        let (pa, ja) = pattern
            .side_polyline(a)
            .map_err(|e| invalid(e.to_string()))?;
        let (pb, jb) = pattern
            .side_polyline(b)
            .map_err(|e| invalid(e.to_string()))?;
        let na = pattern
            .notch_fractions(a)
            .map_err(|e| invalid(e.to_string()))?;
        let nb = pattern
            .notch_fractions(b)
            .map_err(|e| invalid(e.to_string()))?;
        let (_, ea) = pattern.side(a).map_err(|e| invalid(e.to_string()))?;
        let (_, eb) = pattern.side(b).map_err(|e| invalid(e.to_string()))?;
        let count = ((polyline_length(&pa) + polyline_length(&pb)) / spacing).ceil()
            + (ja.len() + jb.len() + na.len() + nb.len() + 4) as f64;
        boundary += count * (ea.len() + eb.len()) as f64;
    }
    let bound = boundary + lattice;
    if !bound.is_finite() || bound < 3.0 || bound > limit as f64 {
        return Err(budget(
            "scenario conservative mesh bound exceeded; coarsen spacing or raise max_mesh_points",
        ));
    }
    Ok(bound.ceil() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_wind_uses_actual_scenario_drag_during_preflight() {
        let mut scenario: Scenario = serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-scenario.json"
        ))
        .unwrap();
        scenario.motion = Some(
            serde_json::from_value(json!({
                "schema": "ftx-drape-motion/1",
                "keyframes": [{"time_s": 0.002, "arm_abduction_deg": 35.0}],
                "max_step_s": 0.001,
                "max_trials": 4,
                "max_pairs": 1000,
                "air_velocity_schedule_m_s": [[2.0, 0.0, 0.0]]
            }))
            .unwrap(),
        );
        scenario.options.damping.air_drag = None;
        let missing_drag = scenario.validate().unwrap_err();
        assert!(missing_drag.message.contains("air_drag"));

        scenario.options.damping.air_drag = Some(crate::damping::AirDrag::standard());
        scenario.validate().unwrap();
        let encoded = serde_json::to_value(&scenario).unwrap();
        assert_eq!(
            encoded["motion"]["air_velocity_schedule_m_s"],
            json!([[2.0, 0.0, 0.0]])
        );

        let drag = scenario.options.damping.air_drag.as_mut().unwrap();
        drag.rho_air_kg_m3 = f64::MAX;
        drag.c_normal = f64::MAX;
        // The initial still-air law remains admitted. Its scheduled nonzero boundary must
        // be refused here, without constructing a body, meshing or starting a solver.
        scenario.options.validate().unwrap();
        assert!(scenario.validate().is_err());
        scenario.motion.as_mut().unwrap().air_velocity_schedule_m_s = None;
        scenario.validate().unwrap();
    }

    #[test]
    fn session_body_identity_binds_actual_arm_pose_and_ignores_overridden_fallback_angle() {
        use crate::start::PartFrame;
        use ftx_body::drape::ArmPose;
        use ftx_core::Vec3;

        struct StubFrames;
        impl crate::scene::PartFrames for StubFrames {
            fn frame(&self, _: &str) -> Option<PartFrame> {
                None
            }
            fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
                None
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                0.0
            }
        }

        let scenario: Scenario = serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-scenario.json"
        ))
        .unwrap();
        let verts = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.1, 0.0, 0.0),
            Vec3::new(0.0, 0.1, 0.0),
        ];
        let tris = [[0, 1, 2]];
        let frames = StubFrames;
        let make_body = |arm_deg, arm_pose| DrapeBody {
            frames: &frames,
            collision: (&verts, &tris),
            display: (&verts, &tris),
            arm_deg,
            arm_pose,
        };

        let legacy_35 = Session::new(&scenario, &make_body(35.0, None))
            .unwrap()
            .descriptor();
        let equal_35 = Session::new(
            &scenario,
            &make_body(
                50.0,
                Some(ArmPose {
                    left_abduction_deg: 35.0,
                    right_abduction_deg: 35.0,
                }),
            ),
        )
        .unwrap()
        .descriptor();
        assert_eq!(
            equal_35["body_geometry_sha256"],
            legacy_35["body_geometry_sha256"]
        );
        assert_eq!(equal_35["scenario_sha256"], legacy_35["scenario_sha256"]);

        let asym_a = Session::new(
            &scenario,
            &make_body(
                35.0,
                Some(ArmPose {
                    left_abduction_deg: 20.0,
                    right_abduction_deg: 80.0,
                }),
            ),
        )
        .unwrap()
        .descriptor();
        let asym_b = Session::new(
            &scenario,
            &make_body(
                50.0,
                Some(ArmPose {
                    left_abduction_deg: 20.0,
                    right_abduction_deg: 80.0,
                }),
            ),
        )
        .unwrap()
        .descriptor();
        let asym_swapped = Session::new(
            &scenario,
            &make_body(
                35.0,
                Some(ArmPose {
                    left_abduction_deg: 80.0,
                    right_abduction_deg: 20.0,
                }),
            ),
        )
        .unwrap()
        .descriptor();
        assert_eq!(
            asym_a["body_geometry_sha256"],
            asym_b["body_geometry_sha256"]
        );
        let asym_zero = Session::new(
            &scenario,
            &make_body(
                35.0,
                Some(ArmPose {
                    left_abduction_deg: 0.0,
                    right_abduction_deg: 80.0,
                }),
            ),
        )
        .unwrap()
        .descriptor();
        let asym_neg_zero = Session::new(
            &scenario,
            &make_body(
                35.0,
                Some(ArmPose {
                    left_abduction_deg: -0.0,
                    right_abduction_deg: 80.0,
                }),
            ),
        )
        .unwrap()
        .descriptor();
        assert_eq!(
            asym_zero["body_geometry_sha256"],
            asym_neg_zero["body_geometry_sha256"]
        );
        assert_ne!(
            asym_a["body_geometry_sha256"],
            legacy_35["body_geometry_sha256"]
        );
        assert_ne!(
            asym_a["body_geometry_sha256"],
            asym_swapped["body_geometry_sha256"]
        );

        assert!(Session::new(&scenario, &make_body(f64::NAN, None)).is_err());
        assert!(
            Session::new(
                &scenario,
                &make_body(
                    35.0,
                    Some(ArmPose {
                        left_abduction_deg: -1.0,
                        right_abduction_deg: 35.0,
                    })
                )
            )
            .is_err()
        );
    }
}
