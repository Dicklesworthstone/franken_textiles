//! The garment mesh (spec 04 §2): every simulated piece instance meshed flat in one vertex numbering,
//! with matched seam samples so that sewing pairs are vertex pairs.
//!
//! Port of the reference's `build_garment`. Selection, seam sampling, boundary samples, the hex interior
//! and the seam records are bit-exact with the reference. Triangulation is `spade`'s constrained
//! Delaunay on the same points and constraint loop where the reference calls Blender's
//! `delaunay_2d_cdt`: both are Delaunay, so they agree except where points are cocircular (the hex
//! interior has many such quadruples) and either diagonal is correct. Exactly coincident points are
//! merged (the reference merges within 1e-6 mm).

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::curve::EDGE_DENSE;
use ftx_core::det;
use ftx_core::np::{arange, interp, linspace, percentile};
use ftx_core::polyline::{at_fractions, cumulative, point_in_polygon, polyline_length};
use ftx_core::py;
use ftx_core::{Refusal, RefusalCode, Vec2, Vec3};
use ftx_pattern::{Instance, Pattern, PyError, Seam, truthy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

/// Default target turning angle per curved boundary segment (radians, ≈ 6.9°) when
/// curvature-adaptive boundary refinement is enabled.
pub const DEFAULT_MAX_TURNING_ANGLE_RAD: f64 = 0.12;
/// Default spacing refinement divisor along gathered seams (`|ratio − 1| > GATHER_RATIO_MARGIN`)
/// when adaptive refinement is enabled.
pub const DEFAULT_GATHER_REFINEMENT: f64 = 2.0;
/// Maximum permitted interior Lloyd CVT relaxation passes.
pub const MAX_CVT_ITERATIONS: usize = 32;
/// Maximum permitted coarse-to-fine spacing ratio `spacing / min_spacing_mm`.
pub const MAX_ADAPTIVE_RATIO: f64 = 8.0;

const MIN_TURNING_ANGLE_RAD: f64 = 0.05;
const SIZING_GRADING_BETA: f64 = 0.15;
const CVT_OMEGA: f64 = 0.8;
const CVT_STOP_REL: f64 = 1e-3;

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

fn is_default_turning_angle(v: &f64) -> bool {
    v.to_bits() == DEFAULT_MAX_TURNING_ANGLE_RAD.to_bits()
}

fn is_default_gather_refinement(v: &f64) -> bool {
    v.to_bits() == DEFAULT_GATHER_REFINEMENT.to_bits()
}

/// Opt-in curvature/gather-adaptive meshing and bounded interior Lloyd CVT smoothing for
/// [`build_garment_with_options`].
///
/// The default (`min_spacing_mm: None`, `cvt_iterations: 0`) disables both features so
/// [`build_garment`] remains bit-identical to the reference mesh generator.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeshOptions {
    /// Minimum local spacing (mm) when adaptive curvature/gather refinement is enabled.
    /// `None` keeps uniform `spacing` on every boundary and in the interior.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_spacing_mm: Option<f64>,
    /// Bounded interior Lloyd centroidal-Voronoi-tessellation (CVT) relaxation passes
    /// (`0` disables smoothing; at most [`MAX_CVT_ITERATIONS`]).
    #[serde(skip_serializing_if = "is_zero_usize")]
    pub cvt_iterations: usize,
    /// Target turning angle per curved boundary segment (radians) when `min_spacing_mm` is set.
    #[serde(skip_serializing_if = "is_default_turning_angle")]
    pub max_turning_angle_rad: f64,
    /// Local spacing refinement factor along gathered seams (`>= 1.0`, clamped by `min_spacing_mm`)
    /// when `min_spacing_mm` is set.
    #[serde(skip_serializing_if = "is_default_gather_refinement")]
    pub gather_refinement: f64,
}

impl Default for MeshOptions {
    fn default() -> Self {
        Self {
            min_spacing_mm: None,
            cvt_iterations: 0,
            max_turning_angle_rad: DEFAULT_MAX_TURNING_ANGLE_RAD,
            gather_refinement: DEFAULT_GATHER_REFINEMENT,
        }
    }
}

impl MeshOptions {
    /// Convenience preset enabling curvature/gather-adaptive refinement down to `min_spacing_mm`
    /// and 6 passes of bounded interior Lloyd CVT smoothing.
    #[must_use]
    pub fn adaptive(min_spacing_mm: f64) -> Self {
        Self {
            min_spacing_mm: Some(min_spacing_mm),
            cvt_iterations: 6,
            ..Self::default()
        }
    }

    /// Whether these options match the bit-identical legacy default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.min_spacing_mm.is_none()
            && self.cvt_iterations == 0
            && is_default_turning_angle(&self.max_turning_angle_rad)
            && is_default_gather_refinement(&self.gather_refinement)
    }

    /// Validates meshing options against the nominal `spacing` (mm).
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`], [`RefusalCode::OutOfRange`], or [`RefusalCode::BudgetExceeded`]
    /// on non-finite, out-of-range, or silently-ignored adaptive tuning parameters.
    pub fn validate(&self, spacing: f64) -> Result<(), Refusal> {
        Refusal::finite("mesh spacing", spacing)?;
        if spacing <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("mesh spacing {spacing} mm must be positive"),
            ));
        }
        Refusal::finite("mesh max_turning_angle_rad", self.max_turning_angle_rad)?;
        Refusal::finite("mesh gather_refinement", self.gather_refinement)?;
        if self.cvt_iterations > MAX_CVT_ITERATIONS {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "cvt_iterations {} exceeds maximum {MAX_CVT_ITERATIONS}",
                    self.cvt_iterations
                ),
            ));
        }
        if !(MIN_TURNING_ANGLE_RAD..=std::f64::consts::PI).contains(&self.max_turning_angle_rad) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "max_turning_angle_rad {} must be in [{MIN_TURNING_ANGLE_RAD}, pi]",
                    self.max_turning_angle_rad
                ),
            ));
        }
        if !(1.0..=MAX_ADAPTIVE_RATIO).contains(&self.gather_refinement) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "gather_refinement {} must be in [1.0, {MAX_ADAPTIVE_RATIO}]",
                    self.gather_refinement
                ),
            ));
        }
        if let Some(min_s) = self.min_spacing_mm {
            Refusal::finite("mesh min_spacing_mm", min_s)?;
            if min_s <= 0.0 || min_s > spacing {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "min_spacing_mm {min_s} must be positive and at most spacing {spacing} mm"
                    ),
                )
                .repair("Choose min_spacing_mm in (0, spacing] or omit it for uniform spacing."));
            }
            if spacing / min_s > MAX_ADAPTIVE_RATIO {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    format!(
                        "adaptive spacing ratio {spacing}/{min_s} exceeds maximum {MAX_ADAPTIVE_RATIO}"
                    ),
                ));
            }
        } else if !is_default_turning_angle(&self.max_turning_angle_rad)
            || !is_default_gather_refinement(&self.gather_refinement)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "max_turning_angle_rad and gather_refinement require min_spacing_mm to be set",
            )
            .repair("Set min_spacing_mm when customizing curvature or gather refinement."));
        }
        Ok(())
    }
}

/// Deterministic triangle angle quality summary for a 2D [`GarmentMesh`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MeshQuality {
    /// Total triangles inspected.
    pub triangle_count: usize,
    /// Smallest interior angle across all triangles (degrees).
    pub min_angle_deg: f64,
    /// 5th percentile of per-triangle minimum angles (degrees).
    pub p05_angle_deg: f64,
    /// Largest interior angle across all triangles (degrees).
    pub max_angle_deg: f64,
    /// Count of obtuse triangles (maximum interior angle > 90°).
    pub obtuse_triangles: usize,
    /// Count of sliver triangles (minimum interior angle < 20°).
    pub sliver_triangles: usize,
}

/// Computes deterministic triangle interior-angle quality metrics on `mesh` using `ftx_core::det`.
#[must_use]
pub fn mesh_quality(mesh: &GarmentMesh) -> MeshQuality {
    if mesh.faces.is_empty() {
        return MeshQuality {
            triangle_count: 0,
            min_angle_deg: 0.0,
            p05_angle_deg: 0.0,
            max_angle_deg: 0.0,
            obtuse_triangles: 0,
            sliver_triangles: 0,
        };
    }
    let rad_to_deg = 180.0 / std::f64::consts::PI;
    let angle_deg = |a: Vec2, b: Vec2, c: Vec2| -> f64 {
        let u = b - a;
        let v = c - a;
        let dot = u.x * v.x + u.y * v.y;
        let cross = (u.x * v.y - u.y * v.x).abs();
        det::atan2(cross, dot) * rad_to_deg
    };
    let mut tri_mins = Vec::with_capacity(mesh.faces.len());
    let mut min_angle_deg = f64::INFINITY;
    let mut max_angle_deg = 0.0_f64;
    let mut obtuse_triangles = 0usize;
    let mut sliver_triangles = 0usize;
    for &[i, j, k] in &mesh.faces {
        let (a, b, c) = (mesh.verts2d[i], mesh.verts2d[j], mesh.verts2d[k]);
        let ang = [angle_deg(a, b, c), angle_deg(b, c, a), angle_deg(c, a, b)];
        let t_min = ang[0].min(ang[1]).min(ang[2]);
        let t_max = ang[0].max(ang[1]).max(ang[2]);
        tri_mins.push(t_min);
        min_angle_deg = min_angle_deg.min(t_min);
        max_angle_deg = max_angle_deg.max(t_max);
        if t_max > 90.0 {
            obtuse_triangles += 1;
        }
        if t_min < 20.0 {
            sliver_triangles += 1;
        }
    }
    MeshQuality {
        triangle_count: mesh.faces.len(),
        min_angle_deg,
        p05_angle_deg: percentile(&tri_mins, 5.0),
        max_angle_deg,
        obtuse_triangles,
        sliver_triangles,
    }
}

/// One seam's sewing record (spec 04 §2.6).
#[derive(Clone, Debug, PartialEq)]
pub struct SeamRecord {
    /// Seam id.
    pub id: String,
    /// Sewing pairs `(side a, side b)`, without self-pairs.
    pub pairs: Vec<(usize, usize)>,
    /// Side a's global vertex path.
    pub side_a: Vec<usize>,
    /// Side b's path in its own loop order.
    pub side_b: Vec<usize>,
    /// `seam.ratio` (default 1).
    pub ratio: f64,
    /// `seam.gather_relief_mm` and `seam.gather_compression` when the seam declares either (spec 04 §5.4,
    /// native extension): the depth of the band of pleats below a gathered seam and the cloth's compression
    /// factor inside it. `None` is the reference's gather zone.
    pub gather_relief: Option<GatherRelief>,
    /// Optional authored pressed-seam dihedral rest angle `θ₀ ∈ (−π, π)` (rad) from
    /// `seam.crease_angle_deg` (FTX-27a native extension; requires [`crate::BendingModel::DiscreteShells`]).
    pub crease_angle_rad: Option<f64>,
    /// `seam.presew` (spec 04 §4.2, native extension): the side that stays put in pre-sew while the other side's
    /// samples move onto it (a gathered crown drawn onto a band the head holds). `None`: both meet at their mean.
    pub presew_stays: Option<SeamSide>,
}

/// One side of a seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeamSide {
    /// Side `a`.
    A,
    /// Side `b`.
    B,
}

/// One authored interior crease or fold edge on the flat mesh (FTX-27a native extension).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreaseEdge {
    /// Global vertex indices into [`GarmentMesh::verts2d`] forming the constrained crease edge.
    pub verts: [usize; 2],
    /// Signed rest dihedral angle `θ₀ ∈ (−π, π)` (rad): positive folds toward the public (`+n`)
    /// face (valley), negative folds toward the inside (`−n`) face (mountain crease).
    pub rest_angle_rad: f64,
}

/// A gathered seam's own band of pleats (spec 04 §5.4, native extension).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GatherRelief {
    /// Distance from the seam's long side over which the cloth keeps the floor factor, before the
    /// reference's [`crate::start::GATHER_ZONE_MM`] ramp back to the cloth's own factor begins. Millimetres.
    pub relief_mm: f64,
    /// Compression factor at the floor, in (0, 1]. The reference's is [`crate::start::GATHER_COMPRESSION`].
    pub compression: f64,
}

/// The garment mesh: 2D rest positions (mm, after `sim_scale`), CCW triangles and the sewing records.
#[derive(Clone, Debug)]
pub struct GarmentMesh {
    /// Simulated instance ids in construction order.
    pub instances: Vec<String>,
    /// 2D vertices (mm).
    pub verts2d: Vec<Vec2>,
    /// Triangles, counter-clockwise in 2D.
    pub faces: Vec<[usize; 3]>,
    /// Owning instance (index into `instances`) of each vertex.
    pub owner: Vec<usize>,
    /// Half-open global vertex range of each instance.
    pub inst_range: Vec<(usize, usize)>,
    /// All sewing pairs, seam by seam, then the closure pairs (spec 04 §2.8, one per button or hook), which
    /// are in no seam record.
    pub pairs: Vec<(usize, usize)>,
    /// Seam records in pattern order.
    pub seams: Vec<SeamRecord>,
    /// `(instance, vertex)` → global index of the first sample of the edge starting there.
    pub corner: BTreeMap<(String, String), usize>,
    /// `(instance, edge)` → global indices along the edge, both ends included.
    pub index: BTreeMap<(String, String), Vec<usize>>,
    /// Authored interior crease/pleat constrained edges (empty unless pieces declare `crease_angle_deg`).
    pub creases: Vec<CreaseEdge>,
    /// How many of `pairs` (the last ones) are closure pairs (spec 04 §2.8).
    pub closure_pairs: usize,
}

/// Transfer from the original unwelded vertices to one refined interior fan.
/// New vertices are consecutive at the end of the owner's range, outer ring first.
#[derive(Debug, Serialize)]
pub struct FanRefinement {
    vertex: usize,
    neighbours: Vec<usize>,
    levels: usize,
    insert_at: usize,
    original_vertices: usize,
    // Part of checkpoint identity. One midpoint keeps its original key.
    #[serde(skip_serializing_if = "Option::is_none")]
    two_ring_fractions: Option<[f64; 2]>,
}

impl FanRefinement {
    // In an equilateral sector, the smaller triangle beside a ring at ratio t
    // has altitude H*t*(1-t)/sqrt(1-t+t²) to its diagonal. Bisecting the
    // inner fan maximizes this altitude there. Equalizing the two limiting
    // altitudes gives 11t² - 23t + 11 = 0 for the outer ring. Use the rounded
    // root in (0,1) on every target, independent of pose and contact offset.
    const OUTER: f64 = 0.740_536_184_886_392_3;

    fn fractions(&self) -> &[f64] {
        self.two_ring_fractions.as_ref().map_or(&[0.5], |r| r)
    }

    /// Transfer a piecewise linear field (positions or velocities) without smoothing the fold.
    ///
    /// # Errors
    /// The input must be in the original garment vertex order, before welding.
    pub fn transfer(&self, field: &[Vec3]) -> Result<Vec<Vec3>, Refusal> {
        if field.len() != self.original_vertices {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "wrong refinement field size",
            ));
        }
        let mut result = field.to_vec();
        let extra = self.fractions().iter().flat_map(|&fraction| {
            self.neighbours
                .iter()
                .map(move |&v| field[self.vertex] + (field[v] - field[self.vertex]) * fraction)
        });
        result.splice(self.insert_at..self.insert_at, extra);
        Ok(result)
    }
}

impl GarmentMesh {
    // Split just the spokes. Even a fan touching a sewn edge leaves its entire rim intact.
    pub(crate) fn refine_fan(
        &mut self,
        vertex: usize,
        levels: usize,
    ) -> Result<FanRefinement, Refusal> {
        let invalid = || {
            Refusal::new(
                RefusalCode::OutOfRange,
                "refinement needs one or two levels at an interior vertex away from seams and creases",
            )
        };
        if !(1..=2).contains(&levels)
            || vertex >= self.verts2d.len()
            || self.index.values().any(|ids| ids.contains(&vertex))
            || self.pairs.iter().any(|&(a, b)| a == vertex || b == vertex)
            || self.creases.iter().any(|c| c.verts.contains(&vertex))
        {
            return Err(invalid());
        }
        let mut rim = BTreeMap::new();
        for f in &self.faces {
            let Some(i) = f.iter().position(|&v| v == vertex) else {
                continue;
            };
            if rim.insert(f[(i + 1) % 3], f[(i + 2) % 3]).is_some() {
                return Err(invalid());
            }
        }
        let neighbours: Vec<_> = rim.keys().copied().collect();
        if neighbours.len() < 3 {
            return Err(invalid());
        }
        // Walk one closed CCW rim, starting at its lowest original index.
        // On even fans alternate the two-ring diagonals. Adjacent diagonals
        // then share a point on their common spoke instead of passing across
        // one another when the cloth folds about that spoke.
        let alternate = levels == 2 && neighbours.len().is_multiple_of(2);
        let mut inward = BTreeSet::new();
        let mut current = neighbours[0];
        for i in 0..neighbours.len() {
            if alternate && i % 2 == 0 {
                inward.insert(current);
            }
            current = rim.remove(&current).ok_or_else(invalid)?;
        }
        if current != neighbours[0] {
            return Err(invalid());
        }
        let owner = self.owner[vertex];
        let insert_at = self.inst_range[owner].1;
        let count = levels * neighbours.len();
        let patch = FanRefinement {
            vertex,
            neighbours,
            levels,
            insert_at,
            original_vertices: self.verts2d.len(),
            two_ring_fractions: (levels == 2)
                .then_some([FanRefinement::OUTER, FanRefinement::OUTER * 0.5]),
        };
        let shift = |v: usize| if v >= insert_at { v + count } else { v };
        let mut extra = Vec::with_capacity(count);
        for &fraction in patch.fractions() {
            for &v in &patch.neighbours {
                extra.push(
                    self.verts2d[vertex] + (self.verts2d[v] - self.verts2d[vertex]) * fraction,
                );
            }
        }
        self.verts2d.splice(insert_at..insert_at, extra);
        self.owner
            .splice(insert_at..insert_at, std::iter::repeat_n(owner, count));
        self.inst_range[owner].1 += count;
        for (lo, hi) in &mut self.inst_range[owner + 1..] {
            *lo += count;
            *hi += count;
        }
        for v in self
            .corner
            .values_mut()
            .chain(self.index.values_mut().flatten())
        {
            *v = shift(*v);
        }
        for seam in &mut self.seams {
            for v in seam.side_a.iter_mut().chain(&mut seam.side_b) {
                *v = shift(*v);
            }
        }
        for (a, b) in self
            .pairs
            .iter_mut()
            .chain(self.seams.iter_mut().flat_map(|s| &mut s.pairs))
        {
            *a = shift(*a);
            *b = shift(*b);
        }
        for crease in &mut self.creases {
            crease.verts = crease.verts.map(shift);
        }
        let x = &self.verts2d;
        for f in std::mem::take(&mut self.faces) {
            let Some(i) = f.iter().position(|&v| v == vertex) else {
                self.faces.push(f.map(shift));
                continue;
            };
            let (mut a, mut b) = (f[(i + 1) % 3], f[(i + 2) % 3]);
            let ia = patch.neighbours.binary_search(&a).unwrap();
            let ib = patch.neighbours.binary_search(&b).unwrap();
            let inward_a = inward.contains(&a);
            for level in 0..levels {
                let base = insert_at + level * patch.neighbours.len();
                let (u, v) = (base + ia, base + ib);
                // Keep the shorter rest diagonal for a single ring or an odd cycle.
                let split_at_u = if alternate {
                    inward_a
                } else {
                    (x[u] - x[b]).norm2() <= (x[a] - x[v]).norm2()
                };
                if split_at_u {
                    self.faces.extend([[u, a, b], [u, b, v]]);
                } else {
                    self.faces.extend([[u, a, v], [a, b, v]]);
                }
                (a, b) = (u, v);
            }
            self.faces.push([vertex, a, b]);
        }
        Ok(patch)
    }
}

fn doc_error(e: &PyError) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, e.message().to_string())
}

/// Admit the production drape's declared piece and seam scope in source order.
/// Every intended simulated instance needs a placement object with a string `part`; only an explicit
/// `sim: false` excludes a physical piece. Frame/landmark validity remains the scene's authority.
/// This does not change [`build_garment`]'s reference-compatible subset meshing primitive.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] for invalid pattern structure/references, unresolved placements,
/// or no active instances. Missing placements never silently remove attachment seams.
pub fn simulation_scope(pattern: &Pattern) -> Result<Value, Refusal> {
    let invalid = |message| Refusal::new(RefusalCode::InvalidDocument, message);
    let errors = pattern.structure_errors();
    if !errors.is_empty() {
        return Err(invalid(format!(
            "cannot determine simulation scope: {}",
            errors.join("; ")
        )));
    }
    let mut simulated_instances = Vec::new();
    let mut excluded_instances = Vec::new();
    let mut excluded = BTreeMap::new();
    let mut missing = Vec::new();
    for (order, instance) in pattern.instances.iter().enumerate() {
        let piece = &pattern.raw()["pieces"][instance.piece_index];
        if piece["sim"] == false {
            excluded.insert(instance.id.as_str(), order);
            excluded_instances.push(json!({"instance":instance.id,"piece":instance.piece,
                "reason":"sim_false"}));
        } else if piece["placement"].as_object().is_some_and(|placement| {
            !placement.is_empty()
                && placement
                    .get("part")
                    .and_then(Value::as_str)
                    .is_some_and(|part| !part.trim().is_empty())
        }) {
            simulated_instances.push(instance.id.as_str());
        } else {
            missing.push(instance.id.as_str());
        }
    }
    let mut simulated_seams = Vec::new();
    let mut excluded_seams = Vec::new();
    let mut affected = Vec::new();
    for (index, seam) in pattern.seams().iter().enumerate() {
        let reference = |key| {
            seam.side_ref(key)
                .ok_or_else(|| invalid(format!("seam {}: missing side {key}", seam.id_text())))
        };
        let (a_ref, b_ref) = (reference("a")?, reference("b")?);
        let (a, _) = pattern.side(a_ref).map_err(|e| doc_error(&e))?;
        let (b, _) = pattern.side(b_ref).map_err(|e| doc_error(&e))?;
        let id = seam.0.get("id").cloned().unwrap_or(Value::Null);
        if missing.contains(&a.id.as_str()) || missing.contains(&b.id.as_str()) {
            affected.push(format!("#{index} {} ({a_ref} -> {b_ref})", seam.id_text()));
        }
        let mut omitted: Vec<_> = [a.id.as_str(), b.id.as_str()]
            .into_iter()
            .filter(|id| excluded.contains_key(id))
            .collect();
        omitted.sort_by_key(|id| excluded[id]);
        omitted.dedup();
        if omitted.is_empty() {
            simulated_seams.push(json!({"index":index,"id":id}));
        } else {
            excluded_seams.push(json!({"index":index,"id":id,"a":a_ref,"b":b_ref,
                "excluded_instances":omitted}));
        }
    }
    if !missing.is_empty() {
        return Err(invalid(format!(
            "unresolved simulation placements for instances [{}]; affected seams: {}",
            missing.join(", "),
            if affected.is_empty() {
                "none (unconnected instances still require a declared scope)".into()
            } else {
                affected.join("; ")
            }
        ))
        .repair("Supply explicit placement objects and body-part anchors for every intended simulated piece.")
        .repair("Set sim:false only for pieces deliberately excluded from this drape; their attachment seams will be reported as excluded."));
    }
    if simulated_instances.is_empty() {
        if excluded_instances.is_empty() {
            return Err(invalid(
                "nothing to drape: this pattern has no pieces to cut".into(),
            ));
        }
        return Err(invalid(
            "nothing to drape: every piece is marked sim:false, so this pattern is judged flat"
                .into(),
        )
        .repair("Check it flat: ftx validate PATTERN --measurements M --fit F.")
        .repair("To drape a piece, give it a placement and take away its sim:false."));
    }
    Ok(
        json!({"basis":if excluded_instances.is_empty() {"complete_pattern"} else {"declared_subset"},
        "simulated_instances":simulated_instances,"excluded_instances":excluded_instances,
        "simulated_seams":simulated_seams,"excluded_seams":excluded_seams}),
    )
}

/// `np.linalg.norm` of a 2-vector, as numpy evaluates it (√(x² + y²), not `hypot`).
fn norm2(d: Vec2) -> f64 {
    (d.x * d.x + d.y * d.y).sqrt()
}

/// Splits a seam path's samples (loop order) into per-edge lists at the samples nearest the internal
/// junction vertices (the reference's `_assign_path`).
fn assign_path(
    inst: &Instance,
    eids: &[String],
    pts: &[Vec2],
    edge_pts: &mut BTreeMap<(String, String), Vec<Vec2>>,
) -> Result<(), Refusal> {
    if pts.len() < 2 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!(
                "{}: seam path has {} samples (need at least 2)",
                inst.id,
                pts.len()
            ),
        ));
    }
    let mut cuts = vec![0];
    for e in &eids[..eids.len().saturating_sub(1)] {
        let to = &inst.edge(e).map_err(|e| doc_error(&e))?.to;
        let v = inst
            .verts
            .get(to)
            .ok_or_else(|| Refusal::new(RefusalCode::InvalidDocument, format!("no vertex {to}")))?;
        let (mut best, mut best_d) = (0, f64::INFINITY);
        for (k, p) in pts.iter().enumerate() {
            let d = norm2(*p - v);
            if d < best_d {
                (best, best_d) = (k, d);
            }
        }
        cuts.push(best);
    }
    cuts.push(pts.len() - 1);
    for (k, e) in eids.iter().enumerate() {
        let (a, b) = (cuts[k], cuts[k + 1]);
        if a > b {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!(
                    "{}/{e}: non-monotonic seam junction cuts ({a} > {b})",
                    inst.id
                ),
            ));
        }
        edge_pts.insert((inst.id.clone(), e.clone()), pts[a..=b].to_vec());
    }
    Ok(())
}

fn path_indices(
    index: &BTreeMap<(String, String), Vec<usize>>,
    iid: &str,
    eids: &[String],
) -> Vec<usize> {
    let mut out = Vec::new();
    for (k, e) in eids.iter().enumerate() {
        let idx = &index[&(iid.to_string(), e.clone())];
        out.extend_from_slice(if k == 0 {
            idx
        } else {
            idx.get(1..).unwrap_or(&[])
        });
    }
    out
}

/// The reference's hex interior: rows `0.866·s` apart from `lo + s/2`, odd rows shifted `s/2`, kept
/// inside the loop (even-odd) and more than `0.55·s` from every boundary sample.
fn interior(boundary: &[Vec2], s: f64) -> Vec<Vec2> {
    let (mut lo, mut hi) = (boundary[0], boundary[0]);
    for p in boundary {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    let gx = arange(lo.x + s / 2.0, hi.x, s);
    let gy = arange(lo.y + s / 2.0, hi.y, s * 0.866);
    let mut out = Vec::new();
    for (j, &y) in gy.iter().enumerate() {
        for &x in &gx {
            let p = Vec2::new(if j % 2 == 1 { x + s / 2.0 } else { x }, y);
            if !point_in_polygon(p, boundary) {
                continue;
            }
            let d = boundary
                .iter()
                .map(|b| norm2(p - *b))
                .fold(f64::INFINITY, f64::min);
            if d > 0.55 * s {
                out.push(p);
            }
        }
    }
    out
}

/// Signed triangle area (positive for CCW).
fn tri_area(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x))
}

/// Shortest Euclidean distance from point `p` to closed segment `[a, b]`.
fn dist_point_segment(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 <= 0.0 {
        return norm2(p - a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
    norm2(Vec2::new(p.x - (a.x + t * ab.x), p.y - (a.y + t * ab.y)))
}

/// Unsigned discrete turning angle (radians, in `[0, π]`) at each vertex of an open polyline.
fn turning_angles(pts: &[Vec2]) -> Vec<f64> {
    let n = pts.len();
    let mut turn = vec![0.0; n];
    if n < 3 {
        return turn;
    }
    for k in 1..(n - 1) {
        let v0 = pts[k] - pts[k - 1];
        let v1 = pts[k + 1] - pts[k];
        if norm2(v0) > 1e-12 && norm2(v1) > 1e-12 {
            let dot = v0.x * v1.x + v0.y * v1.y;
            let cross = (v0.x * v1.y - v0.y * v1.x).abs();
            turn[k] = det::atan2(cross, dot);
        }
    }
    turn
}

/// Cumulative arclength fractions `u ∈ [0, 1]` and cumulative adaptive sample-step monitor `M(u)`
/// combining base spacing, local boundary curvature (`turn / max_turning_angle_rad`), and the
/// minimum spacing floor `min_spacing`.
fn adaptive_density_curve(
    dense: &[Vec2],
    base_spacing: f64,
    min_spacing: f64,
    max_turning_angle_rad: f64,
) -> (Vec<f64>, Vec<f64>) {
    let s = cumulative(dense);
    let total = *s.last().unwrap_or(&0.0);
    if dense.len() < 2 || total <= 0.0 {
        return (vec![0.0, 1.0], vec![0.0, 1.0]);
    }
    let u: Vec<f64> = s.iter().map(|&v| (v / total).clamp(0.0, 1.0)).collect();
    let turn = turning_angles(dense);
    let rho_base = 1.0 / base_spacing.max(min_spacing);
    let rho_max = 1.0 / min_spacing;
    let mut m = Vec::with_capacity(dense.len());
    m.push(0.0);
    for j in 0..(dense.len() - 1) {
        let ds = (s[j + 1] - s[j]).max(0.0);
        let turn_seg = 0.5 * (turn[j] + turn[j + 1]);
        let dm = (ds * rho_base)
            .max(turn_seg / max_turning_angle_rad)
            .min(ds * rho_max);
        m.push(m[j] + dm);
    }
    (u, m)
}

/// Samples an open edge densely and redistributes boundary points according to curvature density.
fn adaptive_edge_samples(
    dense: &[Vec2],
    spacing: f64,
    min_spacing: f64,
    max_turning_angle_rad: f64,
    label: &str,
) -> Result<Vec<Vec2>, Refusal> {
    let (u, m) = adaptive_density_curve(dense, spacing, min_spacing, max_turning_angle_rad);
    let m_tot = *m.last().unwrap_or(&0.0);
    let steps = m_tot.ceil();
    if !steps.is_finite() || steps > 1_000_000.0 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("{label}: adaptive spacing produces too many boundary samples"),
        ));
    }
    let n = (steps as usize).max(1);
    let mut fracs = Vec::with_capacity(n + 1);
    fracs.push(0.0);
    if m_tot <= 0.0 {
        for k in 1..n {
            fracs.push(k as f64 / n as f64);
        }
    } else {
        for k in 1..n {
            let target = m_tot * (k as f64 / n as f64);
            fracs.push(interp(target, &m, &u).clamp(0.0, 1.0));
        }
    }
    fracs.push(1.0);
    Ok(at_fractions(dense, &fracs))
}

fn side_dense_polyline(inst: &Instance, eids: &[String]) -> Result<Vec<Vec2>, Refusal> {
    let mut out = Vec::new();
    for (k, eid) in eids.iter().enumerate() {
        let pts = inst
            .edge_dense(eid, EDGE_DENSE)
            .map_err(|e| doc_error(&e))?;
        if k == 0 {
            out.extend_from_slice(&pts);
        } else if pts.len() > 1 {
            out.extend_from_slice(&pts[1..]);
        }
    }
    Ok(out)
}

/// Matched curvature- and gather-adaptive seam samples preserving exact notch and edge-junction
/// alignment between `side_a` and `side_b`.
#[allow(clippy::too_many_arguments)]
fn adaptive_seam_pairs(
    seam: &Seam,
    pr: &ftx_pattern::SeamPairs,
    ia: &Instance,
    ea: &[String],
    ib: &Instance,
    eb: &[String],
    rev: bool,
    ratio: f64,
    spacing: f64,
    options: MeshOptions,
) -> Result<(Vec<Vec2>, Vec<Vec2>), Refusal> {
    let min_s = options.min_spacing_mm.unwrap_or(spacing);
    let a_dense = side_dense_polyline(ia, ea)?;
    let mut b_dense = side_dense_polyline(ib, eb)?;
    if rev {
        b_dense.reverse();
    }
    let gathered = (ratio - 1.0).abs() > crate::start::GATHER_RATIO_MARGIN;
    let base_s = if gathered {
        (spacing / options.gather_refinement).max(min_s)
    } else {
        spacing
    };
    let (ua, ma) = adaptive_density_curve(&a_dense, base_s, min_s, options.max_turning_angle_rad);
    let (ub, mb) = adaptive_density_curve(&b_dense, base_s, min_s, options.max_turning_angle_rad);
    let (ka, kb) = if !pr.notches_a.is_empty() && pr.notches_a.len() == pr.notches_b.len() {
        let wrap = |v: &[f64]| [&[0.0][..], v, &[1.0][..]].concat();
        (wrap(&pr.notches_a), wrap(&pr.notches_b))
    } else {
        (vec![0.0, 1.0], vec![0.0, 1.0])
    };
    let to_b = |f: f64| interp(f, &ka, &kb);
    let to_a = |f: f64| interp(f, &kb, &ka);
    let mut brk: Vec<f64> = ka
        .iter()
        .chain(&pr.a_junctions)
        .copied()
        .chain(pr.b_junctions.iter().map(|&f| to_a(f)))
        .map(|f| py::round(f, 9))
        .collect();
    brk.sort_by(f64::total_cmp);
    brk.dedup_by(|x, y| x == y);

    let (mut fa, mut fb) = (vec![0.0], vec![0.0]);
    for w in brk.windows(2) {
        let (u0, u1) = (w[0], w[1]);
        if u1 <= u0 {
            continue;
        }
        let (v0, v1) = (to_b(u0), to_b(u1));
        let mut us = Vec::with_capacity(ua.len() + ub.len() + 2);
        us.push(u0);
        us.push(u1);
        for &u in &ua {
            if u > u0 && u < u1 {
                us.push(u);
            }
        }
        for &v in &ub {
            if v > v0 && v < v1 {
                us.push(to_a(v).clamp(u0, u1));
            }
        }
        us.sort_by(f64::total_cmp);
        us.dedup_by(|x, y| (*y - *x).abs() <= 1e-12);
        if let Some(first) = us.first_mut() {
            *first = u0;
        }
        if let Some(last) = us.last_mut() {
            *last = u1;
        }
        let mut m_pair = Vec::with_capacity(us.len());
        m_pair.push(0.0);
        for k in 0..(us.len() - 1) {
            let dma = (interp(us[k + 1], &ua, &ma) - interp(us[k], &ua, &ma)).max(0.0);
            let dmb = (interp(to_b(us[k + 1]), &ub, &mb) - interp(to_b(us[k]), &ub, &mb)).max(0.0);
            m_pair.push(m_pair[k] + dma.max(dmb));
        }
        let m_tot = *m_pair.last().unwrap_or(&0.0);
        let steps = m_tot.ceil();
        if !steps.is_finite() || steps > 1_000_000.0 {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "seam {}: adaptive spacing produces too many samples",
                    seam.id_text()
                ),
            ));
        }
        let n = (steps as usize).max(1);
        for k in 1..=n {
            let u = if k == n {
                u1
            } else if m_tot <= 0.0 {
                u0 + (u1 - u0) * (k as f64 / n as f64)
            } else {
                interp(m_tot * (k as f64 / n as f64), &m_pair, &us).clamp(u0, u1)
            };
            fa.push(u);
            fb.push(to_b(u));
        }
    }
    Ok((at_fractions(&a_dense, &fa), at_fractions(&b_dense, &fb)))
}

/// 1-Lipschitz graded sizing field `h(p)` induced by the sampled boundary loop.
struct SizingField {
    max_spacing: f64,
    min_spacing: f64,
    sources: Vec<(Vec2, f64)>,
}

impl SizingField {
    fn from_boundary(boundary: &[Vec2], spacing: f64, min_spacing: f64) -> Self {
        let nb = boundary.len();
        let mut sources = Vec::new();
        if min_spacing < spacing && nb >= 2 {
            for i in 0..nb {
                let prev = boundary[(i + nb - 1) % nb];
                let curr = boundary[i];
                let next = boundary[(i + 1) % nb];
                let local_h =
                    (0.5 * (norm2(curr - prev) + norm2(next - curr))).clamp(min_spacing, spacing);
                if local_h < spacing * 0.9999 {
                    sources.push((curr, local_h));
                }
            }
        }
        Self {
            max_spacing: spacing,
            min_spacing,
            sources,
        }
    }

    fn eval(&self, p: Vec2) -> f64 {
        let mut h = self.max_spacing;
        for &(s, hs) in &self.sources {
            let cand = hs + SIZING_GRADING_BETA * norm2(p - s);
            if cand < h {
                h = cand;
            }
        }
        h.max(self.min_spacing)
    }
}

/// Deterministic flat 2D uniform cell index with exact brute-force fallback on extreme bounds.
struct SpatialGrid2D {
    lo: Vec2,
    cell: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<usize>>,
    all: Vec<usize>,
    dense: bool,
}

impl SpatialGrid2D {
    fn new(lo: Vec2, hi: Vec2, cell: f64) -> Self {
        let dim = |span: f64| -> Option<usize> {
            let n = (span / cell).ceil();
            if (0.0..=511.0).contains(&n) {
                Some((n as usize).max(1) + 1)
            } else {
                None
            }
        };
        if let (Some(nx), Some(ny)) = (dim(hi.x - lo.x), dim(hi.y - lo.y))
            && nx.saturating_mul(ny) <= 262_144
        {
            return Self {
                lo,
                cell,
                nx,
                ny,
                cells: vec![Vec::new(); nx * ny],
                all: Vec::new(),
                dense: true,
            };
        }
        Self {
            lo,
            cell,
            nx: 0,
            ny: 0,
            cells: Vec::new(),
            all: Vec::new(),
            dense: false,
        }
    }

    fn coord(&self, p: Vec2) -> (usize, usize) {
        let cx = (((p.x - self.lo.x) / self.cell).floor() as isize).clamp(0, self.nx as isize - 1)
            as usize;
        let cy = (((p.y - self.lo.y) / self.cell).floor() as isize).clamp(0, self.ny as isize - 1)
            as usize;
        (cx, cy)
    }

    fn insert_point(&mut self, p: Vec2, id: usize) {
        if self.dense {
            let (cx, cy) = self.coord(p);
            self.cells[cy * self.nx + cx].push(id);
        } else {
            self.all.push(id);
        }
    }

    fn insert_segment(&mut self, a: Vec2, b: Vec2, id: usize) {
        if self.dense {
            let lo = Vec2::new(a.x.min(b.x), a.y.min(b.y));
            let hi = Vec2::new(a.x.max(b.x), a.y.max(b.y));
            let (x0, y0) = self.coord(lo);
            let (x1, y1) = self.coord(hi);
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    self.cells[cy * self.nx + cx].push(id);
                }
            }
        } else {
            self.all.push(id);
        }
    }

    fn any_nearby(&self, p: Vec2, mut pred: impl FnMut(usize) -> bool) -> bool {
        if !self.dense {
            return self.all.iter().copied().any(pred);
        }
        let (cx, cy) = self.coord(p);
        let x0 = cx.saturating_sub(1);
        let x1 = (cx + 1).min(self.nx - 1);
        let y0 = cy.saturating_sub(1);
        let y1 = (cy + 1).min(self.ny - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &id in &self.cells[y * self.nx + x] {
                    if pred(id) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Deterministic sizing-field-graded interior seeding with exact boundary-segment clearance.
fn adaptive_interior(
    boundary: &[Vec2],
    sizing: &SizingField,
    inst_id: &str,
) -> Result<Vec<Vec2>, Refusal> {
    let (mut lo, mut hi) = (boundary[0], boundary[0]);
    for &p in boundary {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    let s_seed = if sizing.sources.is_empty() {
        sizing.max_spacing
    } else {
        sizing.min_spacing
    };
    let step_y = s_seed * 0.866;
    let est = |start: f64, stop: f64, step: f64| -> Option<usize> {
        if !(start.is_finite() && stop.is_finite() && step.is_finite() && step > 0.0) {
            return None;
        }
        if stop <= start {
            return Some(0);
        }
        let n = ((stop - start) / step).ceil();
        if !n.is_finite() || n > 2_000_000.0 {
            None
        } else {
            Some(n as usize)
        }
    };
    let (Some(est_x), Some(est_y)) = (
        est(lo.x + s_seed / 2.0, hi.x, s_seed),
        est(lo.y + s_seed / 2.0, hi.y, step_y),
    ) else {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("{inst_id}: adaptive interior lattice exceeds 2,000,000 candidate sites"),
        ));
    };
    if est_x.saturating_mul(est_y) > 2_000_000 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("{inst_id}: adaptive interior lattice exceeds 2,000,000 candidate sites"),
        ));
    }
    let gx = arange(lo.x + s_seed / 2.0, hi.x, s_seed);
    let gy = arange(lo.y + s_seed / 2.0, hi.y, step_y);
    if gx.len().saturating_mul(gy.len()) > 2_000_000 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("{inst_id}: adaptive interior lattice exceeds 2,000,000 candidate sites"),
        ));
    }
    let nb = boundary.len();
    let mut seg_grid = SpatialGrid2D::new(lo, hi, sizing.max_spacing);
    for i in 0..nb {
        seg_grid.insert_segment(boundary[i], boundary[(i + 1) % nb], i);
    }
    let mut candidates: Vec<(f64, usize, usize, Vec2)> = Vec::new();
    for (j, &y) in gy.iter().enumerate() {
        for (i, &x) in gx.iter().enumerate() {
            let p = Vec2::new(if j % 2 == 1 { x + s_seed / 2.0 } else { x }, y);
            if !point_in_polygon(p, boundary) {
                continue;
            }
            let hp = sizing.eval(p);
            let boundary_clear = 0.55 * hp;
            let too_close_to_boundary = seg_grid.any_nearby(p, |seg_idx| {
                dist_point_segment(p, boundary[seg_idx], boundary[(seg_idx + 1) % nb])
                    <= boundary_clear
            });
            if too_close_to_boundary {
                continue;
            }
            candidates.push((hp, j, i, p));
        }
    }
    if sizing.sources.is_empty() {
        return Ok(candidates.into_iter().map(|(_, _, _, p)| p).collect());
    }
    // Accept finest sizing sites first (deterministic tie-break by lattice row/col) so coarse
    // interior points never shadow out refined triangles along tight curves or gathered seams.
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut pt_grid = SpatialGrid2D::new(lo, hi, sizing.max_spacing);
    let mut accepted: Vec<(Vec2, f64)> = Vec::new();
    for (hp, _, _, p) in candidates {
        let too_close_to_interior = pt_grid.any_nearby(p, |id| {
            let (q, hq) = accepted[id];
            norm2(p - q) < 0.85 * 0.5 * (hp + hq)
        });
        if too_close_to_interior {
            continue;
        }
        let id = accepted.len();
        accepted.push((p, hp));
        pt_grid.insert_point(p, id);
    }
    Ok(accepted.into_iter().map(|(p, _)| p).collect())
}

/// Clamped Voronoi center of a CCW triangle: exact circumcenter when acute, or the midpoint of the
/// hypotenuse when obtuse (guaranteed to lie on/inside the triangle).
fn triangle_voronoi_center(a: Vec2, b: Vec2, c: Vec2) -> Vec2 {
    let ab = b - a;
    let ac = c - a;
    if ab.x * ac.x + ab.y * ac.y <= 0.0 {
        return (b + c) * 0.5;
    }
    let ba = a - b;
    let bc = c - b;
    if ba.x * bc.x + ba.y * bc.y <= 0.0 {
        return (a + c) * 0.5;
    }
    let ca = a - c;
    let cb = b - c;
    if ca.x * cb.x + ca.y * cb.y <= 0.0 {
        return (a + b) * 0.5;
    }
    let d = 2.0 * (ab.x * ac.y - ab.y * ac.x);
    if !d.is_finite() || d.abs() <= 1e-18 {
        return (a + b + c) / 3.0;
    }
    let ab2 = ab.x * ab.x + ab.y * ab.y;
    let ac2 = ac.x * ac.x + ac.y * ac.y;
    let cc = a + Vec2::new((ab2 * ac.y - ac2 * ab.y) / d, (ac2 * ab.x - ab2 * ac.x) / d);
    if cc.x.is_finite() && cc.y.is_finite() {
        cc
    } else {
        (a + b + c) / 3.0
    }
}

type TriangulatedMesh = (Vec<[usize; 3]>, Vec<([usize; 2], f64)>);

/// Bounded density-weighted interior Lloyd CVT smoothing (`ρ(x) = h(x)⁻²`, fixed boundary and
/// authored crease vertices, star-validity backtracking, and constrained Delaunay re-triangulation
/// after each pass).
#[allow(clippy::too_many_arguments)]
fn smooth_interior_cvt(
    allp: &mut [Vec2],
    nb: usize,
    pinned_count: usize,
    crease_constraints: &[([usize; 2], f64)],
    mut faces: Vec<[usize; 3]>,
    mut resolved_creases: Vec<([usize; 2], f64)>,
    sizing: &SizingField,
    iterations: usize,
    inst_id: &str,
) -> Result<TriangulatedMesh, Refusal> {
    let n_free = allp.len().saturating_sub(pinned_count);
    if iterations == 0 || n_free == 0 {
        return Ok((faces, resolved_creases));
    }
    let stop_tol = CVT_STOP_REL * sizing.min_spacing;
    for _ in 0..iterations {
        let mut star: Vec<Vec<[usize; 3]>> = vec![Vec::new(); n_free];
        for &[i, j, k] in &faces {
            if i >= pinned_count {
                star[i - pinned_count].push([i, j, k]);
            }
            if j >= pinned_count {
                star[j - pinned_count].push([j, k, i]);
            }
            if k >= pinned_count {
                star[k - pinned_count].push([k, i, j]);
            }
        }
        let mut max_move = 0.0_f64;
        for v in pinned_count..allp.len() {
            let inc = &star[v - pinned_count];
            if inc.len() < 3 {
                continue;
            }
            let pv = allp[v];
            let mut num = Vec2::ZERO;
            let mut den = 0.0_f64;
            for &[_, u, w] in inc {
                if u == v || w == v || u == w {
                    continue;
                }
                let (pu, pw) = (allp[u], allp[w]);
                let ct = triangle_voronoi_center(pv, pu, pw);
                let m_vu = (pv + pu) * 0.5;
                let m_vw = (pv + pw) * 0.5;
                for (a, g) in [
                    (tri_area(pv, m_vu, ct).max(0.0), (pv + m_vu + ct) / 3.0),
                    (tri_area(pv, ct, m_vw).max(0.0), (pv + ct + m_vw) / 3.0),
                ] {
                    if a > 0.0 {
                        let h = sizing.eval(g);
                        let wt = a / (h * h);
                        num += g * wt;
                        den += wt;
                    }
                }
            }
            if den <= 0.0 || !num.x.is_finite() || !num.y.is_finite() {
                continue;
            }
            let target = num / den;
            let delta = (target - pv) * CVT_OMEGA;
            for alpha in [1.0, 0.5, 0.25, 0.125, 0.0625] {
                let cand = pv + delta * alpha;
                if !(cand.x.is_finite() && cand.y.is_finite()) {
                    continue;
                }
                let star_ok = inc.iter().all(|&[_, u, w]| {
                    let old_a = tri_area(pv, allp[u], allp[w]);
                    let new_a = tri_area(cand, allp[u], allp[w]);
                    new_a > 0.1 * old_a && new_a > 1e-12
                });
                if star_ok && point_in_polygon(cand, &allp[..nb]) {
                    allp[v] = cand;
                    max_move = max_move.max(norm2(cand - pv));
                    break;
                }
            }
        }
        let (next_faces, next_creases) =
            triangulate_with_creases(allp, nb, crease_constraints, inst_id)?;
        faces = next_faces;
        resolved_creases = next_creases;
        if max_move < stop_tol {
            break;
        }
    }
    Ok((faces, resolved_creases))
}

/// Opt-in garment construction mechanics multipliers for folded hem bands and sewn seam allowances
/// (FTX-27d).
///
/// Multipliers are dimensionless factors applied on top of each triangle's single-ply areal mass
/// and each hinge's base bending rigidity. Default values (`1.0×` everywhere, `0.0 mm` band
/// widths) are a bit-identical no-op preserving legacy digests and omitted from serialized reports
/// when default.
///
/// **No-Claim**: generic reference multipliers (e.g. `2×–3×` folded hem mass, `3×–8×` hem bending,
/// `2×–4×` seam-allowance bending) are uncalibrated structural approximations, not measured
/// laminate or stitch-class properties and do not establish garment fit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConstructionMechanicsOptions {
    /// Width of the folded hem band measured inward from open (non-seam) boundary edges, in mm
    /// (default `0.0`; e.g. `15.0–25.0` mm for a double-folded hem).
    pub hem_width_mm: f64,
    /// Areal mass multiplier applied to triangles in the folded hem band (`>= 1.0`, default `1.0`).
    pub hem_mass_multiplier: f64,
    /// Bending rigidity multiplier applied to hinges in the folded hem band (`>= 1.0`, default
    /// `1.0`).
    pub hem_bending_multiplier: f64,
    /// Width of the pressed seam-allowance band measured inward from sewn seam edges, in mm
    /// (default `0.0`: only the welded seam hinge line itself is stiffened unless `seam_width_mm > 0`).
    pub seam_width_mm: f64,
    /// Areal mass multiplier applied to triangles in the seam-allowance band (`>= 1.0`, default
    /// `1.0`).
    pub seam_mass_multiplier: f64,
    /// Bending rigidity multiplier applied to welded seam hinges and interior hinges inside
    /// `seam_width_mm` of a sewn seam (`>= 1.0`, default `1.0`).
    pub seam_bending_multiplier: f64,
}

impl Default for ConstructionMechanicsOptions {
    fn default() -> Self {
        Self {
            hem_width_mm: 0.0,
            hem_mass_multiplier: 1.0,
            hem_bending_multiplier: 1.0,
            seam_width_mm: 0.0,
            seam_mass_multiplier: 1.0,
            seam_bending_multiplier: 1.0,
        }
    }
}

impl ConstructionMechanicsOptions {
    /// Uncalibrated reference garment construction defaults (20 mm folded hem at 2.5× mass / 5×
    /// bending, 10 mm seam allowance at 2× mass / 3× bending). Structural approximation only, not
    /// measured laminate constants.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            hem_width_mm: 20.0,
            hem_mass_multiplier: 2.5,
            hem_bending_multiplier: 5.0,
            seam_width_mm: 10.0,
            seam_mass_multiplier: 2.0,
            seam_bending_multiplier: 3.0,
        }
    }

    /// True when all fields equal the legacy no-op default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// True when any mass or bending multiplier exceeds `1.0`.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.hem_mass_multiplier > 1.0
            || self.hem_bending_multiplier > 1.0
            || self.seam_mass_multiplier > 1.0
            || self.seam_bending_multiplier > 1.0
    }

    /// Validates all widths and multipliers fail-closed.
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`] for any non-finite value; [`RefusalCode::OutOfRange`] for
    /// out-of-range widths/multipliers or band multipliers > 1 paired with zero band width.
    pub fn validate(&self) -> Result<(), Refusal> {
        for (name, value) in [
            ("hem band width", self.hem_width_mm),
            ("hem mass multiplier", self.hem_mass_multiplier),
            ("hem bending multiplier", self.hem_bending_multiplier),
            ("seam allowance width", self.seam_width_mm),
            ("seam mass multiplier", self.seam_mass_multiplier),
            ("seam bending multiplier", self.seam_bending_multiplier),
        ] {
            Refusal::finite(name, value)?;
        }
        if !(0.0..=200.0).contains(&self.hem_width_mm) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "hem_width_mm {} must be within [0, 200] mm",
                    self.hem_width_mm
                ),
            ));
        }
        if !(0.0..=100.0).contains(&self.seam_width_mm) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "seam_width_mm {} must be within [0, 100] mm",
                    self.seam_width_mm
                ),
            ));
        }
        if !(1.0..=10.0).contains(&self.hem_mass_multiplier)
            || !(1.0..=10.0).contains(&self.seam_mass_multiplier)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "hem and seam mass multipliers must be within [1, 10]",
            ));
        }
        if !(1.0..=32.0).contains(&self.hem_bending_multiplier)
            || !(1.0..=32.0).contains(&self.seam_bending_multiplier)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "hem and seam bending multipliers must be within [1, 32]",
            ));
        }
        if (self.hem_mass_multiplier > 1.0 || self.hem_bending_multiplier > 1.0)
            && self.hem_width_mm <= 0.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "hem mass/bending multipliers > 1 require hem_width_mm > 0",
            ));
        }
        if self.hem_width_mm > 0.0
            && self.hem_mass_multiplier == 1.0
            && self.hem_bending_multiplier == 1.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "hem_width_mm > 0 requires hem_mass_multiplier > 1 or hem_bending_multiplier > 1",
            ));
        }
        if self.seam_mass_multiplier > 1.0 && self.seam_width_mm <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "seam_mass_multiplier > 1 requires seam_width_mm > 0",
            ));
        }
        if self.seam_width_mm > 0.0
            && self.seam_mass_multiplier == 1.0
            && self.seam_bending_multiplier == 1.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "seam_width_mm > 0 requires seam_mass_multiplier > 1 or seam_bending_multiplier > 1",
            ));
        }
        Ok(())
    }
}

/// Deterministic per-triangle and per-hinge construction multipliers derived from flat rest
/// geometry, piece ownership, and welded seam topology.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstructionField {
    /// Areal mass multiplier per retained triangle (`>= 1.0`).
    pub triangle_mass_multiplier: Vec<f64>,
    /// Band bending multiplier per retained triangle (`>= 1.0`).
    pub triangle_bending_multiplier: Vec<f64>,
    /// Effective bending rigidity multiplier per solver hinge (`>= 1.0`).
    pub hinge_bending_multiplier: Vec<f64>,
    /// Number of retained triangles classified inside the open hem band.
    pub hem_triangles: usize,
    /// Number of retained triangles classified inside the seam-allowance band.
    pub seam_band_triangles: usize,
    /// Number of welded seam hinges (`common_source_verts < 2`).
    pub seam_hinges: usize,
    /// Number of open (non-seam) boundary edges identified across all pieces.
    pub hem_edges: usize,
}

fn point_seg_dist2(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let ab2 = ab.x * ab.x + ab.y * ab.y;
    let t = if ab2 > 0.0 {
        ((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / ab2
    } else {
        0.0
    }
    .clamp(0.0, 1.0);
    let q = a + ab * t;
    let d = p - q;
    d.x * d.x + d.y * d.y
}

fn build_segment_grid(segs: &[(Vec2, Vec2)], width_m: f64) -> SpatialGrid2D {
    let mut lo = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut hi = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(a, b) in segs {
        lo.x = lo.x.min(a.x).min(b.x);
        lo.y = lo.y.min(a.y).min(b.y);
        hi.x = hi.x.max(a.x).max(b.x);
        hi.y = hi.y.max(a.y).max(b.y);
    }
    let pad = (width_m + 1e-12) * 1.01;
    let mut grid = SpatialGrid2D::new(
        Vec2::new(lo.x - pad, lo.y - pad),
        Vec2::new(hi.x + pad, hi.y + pad),
        pad.max(1e-6),
    );
    for (id, &(a, b)) in segs.iter().enumerate() {
        grid.insert_segment(a, b, id);
    }
    grid
}

/// Classifies open (non-seam) hem boundaries, welded seam hinges, and their inward construction
/// bands in each piece's flat rest coordinates (metres).
///
/// # Errors
/// [`RefusalCode::NonFinite`] or [`RefusalCode::OutOfRange`] on invalid `options`;
/// [`RefusalCode::DegenerateGeometry`] on mismatched array lengths, out-of-range indices, or
/// non-manifold welded edges shared by more than two retained triangles.
pub fn compute_construction_field(
    source_rest_m: &[Vec2],
    source_triangles: &[[usize; 3]],
    triangle_owner: &[usize],
    weld: &[usize],
    hinge_support: &[[(usize, f64); 2]],
    options: ConstructionMechanicsOptions,
) -> Result<ConstructionField, Refusal> {
    options.validate()?;
    let n_tris = source_triangles.len();
    if triangle_owner.len() != n_tris || source_rest_m.len() != weld.len() {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "construction field requires matching triangle owners and source/weld vertex maps",
        ));
    }
    if source_rest_m
        .iter()
        .any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "construction field requires finite flat rest coordinates",
        ));
    }
    type ConstructionEdgeUses = BTreeMap<(usize, usize), Vec<(usize, [usize; 2])>>;
    let mut edge_uses: ConstructionEdgeUses = BTreeMap::new();
    for (t, tri) in source_triangles.iter().enumerate() {
        if tri.iter().any(|&v| v >= source_rest_m.len()) {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("construction source triangle {t} indexes a missing vertex"),
            ));
        }
        let w = tri.map(|v| weld[v]);
        if w[0] == w[1] || w[1] == w[2] || w[0] == w[2] {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("construction triangle {t} is collapsed after welding"),
            ));
        }
        for k in 0..3 {
            let (sa, sb) = (tri[k], tri[(k + 1) % 3]);
            let (wa, wb) = (w[k], w[(k + 1) % 3]);
            edge_uses
                .entry((wa.min(wb), wa.max(wb)))
                .or_default()
                .push((t, [sa, sb]));
        }
    }

    let mut hem_segments: BTreeMap<usize, Vec<(Vec2, Vec2)>> = BTreeMap::new();
    let mut seam_segments: BTreeMap<usize, Vec<(Vec2, Vec2)>> = BTreeMap::new();
    let mut hem_edges = 0usize;
    for (key, uses) in &edge_uses {
        match uses.as_slice() {
            [(t, [sa, sb])] => {
                hem_edges += 1;
                hem_segments
                    .entry(triangle_owner[*t])
                    .or_default()
                    .push((source_rest_m[*sa], source_rest_m[*sb]));
            }
            [(t1, [a1, b1]), (t2, [a2, b2])] => {
                let common = source_triangles[*t1]
                    .iter()
                    .filter(|v| source_triangles[*t2].contains(v))
                    .count();
                if common < 2 {
                    seam_segments
                        .entry(triangle_owner[*t1])
                        .or_default()
                        .push((source_rest_m[*a1], source_rest_m[*b1]));
                    seam_segments
                        .entry(triangle_owner[*t2])
                        .or_default()
                        .push((source_rest_m[*a2], source_rest_m[*b2]));
                }
            }
            _ => {
                return Err(Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!("construction edge {key:?} is shared by more than two triangles"),
                ));
            }
        }
    }

    let hem_w_m = options.hem_width_mm * 1e-3;
    let seam_w_m = options.seam_width_mm * 1e-3;
    let hem_w_tol2 = (hem_w_m + 1e-12) * (hem_w_m + 1e-12);
    let seam_w_tol2 = (seam_w_m + 1e-12) * (seam_w_m + 1e-12);

    let hem_grids: BTreeMap<usize, SpatialGrid2D> = if hem_w_m > 0.0 {
        hem_segments
            .iter()
            .map(|(&owner, segs)| (owner, build_segment_grid(segs, hem_w_m)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let seam_grids: BTreeMap<usize, SpatialGrid2D> = if seam_w_m > 0.0 {
        seam_segments
            .iter()
            .map(|(&owner, segs)| (owner, build_segment_grid(segs, seam_w_m)))
            .collect()
    } else {
        BTreeMap::new()
    };

    let mut triangle_mass_multiplier = Vec::with_capacity(n_tris);
    let mut triangle_bending_multiplier = Vec::with_capacity(n_tris);
    let mut hem_triangles = 0usize;
    let mut seam_band_triangles = 0usize;

    for (t, tri) in source_triangles.iter().enumerate() {
        let owner = triangle_owner[t];
        let c = (source_rest_m[tri[0]] + source_rest_m[tri[1]] + source_rest_m[tri[2]]) / 3.0;
        let in_hem = hem_w_m > 0.0
            && hem_grids.get(&owner).is_some_and(|grid| {
                let segs = &hem_segments[&owner];
                grid.any_nearby(c, |id| {
                    let (a, b) = segs[id];
                    point_seg_dist2(c, a, b) <= hem_w_tol2
                })
            });
        let in_seam = seam_w_m > 0.0
            && seam_grids.get(&owner).is_some_and(|grid| {
                let segs = &seam_segments[&owner];
                grid.any_nearby(c, |id| {
                    let (a, b) = segs[id];
                    point_seg_dist2(c, a, b) <= seam_w_tol2
                })
            });
        let mut m_mult = 1.0_f64;
        let mut b_mult = 1.0_f64;
        if in_hem {
            hem_triangles += 1;
            m_mult = m_mult.max(options.hem_mass_multiplier);
            b_mult = b_mult.max(options.hem_bending_multiplier);
        }
        if in_seam {
            seam_band_triangles += 1;
            m_mult = m_mult.max(options.seam_mass_multiplier);
            b_mult = b_mult.max(options.seam_bending_multiplier);
        }
        triangle_mass_multiplier.push(m_mult);
        triangle_bending_multiplier.push(b_mult);
    }

    let mut hinge_bending_multiplier = Vec::with_capacity(hinge_support.len());
    let mut seam_hinges = 0usize;
    for &[(t1, wa), (t2, wb)] in hinge_support {
        if t1 >= n_tris
            || t2 >= n_tris
            || !wa.is_finite()
            || !wb.is_finite()
            || wa < 0.0
            || wb < 0.0
            || wa + wb <= 0.0
        {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "invalid hinge support in construction field",
            ));
        }
        let common = source_triangles[t1]
            .iter()
            .filter(|v| source_triangles[t2].contains(v))
            .count();
        let is_seam_hinge = common < 2;
        let (ba, bb) = (
            triangle_bending_multiplier[t1],
            triangle_bending_multiplier[t2],
        );
        let mut hm = if ba == bb {
            ba
        } else {
            let scale = wa.max(wb);
            let (u, v) = (wa / scale, wb / scale);
            ba * (u / (u + v)) + bb * (v / (u + v))
        };
        if is_seam_hinge {
            seam_hinges += 1;
            hm = hm.max(options.seam_bending_multiplier);
        }
        hinge_bending_multiplier.push(hm);
    }

    Ok(ConstructionField {
        triangle_mass_multiplier,
        triangle_bending_multiplier,
        hinge_bending_multiplier,
        hem_triangles,
        seam_band_triangles,
        seam_hinges,
        hem_edges,
    })
}

fn parse_crease_angle_rad(raw: Option<&Value>, context: &str) -> Result<Option<f64>, Refusal> {
    let Some(v) = raw.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let deg = number(v, &format!("{context} crease_angle_deg"))?;
    if !(deg.is_finite() && deg.abs() < 180.0) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "{context}: crease_angle_deg {deg} must be finite and strictly within (-180, 180)"
            ),
        ));
    }
    if deg == 0.0 {
        return Ok(None);
    }
    Ok(Some(deg.to_radians()))
}

fn extract_piece_creases(
    piece: &Value,
    inst: &Instance,
    loop_pts: &[Vec2],
    spacing: f64,
) -> Result<Vec<(Vec<Vec2>, f64)>, Refusal> {
    let Some(marks) = piece.get("internal").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let nb = loop_pts.len();
    let min_boundary_dist = |p: Vec2| -> f64 {
        (0..nb)
            .map(|i| dist_point_segment(p, loop_pts[i], loop_pts[(i + 1) % nb]))
            .fold(f64::INFINITY, f64::min)
    };
    let fold_axis: Option<(Vec2, Vec2)> = piece
        .get("cut")
        .and_then(|c| c.get("on_fold"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .and_then(|fold_id| {
            let edge = piece
                .get("edges")?
                .as_array()?
                .iter()
                .find(|e| e.get("id").and_then(Value::as_str) == Some(fold_id))?;
            let (from, to) = (edge.get("from")?.as_str()?, edge.get("to")?.as_str()?);
            let verts = piece.get("vertices")?.as_object()?;
            let pt = |k: &str| -> Option<Vec2> {
                let a = verts.get(k)?.as_array()?;
                Some(Vec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?))
            };
            let (a, b) = (pt(from)?, pt(to)?);
            let len = det::hypot(b.x - a.x, b.y - a.y);
            (a.is_finite() && b.is_finite() && len.is_finite() && len > 0.0).then_some((a, b))
        });
    let reflect_across = |p: Vec2, a: Vec2, b: Vec2| -> Vec2 {
        let ab = b - a;
        let len = det::hypot(ab.x, ab.y);
        let d = Vec2::new(ab.x / len, ab.y / len);
        let w = p - a;
        let k = 2.0 * (w.x * d.x + w.y * d.y);
        Vec2::new((a.x + k * d.x) - w.x, (a.y + k * d.y) - w.y)
    };
    let mut out = Vec::new();
    for (idx, mark) in marks.iter().enumerate() {
        let context = format!("{} internal[{idx}]", inst.id);
        let Some(angle_rad) = parse_crease_angle_rad(mark.get("crease_angle_deg"), &context)?
        else {
            continue;
        };
        if mark.get("kind").and_then(Value::as_str) == Some("cut") {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "{context}: internal cut mark cannot carry crease_angle_deg; use kind \"draw\" for pressed creases/pleats"
                ),
            ));
        }
        let raw_pts = mark
            .get("pts")
            .and_then(Value::as_array)
            .filter(|a| a.len() >= 2)
            .ok_or_else(|| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("{context}: crease requires pts with at least 2 [x, y] points"),
                )
            })?;
        let mut drafted_poly = Vec::with_capacity(raw_pts.len());
        for (pi, item) in raw_pts.iter().enumerate() {
            let pair = item.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("{context}.pts[{pi}] must be [x, y]"),
                )
            })?;
            let x = number(&pair[0], &format!("{context}.pts[{pi}][0]"))?;
            let y = number(&pair[1], &format!("{context}.pts[{pi}][1]"))?;
            if !(x.is_finite() && y.is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("{context}.pts[{pi}] must be finite"),
                ));
            }
            drafted_poly.push(Vec2::new(x, y));
        }
        if mark.get("closed").is_some_and(truthy) {
            let mut ring: Vec<Vec2> = Vec::with_capacity(drafted_poly.len());
            for pt in drafted_poly {
                if ring
                    .last()
                    .is_none_or(|&prev| det::hypot(pt.x - prev.x, pt.y - prev.y) > 1e-6)
                {
                    ring.push(pt);
                }
            }
            if ring.len() > 1
                && det::hypot(
                    ring[0].x - ring.last().unwrap().x,
                    ring[0].y - ring.last().unwrap().y,
                ) <= 1e-6
            {
                ring.pop();
            }
            if ring.len() < 3 {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("{context}: closed crease requires at least 3 distinct [x, y] points"),
                ));
            }
            ring.push(ring[0]);
            drafted_poly = ring;
        }
        let mut copies = vec![drafted_poly.clone()];
        if let Some((fa, fb)) = fold_axis {
            let off_fold = drafted_poly.iter().any(|&p| {
                let r = reflect_across(p, fa, fb);
                det::hypot(r.x - p.x, r.y - p.y) > 1e-3
            });
            if off_fold {
                copies.push(
                    drafted_poly
                        .iter()
                        .map(|&p| reflect_across(p, fa, fb))
                        .collect(),
                );
            }
        }
        for copy in copies {
            let mut poly = Vec::with_capacity(copy.len());
            for (pi, raw_p) in copy.into_iter().enumerate() {
                let p = if inst.mirrored {
                    Vec2::new(-raw_p.x, raw_p.y)
                } else {
                    raw_p
                };
                if !point_in_polygon(p, loop_pts) && min_boundary_dist(p) > 1e-3 {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!("{context}.pts[{pi}] lies outside the piece outline"),
                    ));
                }
                poly.push(p);
            }
            let mut sampled = Vec::new();
            for seg in poly.windows(2) {
                let len = det::hypot(seg[1].x - seg[0].x, seg[1].y - seg[0].y);
                if len <= 1e-6 {
                    continue;
                }
                let n = ((len / spacing).ceil() as usize).max(1);
                if n > 100_000 {
                    return Err(Refusal::new(
                        RefusalCode::BudgetExceeded,
                        format!("{context}: crease sampling exceeds 100,000 segments"),
                    ));
                }
                if sampled.is_empty() {
                    sampled.push(seg[0]);
                }
                for k in 1..=n {
                    let t = k as f64 / n as f64;
                    let pt = seg[0] + (seg[1] - seg[0]) * t;
                    if !point_in_polygon(pt, loop_pts) && min_boundary_dist(pt) > 1e-3 {
                        return Err(Refusal::new(
                            RefusalCode::OutOfRange,
                            format!("{context}: crease segment exits the piece outline"),
                        ));
                    }
                    sampled.push(pt);
                }
            }
            if sampled.len() < 2 {
                return Err(Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!("{context}: crease polyline has zero length"),
                ));
            }
            out.push((sampled, angle_rad));
        }
    }
    Ok(out)
}

/// Inserts crease vertices that fall strictly between boundary samples into unsewn outline edges
/// (preserving CCW order and `mesh.index` with zero T-junctions) and refuses crease vertices that
/// land mid-segment on a sewn edge (where inserting a vertex would break 1-to-1 seam pairing).
fn anchor_boundary_crease_points(
    inst_id: &str,
    edge_samples: &mut [(String, String, Vec<Vec2>, bool)],
    piece_creases: &mut [(Vec<Vec2>, f64)],
) -> Result<bool, Refusal> {
    let mut insertions: Vec<(usize, usize, f64, Vec2)> = Vec::new();
    for (poly, _) in piece_creases.iter_mut() {
        for p in poly.iter_mut() {
            // Exact match against any existing boundary vertex needs no boundary edit.
            if let Some(existing) = edge_samples
                .iter()
                .flat_map(|(_, _, pts, _)| pts.iter())
                .find(|q| norm2(**q - *p) <= 1e-3)
            {
                *p = *existing;
                continue;
            }
            let mut best: Option<(f64, usize, usize, f64, Vec2)> = None;
            for (ei, (_, _, pts, _)) in edge_samples.iter().enumerate() {
                for (si, seg) in pts.windows(2).enumerate() {
                    let d = dist_point_segment(*p, seg[0], seg[1]);
                    if d <= 1e-3 && best.is_none_or(|b| d < b.0) {
                        let ab = seg[1] - seg[0];
                        let l2 = ab.x * ab.x + ab.y * ab.y;
                        let t = if l2 > 0.0 {
                            (((p.x - seg[0].x) * ab.x + (p.y - seg[0].y) * ab.y) / l2)
                                .clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let proj = seg[0] + ab * t;
                        best = Some((d, ei, si, t, proj));
                    }
                }
            }
            let Some((_, ei, si, t, proj)) = best else {
                continue;
            };
            if edge_samples[ei].3 {
                return Err(Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!(
                        "{inst_id}/{}: authored crease meets a sewn edge between seam mesh samples",
                        edge_samples[ei].0
                    ),
                )
                .repair(
                    "Split the sewn edge with a pattern vertex at the crease intersection (so both \
                     sides of the seam share the node) or end the crease inside the piece.",
                ));
            }
            *p = proj;
            insertions.push((ei, si, t, proj));
        }
    }
    if insertions.is_empty() {
        return Ok(false);
    }
    // Insert from back to front per edge/segment so earlier indices stay valid.
    insertions.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.total_cmp(&a.2))
    });
    for (ei, si, _, proj) in insertions {
        let pts = &mut edge_samples[ei].2;
        if pts.iter().all(|q| norm2(*q - proj) > 1e-3) {
            pts.insert(si + 1, proj);
        }
    }
    Ok(true)
}

/// At most this many closure pairs per pattern (spec 04 §2.8).
const MAX_CLOSURE_PAIRS: usize = 4096;

/// One end of an authored closure pair (spec 04 §2.8, native extension): a point of a simulated instance, in
/// that instance's frame (a `.L` instance's piece x mirrored, as for internal marks).
struct ClosureEnd {
    closure: String,
    instance: String,
    at: Vec2,
    vertex: Option<usize>,
}

/// The pattern's `closures` (spec 04 §2.8): two ends per pair, a then b. A closure naming an instance outside the
/// drape is left out, as a seam is; any malformed closure refuses.
fn authored_closures(pattern: &Pattern, simulated: &[&str]) -> Result<Vec<ClosureEnd>, Refusal> {
    let invalid = |m: String| Refusal::new(RefusalCode::InvalidDocument, m);
    let Some(list) = pattern.raw().get("closures") else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .ok_or_else(|| invalid("closures must be a list".into()))?;
    let mut ids = BTreeSet::new();
    let (mut ends, mut pairs) = (Vec::new(), 0usize);
    for (i, closure) in list.iter().enumerate() {
        let id = closure
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid(format!("closures[{i}] needs a non-empty string id")))?;
        if !ids.insert(id) {
            return Err(invalid(format!("duplicate closure id '{id}'")));
        }
        let instance = |key: &str| -> Result<&Instance, Refusal> {
            let name = closure
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| invalid(format!("closure {id}: '{key}' must name an instance")))?;
            pattern.instance(name).ok_or_else(|| {
                invalid(format!("closure {id}: unknown instance '{name}'"))
                    .repair("Name a cut instance (`front.R`, `front.L`, or the piece id when it is cut once).")
            })
        };
        let (a, b) = (instance("a")?, instance("b")?);
        let points = closure
            .get("points")
            .and_then(Value::as_array)
            .filter(|p| !p.is_empty())
            .ok_or_else(|| {
                invalid(format!(
                    "closure {id}: 'points' must list [[xa, ya], [xb, yb]] pairs"
                ))
            })?;
        pairs = pairs.saturating_add(points.len());
        if pairs > MAX_CLOSURE_PAIRS {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!("more than {MAX_CLOSURE_PAIRS} closure pairs"),
            ));
        }
        let point = |v: &Value, inst: &Instance, at: String| -> Result<Vec2, Refusal> {
            let xy = v
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or_else(|| invalid(format!("{at} must be [x, y]")))?;
            let (x, y) = (number(&xy[0], &at)?, number(&xy[1], &at)?);
            if !(x.is_finite() && y.is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("{at} must be finite"),
                ));
            }
            Ok(Vec2::new(if inst.mirrored { -x } else { x }, y))
        };
        let active = simulated.contains(&a.id.as_str()) && simulated.contains(&b.id.as_str());
        for (k, pair) in points.iter().enumerate() {
            let pair = pair.as_array().filter(|p| p.len() == 2).ok_or_else(|| {
                invalid(format!(
                    "closure {id}: points[{k}] must be [[xa, ya], [xb, yb]]"
                ))
            })?;
            let pa = point(&pair[0], a, format!("closure {id}: points[{k}][0]"))?;
            let pb = point(&pair[1], b, format!("closure {id}: points[{k}][1]"))?;
            if a.id == b.id && norm2(pa - pb) <= 1e-3 {
                return Err(invalid(format!(
                    "closure {id}: points[{k}] joins a point of {} to itself",
                    a.id
                )));
            }
            if active {
                for (inst, at) in [(a, pa), (b, pb)] {
                    ends.push(ClosureEnd {
                        closure: id.to_string(),
                        instance: inst.id.clone(),
                        at,
                        vertex: None,
                    });
                }
            }
        }
    }
    Ok(ends)
}

/// How near the sampled outline a closure point is taken to lie on it (mm): an authored point on a curved edge lies
/// up to a chord's sagitta off the straight segments between samples (spec 04 §2.8).
const CLOSURE_ON_OUTLINE_MM: f64 = 1.0;

/// Places one instance's closure points on its outline (spec 04 §2.8). A point within [`CLOSURE_ON_OUTLINE_MM`] of
/// the sampled outline must lie on an unsewn edge: it moves onto the nearest outline segment and takes the place of
/// that segment's nearer end sample when that is within half a spacing and is neither a pattern corner nor another
/// closure point's (so no short edge is made: hooks every 10 mm on an edge sampled every 10 mm each take a sample);
/// otherwise it is inserted between the two. Points inside the outline are left for the interior; points outside
/// refuse. Returns whether any edge's samples changed.
fn anchor_boundary_closure_points(
    inst_id: &str,
    edge_samples: &mut [(String, String, Vec<Vec2>, bool)],
    points: &mut [Vec2],
    spacing: f64,
) -> Result<bool, Refusal> {
    let mut changed = false;
    let mut claimed: Vec<Vec2> = Vec::new();
    for p in points.iter_mut() {
        let outline: Vec<Vec2> = edge_samples
            .iter()
            .flat_map(|(_, _, pts, _)| pts[..pts.len().saturating_sub(1)].iter().copied())
            .collect();
        let mut best: Option<(f64, usize, usize, Vec2)> = None;
        for (ei, (_, _, pts, _)) in edge_samples.iter().enumerate() {
            for (si, seg) in pts.windows(2).enumerate() {
                let d = dist_point_segment(*p, seg[0], seg[1]);
                if best.is_none_or(|b| d < b.0) {
                    let ab = seg[1] - seg[0];
                    let l2 = ab.x * ab.x + ab.y * ab.y;
                    let t = if l2 > 0.0 {
                        (((p.x - seg[0].x) * ab.x + (p.y - seg[0].y) * ab.y) / l2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    best = Some((d, ei, si, seg[0] + ab * t));
                }
            }
        }
        let Some((d, ei, si, proj)) = best else {
            continue;
        };
        if d > CLOSURE_ON_OUTLINE_MM {
            if !point_in_polygon(*p, &outline) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "{inst_id}: closure point ({:.2}, {:.2}) lies outside the piece outline",
                        p.x, p.y
                    ),
                )
                .repair("Give closure points in the piece's own drafted frame, inside its outline or on an unsewn edge."));
            }
            continue;
        }
        let (edge, _, pts, sewn) = &mut edge_samples[ei];
        if *sewn {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("{inst_id}/{edge}: a closure point lies on a sewn edge"),
            )
            .repair("Place the closure point inside the piece or on an unsewn edge (a front edge, a hem)."));
        }
        if let Some(existing) = pts.iter().find(|q| norm2(**q - proj) <= 1e-3) {
            *p = *existing;
            claimed.push(*p);
            continue;
        }
        // Only the segment's own ends may move onto the point (the outline keeps its order), never the edge's end
        // samples (pattern corners and the neighbouring edges' first samples) and never another closure point's.
        let last = pts.len() - 1;
        let near = [si, si + 1]
            .into_iter()
            .filter(|&j| j >= 1 && j < last && claimed.iter().all(|c| norm2(*c - pts[j]) > 1e-3))
            .map(|j| (norm2(pts[j] - proj), j))
            .filter(|&(dist, _)| dist <= 0.5 * spacing)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match near {
            Some((_, j)) => pts[j] = proj,
            None => pts.insert(si + 1, proj),
        }
        *p = proj;
        claimed.push(proj);
        changed = true;
    }
    Ok(changed)
}

/// Two closure pairs whose points are mesh neighbours would weld into one edge carrying every triangle on those
/// neighbour edges: more than two is no surface (welded points a few mm inside both edges, a hook every 10 mm). Points
/// on both unsewn edges weld like a seam (one triangle each side) and pass.
fn refuse_closures_welding_shared_edges(
    mesh: &GarmentMesh,
    ends: &[ClosureEnd],
) -> Result<(), Refusal> {
    let mut pair_of: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, end) in ends.iter().enumerate() {
        if let Some(v) = end.vertex {
            pair_of.entry(v).or_insert(k / 2);
        }
    }
    let mut triangles: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for f in &mesh.faces {
        for (u, v) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            if let (Some(&pu), Some(&pv)) = (pair_of.get(&u), pair_of.get(&v))
                && pu != pv
            {
                *triangles.entry((pu.min(pv), pu.max(pv))).or_insert(0) += 1;
            }
        }
    }
    if let Some((&(p, q), &n)) = triangles.iter().find(|&(_, &n)| n > 2) {
        let at = |k: usize| ends[2 * k].at;
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!(
                "closure {}: points ({:.1}, {:.1}) and ({:.1}, {:.1}) are mesh neighbours on both pieces, so their \
                 welds would share one edge among {n} triangles",
                ends[2 * p].closure,
                at(p).x,
                at(p).y,
                at(q).x,
                at(q).y
            ),
        )
        .repair(
            "Put hooks that meet edge to edge exactly on both unsewn edges (they then join like a seam), or space \
             the closure points at least two mesh spacings apart.",
        ));
    }
    Ok(())
}

/// Constrained Delaunay of `points` with the first `nb` as the closed boundary loop and optional
/// authored interior crease constraints; returns CCW interior faces and resolved crease segments.
/// When `crease_constraints` is empty, delegates directly to [`triangulate`] for bit-exact parity.
fn triangulate_with_creases(
    points: &[Vec2],
    nb: usize,
    crease_constraints: &[([usize; 2], f64)],
    inst: &str,
) -> Result<TriangulatedMesh, Refusal> {
    if crease_constraints.is_empty() {
        return Ok((triangulate(points, nb, inst)?, Vec::new()));
    }
    let bad = |m: String| Refusal::new(RefusalCode::DegenerateGeometry, m);
    let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> =
        ConstrainedDelaunayTriangulation::new();
    let mut handles = Vec::with_capacity(points.len());
    let mut first: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, p) in points.iter().enumerate() {
        let h = cdt
            .insert(Point2::new(p.x, p.y))
            .map_err(|e| bad(format!("{inst}: cannot triangulate point {i}: {e:?}")))?;
        first.entry(h.index()).or_insert(i);
        handles.push(h);
    }
    for k in 0..nb {
        let (a, b) = (handles[k], handles[(k + 1) % nb]);
        if a == b {
            continue;
        }
        if !cdt.can_add_constraint(a, b) {
            return Err(bad(format!(
                "{inst}: the outline crosses itself near boundary sample {k}"
            )));
        }
        cdt.add_constraint(a, b);
    }
    // Snapshot every boundary constraint edge (including any sub-edges split by crease endpoints on
    // the outline) before adding interior crease constraints so interior creases never invert the
    // odd/even inside-outside flood-fill parity.
    let edge_key = |u: usize, v: usize| (u.min(v), u.max(v));
    let mut boundary_constraints: BTreeSet<(usize, usize)> = BTreeSet::new();
    for e in cdt.undirected_edges() {
        if cdt.is_constraint_edge(e.fix()) {
            let [u, v] = e.vertices().map(|h| h.fix().index());
            boundary_constraints.insert(edge_key(u, v));
        }
    }
    let mut assigned_creases: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut record_crease = |su: usize, sv: usize, angle: f64| -> Result<(), Refusal> {
        let sk = edge_key(su, sv);
        if boundary_constraints.contains(&sk) {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "{inst}: authored piece internal crease lies along a boundary edge"
                ),
            )
            .repair(
                "Place piece internal creases inside the piece outline, or set crease_angle_deg on the seam for a creased seam.",
            ));
        }
        let (ia, ib) = (first[&su], first[&sv]);
        if ia == ib {
            return Ok(());
        }
        let pk = edge_key(ia, ib);
        if let Some(&prev) = assigned_creases.get(&pk) {
            if (prev - angle).abs() > 1e-9 {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("{inst}: conflicting crease angles on shared edge {pk:?}"),
                ));
            }
        } else {
            assigned_creases.insert(pk, angle);
        }
        Ok(())
    };
    for &([ca, cb], angle) in crease_constraints {
        let (ha, hb) = (handles[ca], handles[cb]);
        if ha == hb {
            continue;
        }
        if !cdt.can_add_constraint(ha, hb) {
            return Err(bad(format!(
                "{inst}: authored crease segment ({ca}, {cb}) crosses outline or another crease"
            )));
        }
        cdt.add_constraint(ha, hb);
        if let Some(dir) = cdt.get_edge_from_neighbors(ha, hb)
            && cdt.is_constraint_edge(dir.as_undirected().fix())
        {
            record_crease(ha.index(), hb.index(), angle)?;
        } else {
            // Spade split `(ha, hb)` across one or more collinear vertices. Collect every
            // constraint sub-edge lying on `[pa, pb]` (including already-constrained sub-edges)
            // so conflicting overlapping creases are refused rather than silently skipped.
            let (pa, pb) = (points[ca], points[cb]);
            let tol = (1e-6 * norm2(pb - pa)).max(1e-9);
            let seg_edges: Vec<(usize, usize)> = cdt
                .undirected_edges()
                .filter_map(|e| {
                    if !cdt.is_constraint_edge(e.fix()) {
                        return None;
                    }
                    let [u, v] = e.vertices().map(|h| h.fix().index());
                    let (pu, pv) = (points[first[&u]], points[first[&v]]);
                    (dist_point_segment(pu, pa, pb) <= tol && dist_point_segment(pv, pa, pb) <= tol)
                        .then_some(edge_key(u, v))
                })
                .collect();
            for (su, sv) in seg_edges {
                record_crease(su, sv, angle)?;
            }
        }
    }
    let mut adjacent: Vec<Vec<(usize, usize)>> = vec![Vec::new(); cdt.num_all_faces()];
    for e in cdt.undirected_edges() {
        let d = e.as_directed();
        let (f1, f2) = (d.face().fix().index(), d.rev().face().fix().index());
        let [u, v] = e.vertices().map(|h| h.fix().index());
        let crossing = usize::from(boundary_constraints.contains(&edge_key(u, v)));
        adjacent[f1].push((f2, crossing));
        adjacent[f2].push((f1, crossing));
    }
    let mut depth: Vec<Option<usize>> = vec![None; adjacent.len()];
    let outer = cdt.outer_face().fix().index();
    depth[outer] = Some(0);
    let mut queue = std::collections::VecDeque::from([outer]);
    while let Some(fi) = queue.pop_front() {
        let d = depth[fi].unwrap_or(0);
        for &(n, crossing) in &adjacent[fi] {
            if depth[n].is_none() {
                depth[n] = Some(d + crossing);
                queue.push_back(n);
            }
        }
    }
    let mut faces = Vec::new();
    for f in cdt.inner_faces() {
        if depth[f.fix().index()].unwrap_or(0).is_multiple_of(2) {
            continue;
        }
        let v = f.vertices().map(|h| first[&h.fix().index()]);
        let (a, b, c) = (points[v[0]], points[v[1]], points[v[2]]);
        let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        faces.push(if cross < 0.0 { [v[2], v[1], v[0]] } else { v });
    }
    let resolved = assigned_creases
        .into_iter()
        .map(|((u, v), a)| ([u, v], a))
        .collect();
    Ok((faces, resolved))
}

/// Constrained Delaunay of `points` with the first `nb` as the closed boundary loop; the triangles
/// inside the loop, counter-clockwise, as indices into `points`.
fn triangulate(points: &[Vec2], nb: usize, inst: &str) -> Result<Vec<[usize; 3]>, Refusal> {
    let bad = |m: String| Refusal::new(RefusalCode::DegenerateGeometry, m);
    let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> =
        ConstrainedDelaunayTriangulation::new();
    let mut handles = Vec::with_capacity(points.len());
    // First input index of each spade vertex (coincident points share one).
    let mut first: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, p) in points.iter().enumerate() {
        let h = cdt
            .insert(Point2::new(p.x, p.y))
            .map_err(|e| bad(format!("{inst}: cannot triangulate point {i}: {e:?}")))?;
        first.entry(h.index()).or_insert(i);
        handles.push(h);
    }
    for k in 0..nb {
        let (a, b) = (handles[k], handles[(k + 1) % nb]);
        if a == b {
            continue;
        }
        if !cdt.can_add_constraint(a, b) {
            return Err(bad(format!(
                "{inst}: the outline crosses itself near boundary sample {k}"
            )));
        }
        cdt.add_constraint(a, b);
    }
    // Inside = an odd number of constraint edges crossed on the way in from the outer face (a flood
    // fill over face adjacency, as the reference keeps the faces of the constraint loop's region; a
    // centroid test would keep slivers along straight edges whose centroid rounds onto the line).
    let mut adjacent: Vec<Vec<(usize, usize)>> = vec![Vec::new(); cdt.num_all_faces()];
    for e in cdt.undirected_edges() {
        let d = e.as_directed();
        let (f1, f2) = (d.face().fix().index(), d.rev().face().fix().index());
        let crossing = usize::from(cdt.is_constraint_edge(e.fix()));
        adjacent[f1].push((f2, crossing));
        adjacent[f2].push((f1, crossing));
    }
    let mut depth: Vec<Option<usize>> = vec![None; adjacent.len()];
    let outer = cdt.outer_face().fix().index();
    depth[outer] = Some(0);
    let mut queue = std::collections::VecDeque::from([outer]);
    while let Some(fi) = queue.pop_front() {
        let d = depth[fi].unwrap_or(0);
        for &(n, crossing) in &adjacent[fi] {
            if depth[n].is_none() {
                depth[n] = Some(d + crossing);
                queue.push_back(n);
            }
        }
    }
    let mut faces = Vec::new();
    for f in cdt.inner_faces() {
        if depth[f.fix().index()].unwrap_or(0).is_multiple_of(2) {
            continue;
        }
        let v = f.vertices().map(|h| first[&h.fix().index()]);
        let (a, b, c) = (points[v[0]], points[v[1]], points[v[2]]);
        let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        faces.push(if cross < 0.0 { [v[2], v[1], v[0]] } else { v });
    }
    Ok(faces)
}

fn number(v: &Value, what: &str) -> Result<f64, Refusal> {
    v.as_f64().ok_or_else(|| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            format!("{what} must be a number, not {v}"),
        )
    })
}

/// Builds the garment mesh of `pattern` at `spacing` mm (spec 04 §2; the reference uses 12 mm).
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] for a broken reference (unknown edge, malformed seam, a non-numeric
/// ratio or `sim_scale`); [`RefusalCode::DegenerateGeometry`] for implausible seam sides, an outline
/// that crosses itself, or seam sides with different sample counts; [`RefusalCode::OutOfRange`] for a
/// non-positive spacing.
pub fn build_garment(pattern: &Pattern, spacing: f64) -> Result<GarmentMesh, Refusal> {
    build_garment_with_options(pattern, spacing, MeshOptions::default())
}

/// Builds the garment mesh of `pattern` at nominal `spacing` mm with optional curvature/gather
/// refinement and bounded interior Lloyd CVT smoothing ([`MeshOptions`]).
///
/// When `options` is [`MeshOptions::default()`], the output is bit-identical to [`build_garment`].
///
/// # Errors
/// As [`build_garment`], plus [`MeshOptions::validate`] and [`RefusalCode::BudgetExceeded`] if
/// adaptive refinement exceeds sample or lattice bounds.
#[allow(clippy::too_many_lines)] // one pass, in the reference's order
pub fn build_garment_with_options(
    pattern: &Pattern,
    spacing: f64,
    options: MeshOptions,
) -> Result<GarmentMesh, Refusal> {
    if !(spacing.is_finite() && spacing > 0.0) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("mesh spacing {spacing} mm must be positive"),
        ));
    }
    if !options.is_default() {
        options.validate(spacing)?;
    }
    if !pattern.build_errors.is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "cannot mesh malformed pattern: {}",
                pattern.build_errors.join("; ")
            ),
        ));
    }
    let raw = pattern.raw();
    let piece_def = |inst: &Instance| &raw["pieces"][inst.piece_index];
    let insts: Vec<&Instance> = pattern
        .instances
        .iter()
        .filter(|i| {
            let p = piece_def(i);
            p.get("sim") != Some(&Value::Bool(false)) && p.get("placement").is_some_and(truthy)
        })
        .collect();
    let ids: Vec<&str> = insts.iter().map(|i| i.id.as_str()).collect();
    let on_sim =
        |r: Option<&str>| r.is_some_and(|r| ids.contains(&r.split('/').next().unwrap_or(r)));
    let mut edge_pts: BTreeMap<(String, String), Vec<Vec2>> = BTreeMap::new();
    let mut seam_info = Vec::new();
    for s in pattern.seams() {
        if !(on_sim(s.side_ref("a")) && on_sim(s.side_ref("b"))) {
            continue;
        }
        let pr = pattern
            .seam_pairs(s, spacing)
            .map_err(|e| Refusal::new(RefusalCode::DegenerateGeometry, e.message().to_string()))?;
        let (ra, rb) = (s.side_ref("a").unwrap_or(""), s.side_ref("b").unwrap_or(""));
        let (ia, ea) = pattern.side(ra).map_err(|e| doc_error(&e))?;
        let (ib, eb) = pattern.side(rb).map_err(|e| doc_error(&e))?;
        let rev = s.reverse();
        let ratio = match s.0.get("ratio") {
            None => 1.0,
            Some(v) => number(v, &format!("seam {} ratio", s.id_text()))?,
        };
        let (a_pts, b_pts) = if options.min_spacing_mm.is_some() {
            adaptive_seam_pairs(s, &pr, ia, &ea, ib, &eb, rev, ratio, spacing, options)?
        } else {
            (pr.a, pr.b)
        };
        let b_loop: Vec<Vec2> = if rev {
            b_pts.iter().rev().copied().collect()
        } else {
            b_pts
        };
        assign_path(ia, &ea, &a_pts, &mut edge_pts)?;
        assign_path(ib, &eb, &b_loop, &mut edge_pts)?;
        let declared = |key: &str| {
            s.0.get(key)
                .map(|v| number(v, &format!("seam {} {key}", s.id_text())))
                .transpose()
        };
        let gather_relief = match (
            declared("gather_relief_mm")?,
            declared("gather_compression")?,
        ) {
            (None, None) => None,
            (relief, compression) => {
                let relief = GatherRelief {
                    relief_mm: relief.unwrap_or(0.0),
                    compression: compression.unwrap_or(crate::start::GATHER_COMPRESSION),
                };
                let valid = relief.relief_mm.is_finite()
                    && relief.relief_mm >= 0.0
                    && relief.compression > 0.0
                    && relief.compression <= 1.0;
                if !valid {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "seam {}: gather_relief_mm must be a length of 0 or more and gather_compression a factor in (0, 1] (got {} and {})",
                            s.id_text(),
                            relief.relief_mm,
                            relief.compression
                        ),
                    )
                    .repair("Omit both for the reference's gather zone: 3 % compression at the seam, back to the cloth's own within 50 mm."));
                }
                // The solver gathers only a seam whose ratio is clear of 1; on any other seam the band
                // would be ignored, so it is refused instead.
                if (ratio - 1.0).abs() <= crate::start::GATHER_RATIO_MARGIN {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "seam {}: a band of pleats is declared, but ratio {ratio} is within {} of 1, which the solver does not gather",
                            s.id_text(),
                            crate::start::GATHER_RATIO_MARGIN
                        ),
                    )
                    .repair("Remove gather_relief_mm and gather_compression from this seam, or give it the ratio of its gathered length to its sewn length."));
                }
                Some(relief)
            }
        };
        let crease_angle_rad = parse_crease_angle_rad(
            s.0.get("crease_angle_deg"),
            &format!("seam {}", s.id_text()),
        )?;
        let presew_stays = match s.0.get("presew") {
            None => None,
            Some(Value::String(side)) if side == "a" => Some(SeamSide::A),
            Some(Value::String(side)) if side == "b" => Some(SeamSide::B),
            Some(other) => {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!(
                        "seam {}: presew must be \"a\" or \"b\" (the side that stays), not {other}",
                        s.id_text()
                    ),
                ));
            }
        };
        seam_info.push((
            s.id_text(),
            ia.id.clone(),
            ea,
            ib.id.clone(),
            eb,
            rev,
            ratio,
            gather_relief,
            crease_angle_rad,
            presew_stays,
        ));
    }

    let mut closure_ends = authored_closures(pattern, &ids)?;
    let mut mesh = GarmentMesh {
        instances: ids.iter().map(|s| (*s).to_string()).collect(),
        verts2d: Vec::new(),
        faces: Vec::new(),
        owner: Vec::new(),
        inst_range: Vec::new(),
        pairs: Vec::new(),
        seams: Vec::new(),
        corner: BTreeMap::new(),
        index: BTreeMap::new(),
        creases: Vec::new(),
        closure_pairs: 0,
    };
    for (k, inst) in insts.iter().enumerate() {
        let base = mesh.verts2d.len();
        let mut edge_samples: Vec<(String, String, Vec<Vec2>, bool)> =
            Vec::with_capacity(inst.edges.len());
        for e in &inst.edges {
            let key = (inst.id.clone(), e.id.clone());
            let (pts, is_sewn) = if let Some(p) = edge_pts.get(&key) {
                (p.clone(), true)
            } else {
                let dense = inst
                    .edge_dense(&e.id, EDGE_DENSE)
                    .map_err(|e| doc_error(&e))?;
                let sampled = if let Some(min_s) = options.min_spacing_mm {
                    adaptive_edge_samples(
                        &dense,
                        spacing,
                        min_s,
                        options.max_turning_angle_rad,
                        &format!("{}/{}", inst.id, e.id),
                    )?
                } else {
                    let n = ((polyline_length(&dense) / spacing).ceil() as usize).max(1);
                    at_fractions(&dense, &linspace(0.0, 1.0, n + 1))
                };
                (sampled, false)
            };
            edge_samples.push((e.id.clone(), e.from.clone(), pts, is_sewn));
        }
        let flatten_boundary = |edges: &[(String, String, Vec<Vec2>, bool)]| {
            let mut pts_out: Vec<Vec2> = Vec::new();
            let mut idx_out = Vec::with_capacity(edges.len());
            for (eid, from, pts, _) in edges {
                let start = pts_out.len();
                pts_out.extend_from_slice(&pts[..pts.len().saturating_sub(1)]);
                idx_out.push((eid.clone(), from.clone(), start, pts.len()));
            }
            (pts_out, idx_out)
        };
        let (mut loop_pts, mut loop_edge_idx) = flatten_boundary(&edge_samples);
        let min_s = options.min_spacing_mm.unwrap_or(spacing);
        let mut piece_creases = extract_piece_creases(piece_def(inst), inst, &loop_pts, min_s)?;
        if !piece_creases.is_empty()
            && anchor_boundary_crease_points(&inst.id, &mut edge_samples, &mut piece_creases)?
        {
            (loop_pts, loop_edge_idx) = flatten_boundary(&edge_samples);
        }
        // This instance's closure ends (spec 04 §2.8): on the outline they become boundary samples, inside it
        // pinned interior vertices, both at exactly the authored point.
        let my_ends: Vec<usize> = (0..closure_ends.len())
            .filter(|&e| closure_ends[e].instance == inst.id)
            .collect();
        let mut closure_pts: Vec<Vec2> = my_ends.iter().map(|&e| closure_ends[e].at).collect();
        if !closure_pts.is_empty()
            && anchor_boundary_closure_points(&inst.id, &mut edge_samples, &mut closure_pts, min_s)?
        {
            (loop_pts, loop_edge_idx) = flatten_boundary(&edge_samples);
        }
        let nb = loop_pts.len();
        if nb < 3 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("{}: the outline has {nb} boundary samples", inst.id),
            ));
        }
        for (eid, from, start, n) in &loop_edge_idx {
            mesh.index.insert(
                (inst.id.clone(), eid.clone()),
                (0..*n).map(|j| base + (start + j) % nb).collect(),
            );
            mesh.corner
                .insert((inst.id.clone(), from.clone()), base + start);
        }
        let mut allp = loop_pts.clone();
        let mut crease_constraints: Vec<([usize; 2], f64)> = Vec::new();
        let mut crease_segs_geo: Vec<(Vec2, Vec2)> = Vec::new();
        for (poly, angle_rad) in piece_creases {
            let mut prev_idx: Option<usize> = None;
            for p in poly {
                let idx = if let Some((existing, _)) = allp
                    .iter()
                    .enumerate()
                    .find(|(_, q)| norm2(**q - p) <= 1e-3)
                {
                    existing
                } else {
                    let i = allp.len();
                    allp.push(p);
                    i
                };
                if let Some(prev) = prev_idx
                    && prev != idx
                {
                    crease_constraints.push(([prev, idx], angle_rad));
                    crease_segs_geo.push((allp[prev], allp[idx]));
                }
                prev_idx = Some(idx);
            }
        }
        let mut inner_closures: Vec<Vec2> = Vec::new();
        for &p in &closure_pts {
            if allp.iter().all(|q| norm2(*q - p) > 1e-3) {
                allp.push(p);
                inner_closures.push(p);
            }
        }
        let pinned_count = allp.len();
        // Grid points within half a spacing of a closure vertex would make slivers beside it.
        let clear_of_closures =
            |p: &Vec2| inner_closures.iter().all(|&c| norm2(*p - c) > 0.5 * min_s);
        let clear_of_creases = |p: Vec2| -> bool {
            if crease_segs_geo.is_empty() {
                return true;
            }
            let min_clear = 0.35 * min_s;
            crease_segs_geo
                .iter()
                .all(|&(a, b)| dist_point_segment(p, a, b) > min_clear)
        };
        let (faces, resolved_creases) = if options.is_default() && crease_constraints.is_empty() {
            allp.extend(
                interior(&loop_pts, spacing)
                    .into_iter()
                    .filter(clear_of_closures),
            );
            (triangulate(&allp, nb, &inst.id)?, Vec::new())
        } else {
            let sizing = SizingField::from_boundary(&loop_pts, spacing, min_s);
            let inner_pts = if options.min_spacing_mm.is_some() {
                adaptive_interior(&loop_pts, &sizing, &inst.id)?
            } else {
                interior(&loop_pts, spacing)
            };
            allp.extend(
                inner_pts
                    .into_iter()
                    .filter(|&p| clear_of_creases(p) && clear_of_closures(&p)),
            );
            let (faces, resolved) =
                triangulate_with_creases(&allp, nb, &crease_constraints, &inst.id)?;
            if options.cvt_iterations > 0 {
                smooth_interior_cvt(
                    &mut allp,
                    nb,
                    pinned_count,
                    &crease_constraints,
                    faces,
                    resolved,
                    &sizing,
                    options.cvt_iterations,
                    &inst.id,
                )?
            } else {
                (faces, resolved)
            }
        };
        for f in faces {
            mesh.faces.push(f.map(|j| base + j));
        }
        for ([u, v], rest_angle_rad) in resolved_creases {
            mesh.creases.push(CreaseEdge {
                verts: [base + u, base + v],
                rest_angle_rad,
            });
        }
        for (&e, p) in my_ends.iter().zip(&closure_pts) {
            let j = allp
                .iter()
                .position(|q| norm2(*q - *p) <= 1e-3)
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::DegenerateGeometry,
                        format!(
                            "{}: closure point ({:.2}, {:.2}) did not become a mesh vertex",
                            inst.id, p.x, p.y
                        ),
                    )
                })?;
            closure_ends[e].vertex = Some(base + j);
        }
        mesh.owner.extend(std::iter::repeat_n(k, allp.len()));
        mesh.verts2d.extend(allp);
        mesh.inst_range.push((base, mesh.verts2d.len()));
    }

    let pos = |id: &str| ids.iter().position(|x| *x == id).unwrap_or(0);
    for (sid, ia, ea, ib, eb, rev, ratio, gather_relief, crease_angle_rad, presew_stays) in
        seam_info
    {
        let pa = path_indices(&mesh.index, &ia, &ea);
        let mut pb = path_indices(&mesh.index, &ib, &eb);
        if rev {
            pb.reverse();
        }
        if pa.len() != pb.len() {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("seam {sid}: {} vs {} samples", pa.len(), pb.len()),
            ));
        }
        let sp: Vec<(usize, usize)> = pa
            .iter()
            .zip(&pb)
            .filter(|(a, b)| a != b)
            .map(|(a, b)| (*a, *b))
            .collect();
        mesh.pairs.extend_from_slice(&sp);
        if rev {
            pb.reverse();
        }
        mesh.seams.push(SeamRecord {
            id: sid,
            pairs: sp,
            side_a: pa,
            side_b: pb,
            ratio,
            gather_relief,
            crease_angle_rad,
            presew_stays,
        });
    }
    // Closure pairs follow the seam pairs and weld exactly as they do (spec 04 §2.8).
    for end in closure_ends.as_chunks::<2>().0 {
        let (Some(a), Some(b)) = (end[0].vertex, end[1].vertex) else {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("{}: a closure point has no mesh vertex", end[0].instance),
            ));
        };
        if a == b {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!(
                    "{}: a closure pair joins one mesh vertex to itself",
                    end[0].instance
                ),
            ));
        }
        mesh.pairs.push((a, b));
        mesh.closure_pairs += 1;
    }
    refuse_closures_welding_shared_edges(&mesh, &closure_ends)?;
    for inst in &insts {
        if let Some(sc) = piece_def(inst).get("sim_scale").filter(|v| truthy(v)) {
            let pair = sc.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("{}: sim_scale must be [sx, sy]", inst.id),
                )
            })?;
            let (sx, sy) = (
                number(&pair[0], "sim_scale[0]")?,
                number(&pair[1], "sim_scale[1]")?,
            );
            if !(sx.is_finite() && sx > 0.0 && sy.is_finite() && sy > 0.0) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "{}: sim_scale [{sx}, {sy}] must be finite and positive",
                        inst.id
                    ),
                ));
            }
            let (lo, hi) = mesh.inst_range[pos(&inst.id)];
            for p in &mut mesh.verts2d[lo..hi] {
                *p = Vec2::new(p.x * sx, p.y * sy);
            }
        }
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rect(id: &str, w: f64, h: f64) -> Value {
        json!({
            "id": id, "name": id,
            "vertices": {"a": [0, 0], "b": [w, 0], "c": [w, h], "d": [0, h]},
            "edges": [
                {"id": "bottom", "from": "a", "to": "b"},
                {"id": "right", "from": "b", "to": "c", "curve": {"type": "quad", "c": [[0.5, 0.12]]}},
                {"id": "top", "from": "c", "to": "d"},
                {"id": "left", "from": "d", "to": "a"}
            ],
            "notches": [], "cut": {"qty": 1}, "grain": [[10, 10], [10, 40]],
            "placement": {"part": "torso"}
        })
    }

    fn imported_sleeve() -> Value {
        let mut notes: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/import/synthetic-sleeve.annotations.json"
        ))
        .unwrap();
        for (panel, angle) in [("outer", 0.), ("under", 180.)] {
            notes["panels"][panel]["placement"] = json!({"part":"arm","side":"R",
                "y0_landmark":"shoulder_tip","y0":200.,"x0":0.,"theta_deg":angle,
                "radius_mm":100. / std::f64::consts::PI});
            notes["panels"][panel]["sim"] = json!(true);
        }
        let imported = ftx_pattern::garmentcode_import::import_garmentcode_json(
            include_str!("../../../tests/fixtures/import/synthetic-sleeve.garmentcode.json"),
            Some(&serde_json::to_string(&notes).unwrap()),
        )
        .unwrap();
        assert_eq!(imported.report["status"], "REVIEW_REQUIRED");
        imported.pattern
    }

    #[test]
    fn production_scope_retains_the_complete_imported_sleeve() {
        let pattern = Pattern::new(imported_sleeve());
        let scope = simulation_scope(&pattern).unwrap();
        assert_eq!(
            scope,
            json!({"basis":"complete_pattern",
            "simulated_instances":["p0000","p0001"],"excluded_instances":[],
            "simulated_seams":[{"index":0,"id":"s0000"},{"index":1,"id":"s0001"}],
            "excluded_seams":[]})
        );
        let mesh = build_garment(&pattern, 12.).unwrap();
        assert_eq!(mesh.instances, ["p0000", "p0001"]);
        assert_eq!(mesh.seams.len(), 2);
        assert!(mesh.seams.iter().all(|seam| !seam.pairs.is_empty()));
        assert_eq!(simulation_scope(&pattern).unwrap(), scope);
    }

    #[test]
    fn unresolved_scope_names_the_missing_panel_and_both_attachment_seams() {
        let mut raw = imported_sleeve();
        raw["pieces"][1]
            .as_object_mut()
            .unwrap()
            .remove("placement");
        let pattern = Pattern::new(raw);
        let refusal = simulation_scope(&pattern).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::InvalidDocument);
        for expected in ["p0001", "s0000", "s0001", "p0000/e0001", "p0001/e0002"] {
            assert!(refusal.message.contains(expected), "{expected}");
        }
        assert!(
            refusal
                .repairs
                .iter()
                .any(|repair| repair.contains("placement"))
        );
        assert!(
            refusal
                .repairs
                .iter()
                .any(|repair| repair.contains("sim:false"))
        );
        // The lower-level reference primitive still deliberately meshes subsets.
        let mesh = build_garment(&pattern, 12.).unwrap();
        assert_eq!(mesh.instances, ["p0000"]);
        assert!(mesh.seams.is_empty() && mesh.pairs.is_empty());
    }

    #[test]
    fn disconnected_or_unusable_placements_cannot_disappear() {
        for placement in [
            Value::Null,
            json!({}),
            json!({"x0":0.}),
            json!({"part":17}),
            json!({"part":""}),
            json!({"part":"  "}),
        ] {
            let mut raw = imported_sleeve();
            let mut pocket = rect("pocket", 50., 40.);
            pocket["placement"] = placement;
            raw["pieces"].as_array_mut().unwrap().push(pocket);
            let refusal = simulation_scope(&Pattern::new(raw)).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::InvalidDocument);
        }
        let mut raw = imported_sleeve();
        let mut pocket = rect("pocket", 50., 40.);
        pocket.as_object_mut().unwrap().remove("placement");
        raw["pieces"].as_array_mut().unwrap().push(pocket);
        let refusal = simulation_scope(&Pattern::new(raw)).unwrap_err();
        assert!(refusal.message.contains("pocket"));
        assert!(refusal.message.contains("affected seams: none"));
    }

    #[test]
    fn deliberate_exclusions_retain_exact_instance_and_seam_scope() {
        let mut raw = imported_sleeve();
        raw["pieces"][1]["sim"] = json!(false);
        raw["pieces"][1]
            .as_object_mut()
            .unwrap()
            .remove("placement");
        let mut lining = rect("lining", 50., 40.);
        lining["sim"] = json!(false);
        lining["cut"]["qty"] = json!(2);
        raw["pieces"].as_array_mut().unwrap().push(lining);
        let pattern = Pattern::new(raw);
        assert_eq!(
            simulation_scope(&pattern).unwrap(),
            json!({
            "basis":"declared_subset","simulated_instances":["p0000"],
            "excluded_instances":[
                {"instance":"p0001","piece":"p0001","reason":"sim_false"},
                {"instance":"lining.R","piece":"lining","reason":"sim_false"},
                {"instance":"lining.L","piece":"lining","reason":"sim_false"}],
            "simulated_seams":[],
            "excluded_seams":[
                {"index":0,"id":"s0000","a":"p0000/e0001","b":"p0001/e0000","excluded_instances":["p0001"]},
                {"index":1,"id":"s0001","a":"p0000/e0003","b":"p0001/e0002","excluded_instances":["p0001"]}]})
        );
        let mesh = build_garment(&pattern, 12.).unwrap();
        assert_eq!(mesh.instances, ["p0000"]);
        assert!(mesh.seams.is_empty());
    }

    #[test]
    fn invalid_hidden_seams_and_empty_active_scope_refuse() {
        let mut raw = imported_sleeve();
        raw["pieces"][1]["sim"] = json!(false);
        for reference in [json!("p0001/missing"), json!("unknown/e0000"), Value::Null] {
            let mut broken = raw.clone();
            broken["seams"][0]["b"] = reference;
            let refusal = simulation_scope(&Pattern::new(broken)).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::InvalidDocument);
            assert!(refusal.message.contains("seam s0000"));
        }
        raw["pieces"][0]["sim"] = json!(false);
        let refusal = simulation_scope(&Pattern::new(raw)).unwrap_err();
        assert!(refusal.message.contains("nothing to drape"));
        assert!(refusal.message.contains("judged flat"));
        assert!(refusal.repairs[0].contains("ftx validate"));
        let empty = json!({"schema":"fabric-pattern/1","units":"mm","pieces":[],"seams":[]});
        let refusal = simulation_scope(&Pattern::new(empty)).unwrap_err();
        assert!(refusal.message.contains("no pieces"));
    }

    /// A skirt top gathered 1.3 to 1 into a band. A seam that declares nothing has no relief field, so the
    /// scene keeps the reference's weights. A declared 100 mm band holds weight 0 and its own floor for
    /// 100 mm, is half way back 25 mm later and is plain cloth by the hem.
    #[test]
    fn a_gathered_seam_may_declare_its_band_of_pleats() {
        let pattern = |seam: Value| {
            Pattern::new(json!({
                "schema": "fabric-pattern/1", "units": "mm",
                "pieces": [rect("skirt", 260.0, 300.0), rect("band", 200.0, 60.0)],
                "seams": [seam]
            }))
        };
        let gathered = json!({"id": "g", "a": "skirt/top", "b": "band/bottom", "ratio": 1.3});
        let plain = build_garment(&pattern(gathered.clone()), 20.0).unwrap();
        assert_eq!(plain.seams[0].gather_relief, None);
        assert!(crate::start::gather_relief(&plain).is_none());

        let mut seam = gathered.clone();
        seam["gather_relief_mm"] = json!(100.0);
        seam["gather_compression"] = json!(0.002);
        let mesh = build_garment(&pattern(seam), 20.0).unwrap();
        assert_eq!(
            mesh.seams[0].gather_relief,
            Some(GatherRelief {
                relief_mm: 100.0,
                compression: 0.002
            })
        );
        // The start state's weights are the reference's whether or not a band is declared.
        assert_eq!(
            crate::start::gather_weights(&mesh),
            crate::start::gather_weights(&plain)
        );
        let (weights, floors) = crate::start::gather_relief(&mesh).unwrap();
        let (lo, hi) = mesh.inst_range[0];
        // Distance is to the nearest sample of the seam's long side (the skirt top), as in the reference.
        let seam_samples = &mesh.seams[0].side_a;
        let mut seen = [false; 3];
        for v in lo..hi {
            let d = seam_samples
                .iter()
                .map(|&j| {
                    let step = mesh.verts2d[v] - mesh.verts2d[j];
                    det::hypot(step.x, step.y)
                })
                .fold(f64::INFINITY, f64::min);
            let want = ((d - 100.0) / 50.0).clamp(0.0, 1.0);
            assert!((weights[v] - want).abs() < 1e-9, "weight at {d} mm");
            assert_eq!(
                floors[v],
                if d < 150.0 {
                    0.002
                } else {
                    crate::start::GATHER_COMPRESSION
                }
            );
            seen[0] |= d > 1.0 && d <= 100.0;
            seen[1] |= d > 100.0 && d < 150.0;
            seen[2] |= d >= 150.0;
        }
        assert_eq!(
            seen, [true; 3],
            "the mesh samples the band, the ramp and the plain cloth"
        );
        let (band_lo, band_hi) = mesh.inst_range[1];
        assert!(weights[band_lo..band_hi].iter().all(|&w| w == 1.0));

        for (key, bad) in [
            ("gather_relief_mm", json!(-1.0)),
            ("gather_compression", json!(0.0)),
            ("gather_compression", json!(1.5)),
        ] {
            let mut seam = gathered.clone();
            seam[key] = bad;
            let refusal = build_garment(&pattern(seam), 20.0).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::OutOfRange, "{key}");
        }
        // A band on a seam the solver does not gather would do nothing, so it refuses and names the ratio.
        for ratio in [json!(1.1), Value::Null] {
            let mut seam = gathered.clone();
            seam["gather_relief_mm"] = json!(100.0);
            if ratio.is_null() {
                seam.as_object_mut().unwrap().remove("ratio");
            } else {
                seam["ratio"] = ratio;
            }
            let refusal = build_garment(&pattern(seam), 20.0).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::OutOfRange);
            assert!(
                refusal.message.contains("does not gather"),
                "{}",
                refusal.message
            );
        }
        let mut seam = gathered.clone();
        seam["gather_relief_mm"] = json!("deep");
        let refusal = build_garment(&pattern(seam), 20.0).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::InvalidDocument);
    }

    #[test]
    fn two_ring_diagonals_clear_a_folded_pair_of_sectors() {
        use crate::distance::{Closest, edge_edge_closest, squared_distance_f64};

        // Two 12 mm equilateral sectors folded about the shared spoke from
        // the origin to B. The outer diagonals approach inside both edges.
        let h = 0.006 * 3.0_f64.sqrt();
        let (sin, cos) = ftx_core::det::sin_cos(137.0_f64.to_radians());
        let a = Vec3::new(0.006, h, 0.);
        let b = Vec3::new(0.012, 0., 0.);
        let c = Vec3::new(0.006, -h * cos, h * sin);
        let separation = |ratio: f64| {
            let (u, v) = (b * ratio, c * ratio);
            let (_, kind) = edge_edge_closest(a, u, b, v);
            assert_eq!(kind, Closest::LineLine);
            squared_distance_f64([a, u, b, v], kind).sqrt()
        };
        assert!(separation(0.75) < 0.002);
        assert!(separation(FanRefinement::OUTER) > 0.002);
    }

    #[test]
    fn two_ring_diagonals_meet_on_every_shared_spoke_of_a_hex_fan() {
        let pat = Pattern::new(json!({
            "schema":"fabric-pattern/1","units":"mm",
            "pieces":[rect("A",120.,120.)],"seams":[]
        }));
        let mut g = build_garment(&pat, 12.).unwrap();
        let centre = (0..g.verts2d.len())
            .find(|i| {
                !g.index.values().any(|edge| edge.contains(i))
                    && g.faces.iter().filter(|f| f.contains(i)).count() == 6
            })
            .unwrap();
        let patch = g.refine_fan(centre, 2).unwrap();
        let mut outer = patch.neighbours;
        for start in [patch.insert_at, patch.insert_at + 6] {
            let inner = start..start + 6;
            for &v in &outer {
                // The spoke itself plus either both diagonals or neither.
                let ends: BTreeSet<_> = g
                    .faces
                    .iter()
                    .filter(|f| f.contains(&v))
                    .flatten()
                    .filter(|i| inner.contains(i))
                    .collect();
                assert!(matches!(ends.len(), 1 | 3));
            }
            outer = inner.collect();
        }
    }

    #[test]
    fn refine_fan_preserves_winding_area_and_seam_correspondence() {
        let pat = Pattern::new(json!({
            "schema":"fabric-pattern/1","units":"mm",
            "pieces":[rect("A",100.,50.),rect("B",80.,50.)],
            "seams":[{"id":"s1","a":"A/right","b":"B/left"}]
        }));
        let g = build_garment(&pat, 12.).unwrap();
        let cut = g.inst_range[0].1;
        let centre = (0..cut)
            .find(|i| !g.index.values().any(|edge| edge.contains(i)))
            .unwrap();
        let area = |mesh: &GarmentMesh| {
            mesh.faces
                .iter()
                .map(|tri| {
                    let [a, b, c] = tri.map(|i| mesh.verts2d[i]);
                    let twice = (b - a).cross(c - a);
                    assert!(twice > 0.);
                    twice * 0.5
                })
                .sum::<f64>()
        };
        let field = |mesh: &GarmentMesh| {
            mesh.verts2d
                .iter()
                .map(|p| Vec3::new(p.x, 3. * p.y, p.x + 2. * p.y))
                .collect::<Vec<_>>()
        };
        for levels in [1, 2] {
            let mut fine = g.clone();
            let patch = fine.refine_fan(centre, levels).unwrap();
            let extra = fine.verts2d.len() - g.verts2d.len();
            assert_eq!(
                extra,
                levels * g.faces.iter().filter(|t| t.contains(&centre)).count()
            );
            assert_eq!(fine.faces.len(), g.faces.len() + 2 * extra);
            assert!((area(&g) - area(&fine)).abs() < 1e-9);
            let centre_point = g.verts2d[centre];
            for (i, &n) in patch.neighbours.iter().enumerate() {
                let radius = (g.verts2d[n] - centre_point).norm();
                let ratio = |j: usize| (fine.verts2d[cut + j] - centre_point).norm() / radius;
                if levels == 1 {
                    assert!((ratio(i) - 0.5).abs() < 1e-12);
                } else {
                    let outer = ratio(i);
                    assert!((11. * outer * outer - 23. * outer + 11.).abs() < 1e-12);
                    assert!((ratio(i + patch.neighbours.len()) - outer * 0.5).abs() < 1e-12);
                }
            }
            assert!(patch.transfer(&[]).is_err());
            for (p, q) in patch.transfer(&field(&g)).unwrap().iter().zip(field(&fine)) {
                assert!((*p - q).norm() < 1e-12);
            }
            let shift = |i: usize| if i < cut { i } else { i + extra };
            for (key, path) in &g.index {
                assert_eq!(
                    fine.index[key],
                    path.iter().copied().map(shift).collect::<Vec<_>>()
                );
            }
            assert_eq!(fine.pairs, fine.seams[0].pairs);
            assert_eq!(
                fine.pairs,
                g.pairs
                    .iter()
                    .map(|&(a, b)| (shift(a), shift(b)))
                    .collect::<Vec<_>>()
            );
            assert_eq!(fine.inst_range[1], (cut + extra, fine.verts2d.len()));
            assert!(
                fine.faces
                    .iter()
                    .all(|f| f.iter().all(|&v| fine.owner[v] == fine.owner[f[0]]))
            );
        }
        let mut invalid = g.clone();
        for (i, n) in [(usize::MAX, 1), (g.pairs[0].0, 1), (centre, 0), (centre, 3)] {
            assert!(invalid.refine_fan(i, n).is_err());
        }
        invalid.creases.push(CreaseEdge {
            verts: [centre, 0],
            rest_angle_rad: 0.5,
        });
        assert!(invalid.refine_fan(centre, 1).is_err());
        assert_eq!(invalid.faces, g.faces);
    }

    /// Two rectangles sewn right edge (curved) to left edge: matched samples, CCW triangles covering
    /// both pieces, and a pinned digest so native and wasm agree.
    #[test]
    fn two_sewn_rectangles() {
        let doc = json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [rect("A", 100.0, 50.0), rect("B", 80.0, 50.0)],
            "seams": [{"id": "s1", "a": "A/right", "b": "B/left"}]
        });
        let g = build_garment(&Pattern::new(doc), 12.0).unwrap();
        assert_eq!(g.instances, ["A", "B"]);
        assert_eq!(g.seams.len(), 1);
        let s = &g.seams[0];
        assert_eq!(s.side_a.len(), s.side_b.len());
        assert_eq!(s.pairs.len(), s.side_a.len());
        for &(a, b) in &s.pairs {
            assert_eq!(g.owner[a], 0);
            assert_eq!(g.owner[b], 1);
        }
        let area = |f: &[usize; 3]| {
            let (a, b, c) = (g.verts2d[f[0]], g.verts2d[f[1]], g.verts2d[f[2]]);
            0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x))
        };
        assert!(g.faces.iter().all(|f| area(f) > 0.0));
        let bytes: Vec<u8> = g
            .verts2d
            .iter()
            .flat_map(|p| [p.x, p.y])
            .flat_map(f64::to_le_bytes)
            .chain(
                g.faces
                    .iter()
                    .flatten()
                    .flat_map(|&i| (i as u64).to_le_bytes()),
            )
            .collect();
        let digest = ftx_core::receipt::sha256_hex(&bytes);
        println!(
            "{} vertices, {} triangles, digest {digest}",
            g.verts2d.len(),
            g.faces.len()
        );
        assert_eq!(
            digest,
            "180a58857b4049576200c36884c5420c96e3b3830fb7461f511fda5b368e78cf"
        );
    }

    /// Two mirrored fronts sewn at the side, with `closures` added to the document.
    fn closed_fronts(closures: Value) -> Value {
        json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [{
                "id": "F", "name": "F",
                "vertices": {"a": [0, 0], "b": [100, 0], "c": [100, 50], "d": [0, 50]},
                "edges": [
                    {"id": "hem", "from": "a", "to": "b"}, {"id": "front", "from": "b", "to": "c"},
                    {"id": "neck", "from": "c", "to": "d"}, {"id": "side", "from": "d", "to": "a"}
                ],
                "notches": [], "cut": {"qty": 2}, "grain": [[10, 10], [10, 40]],
                "placement": {"part": "torso"}
            }],
            "seams": [{"id": "side", "a": "F.R/side", "b": "F.L/side"}],
            "closures": closures
        })
    }

    #[test]
    fn closure_points_become_exact_welded_vertices_after_the_seam_pairs() {
        let doc = closed_fronts(json!([{"id": "cf", "a": "F.R", "b": "F.L",
            "points": [[[90, 38], [90, 38]], [[100, 23], [100, 23]]]}]));
        let g = build_garment(&Pattern::new(doc), 12.0).unwrap();
        let seam_pairs: usize = g.seams.iter().map(|s| s.pairs.len()).sum();
        assert_eq!(g.pairs.len(), seam_pairs + 2, "one pair per button");
        let index = |id: &str| g.instances.iter().position(|i| i == id).unwrap();
        let (right, left) = (index("F.R"), index("F.L"));
        let expect = [
            (Vec2::new(90.0, 38.0), Vec2::new(-90.0, 38.0)),
            (Vec2::new(100.0, 23.0), Vec2::new(-100.0, 23.0)),
        ];
        for (&(a, b), (pa, pb)) in g.pairs[seam_pairs..].iter().zip(expect) {
            assert_eq!((g.owner[a], g.owner[b]), (right, left));
            assert!(
                norm2(g.verts2d[a] - pa) < 1e-9 && norm2(g.verts2d[b] - pb) < 1e-9,
                "the authored points, the .L one mirrored"
            );
        }
        // The point on the free front edge is an outline sample; the one inside is an interior vertex.
        let (edge_vertex, inner_vertex) = (g.pairs[seam_pairs + 1].0, g.pairs[seam_pairs].0);
        assert!(g.index[&("F.R".to_string(), "front".to_string())].contains(&edge_vertex));
        assert!(!g.index.values().any(|e| e.contains(&inner_vertex)));
        let area = |f: &[usize; 3]| {
            let (a, b, c) = (g.verts2d[f[0]], g.verts2d[f[1]], g.verts2d[f[2]]);
            0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x))
        };
        assert!(g.faces.iter().all(|f| area(f) > 0.0));
        assert!(
            g.faces.iter().any(|f| f.contains(&inner_vertex)),
            "the pinned vertex is triangulated"
        );
        // Without closures the mesh is the one the pattern always made.
        let plain = build_garment(&Pattern::new(closed_fronts(json!([]))), 12.0).unwrap();
        assert_eq!(plain.pairs.len(), seam_pairs);
    }

    #[test]
    fn closure_points_that_are_neighbours_inside_both_pieces_refuse_but_edge_hooks_weld_like_a_seam()
     {
        let hooks = |x: f64| {
            closed_fronts(json!([{"id": "hooks", "a": "F.R", "b": "F.L",
                "points": [[[x, 20], [x, 20]], [[x, 30], [x, 30]]]}]))
        };
        // 10 mm apart just inside the front edges: their welds would make one edge of four triangles
        let refusal = build_garment(&Pattern::new(hooks(97.5)), 12.0).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::DegenerateGeometry);
        assert!(
            refusal.message.contains("closure hooks"),
            "{}",
            refusal.message
        );
        // the same hooks on the free front edges join the fronts there as a seam would
        let g = build_garment(&Pattern::new(hooks(100.0)), 12.0).unwrap();
        let seam_pairs: usize = g.seams.iter().map(|s| s.pairs.len()).sum();
        assert_eq!(g.pairs.len(), seam_pairs + 2);
    }

    #[test]
    fn dense_hooks_on_a_free_edge_take_its_samples_instead_of_leaving_short_edges() {
        let ys = [4.8, 14.4, 24.0, 33.6, 43.2];
        let points: Vec<Value> = ys
            .iter()
            .map(|&y| json!([[100.0, y], [100.0, y]]))
            .collect();
        let doc = closed_fronts(json!([{"id": "hooks", "a": "F.R", "b": "F.L", "points": points}]));
        let g = build_garment(&Pattern::new(doc), 10.0).unwrap();
        let edge = &g.index[&("F.R".to_string(), "front".to_string())];
        let lengths: Vec<f64> = edge
            .windows(2)
            .map(|w| norm2(g.verts2d[w[1]] - g.verts2d[w[0]]))
            .collect();
        assert!(lengths.iter().all(|&l| l >= 4.0), "{lengths:?}");
        for &y in &ys {
            assert!(
                edge.iter()
                    .any(|&v| norm2(g.verts2d[v] - Vec2::new(100.0, y)) < 1e-9)
            );
        }
    }

    #[test]
    fn a_closure_point_on_a_curved_free_edge_joins_the_sampled_outline() {
        // `rect`'s right edge is a quad curve bowed in to x = 97 at its middle: the point lies on the curve, off the
        // straight chords between the outline's samples.
        let doc = json!({"schema": "fabric-pattern/1", "units": "mm",
            "pieces": [rect("A", 100.0, 50.0), rect("B", 80.0, 50.0)], "seams": [],
            "closures": [{"id": "hook", "a": "A", "b": "B", "points": [[[97, 25], [40, 25]]]}]});
        let g = build_garment(&Pattern::new(doc), 12.0).unwrap();
        let &(a, b) = g.pairs.last().unwrap();
        assert!(g.index[&("A".to_string(), "right".to_string())].contains(&a));
        assert!(norm2(g.verts2d[a] - Vec2::new(97.0, 25.0)) < CLOSURE_ON_OUTLINE_MM);
        assert!(norm2(g.verts2d[b] - Vec2::new(40.0, 25.0)) < 1e-9);
    }

    #[test]
    fn malformed_or_misplaced_closures_refuse_and_unsimulated_ones_are_left_out() {
        let refuse = |closures: Value| {
            build_garment(&Pattern::new(closed_fronts(closures)), 12.0)
                .err()
                .map(|r| (r.code, r.message))
                .expect("must refuse")
        };
        let one = |a: &str, pa: [f64; 2], pb: [f64; 2]| json!([{"id": "cf", "a": a, "b": "F.L", "points": [[pa, pb]]}]);
        assert_eq!(
            refuse(one("F.R", [150.0, 25.0], [90.0, 25.0])).0,
            RefusalCode::OutOfRange
        );
        let (code, message) = refuse(one("F.R", [0.0, 25.0], [90.0, 25.0]));
        assert_eq!(code, RefusalCode::DegenerateGeometry);
        assert!(message.contains("sewn edge"), "{message}");
        assert_eq!(
            refuse(one("F.X", [90.0, 25.0], [90.0, 25.0])).0,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            refuse(one("F.L", [90.0, 25.0], [90.0, 25.0])).0,
            RefusalCode::InvalidDocument
        );
        assert_eq!(refuse(json!({"id": "cf"})).0, RefusalCode::InvalidDocument);
        let twice = json!([{"id": "cf", "a": "F.R", "b": "F.L", "points": [[[90, 25], [90, 25]]]},
            {"id": "cf", "a": "F.R", "b": "F.L", "points": [[[90, 35], [90, 35]]]}]);
        assert!(refuse(twice).1.contains("duplicate closure id"));
        let mut doc = closed_fronts(
            json!([{"id": "cf", "a": "F.R", "b": "F.L", "points": [[[90, 25], [90, 25]]]}]),
        );
        doc["pieces"][0]["sim"] = json!(false);
        doc["pieces"]
            .as_array_mut()
            .unwrap()
            .push(rect("G", 40.0, 40.0));
        let g = build_garment(&Pattern::new(doc), 12.0).unwrap();
        assert!(
            g.pairs.is_empty(),
            "a closure on an undraped piece is left out, as its seams are"
        );
    }

    #[test]
    fn sim_scale_must_be_two_finite_positive_numbers() {
        for (bad_scale, expected) in [
            (json!([0.0, 1.0]), RefusalCode::OutOfRange),
            (json!([-1.0, 1.0]), RefusalCode::OutOfRange),
            (json!([1.0, -0.5]), RefusalCode::OutOfRange),
            (json!([1.0, 1.0, 2.0]), RefusalCode::InvalidDocument),
            (json!(["x", 1.0]), RefusalCode::InvalidDocument),
            (json!(true), RefusalCode::InvalidDocument),
        ] {
            let mut piece = rect("A", 100.0, 50.0);
            piece["placement"] = json!({"part": "torso"});
            piece["sim_scale"] = bad_scale.clone();
            let doc = json!({
                "schema": "fabric-pattern/1", "units": "mm",
                "pieces": [piece], "seams": []
            });
            let err = build_garment(&Pattern::new(doc), 12.0).unwrap_err();
            assert_eq!(err.code, expected, "sim_scale={bad_scale}: {err:?}");
        }
        let mut ok_piece = rect("A", 100.0, 50.0);
        ok_piece["placement"] = json!({"part": "torso"});
        ok_piece["sim_scale"] = json!([0.8, 0.5]);
        let g = build_garment(
            &Pattern::new(json!({
                "schema": "fabric-pattern/1", "units": "mm",
                "pieces": [ok_piece], "seams": []
            })),
            12.0,
        )
        .unwrap();
        assert!(!g.faces.is_empty());
        assert!(g.faces.iter().all(|f| {
            let (a, b, c) = (g.verts2d[f[0]], g.verts2d[f[1]], g.verts2d[f[2]]);
            (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.0
        }));
    }

    #[test]
    fn assign_path_and_path_indices_handle_empty_and_non_monotonic_cuts_safely() {
        let doc = json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [rect("A", 100.0, 50.0)], "seams": []
        });
        let pat = Pattern::new(doc);
        let inst = pat.instance("A").unwrap();
        let mut edge_pts = BTreeMap::new();
        let err = assign_path(inst, &["bottom".into()], &[], &mut edge_pts).unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);

        // Non-monotonic junction cuts (second junction matches index 0 while first matches index 2).
        let reversed_pts = vec![
            Vec2::new(100.0, 50.0),
            Vec2::new(100.0, 25.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(0.0, 0.0),
        ];
        let err = assign_path(
            inst,
            &["bottom".into(), "right".into(), "top".into()],
            &reversed_pts,
            &mut edge_pts,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);

        // Defensive path_indices guard never panics on an empty second edge entry.
        let mut idx = BTreeMap::new();
        idx.insert(("A".into(), "bottom".into()), vec![0, 1]);
        idx.insert(("A".into(), "right".into()), Vec::new());
        assert_eq!(
            path_indices(&idx, "A", &["bottom".into(), "right".into()]),
            vec![0, 1]
        );
    }

    fn mesh_digest(g: &GarmentMesh) -> String {
        let bytes: Vec<u8> = g
            .verts2d
            .iter()
            .flat_map(|p| [p.x, p.y])
            .flat_map(f64::to_le_bytes)
            .chain(
                g.faces
                    .iter()
                    .flatten()
                    .flat_map(|&i| (i as u64).to_le_bytes()),
            )
            .chain(
                g.pairs
                    .iter()
                    .flat_map(|&(a, b)| [(a as u64).to_le_bytes(), (b as u64).to_le_bytes()])
                    .flatten(),
            )
            .collect();
        ftx_core::receipt::sha256_hex(&bytes)
    }

    fn armhole_bodice_pattern() -> Pattern {
        // Synthetic bodice panel with a tight concave armscye curve and curved neckline — the
        // geometry class where uniform 12 mm hex placement creates obtuse boundary slivers.
        let bodice = json!({
            "id": "bodice", "name": "bodice",
            "vertices": {
                "hem_cf": [0.0, 0.0],
                "hem_side": [140.0, 0.0],
                "arm_low": [140.0, 125.0],
                "shoulder_tip": [105.0, 220.0],
                "neck_side": [52.0, 232.0],
                "neck_cf": [0.0, 185.0]
            },
            "edges": [
                {"id": "hem", "from": "hem_cf", "to": "hem_side"},
                {"id": "side", "from": "hem_side", "to": "arm_low"},
                {"id": "armscye", "from": "arm_low", "to": "shoulder_tip",
                 "curve": {"type": "cubic", "c": [[0.20, 0.52], [0.68, 0.44]]}},
                {"id": "shoulder", "from": "shoulder_tip", "to": "neck_side"},
                {"id": "neckline", "from": "neck_side", "to": "neck_cf",
                 "curve": {"type": "quad", "c": [[0.45, 0.36]]}},
                {"id": "cf", "from": "neck_cf", "to": "hem_cf"}
            ],
            "notches": [], "cut": {"qty": 1}, "grain": [[20, 20], [20, 120]],
            "placement": {"part": "torso"}
        });
        Pattern::new(json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [bodice], "seams": []
        }))
    }

    #[test]
    fn mesh_options_default_is_bit_identical_and_invalid_options_refuse() {
        let doc = json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [rect("A", 100.0, 50.0), rect("B", 80.0, 50.0)],
            "seams": [{"id": "s1", "a": "A/right", "b": "B/left"}]
        });
        let pat = Pattern::new(doc);
        let legacy = build_garment(&pat, 12.0).unwrap();
        let opt_default = build_garment_with_options(&pat, 12.0, MeshOptions::default()).unwrap();
        assert_eq!(mesh_digest(&legacy), mesh_digest(&opt_default));
        assert!(MeshOptions::default().is_default());
        assert_eq!(
            serde_json::to_value(MeshOptions::default()).unwrap(),
            json!({})
        );

        // Adaptive preset round-trips cleanly through JSON.
        let adaptive = MeshOptions::adaptive(6.0);
        assert!(!adaptive.is_default());
        let wire = serde_json::to_value(adaptive).unwrap();
        assert_eq!(wire, json!({"min_spacing_mm": 6.0, "cvt_iterations": 6}));
        assert_eq!(
            serde_json::from_value::<MeshOptions>(wire).unwrap(),
            adaptive
        );

        // Unknown fields refuse.
        assert!(serde_json::from_value::<MeshOptions>(json!({"bogus": true})).is_err());

        // Fail-closed validation checks.
        for (bad, code) in [
            (
                MeshOptions {
                    min_spacing_mm: Some(15.0),
                    ..MeshOptions::default()
                },
                RefusalCode::OutOfRange,
            ),
            (
                MeshOptions {
                    min_spacing_mm: Some(0.0),
                    ..MeshOptions::default()
                },
                RefusalCode::OutOfRange,
            ),
            (
                MeshOptions {
                    min_spacing_mm: Some(f64::NAN),
                    ..MeshOptions::default()
                },
                RefusalCode::NonFinite,
            ),
            (
                MeshOptions {
                    min_spacing_mm: Some(1.0),
                    ..MeshOptions::default()
                },
                RefusalCode::BudgetExceeded,
            ),
            (
                MeshOptions {
                    cvt_iterations: MAX_CVT_ITERATIONS + 1,
                    ..MeshOptions::default()
                },
                RefusalCode::BudgetExceeded,
            ),
            (
                MeshOptions {
                    max_turning_angle_rad: 0.15,
                    ..MeshOptions::default()
                },
                RefusalCode::OutOfRange,
            ),
            (
                MeshOptions {
                    gather_refinement: 2.5,
                    ..MeshOptions::default()
                },
                RefusalCode::OutOfRange,
            ),
            (
                MeshOptions {
                    min_spacing_mm: Some(6.0),
                    max_turning_angle_rad: 0.01,
                    ..MeshOptions::default()
                },
                RefusalCode::OutOfRange,
            ),
            (
                MeshOptions {
                    min_spacing_mm: Some(6.0),
                    gather_refinement: 0.5,
                    ..MeshOptions::default()
                },
                RefusalCode::OutOfRange,
            ),
        ] {
            let err = build_garment_with_options(&pat, 12.0, bad).unwrap_err();
            assert_eq!(err.code, code, "options={bad:?} err={err:?}");
        }
    }

    #[test]
    fn adaptive_curvature_and_cvt_improve_minimum_angle_and_reduce_slivers_deterministically() {
        let pat = armhole_bodice_pattern();
        let uniform = build_garment(&pat, 12.0).unwrap();
        let cvt_only = build_garment_with_options(
            &pat,
            12.0,
            MeshOptions {
                cvt_iterations: 8,
                ..MeshOptions::default()
            },
        )
        .unwrap();
        let adaptive = build_garment_with_options(&pat, 12.0, MeshOptions::adaptive(5.0)).unwrap();
        let adaptive_repeat =
            build_garment_with_options(&pat, 12.0, MeshOptions::adaptive(5.0)).unwrap();

        // Exact determinism across repeated runs.
        assert_eq!(mesh_digest(&adaptive), mesh_digest(&adaptive_repeat));

        let q_uniform = mesh_quality(&uniform);
        let q_cvt = mesh_quality(&cvt_only);
        let q_adaptive = mesh_quality(&adaptive);

        // Every triangle stays strictly CCW and total area is conserved within polygonal curve
        // chord refinement tolerance.
        let total_area = |g: &GarmentMesh| -> f64 {
            g.faces
                .iter()
                .map(|&[i, j, k]| {
                    let a = tri_area(g.verts2d[i], g.verts2d[j], g.verts2d[k]);
                    assert!(a > 0.0, "non-CCW or degenerate triangle [{i},{j},{k}]");
                    a
                })
                .sum()
        };
        let a_uni = total_area(&uniform);
        let a_cvt = total_area(&cvt_only);
        let a_ada = total_area(&adaptive);
        assert!(
            (a_uni - a_cvt).abs() < 1e-9,
            "CVT-only preserves exact boundary polygon area: {a_uni} vs {a_cvt}"
        );
        assert!(
            (a_uni - a_ada).abs() / a_uni < 0.01,
            "adaptive boundary refinement preserves piece area within 1%: {a_uni} vs {a_ada}"
        );

        // Curvature refinement adds samples on the curved armscye/neckline, not the straight hem.
        assert!(
            adaptive.index[&("bodice".into(), "armscye".into())].len()
                > uniform.index[&("bodice".into(), "armscye".into())].len(),
            "curved armscye must be refined"
        );
        assert_eq!(
            adaptive.index[&("bodice".into(), "hem".into())].len(),
            uniform.index[&("bodice".into(), "hem".into())].len(),
            "straight ungathered hem keeps nominal spacing"
        );

        // Both CVT-only and adaptive+CVT must materially improve triangle quality (minimum angle,
        // 5th-percentile angle, and worst obtuse angle) over the uniform hex mesh.
        assert!(
            q_cvt.min_angle_deg > q_uniform.min_angle_deg + 3.0,
            "CVT smoothing must raise min angle: uniform={q_uniform:?} cvt={q_cvt:?}"
        );
        assert!(
            q_adaptive.min_angle_deg > q_uniform.min_angle_deg + 8.0
                && q_adaptive.p05_angle_deg > q_uniform.p05_angle_deg + 2.0
                && q_adaptive.max_angle_deg < q_uniform.max_angle_deg - 10.0,
            "adaptive+CVT must improve min/p05/max angles: uniform={q_uniform:?} adaptive={q_adaptive:?}"
        );
        assert!(
            q_adaptive.sliver_triangles <= q_uniform.sliver_triangles,
            "adaptive+CVT must not increase sliver triangles: uniform={q_uniform:?} adaptive={q_adaptive:?}"
        );
    }

    #[test]
    fn adaptive_meshing_refines_gathered_seams_with_matched_pairs_and_graded_interior() {
        let pat = Pattern::new(json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [rect("skirt", 260.0, 220.0), rect("band", 200.0, 50.0)],
            "seams": [{"id": "waist_gather", "a": "skirt/top", "b": "band/bottom", "ratio": 1.3}]
        }));
        let uniform = build_garment(&pat, 12.0).unwrap();
        let adaptive = build_garment_with_options(
            &pat,
            12.0,
            MeshOptions {
                min_spacing_mm: Some(6.0),
                cvt_iterations: 6,
                gather_refinement: 2.0,
                ..MeshOptions::default()
            },
        )
        .unwrap();

        // Seam matching invariant stays exact and gathers get ~2x finer boundary resolution.
        let su = &uniform.seams[0];
        let sa = &adaptive.seams[0];
        assert_eq!(sa.side_a.len(), sa.side_b.len());
        assert_eq!(sa.pairs.len(), sa.side_a.len());
        assert!(
            sa.side_a.len() >= su.side_a.len() + (su.side_a.len() / 2),
            "gathered seam should be refined: uniform={} adaptive={}",
            su.side_a.len(),
            sa.side_a.len()
        );
        // Straight ungathered hem of the skirt keeps nominal 12 mm spacing.
        assert_eq!(
            adaptive.index[&("skirt".into(), "bottom".into())].len(),
            uniform.index[&("skirt".into(), "bottom".into())].len()
        );

        // Graded interior: mean triangle area near the gathered top (y > 190 mm) is significantly
        // smaller than near the ungathered bottom hem (y < 40 mm).
        let (lo, hi) = adaptive.inst_range[0];
        let mut near_gather = Vec::new();
        let mut near_hem = Vec::new();
        for &[i, j, k] in &adaptive.faces {
            if !(lo..hi).contains(&i) {
                continue;
            }
            let (a, b, c) = (
                adaptive.verts2d[i],
                adaptive.verts2d[j],
                adaptive.verts2d[k],
            );
            let area = tri_area(a, b, c);
            assert!(area > 0.0);
            let cy = (a.y + b.y + c.y) / 3.0;
            if cy > 190.0 {
                near_gather.push(area);
            } else if cy < 40.0 {
                near_hem.push(area);
            }
        }
        assert!(!near_gather.is_empty() && !near_hem.is_empty());
        let mean = |xs: &[f64]| xs.iter().sum::<f64>() / xs.len() as f64;
        assert!(
            mean(&near_gather) < 0.6 * mean(&near_hem),
            "interior near gather seam must be finer than near hem: gather={} hem={}",
            mean(&near_gather),
            mean(&near_hem)
        );
        // Mesh quality remains strong with zero sliver triangles (< 20 deg) and high p05 angle.
        let q = mesh_quality(&adaptive);
        assert!(
            q.sliver_triangles == 0 && q.min_angle_deg >= 20.0 && q.p05_angle_deg >= 35.0,
            "gathered adaptive+CVT mesh should keep healthy angles with zero slivers: {q:?}"
        );

        // Oversized adaptive lattice must refuse BudgetExceeded before allocating arange vectors.
        let giant_boundary = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1e8, 0.0),
            Vec2::new(1e8, 1e8),
            Vec2::new(0.0, 1e8),
        ];
        let sizing = SizingField {
            min_spacing: 1.0,
            max_spacing: 10.0,
            sources: vec![(Vec2::ZERO, 1.0)],
        };
        let err = adaptive_interior(&giant_boundary, &sizing, "giant").unwrap_err();
        assert_eq!(err.code, RefusalCode::BudgetExceeded);
    }

    #[test]
    fn split_creases_refuse_conflict_and_cvt_without_free_vertices_keeps_resolved() {
        // Square [0, 20]^2 with a crease spanning (0, 10) -> (20, 10) across a midpoint (10, 10),
        // so CDT splits the constraint into two sub-edges: (5, 6) and (6, 2).
        let mut pts = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(20.0, 10.0),
            Vec2::new(20.0, 20.0),
            Vec2::new(0.0, 20.0),
            Vec2::new(0.0, 10.0),
            Vec2::new(10.0, 10.0), // collinear interior midpoint on crease (5, 2)
        ];
        let nb = 6;
        let constraints = [([5, 2], 0.5_f64)];
        let (faces, resolved) = triangulate_with_creases(&pts, nb, &constraints, "strip").unwrap();
        assert_eq!(
            resolved,
            vec![([2, 6], 0.5), ([5, 6], 0.5)],
            "CDT must split crease across collinear midpoint"
        );

        // With cvt_iterations > 0 and zero free interior vertices (pinned_count == pts.len()),
        // smooth_interior_cvt must preserve the CDT-resolved split crease edges rather than
        // returning the unsplit raw constraint [5, 2].
        let sizing = SizingField::from_boundary(&pts[..nb], 12.0, 12.0);
        let pinned_count = pts.len();
        let (_, cvt_creases) = smooth_interior_cvt(
            &mut pts,
            nb,
            pinned_count,
            &constraints,
            faces,
            resolved.clone(),
            &sizing,
            4,
            "strip",
        )
        .unwrap();
        assert_eq!(cvt_creases, resolved);

        // A second overlapping crease over the same split path with a different angle must refuse.
        let conflicting = [([5, 2], 0.5_f64), ([5, 2], -0.5_f64)];
        let err = triangulate_with_creases(&pts, nb, &conflicting, "strip").unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
    }

    #[test]
    fn closed_internal_crease_includes_closing_segment_and_refuses_two_point_loop() {
        let mut piece = rect("panel", 100.0, 100.0);
        piece["internal"] = json!([{
            "kind": "draw",
            "pts": [[25.0, 25.0], [75.0, 25.0], [50.0, 75.0]],
            "closed": true,
            "crease_angle_deg": 45.0
        }]);
        let pat = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [piece],
            "seams": []
        }));
        let mesh = build_garment(&pat, 25.0).unwrap();
        let expected_rad = 45.0_f64.to_radians();
        assert!(!mesh.creases.is_empty());
        assert!(
            mesh.creases
                .iter()
                .all(|c| (c.rest_angle_rad - expected_rad).abs() < 1e-12)
        );
        // Every side of the closed triangle — including the closing edge (50, 75) -> (25, 25) —
        // must be represented in mesh.creases.
        let closing_mid = Vec2::new(37.5, 50.0);
        let has_closing = mesh.creases.iter().any(|c| {
            let a = mesh.verts2d[c.verts[0]];
            let b = mesh.verts2d[c.verts[1]];
            dist_point_segment(closing_mid, a, b) <= 1e-3
        });
        assert!(
            has_closing,
            "closed internal crease must mesh its closing edge (50, 75) -> (25, 25)"
        );

        for bad_pts in [
            json!([[25.0, 25.0], [75.0, 25.0]]),
            json!([[25.0, 25.0], [75.0, 25.0], [25.0, 25.0]]),
            json!([[25.0, 25.0], [25.0, 25.0], [75.0, 25.0]]),
        ] {
            let mut bad_piece = rect("panel", 100.0, 100.0);
            bad_piece["internal"] = json!([{
                "kind": "draw",
                "pts": bad_pts,
                "closed": true,
                "crease_angle_deg": 45.0
            }]);
            let bad_pat = Pattern::new(json!({
                "schema": "fabric-pattern/1",
                "units": "mm",
                "pieces": [bad_piece],
                "seams": []
            }));
            let err = build_garment(&bad_pat, 25.0).unwrap_err();
            assert_eq!(err.code, RefusalCode::InvalidDocument);
        }

        // An already-closed 4-point triangle (explicit closing point) still succeeds cleanly.
        let mut closed_piece = rect("panel", 100.0, 100.0);
        closed_piece["internal"] = json!([{
            "kind": "draw",
            "pts": [[25.0, 25.0], [75.0, 25.0], [50.0, 75.0], [25.0, 25.0]],
            "closed": true,
            "crease_angle_deg": 45.0
        }]);
        let closed_pat = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [closed_piece],
            "seams": []
        }));
        let closed_mesh = build_garment(&closed_pat, 25.0).unwrap();
        assert!(closed_mesh.creases.iter().any(|c| {
            dist_point_segment(
                closing_mid,
                closed_mesh.verts2d[c.verts[0]],
                closed_mesh.verts2d[c.verts[1]],
            ) <= 1e-3
        }));

        // An internal cut/slit mark cannot carry a non-zero crease angle; refuse fail-closed.
        let mut cut_piece = rect("panel", 100.0, 100.0);
        cut_piece["internal"] = json!([{
            "kind": "cut",
            "pts": [[25.0, 25.0], [75.0, 25.0]],
            "crease_angle_deg": 45.0
        }]);
        let cut_pat = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [cut_piece],
            "seams": []
        }));
        assert_eq!(
            build_garment(&cut_pat, 25.0).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }
}
