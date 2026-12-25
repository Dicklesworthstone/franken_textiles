//! Source-bound Rung-2 knit garment draping and continuum patch diagnostics.
//!
//! Preserves admitted stitch topology and intrinsic gauge metrics, binds the selected material's
//! mass, contact and constitutive laws, and advances the requested physical schedule. The patch
//! diagnostic samples that same continuum model; it does not run an independent yarn-level RVE.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ftx_core::{Refusal, RefusalCode, Vec3, det};
use ftx_pattern::knit::{DrapeUncertaintyReceipt, KnitDoc};
use ftx_pattern::material_bending::BendingTensor;
use ftx_pattern::material_catalog::ResolvedMaterial;
use ftx_pattern::material_response::StrainDomain;
use ftx_pattern::materials::{Evidence, Mechanics};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cloth::{ClothModel, NewtonStrategy, Solver};
use crate::contact::Body;
use crate::elements::Membrane;
use crate::material::KnitMaterial;
use crate::nedo::NedoWeights;
use crate::run::{
    DrapeBody, DrapeOptions, GRAVITY, NEDO_FIXED_BUDGET_FLAG, NEDO_FIXED_BUDGET_NO_CLAIM,
};
use crate::stepping::SubdivisionOptions;

use super::constitutive::KnitShellAssessment;
use super::surface::{KnitSurfaceMesh, KnitSurfacePlacement, KnitSurfaceTopology, mesh_knit_doc};

const MAX_KNIT_DRAPE_VERTICES: usize = 12_000;
const MAX_RETAINED_VERTEX_FRAMES: usize = 2_000_000;
const QUIET_SPEED_M_S: f64 = 1e-3;
const QUIET_GRAVITY_STEPS: usize = 3;

/// Options controlling [`drape_knit_doc`].
#[derive(Clone, Debug)]
pub struct KnitDrapeOptions {
    /// Solver, contact, and step options.
    pub drape_opts: DrapeOptions,
    /// Actual admitted source record, including independently sourced mass and contact values.
    /// Its explicit coupled law selects membrane, optional bending and optional hysteresis.
    pub material: ResolvedMaterial,
}

/// Completed Rung-2 knit garment drape result (`FTX-K17`).
#[derive(Clone, Debug)]
pub struct KnitDrapeResult {
    /// Exact source stitch IDs, topology and intrinsic gauge charts consumed by the solver.
    pub surface: KnitSurfaceMesh,
    /// Source material identity, active physical inputs and explicit model limits.
    pub material_report: Value,
    /// Final solver state after contact/gravity steps.
    pub solver: Solver,
    /// Welded triangle connectivity indexing `solver.x`.
    pub triangles: Vec<[usize; 3]>,
    /// Sealed continuum assessment receipt; unassessed mechanisms remain explicit in the report.
    pub assessment: KnitShellAssessment,
    /// Trajectory snapshots (initial + one per accepted step).
    pub frames: Vec<Vec<Vec3>>,
    /// Number of dynamic steps executed.
    pub steps_run: usize,
    /// Executed zero-gravity preparation intervals; no seam closure is inferred.
    pub sew_steps_run: usize,
    /// Executed gravity intervals, including any explicitly requested settling tail.
    pub drape_steps_run: usize,
    /// Consecutive accepted gravity substeps with every vertex at or below 1 mm/s.
    pub quiet_gravity_steps: usize,
    /// Total Newton iterations across executed steps.
    pub newton_iterations: usize,
    /// Total NeDO neural iterations across executed steps (0 when NeDO is unused).
    pub nedo_iterations: usize,
    /// Number of accepted substeps that ran unpolished fixed-iteration NeDO rollout.
    pub nedo_fixed_budget_steps: usize,
    /// Peak final gradient infinity-norm residual (N) across executed substeps.
    pub nedo_max_final_residual_n: f64,
    /// Number of unconverged steps.
    pub unconverged_steps: usize,
    /// Maximum vertex speed on the final step (m/s).
    pub max_speed_m_s: f64,
    /// True only after the declared gravity phase has a three-step quiet tail with Newton convergence.
    pub settled: bool,
    /// True if draped as a closed tubular garment rather than a curved open panel.
    pub is_tubular: bool,
    /// Course index span `[min_course, max_course]`.
    pub course_range: [u32; 2],
    /// Wale index span `[min_wale, max_wale]`.
    pub wale_range: [i32; 2],
}

impl KnitDrapeResult {
    /// Returns the canonical `numerical.nedo` JSON block when `strategy` is
    /// [`NewtonStrategy::Nedo`], matching `ftx_drape::run::add_numerical_report`, or `None` for
    /// non-NeDO drapes so legacy JSON stays byte-identical.
    #[must_use]
    pub fn numerical_nedo_json(&self, strategy: NewtonStrategy) -> Option<Value> {
        let NewtonStrategy::Nedo {
            polish, truncation, ..
        } = strategy
        else {
            return None;
        };
        let mut entry = json!({
            "polish": polish,
            "truncation": truncation,
            "nedo_iterations_total": self.nedo_iterations,
            "fixed_budget_steps": self.nedo_fixed_budget_steps,
            "max_final_residual_n": self.nedo_max_final_residual_n,
            "weights_sha256": self
                .solver
                .nedo_weights()
                .map(|w| w.payload_sha256()),
        });
        if self.nedo_fixed_budget_steps > 0 {
            entry["no_claim"] = json!(NEDO_FIXED_BUDGET_NO_CLAIM);
        }
        Some(entry)
    }
}

/// Source-matched continuum patch diagnostic. This is not an independent yarn-level solve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitPatchAuditReport {
    /// Exact selected source material identity.
    pub material_sha256: String,
    /// Explicit physical scope of this calculation.
    pub scope: String,
    /// Exact topological selection: `"all"`, `"boundary"`, or `"selvedge"`.
    pub zone: String,
    /// Number of converged solver triangles aggregated into this patch.
    pub selected_triangles: usize,
    /// Reference-area-weighted macro membrane Green strain `[E11, E22, 2*E12]`.
    pub macro_strain: [f64; 3],
    /// Reference-area-weighted physical curvature `[k11, k22, 2*k12]` in 1/m.
    pub macro_curvature: [f64; 3],
    /// Linear span `L_patch` in metres.
    pub patch_span_m: f64,
    /// Wale pitch in metres.
    pub wale_pitch_m: f64,
    /// Equilibrium membrane plus bound panel-bending energy per reference area, in J/m².
    pub energy_density_j_m2: f64,
    /// Maximum positive principal continuum stress resultant times wale pitch, in Newtons.
    /// This dimensionally consistent estimate is not an independently resolved yarn force.
    pub estimated_peak_yarn_tension_n: f64,
    /// Unavailable without a source optical law; never invented from a reference RVE.
    pub pore_open_fraction: Option<f64>,
    /// Remaining jamming margin (`< 0.05` triggers `KnitJamming`).
    pub jamming_margin: f64,
    /// Evidence basis of the underlying constitutive card.
    pub evidence: Evidence,
    /// Always `false`: software audit never authorizes live hardware execution.
    pub hardware_execution_authorized: bool,
    /// Always `false`: software audit never validates physical knitting.
    pub physical_knitting_validated: bool,
    /// Always `false`: software audit never claims wearer fit.
    pub fit_claimed: bool,
}

struct KnitMaterialInputs {
    law: KnitMaterial,
    domain: Option<StrainDomain>,
    tensor: Option<BendingTensor>,
    mechanics: Mechanics,
    options: DrapeOptions,
    evidence: Evidence,
    report: Value,
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn combine_evidence(first: Evidence, second: Evidence) -> Evidence {
    match (first, second) {
        (Evidence::Estimate, _) | (_, Evidence::Estimate) => Evidence::Estimate,
        (Evidence::Published, _) | (_, Evidence::Published) => Evidence::Published,
        _ => Evidence::Measured,
    }
}

fn with_tensor_evidence(
    record: &ResolvedMaterial,
    mut evidence: Evidence,
    tensor: Option<BendingTensor>,
) -> Evidence {
    if tensor.is_some() {
        for key in [
            "bending_warp",
            "bending_weft",
            "bending_coupling",
            "bending_twist",
            "preferred_curvature_warp",
            "preferred_curvature_weft",
            "preferred_curvature_twist",
        ] {
            if let Some(quantity) = record.material().properties.get(key) {
                evidence = combine_evidence(evidence, quantity.evidence);
            }
        }
    }
    evidence
}

fn resolve_material(
    record: &ResolvedMaterial,
    options: &DrapeOptions,
) -> Result<KnitMaterialInputs, Refusal> {
    options.validate()?;
    if options.spacing != DrapeOptions::default().spacing {
        return Err(invalid("KnitDoc surfaces retain one vertex per source loop; mesh spacing cannot override that topology")
            .repair("omit --spacing; change the authored stitch topology/gauge, or use the sewn-panel mesh pathway"));
    }
    if options.compression != DrapeOptions::default().compression
        || options.compression_model != DrapeOptions::default().compression_model
    {
        return Err(invalid(
            "legacy compression overrides do not apply to the selected coupled knit law",
        )
        .repair(
            "retain the source coupled material response and omit the legacy compression override",
        ));
    }
    let compiled = record.coupled_knit()?.ok_or_else(|| {
        invalid("KnitDoc draping requires an explicitly selected source-bearing coupled knit law")
            .repair("select a material record with knit_response and independently sourced sheet mass/contact properties")
    })?;
    let law = KnitMaterial::from_compiled(&compiled)?;
    let domain = ftx_pattern::material_calibration::fitted_domain(record.material())?;
    let mechanics = record.mechanics_for_contacts(options.self_contact.is_some())?;
    let tensor = record.bending_response()?;
    let retained_liquid = record
        .material()
        .retained_liquid_mass(record.allows_estimates())?;
    if options.stick_slip.is_some() || options.self_stick_slip.is_some() {
        return Err(invalid(
            "uniform stick-slip overrides cannot replace the selected material's friction evidence",
        ));
    }
    if options.construction.is_active()
        || options.mesh != crate::garment::MeshOptions::default()
        || options.start_self_repulsion.is_some()
        || options.elastic_ea != DrapeOptions::default().elastic_ea
    {
        return Err(invalid(
            "KnitDoc surfaces do not admit woven construction multipliers, adaptive remeshing, start repulsion or casing-elastic overrides",
        ));
    }
    if options.elastic_hold_steps != 0 || options.static_equilibrium.is_some() {
        return Err(invalid(
            "KnitDoc draping does not yet emit elastic-hold or separate static-equilibrium studies",
        ));
    }
    if law.hysteresis.is_some() && options.integrator != crate::TimeIntegrator::ImplicitEuler {
        return Err(invalid(
            "source-selected knit hysteresis requires ImplicitEuler",
        ));
    }
    if (law.bending.is_some() || tensor.is_some())
        && options.bending_model == crate::BendingModel::DiscreteShells
    {
        return Err(invalid(
            "source-selected panel bending requires the quadratic patch formulation",
        ));
    }
    if law.bending.is_some() && options.damping.rayleigh_bending_s > 0.0 {
        return Err(invalid(
            "Rayleigh bending damping is not characterized for asymmetric knit bending",
        ));
    }
    let mut effective = *options;
    effective.contact.thickness = 0.5 * mechanics.thickness_m;
    effective.contact.mu = mechanics.friction_skin;
    if let Some(contact) = &mut effective.self_contact {
        contact.thickness = mechanics.thickness_m;
        contact.mu = mechanics.friction_self.ok_or_else(|| {
            invalid("self-contact requires independently sourced same-sheet friction")
        })?;
    }
    effective.validate()?;
    let mut evidence = compiled.evidence();
    for key in [
        "areal_density",
        "retained_liquid_areal_density",
        "thickness",
        "bending_rigidity",
        "friction_skin",
        "friction_self",
    ] {
        if key == "friction_self" && effective.self_contact.is_none() {
            continue;
        }
        if key == "retained_liquid_areal_density" && retained_liquid.is_none() {
            continue;
        }
        if let Some(quantity) = record.material().properties.get(key) {
            evidence = combine_evidence(evidence, quantity.evidence);
        }
    }
    evidence = with_tensor_evidence(record, evidence, tensor);
    let mut report = json!({
        "basis":"characterized_record", "record":record, "record_sha256":record.sha256(),
        "mechanics":mechanics, "knit_law_sha256":compiled.fingerprint(), "evidence":evidence,
        "knit_response":compiled, "body_offset_m":effective.contact.thickness,
        "fitted_strain_range":domain.map(StrainDomain::ranges),
        "self_contact_enabled":effective.self_contact.is_some(),
        "contact_policy":"source material owns thickness and friction; caller owns numerical tolerances",
        "material_axes":"u: course growth (wale); v: negative ordered course contour",
        "surface_basis":"actual source loop centres and parent-connected triangles; no extra half-stitch boundary extension",
        "mesh_resolution":"source_loop_centres",
        "not_simulated":["yarn-resolved RVE audit","pore optics","snagging and laddering","physical garment fit"],
        "fit_claimed":false,
    });
    if let Some(mass) = retained_liquid {
        report["retained_liquid_mass"] = json!({
            "model":ftx_pattern::material_mass::RETAINED_LIQUID_MODEL,
            "mass":mass,
            "basis":"source-qualified fixed co-moving liquid on dry textile reference area; conserved through preparation and draping",
            "not_simulated":["liquid exchange/drainage/evaporation","liquid relative momentum","unqualified wet mechanical changes","liquid thermal storage/transport"]
        });
    }
    Ok(KnitMaterialInputs {
        law,
        domain,
        tensor,
        mechanics,
        options: effective,
        evidence,
        report,
    })
}

fn check_material_gauge(doc: &KnitDoc, record: &ResolvedMaterial) -> Result<(), Refusal> {
    if doc
        .metadata
        .get("material_sha256")
        .is_some_and(|hash| hash != record.sha256())
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "KnitDoc material identity differs from the consumed material record",
        ));
    }
    for (key, density) in [
        ("knit_wale_density", doc.gauge.wales_per_100mm * 10.0),
        ("knit_course_density", doc.gauge.courses_per_100mm * 10.0),
    ] {
        if record.material().properties.contains_key(key) {
            let source = record
                .material()
                .require(key, "1/m", record.allows_estimates())?;
            if source <= 0.0 || (source - density).abs() > 1e-12 * source.abs().max(density.abs()) {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!("KnitDoc gauge differs from selected material {key}"),
                ));
            }
        }
    }
    Ok(())
}

struct Placement {
    positions: Vec<Vec3>,
    fixed: Vec<[bool; 3]>,
    report: Value,
}

fn place_surface(
    surface: &KnitSurfaceMesh,
    body: &DrapeBody,
    opts: &DrapeOptions,
) -> Result<Placement, Refusal> {
    let (part, landmark) = match surface.placement {
        KnitSurfacePlacement::Torso => ("torso", "snp"),
        KnitSurfacePlacement::LeftSleeve => ("arm_L", "wrist"),
        KnitSurfacePlacement::RightSleeve => ("arm_R", "wrist"),
        KnitSurfacePlacement::Head => ("head", "crown"),
    };
    let frame = body
        .frames
        .frame(part)
        .ok_or_else(|| invalid(format!("knit placement requires the actual {part} frame")))?;
    let anchor_mm = body.frames.landmark_h(part, landmark).ok_or_else(|| {
        invalid(format!(
            "knit placement requires the source {part} {landmark} landmark"
        ))
    })?;
    Refusal::finite(&format!("{part} {landmark} landmark"), anchor_mm)?;
    if !frame.origin.is_finite()
        || [frame.up, frame.front, frame.lat]
            .iter()
            .any(|axis| !axis.is_finite() || (axis.norm2() - 1.0).abs() > 1e-8)
        || frame.up.dot(frame.front).abs() > 1e-8
        || frame.up.dot(frame.lat).abs() > 1e-8
        || frame.front.dot(frame.lat).abs() > 1e-8
        || (frame.up.cross(frame.front) - frame.lat).norm() > 1e-8
    {
        return Err(invalid(format!(
            "knit placement needs a finite orthonormal source {part} frame"
        )));
    }
    let origin = frame.origin * 0.001;
    let is_head = surface.placement == KnitSurfacePlacement::Head;
    let is_sleeve = matches!(
        surface.placement,
        KnitSurfacePlacement::LeftSleeve | KnitSurfacePlacement::RightSleeve
    );
    let clearance = opts.contact.thickness + opts.contact.dhat;
    let anchor = origin + frame.up * (anchor_mm * 0.001 + if is_head { clearance } else { 0.0 });
    let mut front_extent = f64::NEG_INFINITY;
    for vertex in body.collision.0 {
        if !vertex.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "nonfinite source body vertex",
            ));
        }
        front_extent = front_extent.max((*vertex - origin).dot(frame.front));
    }
    if !front_extent.is_finite() {
        return Err(invalid("knit placement requires a nonempty collision body"));
    }
    let is_tube = surface.topology == KnitSurfaceTopology::Tube;
    let max_distance = surface
        .vertices
        .iter()
        .map(|v| v.course_distance_m)
        .fold(0.0, f64::max);
    let center_wale = 0.5 * (f64::from(surface.wale_range[0]) + f64::from(surface.wale_range[1]));
    let mut positions = Vec::with_capacity(surface.vertices.len());
    let anchor_course = if surface.course_growth_upward {
        surface.course_range[1]
    } else {
        surface.course_range[0]
    };
    let anchors: Vec<_> = surface
        .vertices
        .iter()
        .enumerate()
        .filter(|(_, v)| v.course == anchor_course)
        .map(|(i, _)| i)
        .collect();
    if anchors.len() < 2 {
        return Err(invalid(
            "knit placement requires two source loops on its support course",
        ));
    }
    let supports = if is_tube {
        [anchors[0], anchors[anchors.len() / 2]]
    } else {
        [anchors[0], *anchors.last().unwrap()]
    };
    let mut fixed = vec![[false; 3]; surface.vertices.len()];
    if !is_head {
        for &i in &supports {
            fixed[i] = [true; 3];
        }
    }
    let shaped_tube = is_tube
        && surface.vertices.first().is_some_and(|first| {
            surface.vertices.iter().any(|v| {
                v.course_stitches != first.course_stitches
                    || (v.course_position == 0 && v.logical_wale != first.logical_wale)
            })
        });
    if is_tube {
        // Material +u follows course growth and +v opposes the ordered contour. Reversing
        // growth must also reverse the contour embedding to keep the physical normal outward.
        let orientation = if surface.course_growth_upward {
            1.0
        } else {
            -1.0
        };
        let mut local_pos = Vec::with_capacity(surface.vertices.len());
        for vertex in &surface.vertices {
            let count = vertex.course_stitches as f64;
            let radius = surface.wale_pitch_m / (2.0 * det::sin(std::f64::consts::PI / count));
            // For shaped tubes, shift by half a pitch so both left and right side seams stay
            // symmetrically centered at `theta = 0` and `+/- pi` when stitch counts change.
            let pos = if shaped_tube {
                vertex.course_position as f64 + 0.5
            } else {
                vertex.course_position as f64
            };
            let theta = orientation * std::f64::consts::TAU * pos / count;
            let (sin, cos) = det::sin_cos(theta);
            let height = if is_sleeve {
                // Source cuff semantics anchor the actual wrist, including horizontal or raised
                // arms. Axial gauge spacing is never resized to force the armhole onto the body.
                if surface.course_growth_upward {
                    vertex.course_distance_m
                } else {
                    max_distance - vertex.course_distance_m
                }
            } else if surface.course_growth_upward {
                vertex.course_distance_m - max_distance
            } else {
                -vertex.course_distance_m
            };
            local_pos.push([radius * cos, radius * sin, height]);
        }
        if shaped_tube {
            relax_shaped_tube_isometric(surface, supports, &mut local_pos);
        }
        for &[qf, ql, height] in &local_pos {
            let position = anchor + frame.up * height + frame.front * qf + frame.lat * ql;
            if !position.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "unrepresentable knit source placement",
                ));
            }
            positions.push(position);
        }
    } else {
        for vertex in &surface.vertices {
            let position = anchor
                + frame.up * (vertex.course_distance_m - max_distance)
                + frame.lat
                    * ((f64::from(vertex.logical_wale) - center_wale) * surface.wale_pitch_m)
                + frame.front * (front_extent + clearance);
            if !position.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "unrepresentable knit source placement",
                ));
            }
            positions.push(position);
        }
    }
    let mut report = json!({
        "model":if is_head {"source_gauge_posed_head_crown_rings"} else if is_sleeve {"source_gauge_posed_sleeve_rings"} else if is_tube {"source_gauge_torso_rings"} else {"source_gauge_front_hanging_panel"},
        "part":part, "landmark":landmark, "support_stitch_ids":supports.map(|i| surface.vertices[i].stitch_id),
        "tube_radius_resized":false, "dimensions_resized":false,
        "shaped_tube_intrinsic_relaxation":shaped_tube,
        "course_growth_upward":surface.course_growth_upward,
        "scope":"numerical initial placement in the selected body part frame with two explicit proximal support loops; sleeve cuffs anchor the source wrist on straight arms without changing gauge dimensions; no bent-elbow dressing or physical shoulder attachment claim",
    });
    if is_head {
        report["support_stitch_ids"] = json!([]);
        report["initial_crown_anchor_stitch_ids"] =
            json!(supports.map(|i| surface.vertices[i].stitch_id));
        report["crown_boundary_stitch_ids"] = json!(
            anchors
                .iter()
                .map(|&i| surface.vertices[i].stitch_id)
                .collect::<Vec<_>>()
        );
        report["crown_clearance_m"] = json!(clearance);
        report["crown_closure_simulated"] = json!(false);
        report["manual_crown_finishing_required"] = json!(true);
        report["scope"] = json!(
            "source-gauge small-open-crown beanie initialized at the actual posed head crown; all source loops remain free in the contact/gravity solve, without a virtual cap, head attachment or simulated manual crown seam; intersecting or out-of-domain starts refuse"
        );
    }
    Ok(Placement {
        positions,
        fixed,
        report,
    })
}

/// Deterministic local-global projective-dynamics (ARAP) 3D isometric relaxation for shaped tubes
/// whose stitch count or side-seam alignment changes between courses. Fits every triangle rigidly
/// to its exact intrinsic rest chart (`surface.tri_rest_m`) and solves the SPD edge-incidence
/// Laplacian with Jacobi-preconditioned CG in fixed deterministic order, without ever using body
/// dimensions to resize source gauge. Rigidly re-centers the cross-section on the body axis and
/// restores the proximal anchor height (torso supports or sleeve cuff) after relaxation.
fn relax_shaped_tube_isometric(
    surface: &KnitSurfaceMesh,
    supports: [usize; 2],
    local_pos: &mut [[f64; 3]],
) {
    let n = local_pos.len();
    if n == 0 || surface.triangles.is_empty() {
        return;
    }
    let sleeve = matches!(
        surface.placement,
        KnitSurfacePlacement::LeftSleeve | KnitSurfacePlacement::RightSleeve
    );
    let anchor_z_before = if !sleeve {
        0.5 * (local_pos[supports[0]][2] + local_pos[supports[1]][2])
    } else {
        let cuff_course = if surface.course_growth_upward {
            surface.course_range[0]
        } else {
            surface.course_range[1]
        };
        let (sum, count) = surface
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.course == cuff_course)
            .fold((0.0_f64, 0usize), |(s, c), (i, _)| {
                (s + local_pos[i][2], c + 1)
            });
        if count > 0 { sum / count as f64 } else { 0.0 }
    };

    let mut diag = vec![0.0_f64; n];
    let mut off_diag: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for tri in &surface.triangles {
        for (ai, bi) in [(0, 1), (1, 2), (2, 0)] {
            let (u, v) = (tri[ai], tri[bi]);
            diag[u] += 1.0;
            diag[v] += 1.0;
            *off_diag.entry((u, v)).or_insert(0.0) -= 1.0;
            *off_diag.entry((v, u)).or_insert(0.0) -= 1.0;
        }
    }
    let mut row_ptr = vec![0usize; n + 1];
    let mut col_val: Vec<(usize, f64)> = Vec::with_capacity(off_diag.len());
    let mut cur_row = 0usize;
    for ((u, v), w) in off_diag {
        while cur_row < u {
            cur_row += 1;
            row_ptr[cur_row] = col_val.len();
        }
        col_val.push((v, w));
    }
    while cur_row < n {
        cur_row += 1;
        row_ptr[cur_row] = col_val.len();
    }

    const REG: f64 = 1e-6;
    const OUTER_ITERS: usize = 30;
    const CHEBY_RHO: f64 = 0.90;
    let cg_cap = ((2.5 * det::sqrt(n as f64)) as usize).clamp(40, 160);

    let mut rhs = vec![[0.0_f64; 3]; n];
    let mut prev_pos = local_pos.to_vec();
    let mut next_pos = vec![[0.0_f64; 3]; n];
    let mut accel_pos = vec![[0.0_f64; 3]; n];
    let mut x = vec![0.0_f64; n];
    let mut r = vec![0.0_f64; n];
    let mut z = vec![0.0_f64; n];
    let mut p_cg = vec![0.0_f64; n];
    let mut ap = vec![0.0_f64; n];
    let mut omega = 1.0_f64;
    let mut cheby_step = 0_usize;

    for _ in 0..OUTER_ITERS {
        for i in 0..n {
            rhs[i] = [
                REG * local_pos[i][0],
                REG * local_pos[i][1],
                REG * local_pos[i][2],
            ];
        }
        for (tri, chart) in surface.triangles.iter().zip(&surface.tri_rest_m) {
            let p = [local_pos[tri[0]], local_pos[tri[1]], local_pos[tri[2]]];
            let pm = [
                (p[0][0] + p[1][0] + p[2][0]) / 3.0,
                (p[0][1] + p[1][1] + p[2][1]) / 3.0,
                (p[0][2] + p[1][2] + p[2][2]) / 3.0,
            ];
            let um_x = (chart[0].x + chart[1].x + chart[2].x) / 3.0;
            let um_y = (chart[0].y + chart[1].y + chart[2].y) / 3.0;
            let mut h0 = [0.0_f64; 3];
            let mut h1 = [0.0_f64; 3];
            for k in 0..3 {
                let du0 = chart[k].x - um_x;
                let du1 = chart[k].y - um_y;
                for d in 0..3 {
                    let dp = p[k][d] - pm[d];
                    h0[d] += dp * du0;
                    h1[d] += dp * du1;
                }
            }
            let a00 = h0[0] * h0[0] + h0[1] * h0[1] + h0[2] * h0[2];
            let a11 = h1[0] * h1[0] + h1[1] * h1[1] + h1[2] * h1[2];
            let a01 = h0[0] * h1[0] + h0[1] * h1[1] + h0[2] * h1[2];
            let tr = a00 + a11;
            let diff = a00 - a11;
            let disc = det::sqrt(diff * diff + 4.0 * a01 * a01);
            let l1 = 0.5 * (tr + disc);
            let l2 = (0.5 * (tr - disc)).max(0.0);
            if l1 > 1e-24 && l2 > 1e-18 * l1 {
                let (s_a, c_a) = if a01.abs() > 1e-18 * l1 {
                    det::sin_cos(0.5 * det::atan2(2.0 * a01, diff))
                } else if a00 >= a11 {
                    (0.0, 1.0)
                } else {
                    (1.0, 0.0)
                };
                let il1 = 1.0 / det::sqrt(l1);
                let il2 = 1.0 / det::sqrt(l2);
                let s00 = c_a * c_a * il1 + s_a * s_a * il2;
                let s11 = s_a * s_a * il1 + c_a * c_a * il2;
                let s01 = c_a * s_a * (il1 - il2);
                let r0 = [
                    h0[0] * s00 + h1[0] * s01,
                    h0[1] * s00 + h1[1] * s01,
                    h0[2] * s00 + h1[2] * s01,
                ];
                let r1 = [
                    h0[0] * s01 + h1[0] * s11,
                    h0[1] * s01 + h1[1] * s11,
                    h0[2] * s01 + h1[2] * s11,
                ];
                for (ai, bi) in [(0, 1), (1, 2), (2, 0)] {
                    let (u, v) = (tri[ai], tri[bi]);
                    let du0 = chart[bi].x - chart[ai].x;
                    let du1 = chart[bi].y - chart[ai].y;
                    for d in 0..3 {
                        let e = r0[d] * du0 + r1[d] * du1;
                        rhs[u][d] -= e;
                        rhs[v][d] += e;
                    }
                }
            } else {
                for (ai, bi) in [(0, 1), (1, 2), (2, 0)] {
                    let (u, v) = (tri[ai], tri[bi]);
                    for d in 0..3 {
                        let e = p[bi][d] - p[ai][d];
                        rhs[u][d] -= e;
                        rhs[v][d] += e;
                    }
                }
            }
        }

        for d in 0..3 {
            for i in 0..n {
                x[i] = local_pos[i][d];
            }
            let mut rz = 0.0_f64;
            for i in 0..n {
                let mut ax = (diag[i] + REG) * x[i];
                for &(j, w) in &col_val[row_ptr[i]..row_ptr[i + 1]] {
                    ax += w * x[j];
                }
                r[i] = rhs[i][d] - ax;
                z[i] = r[i] / (diag[i] + REG);
                p_cg[i] = z[i];
                rz += r[i] * z[i];
            }
            let rz_tol = (1e-10 * rz).max(1e-24);
            for _ in 0..cg_cap {
                if !rz.is_finite() || rz <= rz_tol {
                    break;
                }
                let mut pap = 0.0_f64;
                for i in 0..n {
                    let mut val = (diag[i] + REG) * p_cg[i];
                    for &(j, w) in &col_val[row_ptr[i]..row_ptr[i + 1]] {
                        val += w * p_cg[j];
                    }
                    ap[i] = val;
                    pap += p_cg[i] * val;
                }
                if !pap.is_finite() || pap <= 1e-24 {
                    break;
                }
                let alpha = rz / pap;
                let mut rz_new = 0.0_f64;
                for i in 0..n {
                    x[i] += alpha * p_cg[i];
                    r[i] -= alpha * ap[i];
                    z[i] = r[i] / (diag[i] + REG);
                    rz_new += r[i] * z[i];
                }
                if !rz_new.is_finite() || rz_new <= rz_tol {
                    break;
                }
                let beta = rz_new / rz;
                for i in 0..n {
                    p_cg[i] = z[i] + beta * p_cg[i];
                }
                rz = rz_new;
            }
            for i in 0..n {
                next_pos[i][d] = x[i];
            }
        }

        // Chebyshev semi-iterative acceleration (Wang 2015) after 3 warmup PD iterations so
        // adult-scale shaped tubes (3,000+ vertices) converge cleanly inside the jamming hull.
        let unaccel_finite = next_pos
            .iter()
            .all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite());
        if !unaccel_finite {
            omega = 1.0;
            cheby_step = 0;
            continue;
        }
        if cheby_step < 3 {
            omega = 1.0;
        } else if cheby_step == 3 {
            omega = 2.0 / (2.0 - CHEBY_RHO * CHEBY_RHO);
        } else {
            omega = 4.0 / (4.0 - CHEBY_RHO * CHEBY_RHO * omega);
        }
        if omega > 1.0 {
            let mut all_finite = true;
            for i in 0..n {
                for d in 0..3 {
                    let v = omega * (next_pos[i][d] - prev_pos[i][d]) + prev_pos[i][d];
                    if !v.is_finite() {
                        all_finite = false;
                    }
                    accel_pos[i][d] = v;
                }
            }
            if all_finite {
                next_pos.copy_from_slice(&accel_pos);
                cheby_step += 1;
            } else {
                // Keep the unaccelerated PD iterate in `next_pos` and restart Chebyshev warmup.
                omega = 1.0;
                cheby_step = 0;
            }
        } else {
            cheby_step += 1;
        }
        prev_pos.copy_from_slice(local_pos);
        local_pos.copy_from_slice(&next_pos);
    }

    let inv_n = 1.0 / n as f64;
    let mean_x = local_pos.iter().map(|p| p[0]).sum::<f64>() * inv_n;
    let mean_y = local_pos.iter().map(|p| p[1]).sum::<f64>() * inv_n;
    let anchor_z_after = if !sleeve {
        0.5 * (local_pos[supports[0]][2] + local_pos[supports[1]][2])
    } else {
        let cuff_course = if surface.course_growth_upward {
            surface.course_range[0]
        } else {
            surface.course_range[1]
        };
        let (sum, count) = surface
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.course == cuff_course)
            .fold((0.0_f64, 0usize), |(s, c), (i, _)| {
                (s + local_pos[i][2], c + 1)
            });
        if count > 0 { sum / count as f64 } else { 0.0 }
    };
    let z_shift = anchor_z_before - anchor_z_after;
    for p in local_pos.iter_mut() {
        p[0] -= mean_x;
        p[1] -= mean_y;
        p[2] += z_shift;
    }
}

/// Validates a knitted document's structure, material identity, gauge densities, and solver-option
/// compatibility before loading a body model or reserving output directories.
///
/// # Errors
/// Any document, constitutive, contact-friction, gauge-density, material-identity, or solver-option
/// refusal that [`drape_knit_doc`] would raise.
pub fn validate_knit_drape_inputs(doc: &KnitDoc, opts: &KnitDrapeOptions) -> Result<(), Refusal> {
    doc.validate()?;
    check_material_gauge(doc, &opts.material)?;
    resolve_material(&opts.material, &opts.drape_opts)?;
    Ok(())
}

/// Drapes a validated `ftx-knit/1` [`KnitDoc`] on a [`DrapeBody`] using Rung-2 homogenized knit
/// constitutive laws and emits a sealed Seam-4 `DrapeUncertaintyReceipt` for the admitted continuum
/// diagnostics. The material report identifies mechanisms that have not been assessed.
///
/// # Errors
/// Invalid document/options, non-finite geometry, body-intersection at placement, jammed start,
/// or non-converged Newton steps.
pub fn drape_knit_doc(
    doc: &KnitDoc,
    body: &DrapeBody,
    opts: &KnitDrapeOptions,
) -> Result<KnitDrapeResult, Refusal> {
    drape_knit_doc_with_nedo(doc, body, opts, None)
}

/// [`drape_knit_doc`] with optional pre-loaded NeDO neural optimizer weights.
///
/// # Errors
/// As [`drape_knit_doc`], plus immediate refusal when `NewtonStrategy::Nedo` is requested without
/// weights.
pub fn drape_knit_doc_with_nedo(
    doc: &KnitDoc,
    body: &DrapeBody,
    opts: &KnitDrapeOptions,
    nedo_weights: Option<Arc<NedoWeights>>,
) -> Result<KnitDrapeResult, Refusal> {
    if matches!(opts.drape_opts.newton_strategy, NewtonStrategy::Nedo { .. })
        && nedo_weights.is_none()
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "NewtonStrategy::Nedo requires loaded NeDO weights",
        )
        .repair(
            "Pass `--nedo-weights <path>` or set `FTX_NEDO_WEIGHTS` (see tools/nedo/PIN.md).",
        ));
    }
    doc.validate()?;
    check_material_gauge(doc, &opts.material)?;
    let mut material = resolve_material(&opts.material, &opts.drape_opts)?;
    let options = material.options;
    let surface = mesh_knit_doc(doc, MAX_KNIT_DRAPE_VERTICES)?;
    let nominal_steps = options
        .sew_steps
        .checked_add(options.drape_steps)
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::BudgetExceeded,
                "knit physical schedule overflows",
            )
        })?;
    let max_steps = nominal_steps
        .checked_add(options.max_settle_steps)
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::BudgetExceeded,
                "knit settling schedule overflows",
            )
        })?;
    if max_steps
        .checked_add(1)
        .and_then(|n| n.checked_mul(surface.vertices.len()))
        .is_none_or(|n| n > MAX_RETAINED_VERTEX_FRAMES)
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "requested knit trajectory exceeds the 2,000,000 retained vertex-frame bound; no steps or source vertices were dropped",
        ));
    }
    let placement = place_surface(&surface, body, &options)?;
    let mechanics = material.mechanics;
    let base_membrane = Membrane::orthotropic(
        mechanics.warp_n_m,
        mechanics.weft_n_m,
        mechanics.poisson,
        mechanics.shear_n_m,
        options.compression,
    );
    base_membrane.validate()?;
    let mut model = ClothModel::from_triangles(
        surface.vertices.len(),
        &surface.triangles,
        &surface.tri_rest_m,
        base_membrane,
        mechanics.bending_nm,
        mechanics.areal_kg_m2,
    )?;
    model.compression_model = options.compression_model;
    model.bending_model = options.bending_model;
    model
        .set_coupled_knit_membranes(&vec![Some(material.law.membrane); surface.triangles.len()])?;
    model.set_membrane_domains(&vec![material.domain; surface.triangles.len()])?;
    let weld: Vec<_> = (0..surface.vertices.len()).collect();
    model.set_intrinsic_panel_bending(
        &surface.triangles,
        &surface.tri_rest_m,
        &weld,
        &vec![material.tensor; surface.triangles.len()],
        &vec![material.law.bending; surface.triangles.len()],
    )?;
    let body_collider = Body::new(
        body.collision.0.to_vec(),
        body.collision.1.to_vec(),
        options.contact.dhat,
    )?;
    let mut solver = Solver::new(
        model,
        placement.positions.clone(),
        &placement.fixed,
        Vec3::ZERO,
    )
    .with_contact(body_collider, options.contact)?;
    if let Some(contact) = options.self_contact {
        solver = solver.with_self_contact(contact)?;
    }
    if let Some(bank) = &material.law.hysteresis {
        solver = solver.with_knit_hysteresis(&vec![Some(bank.clone()); surface.triangles.len()])?;
    }
    solver.tol = options.tol;
    solver.pcg_iters = options.pcg_iters;
    solver.newton_strategy = options.newton_strategy;
    if let Some(weights) = nedo_weights {
        solver.set_nedo_weights(weights);
    }
    solver.integrator = options.integrator;
    solver.damping = options.damping;
    if let Some(policy) = options.adaptive_barrier {
        let mean_mass = solver.model.mass.iter().sum::<f64>() / solver.model.mass.len() as f64;
        let stiffness = 0.5 * (material.law.membrane.q11 + material.law.membrane.q22);
        let gravity = if options.drape_steps + options.max_settle_steps > 0 {
            GRAVITY
        } else {
            0.0
        };
        solver
            .contact
            .as_mut()
            .unwrap()
            .set_adaptive_barrier(policy, mean_mass, stiffness, gravity)?;
    }
    solver.check_constitutive_models()?;
    solver.check_integrator_history()?;
    if options.max_settle_steps > 0 {
        solver.check_settling_history()?;
    }
    solver.model.check_membrane_domains(&solver.x)?;
    solver.model.check_panel_bending_domains(&solver.x)?;
    let mut frames = Vec::with_capacity(max_steps + 1);
    frames.push(placement.positions);
    let mut newton_iterations = 0usize;
    let mut nedo_iterations = 0usize;
    let mut nedo_fixed_budget_steps = 0usize;
    let mut nedo_max_final_residual_n = 0.0_f64;
    let mut max_speed_m_s = 0.0_f64;
    let mut quiet_gravity_steps = 0usize;
    let mut drape_steps_run = 0usize;
    let mut partitions = Vec::with_capacity(max_steps);
    let mut remaining_trials = options.time_subdivision.map_or(max_steps, |p| p.max_trials);
    for interval in 0..max_steps {
        if interval >= nominal_steps && quiet_gravity_steps >= QUIET_GRAVITY_STEPS {
            break;
        }
        let gravity = interval >= options.sew_steps;
        let target_gravity = if gravity {
            Vec3::new(0.0, 0.0, -GRAVITY)
        } else {
            Vec3::ZERO
        };
        if solver.gravity != target_gravity {
            solver.gravity = target_gravity;
            solver.reset_acceleration();
        }
        solver.friction_rounds = options.lag_rounds[usize::from(gravity)];
        if remaining_trials == 0 {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "knit time-subdivision trial budget exhausted",
            ));
        }
        let subdivision = options.time_subdivision.map_or(
            SubdivisionOptions {
                max_halvings: 0,
                max_trials: 1,
            },
            |p| SubdivisionOptions {
                max_trials: remaining_trials,
                ..p
            },
        );
        let (report, speeds) =
            solver.step_subdivided_with(options.step, subdivision, false, |state, _| {
                let mut peak = 0.0_f64;
                for velocity in &state.v {
                    let speed = velocity.norm();
                    Refusal::finite("knit vertex speed", speed)?;
                    peak = peak.max(speed);
                }
                Ok(Ok(peak))
            })?;
        remaining_trials -= report.trials;
        for (step, speed) in report.accepted.iter().zip(speeds) {
            newton_iterations += step.solve.iterations;
            nedo_iterations += step.solve.nedo_iterations;
            nedo_fixed_budget_steps += usize::from(step.solve.nedo_fixed_budget);
            nedo_max_final_residual_n = nedo_max_final_residual_n.max(step.solve.residual);
            max_speed_m_s = speed;
            if gravity {
                quiet_gravity_steps = if !step.solve.nedo_fixed_budget && speed <= QUIET_SPEED_M_S {
                    quiet_gravity_steps + 1
                } else {
                    0
                };
            }
        }
        drape_steps_run += usize::from(gravity);
        partitions.push(report);
        frames.push(solver.x.clone());
        let more = interval + 1 < nominal_steps
            || (interval + 1 < max_steps && quiet_gravity_steps < QUIET_GRAVITY_STEPS);
        if more && let Some(contact) = &mut solver.contact {
            contact.adapt_barrier_stiffness(&solver.x);
        }
    }
    let mut assessment = solver.assess_knit_shell(
        surface.pattern_sha256.clone(),
        opts.material.sha256().to_string(),
        None,
        material.evidence,
    )?;
    if nedo_fixed_budget_steps > 0 {
        let mut gating_flags = assessment.receipt.gating_flags.clone();
        if !gating_flags.iter().any(|f| f == NEDO_FIXED_BUDGET_FLAG) {
            gating_flags.push(NEDO_FIXED_BUDGET_FLAG.to_owned());
        }
        assessment.receipt = DrapeUncertaintyReceipt::seal(
            assessment.receipt.pattern_sha256.clone(),
            assessment.receipt.material_sha256.clone(),
            assessment.receipt.max_strain_ratio,
            assessment.receipt.jamming_margin,
            assessment.receipt.edge_curl_rad,
            assessment.receipt.crease_risk,
            gating_flags,
            assessment.receipt.evidence,
        )?;
    }
    material.report["gauge"] = json!(doc.gauge);
    material.report["source_wale_density_present"] = json!(
        opts.material
            .material()
            .properties
            .contains_key("knit_wale_density")
    );
    material.report["source_course_density_present"] = json!(
        opts.material
            .material()
            .properties
            .contains_key("knit_course_density")
    );
    material.report["placement"] = placement.report;
    material.report["time_intervals"] = json!(partitions);
    material.report["total_mass_kg"] = json!(solver.model.mass.iter().sum::<f64>());
    material.report["settling_basis"] = json!(
        "at least three accepted gravity substeps with every vertex speed <= 1 mm/s; converged Newton solves alone do not establish settling"
    );
    material.report["complete_knit_assessment"] = json!(false);
    material.report["unassessed_mechanisms"] = json!([
        "source-qualified pore optics",
        "rib snap-through from a rib-specific constitutive model",
        "free-boundary edge curl distinguished from ordinary garment curvature",
        "yarn migration, snagging and laddering",
        "independent yarn-resolved patch validation"
    ]);
    let steps_run = frames.len() - 1;
    Ok(KnitDrapeResult {
        solver,
        triangles: surface.triangles.clone(),
        assessment,
        frames,
        steps_run,
        sew_steps_run: options.sew_steps,
        drape_steps_run,
        quiet_gravity_steps,
        newton_iterations,
        nedo_iterations,
        nedo_fixed_budget_steps,
        nedo_max_final_residual_n,
        unconverged_steps: 0,
        max_speed_m_s,
        settled: drape_steps_run > 0
            && quiet_gravity_steps >= QUIET_GRAVITY_STEPS
            && nedo_fixed_budget_steps == 0,
        is_tubular: surface.topology == KnitSurfaceTopology::Tube,
        course_range: surface.course_range,
        wale_range: surface.wale_range,
        surface,
        material_report: material.report,
    })
}

/// Samples the actual bound coupled law over an exact topological selection. Nonlinear energies
/// and extrema are evaluated per triangle before aggregation; no averaged-strain surrogate or
/// reference RVE is substituted for the selected material.
///
/// # Errors
/// Unsupported anatomical labels or vector-Hessian curvature diagnostics, empty selection,
/// mismatched source laws/compression mappings, non-finite solver state, or jammed local patch.
/// Anatomical zones require source region bindings not inferred here.
pub fn audit_solver_knit_patch(
    solver: &Solver,
    zone: &str,
    material: &ResolvedMaterial,
    wale_pitch_m: f64,
) -> Result<KnitPatchAuditReport, Refusal> {
    let zone = zone.trim().to_ascii_lowercase();
    if !matches!(zone.as_str(), "all" | "boundary" | "selvedge") {
        return Err(invalid("patch audit admits all, boundary, or selvedge; anatomical zone names require explicit source region bindings")
            .repair("select all or an actual topological boundary; do not infer collar, hem, cuff or armhole from global height"));
    }
    Refusal::finite("wale_pitch_m", wale_pitch_m)?;
    if wale_pitch_m <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "wale_pitch_m must be strictly positive",
        ));
    }
    if solver.model.membranes.is_empty() {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "cannot audit patch on empty cloth model",
        ));
    }
    if solver.x.len() != solver.model.rest.len()
        || solver
            .model
            .membranes
            .iter()
            .any(|e| e.v.iter().any(|&v| v >= solver.x.len()))
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "patch audit requires cloth positions matching triangle topology",
        ));
    }
    if solver.x.iter().any(|p| !p.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "patch audit requires finite cloth vertex positions",
        ));
    }
    let compiled = material.coupled_knit()?.ok_or_else(|| {
        invalid("patch audit requires the actual source-bearing coupled knit material")
    })?;
    let law = KnitMaterial::from_compiled(&compiled)?;
    let tensor = material.bending_response()?;
    if tensor.is_some_and(|law| !law.uses_normal()) {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "vector-Hessian bending has a valid drape energy, but this patch audit does not provide its physical normal-curvature diagnostic",
        )
        .repair("omit --audit-patch to retain the selected vector-Hessian drape; no substitute normal-projected law is inferred"));
    }

    // Boundary means an edge incident on one triangle, independent of its current height.
    let mut edge_counts: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for e in &solver.model.membranes {
        for k in 0..3 {
            let (a, b) = (e.v[k], e.v[(k + 1) % 3]);
            *edge_counts.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let mut selected: Vec<usize> = Vec::new();
    for (ti, e) in solver.model.membranes.iter().enumerate() {
        let is_boundary = (0..3).any(|k| {
            let (a, b) = (e.v[k], e.v[(k + 1) % 3]);
            edge_counts.get(&(a.min(b), a.max(b))).copied().unwrap_or(0) == 1
        });
        if zone == "all" || is_boundary {
            if solver.model.coupled_knit_membrane(ti) != Some(&law.membrane) {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "selected triangle {ti} is not bound to the selected coupled material law"
                    ),
                ));
            }
            if solver.model.compression.get(ti) != Some(&[1.0, 1.0]) {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "selected triangle {ti} has a modified or missing compression mapping; the source-law audit requires [1, 1]"
                    ),
                ));
            }
            selected.push(ti);
        }
    }
    if selected.is_empty() {
        return Err(invalid("requested topological patch selection is empty"));
    }

    let selected_set: BTreeSet<usize> = selected.iter().copied().collect();
    let mut mean_strain = [0.0_f64; 3];
    let mut reference_area = 0.0_f64;
    let mut energy = 0.0_f64;
    let mut peak_tension = 0.0_f64;
    let mut jamming_margin = 1.0_f64;
    let mut bb_min = [f64::INFINITY; 3];
    let mut bb_max = [f64::NEG_INFINITY; 3];
    for &ti in &selected {
        let e = &solver.model.membranes[ti];
        let s = e.strain(&solver.x);
        let evaluated = law.membrane.evaluate(s)?;
        reference_area += e.area;
        energy += evaluated.energy_density * e.area;
        jamming_margin = jamming_margin.min(evaluated.jamming_margin);
        let [s11, s22, s12] = evaluated.stress;
        let principal = 0.5 * (s11 + s22) + det::sqrt(0.25 * (s11 - s22).powi(2) + s12 * s12);
        peak_tension = peak_tension.max(principal.max(0.0) * wale_pitch_m);
        for k in 0..3 {
            mean_strain[k] += s[k] * e.area;
        }
        for &vi in &e.v {
            let p = solver.x[vi];
            bb_min[0] = bb_min[0].min(p.x);
            bb_min[1] = bb_min[1].min(p.y);
            bb_min[2] = bb_min[2].min(p.z);
            bb_max[0] = bb_max[0].max(p.x);
            bb_max[1] = bb_max[1].max(p.y);
            bb_max[2] = bb_max[2].max(p.z);
        }
    }
    if !reference_area.is_finite() || reference_area <= 0.0 {
        return Err(invalid(
            "selected patch has no finite positive reference area",
        ));
    }
    for s in &mut mean_strain {
        *s /= reference_area;
    }

    let mut mean_curvature = [0.0_f64; 3];
    let mut curvature_area = 0.0_f64;
    let mut covered = BTreeSet::new();
    let patch_tris = solver.model.panel_bending_triangles();
    for (pi, patch) in solver.model.panel_bending_patches().iter().enumerate() {
        let tri_idx = *patch_tris
            .get(pi)
            .ok_or_else(|| invalid("panel bending patch has no source triangle binding"))?;
        if !selected_set.contains(&tri_idx) {
            continue;
        }
        let active = solver.model.panel_knit_bending(pi);
        if active != law.bending.as_ref() || (active.is_none() && tensor != Some(patch.tensor())) {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("selected panel patch {pi} differs from the selected source bending law"),
            ));
        }
        patch.check_domain(&solver.x)?;
        let kp = patch.physical_curvature(&solver.x)?;
        let area = patch.reference_area();
        energy += active.map_or_else(
            || patch.energy(&solver.x),
            |bending| bending.evaluate_from_kappa(kp).energy_density * area,
        );
        for k in 0..3 {
            mean_curvature[k] += kp[k] * area;
        }
        curvature_area += area;
        covered.insert(tri_idx);
    }
    if (law.bending.is_some() || tensor.is_some()) && covered != selected_set {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "selected patch is missing the source material's panel bending binding",
        ));
    }
    if curvature_area > 0.0 {
        for c in &mut mean_curvature {
            *c /= curvature_area;
        }
    }

    let dx = bb_max[0] - bb_min[0];
    let dy = bb_max[1] - bb_min[1];
    let dz = bb_max[2] - bb_min[2];
    let patch_span_m = det::sqrt(dx * dx + dy * dy + dz * dz);
    for (label, value) in [
        ("patch span", patch_span_m),
        ("patch energy", energy),
        ("patch tension estimate", peak_tension),
        ("patch curvature area", curvature_area),
    ] {
        Refusal::finite(label, value)?;
    }

    Ok(KnitPatchAuditReport {
        material_sha256: material.sha256().to_string(),
        scope: "source-matched equilibrium continuum membrane and panel bending; excludes scalar seam hinges, history storage, contact, optical pores and independent yarn mechanics".to_string(),
        zone,
        selected_triangles: selected.len(),
        macro_strain: mean_strain,
        macro_curvature: mean_curvature,
        patch_span_m,
        wale_pitch_m,
        energy_density_j_m2: energy / reference_area,
        estimated_peak_yarn_tension_n: peak_tension,
        pore_open_fraction: None,
        jamming_margin,
        evidence: with_tensor_evidence(material, compiled.evidence(), tensor),
        hardware_execution_authorized: false,
        physical_knitting_validated: false,
        fit_claimed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_pattern::knit::{
        CarrierId, GaugeSpec, MachineProfile, RaglanPulloverSpec, WearerAgeClass,
        draft_seamless_raglan_tube,
    };

    #[test]
    fn chebyshev_arap_placement_keeps_adult_scale_shaped_raglan_inside_jamming_hull() {
        let profile = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let doc = draft_seamless_raglan_tube(
            &RaglanPulloverSpec {
                name: "adult_scale_shaped_raglan".to_string(),
                wearer_age_class: WearerAgeClass::Adult,
                neck_girth_mm: 240.0,
                chest_girth_mm: 480.0,
                yoke_depth_mm: 96.0,
                body_length_below_arm_mm: 48.0,
                collar_rib_courses: 0,
                hem_rib_courses: 0,
                rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 7.0,
                yarn_id: "synthetic-yarn".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
        )
        .unwrap();
        let surface = mesh_knit_doc(&doc, MAX_KNIT_DRAPE_VERTICES).unwrap();
        assert!(surface.vertices.len() > 2_000);
        let max_distance = surface
            .vertices
            .iter()
            .map(|v| v.course_distance_m)
            .fold(0.0_f64, f64::max);
        let mut local_pos: Vec<[f64; 3]> = surface
            .vertices
            .iter()
            .map(|v| {
                let count = v.course_stitches as f64;
                let radius = surface.wale_pitch_m / (2.0 * det::sin(std::f64::consts::PI / count));
                let theta = std::f64::consts::TAU * (v.course_position as f64 + 0.5) / count;
                let (sin, cos) = det::sin_cos(theta);
                [
                    radius * cos,
                    radius * sin,
                    v.course_distance_m - max_distance,
                ]
            })
            .collect();
        let top_course = surface.course_range[1];
        let anchors: Vec<usize> = surface
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.course == top_course)
            .map(|(i, _)| i)
            .collect();
        let supports = [anchors[0], anchors[anchors.len() / 2]];
        relax_shaped_tube_isometric(&surface, supports, &mut local_pos);

        let mut worst_margin = f64::INFINITY;
        for (tri, chart) in surface.triangles.iter().zip(&surface.tri_rest_m) {
            let p = [local_pos[tri[0]], local_pos[tri[1]], local_pos[tri[2]]];
            let u1 = chart[1].x - chart[0].x;
            let v1 = chart[1].y - chart[0].y;
            let u2 = chart[2].x - chart[0].x;
            let v2 = chart[2].y - chart[0].y;
            let det_m = u1 * v2 - u2 * v1;
            let mut c11 = 0.0;
            let mut c22 = 0.0;
            let mut c12 = 0.0;
            for d in 0..3 {
                let d1 = p[1][d] - p[0][d];
                let d2 = p[2][d] - p[0][d];
                let f0 = (d1 * v2 - d2 * v1) / det_m;
                let f1 = (-d1 * u2 + d2 * u1) / det_m;
                c11 += f0 * f0;
                c22 += f1 * f1;
                c12 += f0 * f1;
            }
            let e1 = 0.5 * (c11 - 1.0);
            let e2 = 0.5 * (c22 - 1.0);
            let g = 2.0 * c12;
            let r2 =
                (e1 / 0.45) * (e1 / 0.45) + (e2 / 0.75) * (e2 / 0.75) + (g / 0.65) * (g / 0.65);
            worst_margin = worst_margin.min(1.0 - r2);
        }
        assert!(
            worst_margin > 0.5,
            "adult-scale shaped raglan must relax deeply inside the jamming hull (got {worst_margin:.4})"
        );
    }

    #[test]
    fn validate_knit_drape_inputs_rejects_material_and_solver_conflicts_before_body_loading() {
        let selection: ftx_pattern::material_catalog::Selection = serde_json::from_str(
            include_str!("../../../../tests/fixtures/materials/synthetic-coupled-knit.json"),
        )
        .unwrap();
        let material = ftx_pattern::textile_import::resolve_fabric(&json!({"material": selection}))
            .unwrap()
            .unwrap();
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
            name: "validate_inputs_panel".into(),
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

        let base_opts = KnitDrapeOptions {
            drape_opts: DrapeOptions::default(),
            material: material.clone(),
        };
        validate_knit_drape_inputs(&doc, &base_opts).unwrap();

        // Non-default compatible options pass preflight cleanly.
        let mut ok_opts = base_opts.clone();
        ok_opts.drape_opts.newton_strategy = crate::NewtonStrategy::adaptive_ilu_default();
        ok_opts.drape_opts.damping.rayleigh_membrane_s = 0.002;
        validate_knit_drape_inputs(&doc, &ok_opts).unwrap();

        // Incompatible solver controls refuse before any body model is decoded.
        let mut ga_opts = base_opts.clone();
        ga_opts.drape_opts.integrator = crate::TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 };
        assert_eq!(
            validate_knit_drape_inputs(&doc, &ga_opts).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        let mut ds_opts = base_opts.clone();
        ds_opts.drape_opts.bending_model = crate::BendingModel::DiscreteShells;
        assert_eq!(
            validate_knit_drape_inputs(&doc, &ds_opts).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        let mut rb_opts = base_opts.clone();
        rb_opts.drape_opts.damping.rayleigh_bending_s = 0.002;
        assert_eq!(
            validate_knit_drape_inputs(&doc, &rb_opts).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // Mismatched retained material_sha256 refuses fail-fast with VerificationMismatch.
        doc.metadata
            .insert("material_sha256".into(), "0".repeat(64));
        assert_eq!(
            validate_knit_drape_inputs(&doc, &base_opts)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
    }
}
