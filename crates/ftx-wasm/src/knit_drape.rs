//! Local KnitDoc draping on the selected Anny body, with the shared source-bound solver.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ftx_body::{AnnyData, AnnyModel, FootCollider, HandCollider, Pose, SkinningMode};
use ftx_core::{Refusal, RefusalCode, Vec3, receipt::sha256_hex};
use ftx_drape::cloth::local_patch_audit::{LocalPatchAuditConfig, audit_flagged_patch};
use ftx_drape::knit::{
    KnitDrapeOptions, KnitSurfacePlacement, KnitSurfaceSide, KnitSurfaceTopology,
    audit_solver_knit_patch, drape_knit_doc_with_nedo, mesh_knit_doc, validate_knit_drape_inputs,
};
use ftx_drape::nedo::NedoWeights;
use ftx_drape::run::DrapeOptions;
use ftx_drape::stepping::SubdivisionOptions;
use ftx_drape::study::fitted::{BodyRequest, FittedBody};
use ftx_drape::{
    AdaptiveBarrierPolicy, BendingModel, DampingOptions, NewtonStrategy, TimeIntegrator,
};
use ftx_pattern::knit::{Bed, KnitDoc, LoopKind};
use ftx_pattern::material_catalog::Selection;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const MAX_REQUEST_BYTES: usize = 32 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: usize = 16 * 1024 * 1024;
const MAX_MODEL_BYTES: usize = 256 * 1024 * 1024;
const MAX_STEPS: usize = 512;
const MAX_VERTICES: usize = 12_000;
const MAX_VERTEX_FRAMES: usize = 500_000;
const MAX_ARTIFACT_BYTES: usize = 64 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 96 * 1024 * 1024;

/// Physical schedule and numerical controls. Material sources own thickness and friction.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KnitDrapeSettings {
    /// Zero-gravity preparation intervals, without claiming seam closure.
    pub sew_steps: usize,
    /// Requested gravity intervals.
    pub drape_steps: usize,
    /// Additional gravity intervals until the shared quiet-tail criterion is met.
    pub max_settle_steps: usize,
    /// Duration of each physical interval in seconds.
    pub step_s: f64,
    /// Newton correction speed tolerance in metres per second.
    pub newton_tolerance_m_s: f64,
    /// Enable cloth self-contact using the selected source's thickness and friction.
    pub self_contact: bool,
    /// Nonlinear globalization and linear-solve strategy (omitted when legacy `ProjectedNewton`).
    #[serde(default, skip_serializing_if = "NewtonStrategy::is_default")]
    pub newton_strategy: NewtonStrategy,
    /// Structural time-integration scheme (omitted when legacy `ImplicitEuler`).
    #[serde(default, skip_serializing_if = "TimeIntegrator::is_default")]
    pub integrator: TimeIntegrator,
    /// Hinge bending formulation (omitted when legacy `Quadratic`).
    #[serde(default, skip_serializing_if = "BendingModel::is_default")]
    pub bending_model: BendingModel,
    /// Opt-in aerodynamic drag and SE(3)-invariant Rayleigh internal damping (omitted when disabled).
    #[serde(default, skip_serializing_if = "DampingOptions::is_default")]
    pub damping: DampingOptions,
    /// Opt-in Li et al. (2020) adaptive IPC barrier stiffness scaling (`None` preserves fixed `kappa`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptive_barrier: Option<AdaptiveBarrierPolicy>,
    /// Opt-in automatic step-halving when a physical interval hits contact or Newton difficulty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub time_subdivision: bool,
}

impl Default for KnitDrapeSettings {
    fn default() -> Self {
        let options = DrapeOptions::default();
        Self {
            sew_steps: options.sew_steps,
            drape_steps: options.drape_steps,
            max_settle_steps: options.max_settle_steps,
            step_s: options.step,
            newton_tolerance_m_s: options.tol,
            self_contact: true,
            newton_strategy: options.newton_strategy,
            integrator: options.integrator,
            bending_model: options.bending_model,
            damping: options.damping,
            adaptive_barrier: options.adaptive_barrier,
            time_subdivision: false,
        }
    }
}

impl KnitDrapeSettings {
    fn options(self, vertices: usize) -> Result<DrapeOptions, Refusal> {
        let steps = self
            .sew_steps
            .checked_add(self.drape_steps)
            .and_then(|value| value.checked_add(self.max_settle_steps))
            .filter(|value| *value <= MAX_STEPS)
            .ok_or_else(|| budget("knit browser drape exceeds 512 physical intervals"))?;
        if steps
            .checked_add(1)
            .and_then(|frames| frames.checked_mul(vertices))
            .is_none_or(|count| count > MAX_VERTEX_FRAMES)
        {
            return Err(budget(
                "knit browser drape exceeds 500,000 retained vertex-frames; no stitches or time intervals were dropped",
            ));
        }
        let strategy_within_budget = match self.newton_strategy {
            NewtonStrategy::ProjectedNewton => true,
            NewtonStrategy::AdaptiveIlu {
                pcg_iters,
                max_shifts,
            } => pcg_iters <= 256 && max_shifts <= 16,
            NewtonStrategy::TrustRegionSteihaug { cg_iters, .. } => cg_iters <= 4096,
            NewtonStrategy::Nedo { iterations, .. } => (1..=128).contains(&iterations),
            NewtonStrategy::SubspaceVbd {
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
        if !strategy_within_budget {
            return Err(budget(
                "configured knit newton_strategy exceeds the browser solver work budget",
            ));
        }
        let defaults = DrapeOptions::default();
        let options = DrapeOptions {
            sew_steps: self.sew_steps,
            drape_steps: self.drape_steps,
            max_settle_steps: self.max_settle_steps,
            step: self.step_s,
            tol: self.newton_tolerance_m_s,
            self_contact: self.self_contact.then_some(defaults.contact),
            newton_strategy: self.newton_strategy,
            integrator: self.integrator,
            bending_model: self.bending_model,
            damping: self.damping,
            adaptive_barrier: self.adaptive_barrier,
            time_subdivision: self.time_subdivision.then(SubdivisionOptions::default),
            ..defaults
        };
        options.validate()?;
        Ok(options)
    }
}

/// Complete source documents stay raw strings across the JavaScript boundary.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitDrapeRequest {
    /// Original `ftx-knit/1` document.
    pub pattern_json: String,
    /// Original source-bearing material `Selection`, with explicit estimate consent if needed.
    pub material_json: String,
    /// Original measurement evidence; record-bearing fused caches are recomputed.
    pub measurements_json: String,
    /// Explicit permission to fill missing record-bearing measurements from chart priors.
    /// Target-only inputs retain their authored values and provenance unchanged.
    #[serde(default)]
    pub use_priors: bool,
    /// Optional accepted shape for the exact supplied model. Invalid reports never refit.
    pub body_fit_json: Option<String>,
    /// Independently requested drape pose; accepted image-frame poses are never reused.
    #[serde(default = "default_arm_angle")]
    pub arm_abduction_deg: f64,
    /// Skinning operator (`"lbs"` default; `"dqs"` opt-in dual-quaternion linear blending).
    #[serde(default)]
    pub skinning: SkinningMode,
    /// Hand collider cut (`"wrist"` default knit-scenario cap; `"palm"`, `"knuckle"`, `"full"`, or `"convex"`).
    #[serde(default = "default_hand_collider_wrist")]
    pub hand_collider: HandCollider,
    /// Foot collider cut (`"ankle"` default knit-scenario cap; `"convex"` encloses each foot in a closed hull).
    #[serde(default = "default_foot_collider_ankle")]
    pub foot_collider: FootCollider,
    /// Bounded physical schedule and explicit self-contact choice.
    #[serde(default)]
    pub settings: KnitDrapeSettings,
    /// Optional continuum diagnostic on `all`, `boundary`, or `selvedge` triangles.
    pub audit_patch: Option<String>,
    /// Optional Kirchhoff–Love Rung-1 Cosserat local yarn patch zoom (`all`, `boundary`,
    /// `selvedge`, or `cable`; `Evidence::Estimate` reference worsted yarn mechanics).
    #[serde(default)]
    pub audit_patch_rung1: Option<String>,
    /// Deterministic ZIP timestamp, matching the ordinary knitting export default.
    #[serde(default = "crate::knit::default_created")]
    pub created: String,
}

fn default_arm_angle() -> f64 {
    Pose::A_POSE_DEG
}

fn default_hand_collider_wrist() -> HandCollider {
    HandCollider::Wrist
}

fn default_foot_collider_ankle() -> FootCollider {
    FootCollider::Ankle
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn budget(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::BudgetExceeded, message)
}

fn parse<T: DeserializeOwned>(text: &str, label: &str) -> Result<T, Refusal> {
    serde_json::from_str(text).map_err(|error| invalid(format!("{label}: {error}")))
}

fn pretty(value: &impl Serialize) -> Result<String, Refusal> {
    serde_json::to_string_pretty(value).map_err(|error| invalid(error.to_string()))
}

fn obj(vertices: &[Vec3], triangles: &[[usize; 3]]) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for vertex in vertices {
        let _ = writeln!(output, "v {} {} {}", vertex.x, vertex.y, vertex.z);
    }
    for triangle in triangles {
        let _ = writeln!(
            output,
            "f {} {} {}",
            triangle[0] + 1,
            triangle[1] + 1,
            triangle[2] + 1
        );
    }
    output
}

#[derive(Serialize)]
struct BodyMesh<'a> {
    vertices_m: &'a [Vec3],
    triangles: &'a [[usize; 3]],
}

#[derive(Serialize)]
struct GarmentMesh<'a> {
    triangles: &'a [[usize; 3]],
    frames_m: &'a [Vec<Vec3>],
    stitch_ids: Vec<u32>,
}

#[derive(Serialize)]
struct Mesh<'a> {
    body: BodyMesh<'a>,
    garment: GarmentMesh<'a>,
}

#[derive(Serialize)]
struct Response<'a> {
    report: &'a Value,
    report_json: &'a str,
    receipt_json: &'a str,
    surface_json: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    patch_audit_json: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    patch_audit_rung1_json: Option<&'a str>,
    mesh: Mesh<'a>,
    files: Vec<Value>,
    archive_base64: String,
    archive_sha256: String,
    hardware_execution_authorized: bool,
    physical_knitting_validated: bool,
    fit_claimed: bool,
}

/// Drape the actual source stitch surface on a fitted or accepted Anny body, entirely in memory.
/// The same material, surface, contact, hysteresis and settling authorities serve the native CLI.
/// The result retains every nominal frame, exact source strings and a sealed continuum receipt.
///
/// # Errors
/// Input/work budgets, malformed or stale sources, unavailable material evidence, unsupported stitch
/// topology, invalid body geometry, intersecting or jammed starts, and failed nonlinear solves.
pub fn knit_drape_json(request_json: &str, model_bytes: &[u8]) -> Result<String, Refusal> {
    knit_drape_json_with_nedo(request_json, model_bytes, None)
}

/// As [`knit_drape_json`], optionally supplying validated local NeDO weights when
/// `request.settings.newton_strategy` uses [`NewtonStrategy::Nedo`].
///
/// # Errors
/// As [`knit_drape_json`], plus immediate fail-closed refusal (before loading the body model) when
/// `NewtonStrategy::Nedo` is requested without weights.
pub fn knit_drape_json_with_nedo(
    request_json: &str,
    model_bytes: &[u8],
    nedo_weights: Option<Arc<NedoWeights>>,
) -> Result<String, Refusal> {
    if request_json.len() > MAX_REQUEST_BYTES || model_bytes.len() > MAX_MODEL_BYTES {
        return Err(budget(
            "knit drape request/model exceeds its 32/256 MiB input budget",
        ));
    }
    let request: KnitDrapeRequest = parse(request_json, "knit drape request")?;
    if [
        Some(&request.pattern_json),
        Some(&request.material_json),
        Some(&request.measurements_json),
        request.body_fit_json.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|text| text.len() > MAX_DOCUMENT_BYTES)
    {
        return Err(budget("knit drape source exceeds 16 MiB per document"));
    }
    if let Some(zone) = request.audit_patch.as_deref()
        && !matches!(zone, "all" | "boundary" | "selvedge")
    {
        return Err(invalid("audit_patch must be all, boundary, or selvedge"));
    }
    if let Some(zone) = request.audit_patch_rung1.as_deref()
        && !matches!(zone, "all" | "boundary" | "selvedge" | "cable")
    {
        return Err(invalid(
            "audit_patch_rung1 must be all, boundary, selvedge, or cable",
        ));
    }
    let doc: KnitDoc = parse(&request.pattern_json, "knit pattern")?;
    let options = request.settings.options(doc.stitches.len())?;
    if matches!(options.newton_strategy, NewtonStrategy::Nedo { .. }) && nedo_weights.is_none() {
        return Err(invalid(
            "knit drape selected NewtonStrategy::Nedo without loading local NeDO weights",
        )
        .repair("Load a local `.ftxnedo` or `NEDW` file via `knit_drape_with_nedo`."));
    }
    // Fail on unsupported branch/short-row/cable topology before loading the large body model.
    mesh_knit_doc(&doc, MAX_VERTICES)?;
    let selection: Selection = parse(&request.material_json, "knit material selection")?;
    let material = ftx_pattern::textile_import::resolve_fabric(&json!({"material":selection}))?
        .ok_or_else(|| invalid("knit draping requires a source-bearing material selection"))?;
    if material.coupled_knit()?.is_none() {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "selected material has no coupled knit constitutive law",
        ));
    }
    let knit_options = KnitDrapeOptions {
        drape_opts: options,
        material: material.clone(),
    };
    validate_knit_drape_inputs(&doc, &knit_options)?;
    let raw_measurements: Value = parse(&request.measurements_json, "measurements")?;
    if raw_measurements["records"]
        .as_array()
        .is_some_and(|records| records.len() > 4096)
    {
        return Err(budget("knit drape source exceeds 4096 measurement records"));
    }
    let measurements = if raw_measurements.get("records").is_some() {
        ftx_measure::fuse(&raw_measurements, request.use_priors)?
    } else {
        raw_measurements
    };
    let mut body_input = json!({
        "schema":"ftx-scenario-body/1", "measurements":measurements,
        "arm_abduction_deg":request.arm_abduction_deg,
    });
    if !request.skinning.is_lbs() {
        body_input["skinning"] = json!(request.skinning);
    }
    if !request.hand_collider.is_wrist() {
        body_input["hand_collider"] = json!(request.hand_collider);
    }
    if !request.foot_collider.is_ankle() {
        body_input["foot_collider"] = json!(request.foot_collider);
    }
    if let Some(report) = &request.body_fit_json {
        body_input["accepted_body_fit"] = parse::<Value>(report, "accepted body fit")?;
    }
    let body_request = BodyRequest::read(&body_input)?;
    let model_sha256 = sha256_hex(model_bytes);
    let model = AnnyModel::from_data(AnnyData::from_bytes(model_bytes, true)?)?;
    let fitted = FittedBody::prepare(&model, &model_sha256, &body_request)?;
    // The selected collider and frames own what the solve needs; release model tensors first.
    drop(model);
    let body = fitted.body();
    let result = drape_knit_doc_with_nedo(&doc, &body, &knit_options, nedo_weights)?;
    let patch = request
        .audit_patch
        .as_deref()
        .map(|zone| {
            audit_solver_knit_patch(
                &result.solver,
                zone,
                &material,
                doc.gauge.blocked_wale_pitch_mm() * 0.001,
            )
        })
        .transpose()?;
    let patch_rung1 = request
        .audit_patch_rung1
        .as_deref()
        .map(|zone| {
            audit_flagged_patch(
                &result,
                &doc,
                zone,
                &LocalPatchAuditConfig::reference_worsted_estimate(),
            )
        })
        .transpose()?;
    let receipt = &result.assessment.receipt;
    let receipt_json = pretty(receipt)?;
    let surface_json = pretty(&result.surface)?;
    let source = json!({
        "request_sha256":sha256_hex(request_json.as_bytes()),
        "pattern_source_sha256":sha256_hex(request.pattern_json.as_bytes()),
        "material_source_sha256":sha256_hex(request.material_json.as_bytes()),
        "measurements_sha256":sha256_hex(request.measurements_json.as_bytes()),
        "use_priors":request.use_priors,
        "body_fit_source_sha256":request.body_fit_json.as_ref().map(|text|sha256_hex(text.as_bytes())),
        "model_sha256":model_sha256,
    });
    let scope = if patch_rung1.is_some() {
        "Source-loop continuum mechanics on the selected model body plus an Evidence::Estimate local Kirchhoff-Love Rung-1 yarn patch zoom; the exact gauge is authored, not independently swatch-qualified by this consumer. No empirical validation, physical dressing or wearer-fit claim."
    } else {
        "Source-loop continuum mechanics on the selected model body; the exact gauge is authored, not independently swatch-qualified by this consumer. No yarn-resolved audit, empirical validation, physical dressing or wearer-fit claim."
    };
    let mut report = json!({
        "schema":"ftx-knit-drape/1", "pattern_schema":ftx_pattern::knit::KNIT_SCHEMA,
        "pattern_name":doc.name, "pattern_sha256":receipt.pattern_sha256,
        "wearer_age_class":doc.wearer_age_class,
        "material_sha256":receipt.material_sha256, "material":result.material_report,
        "source":source, "body":fitted.report, "settings":request.settings,
        "is_tubular":result.is_tubular,
        "surface":{"file":"knit_surface.json","sha256":sha256_hex(surface_json.as_bytes()),
            "pattern_sha256":result.surface.pattern_sha256,"topology":result.surface.topology,
            "placement":result.surface.placement,
            "vertices":result.surface.vertices.len(),"triangles":result.surface.triangles.len(),
            "boundary_loops":result.surface.boundary_loops.len(),
            "course_growth_upward":result.surface.course_growth_upward},
        "course_range":result.course_range,"wale_range":result.wale_range,
        "steps_run":result.steps_run,"sew_steps_run":result.sew_steps_run,
        "drape_steps_run":result.drape_steps_run,"quiet_gravity_steps":result.quiet_gravity_steps,
        "newton_iterations":result.newton_iterations,"unconverged_steps":result.unconverged_steps,
        "max_speed_m_s":result.max_speed_m_s,"settled":result.settled,
        "flags":receipt.gating_flags,"gating":receipt.gating_flags,
        "drape_uncertainty_receipt":receipt,"receipt_sha256":receipt.payload_sha256,
        "patch_audit":patch,"complete_knit_assessment":false,
        "swatch_qualification_checked":false,
        "scope":scope,
        "hardware_execution_authorized":false,"physical_knitting_validated":false,"fit_claimed":false,
    });
    if let Some(nedo) = result.numerical_nedo_json(knit_options.drape_opts.newton_strategy) {
        report["numerical"] = json!({ "nedo": nedo });
    }
    if let Some(audit) = &patch_rung1 {
        report["patch_audit_rung1"] = json!(audit);
    }
    let report_json = pretty(&report)?;
    let mesh = Mesh {
        body: BodyMesh {
            vertices_m: body.display.0,
            triangles: body.display.1,
        },
        garment: GarmentMesh {
            triangles: &result.triangles,
            frames_m: &result.frames,
            stitch_ids: result
                .surface
                .vertices
                .iter()
                .map(|vertex| vertex.stitch_id)
                .collect(),
        },
    };
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("sim_report.json".into(), report_json.as_bytes().to_vec()),
        (
            "drape_uncertainty_receipt.json".into(),
            receipt_json.as_bytes().to_vec(),
        ),
        ("knit_surface.json".into(), surface_json.as_bytes().to_vec()),
        (
            "trajectory.json".into(),
            serde_json::to_vec(&mesh).map_err(|error| invalid(error.to_string()))?,
        ),
        (
            "garment.obj".into(),
            obj(&result.solver.x, &result.triangles).into_bytes(),
        ),
        (
            "body.obj".into(),
            obj(body.display.0, body.display.1).into_bytes(),
        ),
        (
            "request.source.json".into(),
            request_json.as_bytes().to_vec(),
        ),
        (
            "pattern.source.json".into(),
            request.pattern_json.into_bytes(),
        ),
        (
            "material.source.json".into(),
            request.material_json.into_bytes(),
        ),
        (
            "material.selection.json".into(),
            pretty(&material.frozen_selection())?.into_bytes(),
        ),
        (
            "measurements.source.json".into(),
            request.measurements_json.into_bytes(),
        ),
        (
            "measurements.fused.json".into(),
            pretty(&body_request.measurements)?.into_bytes(),
        ),
    ];
    if let Some(text) = request.body_fit_json {
        files.push(("body_fit.source.json".into(), text.into_bytes()));
    }
    let patch_audit_json = patch.as_ref().map(pretty).transpose()?;
    if let Some(text) = &patch_audit_json {
        files.push(("patch_audit.json".into(), text.as_bytes().to_vec()));
    }
    let patch_audit_rung1_json = patch_rung1.as_ref().map(pretty).transpose()?;
    if let Some(text) = &patch_audit_rung1_json {
        files.push(("patch_audit_rung1.json".into(), text.as_bytes().to_vec()));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    if files.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() > MAX_ARTIFACT_BYTES {
        return Err(budget("knit drape artifacts exceed 64 MiB"));
    }
    let manifest = files
        .iter()
        .map(|(name, bytes)| {
            json!({
                "name":name,"bytes":bytes.len(),"sha256":sha256_hex(bytes),
            })
        })
        .collect();
    let archive = crate::zip::zip(&files, &request.created);
    drop(files);
    let response = Response {
        report: &report,
        report_json: &report_json,
        receipt_json: &receipt_json,
        surface_json: &surface_json,
        patch_audit_json: patch_audit_json.as_deref(),
        patch_audit_rung1_json: patch_audit_rung1_json.as_deref(),
        mesh,
        files: manifest,
        archive_base64: crate::knit::encode_base64(&archive),
        archive_sha256: sha256_hex(&archive),
        hardware_execution_authorized: false,
        physical_knitting_validated: false,
        fit_claimed: false,
    };
    let output = serde_json::to_string(&response).map_err(|error| invalid(error.to_string()))?;
    if output.len() > MAX_RESPONSE_BYTES {
        return Err(budget("knit drape response exceeds 96 MiB"));
    }
    Ok(output)
}

/// Request for source-bound stitch-centre 3D continuum surface extraction without a body model.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitSurfaceRequest {
    /// Original `ftx-knit/1` document JSON.
    pub pattern_json: String,
    /// Optional explicit vertex budget; refuses if zero or above `MAX_VERTICES` (never clamps).
    #[serde(default)]
    pub max_vertices: Option<usize>,
}

#[derive(Serialize)]
struct SurfaceResponse {
    schema: &'static str,
    pattern_name: String,
    pattern_sha256: String,
    topology: KnitSurfaceTopology,
    placement: KnitSurfacePlacement,
    course_growth_upward: bool,
    course_range: [u32; 2],
    wale_range: [i32; 2],
    wale_pitch_m: f64,
    course_height_m: f64,
    vertex_count: usize,
    triangle_count: usize,
    boundary_loop_count: usize,
    area_m2: f64,
    positions_m: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
    boundary_loops: Vec<Vec<usize>>,
    stitch_ids: Vec<u32>,
    courses: Vec<u32>,
    wales: Vec<i32>,
    kinds: Vec<u8>,
    contrast: Vec<u8>,
    scope: &'static str,
    hardware_execution_authorized: bool,
    physical_knitting_validated: bool,
    fit_claimed: bool,
}

/// Build the source-bound stitch-centre continuum mesh for any admitted `ftx-knit/1` document
/// using `ftx_drape::knit::mesh_knit_doc`, returning exact rest-state 3D coordinates, manifold
/// triangles, oriented boundary loops and per-vertex source stitch classification.
///
/// # Errors
/// Budgets, malformed JSON, invalid stitch documents or unsupported stitch topologies.
pub fn knit_surface_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_REQUEST_BYTES {
        return Err(budget("knit surface request exceeds 32 MiB"));
    }
    let request: KnitSurfaceRequest = parse(request_json, "knit surface request")?;
    if request.pattern_json.len() > MAX_DOCUMENT_BYTES {
        return Err(budget("knit surface pattern exceeds 16 MiB"));
    }
    let limit = match request.max_vertices {
        Some(0) => return Err(invalid("max_vertices must be positive")),
        Some(n) if n > MAX_VERTICES => {
            return Err(budget(format!(
                "knit surface vertex budget {n} exceeds the browser ceiling of {MAX_VERTICES}"
            )));
        }
        Some(n) => n,
        None => MAX_VERTICES,
    };
    let doc: KnitDoc = parse(&request.pattern_json, "knit pattern")?;
    let surface = mesh_knit_doc(&doc, limit)?;
    let by_id: BTreeMap<u32, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
    let held: BTreeSet<u32> = doc
        .metadata
        .get("held_neck_stitch_ids")
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<u32>().ok())
                .collect()
        })
        .unwrap_or_default();
    let primary_yarn = surface
        .vertices
        .first()
        .map(|v| by_id[&v.stitch_id].yarn_id.as_str());
    let course_min = surface.course_range[0];
    let positions_m = surface.rest_positions_m();
    let area_m2 = surface.intrinsic_area_m2();

    let mut stitch_ids = Vec::with_capacity(surface.vertices.len());
    let mut courses = Vec::with_capacity(surface.vertices.len());
    let mut wales = Vec::with_capacity(surface.vertices.len());
    let mut kinds = Vec::with_capacity(surface.vertices.len());
    let mut contrast = Vec::with_capacity(surface.vertices.len());

    for v in &surface.vertices {
        stitch_ids.push(v.stitch_id);
        courses.push(v.course);
        wales.push(v.wale);
        let node = by_id[&v.stitch_id];
        let is_purl_or_rib = match v.logical_side {
            // Circular tube drafters assign LoopKind::Purl to every back-bed stitch in machine
            // coordinates; on the outside of the tube, a rib purl is one knitted on the bed
            // opposite its logical side.
            Some(KnitSurfaceSide::Front) => node.bed == Bed::Back,
            Some(KnitSurfaceSide::Back) => node.bed == Bed::Front,
            None => node.kind == LoopKind::Purl || node.bed == Bed::Back,
        };
        let kind_code = if held.contains(&node.id) {
            5
        } else {
            match node.kind {
                LoopKind::BindOff => 6,
                LoopKind::Decrease => 2,
                LoopKind::CastOn => {
                    if node.course == course_min {
                        3
                    } else {
                        4
                    }
                }
                LoopKind::Increase | LoopKind::Split => 4,
                _ => u8::from(is_purl_or_rib),
            }
        };
        kinds.push(kind_code);
        contrast.push(u8::from(
            primary_yarn.is_some_and(|primary| node.yarn_id != primary)
                || node.carrier_ids.len() > 1,
        ));
    }

    let response = SurfaceResponse {
        schema: "ftx-knit-surface/1",
        pattern_name: doc.name,
        pattern_sha256: surface.pattern_sha256,
        topology: surface.topology,
        placement: surface.placement,
        course_growth_upward: surface.course_growth_upward,
        course_range: surface.course_range,
        wale_range: surface.wale_range,
        wale_pitch_m: surface.wale_pitch_m,
        course_height_m: surface.course_height_m,
        vertex_count: surface.vertices.len(),
        triangle_count: surface.triangles.len(),
        boundary_loop_count: surface.boundary_loops.len(),
        area_m2,
        positions_m,
        triangles: surface.triangles,
        boundary_loops: surface.boundary_loops,
        stitch_ids,
        courses,
        wales,
        kinds,
        contrast,
        scope: "Source-bound stitch-centre continuum mesh from ftx-drape::knit::mesh_knit_doc; blocked-gauge rest geometry only, without cloth draping, swatch qualification, or fit claims.",
        hardware_execution_authorized: false,
        physical_knitting_validated: false,
        fit_claimed: false,
    };
    let output = serde_json::to_string(&response).map_err(|error| invalid(error.to_string()))?;
    if output.len() > MAX_RESPONSE_BYTES {
        return Err(budget("knit surface response exceeds 96 MiB"));
    }
    Ok(output)
}

/// Browser binding for [`knit_surface_json`], preserving structured refusals.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_surface_json)]
pub fn web_knit_surface_json(request_json: &str) -> String {
    match knit_surface_json(request_json) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

/// Browser binding preserving the full structured refusal and ranked repairs.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_drape_json)]
pub fn web_knit_drape_json(request_json: &str, model_bytes: &[u8]) -> String {
    match knit_drape_json(request_json, model_bytes) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

/// Browser binding for [`knit_drape_json_with_nedo`], accepting local `.ftxnedo` / `NEDW` weights.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_drape_with_nedo)]
pub fn web_knit_drape_with_nedo(
    request_json: &str,
    model_bytes: &[u8],
    nedo_weight_bytes: &[u8],
) -> String {
    if nedo_weight_bytes.len() > crate::MAX_NEDO_WEIGHTS_BYTES {
        let refusal = budget(format!(
            "NeDO weight binary ({} bytes) exceeds browser {}-byte limit",
            nedo_weight_bytes.len(),
            crate::MAX_NEDO_WEIGHTS_BYTES
        ));
        return json!({"ok":false,"refusal":refusal}).to_string();
    }
    let weights = match NedoWeights::from_auto_bytes(nedo_weight_bytes) {
        Ok(w) => Arc::new(w),
        Err(refusal) => return json!({"ok":false,"refusal":refusal}).to_string(),
    };
    match knit_drape_json_with_nedo(request_json, model_bytes, Some(weights)) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

/// Runs the shared `Exp-1` (`GK3`) 4-stitch stockinette RVE benchmark kernel (identical to native).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_exp1_rve_json)]
pub fn web_knit_exp1_rve_json() -> String {
    match ftx_drape::knit::exp1::run_rve_4_stitch() {
        Ok(result) => json!({"ok":true,"result":result}).to_string(),
        Err(refusal) => json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

/// Runs the shared `Exp-1` (`GK3`) `zouave_bolero-920` woven baseline or coupled knit shell
/// (`knit = true`) from caller-supplied pattern JSON (zero embedded fixture bloat in `.wasm`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_exp1_bolero_json)]
pub fn web_knit_exp1_bolero_json(pattern_json: &str, knit: bool) -> String {
    let val: serde_json::Value = match serde_json::from_str(pattern_json) {
        Ok(v) => v,
        Err(e) => return json!({"ok":false,"refusal":invalid(e.to_string())}).to_string(),
    };
    let res = if knit {
        ftx_drape::knit::exp1::run_bolero_knit(val)
    } else {
        ftx_drape::knit::exp1::run_bolero_baseline(val)
    };
    match res {
        Ok(result) => json!({"ok":true,"result":result}).to_string(),
        Err(refusal) => json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_schedule_preserves_requested_work_or_refuses_before_loading_a_model() {
        let settings = KnitDrapeSettings {
            sew_steps: 12,
            drape_steps: 240,
            max_settle_steps: 256,
            ..Default::default()
        };
        let options = settings.options(64).unwrap();
        assert_eq!(options.drape_steps, 240);
        assert_eq!(options.max_settle_steps, 256);
        assert!(options.self_contact.is_some());
        for settings in [
            KnitDrapeSettings {
                drape_steps: 245,
                ..settings
            },
            KnitDrapeSettings {
                sew_steps: usize::MAX,
                ..settings
            },
        ] {
            assert_eq!(
                settings.options(64).unwrap_err().code,
                RefusalCode::BudgetExceeded
            );
        }
        assert_eq!(
            settings.options(12_000).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        let error = knit_drape_json(r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}","audit_patch":"cable"}"#, &[]).unwrap_err();
        assert_eq!(error.code, RefusalCode::InvalidDocument);
        assert!(error.message.contains("audit_patch"));
        let rung1_err = knit_drape_json(
            r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}","audit_patch_rung1":"collar"}"#,
            &[],
        )
        .unwrap_err();
        assert_eq!(rung1_err.code, RefusalCode::InvalidDocument);
        assert!(rung1_err.message.contains("audit_patch_rung1"));

        let bad_skinning = knit_drape_json(
            r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}","skinning":"bogus"}"#,
            &[],
        )
        .unwrap_err();
        assert_eq!(bad_skinning.code, RefusalCode::InvalidDocument);
        let bad_hands = knit_drape_json(
            r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}","hand_collider":"elbow"}"#,
            &[],
        )
        .unwrap_err();
        assert_eq!(bad_hands.code, RefusalCode::InvalidDocument);
        let bad_feet = knit_drape_json(
            r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}","foot_collider":"shoe"}"#,
            &[],
        )
        .unwrap_err();
        assert_eq!(bad_feet.code, RefusalCode::InvalidDocument);

        let parsed_default: KnitDrapeRequest = parse(
            r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}"}"#,
            "req",
        )
        .unwrap();
        assert!(parsed_default.skinning.is_lbs());
        assert!(parsed_default.hand_collider.is_wrist());
        assert!(parsed_default.foot_collider.is_ankle());

        let parsed_opt_in: KnitDrapeRequest = parse(
            r#"{"pattern_json":"{}","material_json":"{}","measurements_json":"{}","skinning":"dqs","hand_collider":"knuckle","foot_collider":"convex","settings":{"adaptive_barrier":{},"time_subdivision":true}}"#,
            "req",
        )
        .unwrap();
        assert_eq!(parsed_opt_in.skinning, SkinningMode::DualQuaternion);
        assert_eq!(parsed_opt_in.hand_collider, HandCollider::Knuckle);
        assert_eq!(parsed_opt_in.foot_collider, FootCollider::Convex);
        assert_eq!(
            parsed_opt_in.settings.adaptive_barrier,
            Some(AdaptiveBarrierPolicy::default())
        );
        assert!(parsed_opt_in.settings.time_subdivision);
        let opt_in_drape = parsed_opt_in.settings.options(64).unwrap();
        assert_eq!(
            opt_in_drape.adaptive_barrier,
            Some(AdaptiveBarrierPolicy::default())
        );
        assert!(opt_in_drape.time_subdivision.is_some());

        // Legacy default settings omit all opt-in solver controls in serialized JSON.
        let default_json = serde_json::to_value(parsed_default.settings).unwrap();
        for key in [
            "newton_strategy",
            "integrator",
            "bending_model",
            "damping",
            "adaptive_barrier",
            "time_subdivision",
        ] {
            assert!(
                default_json.get(key).is_none(),
                "default KnitDrapeSettings must omit '{key}'"
            );
        }

        // Opt-in newton_strategy, integrator, bending_model, and damping parse and forward cleanly.
        let parsed_solver: KnitDrapeRequest = parse(
            r#"{
                "pattern_json":"{}",
                "material_json":"{}",
                "measurements_json":"{}",
                "settings":{
                    "newton_strategy":{"kind":"adaptive_ilu","pcg_iters":64,"max_shifts":4},
                    "integrator":{"kind":"generalized_alpha","rho_inf":0.75},
                    "bending_model":"discrete_shells",
                    "damping":{"rayleigh_membrane_s":0.002,"rayleigh_bending_s":0.001}
                }
            }"#,
            "req",
        )
        .unwrap();
        let solver_opts = parsed_solver.settings.options(64).unwrap();
        assert_eq!(
            solver_opts.newton_strategy,
            NewtonStrategy::AdaptiveIlu {
                pcg_iters: 64,
                max_shifts: 4,
            }
        );
        assert_eq!(
            solver_opts.integrator,
            TimeIntegrator::GeneralizedAlpha { rho_inf: 0.75 }
        );
        assert_eq!(solver_opts.bending_model, BendingModel::DiscreteShells);
        assert_eq!(solver_opts.damping.rayleigh_membrane_s, 0.002);
        assert_eq!(solver_opts.damping.rayleigh_bending_s, 0.001);

        // Oversized newton_strategy budgets refuse before model loading.
        for bad_strategy in [
            NewtonStrategy::AdaptiveIlu {
                pcg_iters: 257,
                max_shifts: 4,
            },
            NewtonStrategy::AdaptiveIlu {
                pcg_iters: 64,
                max_shifts: 17,
            },
            NewtonStrategy::TrustRegionSteihaug {
                initial_radius: 0.05,
                max_radius: 0.5,
                min_radius: 1e-12,
                cg_iters: 4097,
            },
            NewtonStrategy::Nedo {
                iterations: 129,
                polish: ftx_drape::NedoPolish::ProjectedNewton,
                truncation: ftx_drape::NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            },
        ] {
            let over = KnitDrapeSettings {
                newton_strategy: bad_strategy,
                ..Default::default()
            };
            assert_eq!(
                over.options(64).unwrap_err().code,
                RefusalCode::BudgetExceeded
            );
        }

        // Invalid adaptive_barrier bounds refuse fail-closed during option validation.
        let bad_barrier = KnitDrapeSettings {
            adaptive_barrier: Some(AdaptiveBarrierPolicy {
                kappa_min: 100.0,
                kappa_max: 10.0,
                ..AdaptiveBarrierPolicy::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            bad_barrier.options(64).unwrap_err().code,
            RefusalCode::OutOfRange
        );

        // Fail-fast preflight catches mismatched material_sha256 and solver-vs-knit-law conflicts
        // BEFORE decoding empty model_bytes.
        let profile = ftx_pattern::knit::MachineProfile::kniterate_7e();
        let gauge = ftx_pattern::knit::GaugeSpec {
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let panel = ftx_pattern::knit::ParametricPanelSpec {
            name: "wasm_preflight_panel".into(),
            wearer_age_class: ftx_pattern::knit::WearerAgeClass::Adult,
            hem_width_mm: 120.0,
            chest_width_mm: 120.0,
            length_mm: 120.0,
            armhole_depth_mm: 30.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".into(),
            carrier_id: ftx_pattern::knit::CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
        };
        let mut doc = ftx_pattern::knit::draft_shaped_panel(&panel, &gauge, &profile).unwrap();
        let mat_json =
            include_str!("../../../tests/fixtures/materials/synthetic-coupled-knit.json");
        let ga_conflict = json!({
            "pattern_json": serde_json::to_string(&doc).unwrap(),
            "material_json": mat_json,
            "measurements_json": "{}",
            "settings": { "integrator": { "kind": "generalized_alpha", "rho_inf": 0.5 } }
        });
        assert_eq!(
            knit_drape_json(&ga_conflict.to_string(), &[])
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        let nedo_no_weights = json!({
            "pattern_json": serde_json::to_string(&doc).unwrap(),
            "material_json": mat_json,
            "measurements_json": "{}",
            "settings": { "newton_strategy": { "kind": "nedo", "iterations": 8 } }
        });
        let nedo_err = knit_drape_json(&nedo_no_weights.to_string(), &[]).unwrap_err();
        assert_eq!(nedo_err.code, RefusalCode::InvalidDocument);
        assert!(
            nedo_err.message.contains("local NeDO weights"),
            "{nedo_err}"
        );
        doc.metadata
            .insert("material_sha256".into(), "0".repeat(64));
        let mismatch = json!({
            "pattern_json": serde_json::to_string(&doc).unwrap(),
            "material_json": mat_json,
            "measurements_json": "{}",
        });
        assert_eq!(
            knit_drape_json(&mismatch.to_string(), &[])
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn knit_surface_json_builds_panel_and_tube_meshes_and_refuses_bad_budgets() {
        let profile = ftx_pattern::knit::MachineProfile::kniterate_7e();
        let gauge = ftx_pattern::knit::GaugeSpec {
            wales_per_100mm: 25.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let panel = ftx_pattern::knit::ParametricPanelSpec {
            name: "wasm_surface_panel".into(),
            wearer_age_class: ftx_pattern::knit::WearerAgeClass::Adult,
            hem_width_mm: 32.0,
            chest_width_mm: 40.0,
            length_mm: 48.0,
            armhole_depth_mm: 16.0,
            armhole_inset_total_mm: 8.0,
            neck_width_mm: 8.0,
            neck_depth_mm: 16.0,
            rib_hem_courses: 2,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".into(),
            carrier_id: ftx_pattern::knit::CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = ftx_pattern::knit::draft_shaped_panel(&panel, &gauge, &profile).unwrap();
        let doc_json = serde_json::to_string(&doc).unwrap();
        let raw = knit_surface_json(&json!({ "pattern_json": doc_json }).to_string()).unwrap();
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["schema"], "ftx-knit-surface/1");
        assert_eq!(parsed["topology"], "panel");
        assert_eq!(parsed["vertex_count"], doc.stitches.len());
        assert_eq!(parsed["boundary_loop_count"], 1);
        assert_eq!(parsed["pattern_sha256"], doc.canonical_sha256().unwrap());
        assert!(parsed["area_m2"].as_f64().unwrap() > 0.0);
        assert_eq!(
            parsed["positions_m"].as_array().unwrap().len(),
            doc.stitches.len()
        );
        assert_eq!(
            parsed["kinds"].as_array().unwrap().len(),
            doc.stitches.len()
        );
        assert_eq!(
            parsed["contrast"].as_array().unwrap().len(),
            doc.stitches.len()
        );
        assert_eq!(parsed["hardware_execution_authorized"], false);
        assert_eq!(parsed["physical_knitting_validated"], false);
        assert_eq!(parsed["fit_claimed"], false);
        // Back-bed rib stitches and held neck loops are classified cleanly.
        let kinds: Vec<u64> = parsed["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert!(kinds.contains(&1), "expected rib back-bed stitch kind=1");
        assert!(kinds.contains(&5), "expected held neck stitch kind=5");
        assert!(kinds.contains(&6), "expected bind-off stitch kind=6");

        // Refuses zero budget, over-ceiling budget, and undersized budget without silent clamping.
        assert_eq!(
            knit_surface_json(&json!({ "pattern_json": doc_json, "max_vertices": 0 }).to_string())
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            knit_surface_json(
                &json!({ "pattern_json": doc_json, "max_vertices": MAX_VERTICES + 1 }).to_string()
            )
            .unwrap_err()
            .code,
            RefusalCode::BudgetExceeded
        );
        assert_eq!(
            knit_surface_json(
                &json!({ "pattern_json": doc_json, "max_vertices": doc.stitches.len() - 1 })
                    .to_string()
            )
            .unwrap_err()
            .code,
            RefusalCode::BudgetExceeded
        );

        // Tubular garment surface exposes two boundary rings and cylindrical 3D coordinates.
        let tube = ftx_pattern::knit::draft_seamless_raglan_tube(
            &ftx_pattern::knit::RaglanPulloverSpec {
                name: "wasm_surface_tube".into(),
                wearer_age_class: ftx_pattern::knit::WearerAgeClass::Adult,
                neck_girth_mm: 64.0,
                chest_girth_mm: 80.0,
                yoke_depth_mm: 24.0,
                body_length_below_arm_mm: 24.0,
                collar_rib_courses: 2,
                hem_rib_courses: 2,
                rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".into(),
                carrier_id: ftx_pattern::knit::CarrierId("1".into()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
        )
        .unwrap();
        let tube_raw = knit_surface_json(
            &json!({ "pattern_json": serde_json::to_string(&tube).unwrap() }).to_string(),
        )
        .unwrap();
        let tube_parsed: Value = serde_json::from_str(&tube_raw).unwrap();
        assert_eq!(tube_parsed["topology"], "tube");
        assert_eq!(tube_parsed["boundary_loop_count"], 2);
        let max_abs_y = tube_parsed["positions_m"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p[1].as_f64().unwrap().abs())
            .fold(0.0_f64, f64::max);
        assert!(max_abs_y > 0.005, "tube surface must wrap in 3D");
        // Half-gauge ribbed tube must classify opposite-bed rib stitches as kind=1 and same-side
        // back knit stitches as kind=0 (never inverting the back half of the tube).
        let tube_by_id: BTreeMap<u32, _> = tube.stitches.iter().map(|s| (s.id, s)).collect();
        let tube_ids = tube_parsed["stitch_ids"].as_array().unwrap();
        let tube_kinds = tube_parsed["kinds"].as_array().unwrap();
        let mut saw_back_side_knit = false;
        let mut saw_back_side_purl = false;
        for (id_val, kind_val) in tube_ids.iter().zip(tube_kinds.iter()) {
            let st = tube_by_id[&(id_val.as_u64().unwrap() as u32)];
            if matches!(st.kind, LoopKind::Knit | LoopKind::Purl) && st.wale.rem_euclid(2) != 0 {
                let kind = kind_val.as_u64().unwrap();
                if st.bed == Bed::Back {
                    assert_eq!(kind, 0, "back-side half-gauge knit must stay kind=0");
                    saw_back_side_knit = true;
                } else if st.bed == Bed::Front {
                    assert_eq!(kind, 1, "back-side half-gauge rib purl must be kind=1");
                    saw_back_side_purl = true;
                }
            }
        }
        assert!(saw_back_side_knit && saw_back_side_purl);
    }

    #[test]
    fn knit_surface_json_classifies_hand_purl_plain_tube_and_plated_contrast() {
        // 1) Hand-knit garter panel: front-bed LoopKind::Purl must emit kind=1, and a plated
        // multi-carrier stitch keeping primary yarn_id must emit contrast=1.
        let hand = ftx_pattern::knit::MachineProfile::hand_knit(4.0);
        let mut swatch = ftx_pattern::knit::draft_calibration_swatch(
            &hand,
            "merino-200tex",
            6,
            4,
            &[hand.cam_setting_range[0]],
        )
        .unwrap();
        let overlaid = ftx_pattern::knit::apply_stitch_texture(
            &swatch,
            &ftx_pattern::knit::StitchTexture::Garter,
            &ftx_pattern::knit::TextureZone::default(),
            &hand,
        )
        .unwrap();
        swatch = overlaid.doc;
        let plated_id = {
            let target = swatch
                .stitches
                .iter_mut()
                .find(|s| s.kind == LoopKind::Knit)
                .unwrap();
            target.carrier_ids = vec![
                ftx_pattern::knit::CarrierId("1".into()),
                ftx_pattern::knit::CarrierId("2".into()),
            ];
            target.id
        };
        let raw = knit_surface_json(
            &json!({ "pattern_json": serde_json::to_string(&swatch).unwrap() }).to_string(),
        )
        .unwrap();
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        let by_id: BTreeMap<u32, _> = swatch.stitches.iter().map(|s| (s.id, s)).collect();
        let ids = parsed["stitch_ids"].as_array().unwrap();
        let kinds = parsed["kinds"].as_array().unwrap();
        let contrast = parsed["contrast"].as_array().unwrap();
        let mut saw_purl = false;
        let mut saw_knit = false;
        let mut saw_plated = false;
        for ((id_v, k_v), c_v) in ids.iter().zip(kinds.iter()).zip(contrast.iter()) {
            let id = id_v.as_u64().unwrap() as u32;
            let st = by_id[&id];
            let k = k_v.as_u64().unwrap();
            let c = c_v.as_u64().unwrap();
            if st.kind == LoopKind::Purl {
                assert_eq!(k, 1, "hand-knit LoopKind::Purl must emit kind=1");
                saw_purl = true;
            } else if st.kind == LoopKind::Knit {
                assert_eq!(k, 0, "hand-knit LoopKind::Knit must emit kind=0");
                saw_knit = true;
            }
            if id == plated_id {
                assert_eq!(c, 1, "plated stitch must emit contrast=1");
                saw_plated = true;
            } else {
                assert_eq!(c, 0, "single-carrier primary stitch must emit contrast=0");
            }
        }
        assert!(saw_purl && saw_knit && saw_plated);

        // 2) Plain stockinette circular tube: back-bed knit stitches belong to the logical back
        // half and must NOT be misclassified as purl/rib (kind=1).
        let kniterate = ftx_pattern::knit::MachineProfile::kniterate_7e();
        let kn_gauge = ftx_pattern::knit::GaugeSpec {
            wales_per_100mm: 25.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: kniterate.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let plain_tube = ftx_pattern::knit::draft_seamless_raglan_tube(
            &ftx_pattern::knit::RaglanPulloverSpec {
                name: "wasm_plain_tube".into(),
                wearer_age_class: ftx_pattern::knit::WearerAgeClass::Adult,
                neck_girth_mm: 64.0,
                chest_girth_mm: 80.0,
                yoke_depth_mm: 24.0,
                body_length_below_arm_mm: 24.0,
                collar_rib_courses: 0,
                hem_rib_courses: 0,
                rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".into(),
                carrier_id: ftx_pattern::knit::CarrierId("1".into()),
                has_hood_or_neck_drawstring: false,
            },
            &kn_gauge,
            &kniterate,
        )
        .unwrap();
        let tube_raw = knit_surface_json(
            &json!({ "pattern_json": serde_json::to_string(&plain_tube).unwrap() }).to_string(),
        )
        .unwrap();
        let tube_parsed: Value = serde_json::from_str(&tube_raw).unwrap();
        assert!(
            !tube_parsed["kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_u64() == Some(1)),
            "plain circular stockinette tube must not classify back-half knits as kind=1"
        );
    }
}
