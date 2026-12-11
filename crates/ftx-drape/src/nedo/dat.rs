//! Per-vertex Divide-and-Truncate (DAT) planar truncation with thickness-aware certifying
//! separating planes (adapted from `zhojyu/nedo/nedo/collision/{dat,separators}.py`, Apache-2.0,
//! originally adapted from Newton `https://github.com/newton-physics/newton`).
//!
//! Unlike global scalar ACCD (which scales the entire mesh by a single `alpha in [0, 1]`), DAT
//! computes an approach-weighted separating plane per candidate VT/EE pair and truncates only the
//! vertices participating in that pair (`fractions[v] = min(fractions[v], t)`), keeping distant
//! cloth regions moving at full neural step scale while preventing penetrations.
//!
//! Thickness-offset proof: `division_plane` places `plane = neg_support + ratio * gap * n` with
//! `ratio in [lo, 1 - lo]`, `lo = max(0.05, m / gap)`, and `plane_truncation_t` enforces half-space
//! margin `m`. Setting `m = 0.5 * thickness + separation_eps(coord_scale)` reduces bit-identically
//! to upstream DAT at `thickness == 0` and guarantees `distance' >= thickness + 2 * eps > thickness`
//! (strictly positive IPC barrier gap) whenever `thickness > 0`.

use ftx_core::Vec3;

use crate::contact::{Contact, Pair};

const SMALL_LEN_EPS: f64 = 1.0e-9;
const SEPARATION_EPS: f64 = 1.0e-6;
const FP32_EPS: f64 = 1.192_092_9e-7;
const ULP_FACTOR: f64 = 4.0;
/// Conservative slack matching upstream `1 / (1 - 0.05) ~= 1 / 0.94`.
const MARGIN_SCALE: f64 = 1.0 / 0.94;
/// Default DAT truncation damping factor `gamma` (upstream `SolverConfig.dat_gamma = 0.85`).
pub const DEFAULT_DAT_GAMMA: f64 = 0.85;

/// Coordinate-scale-aware separation epsilon matching `nedo/collision/separators.py::separation_eps`.
#[inline]
#[must_use]
pub fn separation_eps(coord_scale: f64) -> f64 {
    SEPARATION_EPS.max(ULP_FACTOR * FP32_EPS * coord_scale)
}

#[inline]
fn pair_coord_scale(pts: &[Vec3]) -> f64 {
    let mut m = 1.0_f64;
    for &p in pts {
        m = m.max(p.x.abs()).max(p.y.abs()).max(p.z.abs());
    }
    m
}

/// Closest point on triangle `(a, b, c)` to point `p`.
#[must_use]
pub fn triangle_closest_point(a: Vec3, b: Vec3, c: Vec3, p: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let normal = ab.cross(ac);
    let area_sq = normal.norm2();
    if area_sq > 0.0 {
        let v = (p - a).cross(ac).dot(normal) / area_sq;
        let w = ab.cross(p - a).dot(normal) / area_sq;
        let u = 1.0 - v - w;
        if u.min(v).min(w) >= 0.0 {
            return a + ab * v + ac * w;
        }
    }
    let verts = [a, b, c];
    let mut closest = a;
    let mut best = (p - a).norm2();
    for i in 0..3 {
        let j = (i + 1) % 3;
        let edge = verts[j] - verts[i];
        let l2 = edge.norm2();
        if l2 > 0.0 {
            let t = ((p - verts[i]).dot(edge) / l2).clamp(0.0, 1.0);
            let q = verts[i] + edge * t;
            let d2 = (p - q).norm2();
            if d2 < best {
                best = d2;
                closest = q;
            }
        }
    }
    closest
}

#[inline]
fn closest_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let d = b - a;
    let d2 = d.norm2();
    if d2 <= SMALL_LEN_EPS * SMALL_LEN_EPS {
        return a;
    }
    if (p - a).norm2() <= (p - b).norm2() {
        let t = ((p - a).dot(d) / d2).clamp(0.0, 1.0);
        a + d * t
    } else {
        let t = ((p - b).dot(-d) / d2).clamp(0.0, 1.0);
        b - d * t
    }
}

#[inline]
fn closest_edge_edge_st(a0: Vec3, a1: Vec3, b0: Vec3, b1: Vec3) -> (f64, f64) {
    let da = a1 - a0;
    let db = b1 - b0;
    let r = a0 - b0;
    let a = da.norm2();
    let e = db.norm2();
    let f = db.dot(r);
    let eps = SMALL_LEN_EPS * SMALL_LEN_EPS;
    if a <= eps && e <= eps {
        return (0.0, 0.0);
    }
    if a <= eps {
        return (0.0, (f / e).clamp(0.0, 1.0));
    }
    let c = da.dot(r);
    if e <= eps {
        return ((-c / a).clamp(0.0, 1.0), 0.0);
    }
    let b = da.dot(db);
    let denom = a * e - b * b;
    let mut s = if denom > 0.0 {
        ((b * f - c * e) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = (-c / a).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((b - c) / a).clamp(0.0, 1.0);
    }
    (s, t)
}

#[inline]
fn feature_cross(u: Vec3, v: Vec3) -> Vec3 {
    let u2 = u.norm2();
    let v2 = v.norm2();
    let min2 = SMALL_LEN_EPS * SMALL_LEN_EPS;
    if u2 <= min2 || v2 <= min2 {
        return Vec3::ZERO;
    }
    let c = u.cross(v);
    let c2 = c.norm2();
    if c2 <= 1.0e-8 * u2 * v2 {
        return Vec3::ZERO;
    }
    c * (1.0 / c2.sqrt())
}

#[inline]
fn certify_separator(raw_n: Vec3, pos: &[Vec3], neg: &[Vec3]) -> Option<(Vec3, Vec3, f64)> {
    let length = raw_n.norm();
    if !length.is_finite() || length <= SMALL_LEN_EPS {
        return None;
    }
    let n = raw_n * (1.0 / length);
    let origin = neg[0];
    let mut pos_min = n.dot(pos[0] - origin);
    for &v in &pos[1..] {
        pos_min = pos_min.min(n.dot(v - origin));
    }
    let mut neg_support = neg[0];
    let mut neg_max = 0.0_f64;
    for &v in &neg[1..] {
        let proj = n.dot(v - origin);
        if proj > neg_max {
            neg_max = proj;
            neg_support = v;
        }
    }
    let gap = pos_min - neg_max;
    if gap > 0.0 {
        Some((n, neg_support, gap))
    } else {
        None
    }
}

#[inline]
fn certify_unoriented(axis: Vec3, pos: &[Vec3], neg: &[Vec3]) -> Option<(Vec3, Vec3, f64)> {
    certify_separator(axis, pos, neg).or_else(|| certify_separator(-axis, pos, neg))
}

/// Certified separating plane and division point for a candidate contact pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DivisionPlane {
    /// Unit normal pointing from the negative primitive toward the positive primitive.
    pub normal: Vec3,
    /// Point on the approach-weighted separating plane.
    pub plane: Vec3,
    /// Certified current separation gap along `normal` (m).
    pub gap: f64,
    /// Half-space clearance margin `0.5 * thickness + separation_eps` (m).
    pub margin: f64,
}

/// Computes the maximal-gap certified separating plane between vertex `v` and triangle `(t0, t1, t2)`.
#[must_use]
pub fn vt_division_plane(
    v: Vec3,
    dv: Vec3,
    tri: [Vec3; 3],
    dtri: [Vec3; 3],
    thickness: f64,
) -> Option<DivisionPlane> {
    let margin = separation_eps(pair_coord_scale(&[v, tri[0], tri[1], tri[2]])) + 0.5 * thickness;
    let pos = [v];
    let closest = triangle_closest_point(tri[0], tri[1], tri[2], v);
    let mut best = certify_unoriented(v - closest, &pos, &tri);
    if !best.is_some_and(|(_, _, g)| g >= 2.0 * margin) {
        let face_n = feature_cross(tri[1] - tri[0], tri[2] - tri[0]);
        let axes = [
            face_n,
            face_n.cross(tri[1] - tri[0]),
            face_n.cross(tri[2] - tri[0]),
            face_n.cross(tri[2] - tri[1]),
        ];
        for axis in axes {
            if let Some(cand) = certify_unoriented(axis, &pos, &tri)
                && best.is_none_or(|b| cand.2 > b.2)
            {
                best = Some(cand);
            }
        }
    }
    let (normal, support, gap) = best?;
    let pos_approach = (-normal.dot(dv)).max(0.0);
    let neg_approach = normal
        .dot(dtri[0])
        .max(normal.dot(dtri[1]))
        .max(normal.dot(dtri[2]))
        .max(0.0);
    let plane = place_division_plane(normal, support, gap, pos_approach, neg_approach, margin);
    Some(DivisionPlane {
        normal,
        plane,
        gap,
        margin,
    })
}

/// Computes the maximal-gap certified separating plane between edges `(a0, a1)` and `(b0, b1)`.
#[must_use]
pub fn ee_division_plane(
    ea: [Vec3; 2],
    dea: [Vec3; 2],
    eb: [Vec3; 2],
    deb: [Vec3; 2],
    thickness: f64,
) -> Option<DivisionPlane> {
    let margin = separation_eps(pair_coord_scale(&[ea[0], ea[1], eb[0], eb[1]])) + 0.5 * thickness;
    let da = ea[1] - ea[0];
    let db = eb[1] - eb[0];
    let (s, t) = closest_edge_edge_st(ea[0], ea[1], eb[0], eb[1]);
    let axis0 = (ea[0] + da * s) - (eb[0] + db * t);
    let mut best = certify_unoriented(axis0, &ea, &eb);
    if !best.is_some_and(|(_, _, g)| g >= 2.0 * margin) {
        let da2 = da.norm2();
        let db2 = db.norm2();
        let min2 = SMALL_LEN_EPS * SMALL_LEN_EPS;
        let axes = [
            feature_cross(db, da),
            ea[0] - closest_on_segment(ea[0], eb[0], eb[1]),
            ea[1] - closest_on_segment(ea[1], eb[0], eb[1]),
            closest_on_segment(eb[0], ea[0], ea[1]) - eb[0],
            closest_on_segment(eb[1], ea[0], ea[1]) - eb[1],
            if da2 > min2 {
                axis0 - da * (axis0.dot(da) / da2)
            } else {
                Vec3::ZERO
            },
            if db2 > min2 {
                axis0 - db * (axis0.dot(db) / db2)
            } else {
                Vec3::ZERO
            },
        ];
        for axis in axes {
            if let Some(cand) = certify_unoriented(axis, &ea, &eb)
                && best.is_none_or(|b| cand.2 > b.2)
            {
                best = Some(cand);
            }
        }
    }
    let (normal, support, gap) = best?;
    let pos_approach = (-normal.dot(dea[0])).max(-normal.dot(dea[1])).max(0.0);
    let neg_approach = normal.dot(deb[0]).max(normal.dot(deb[1])).max(0.0);
    let plane = place_division_plane(normal, support, gap, pos_approach, neg_approach, margin);
    Some(DivisionPlane {
        normal,
        plane,
        gap,
        margin,
    })
}

#[inline]
fn place_division_plane(
    normal: Vec3,
    neg_support: Vec3,
    gap: f64,
    pos_approach: f64,
    neg_approach: f64,
    margin: f64,
) -> Vec3 {
    let mut ratio = 0.5_f64;
    if gap >= 2.0 * margin {
        let total = pos_approach + neg_approach;
        if total > 0.0 {
            ratio = neg_approach / total;
        }
        let lo = 0.05_f64.max(margin / gap);
        ratio = ratio.clamp(lo, 1.0 - lo);
    }
    neg_support + normal * (ratio * gap)
}

/// Largest fraction `t in [0, 1]` keeping `v + t * dv` on the positive side of `(plane, normal)`
/// with clearance `min_dist`, damped by `gamma` (matching `nedo/collision/separators.py`).
#[inline]
#[must_use]
pub fn plane_truncation_t(
    v: Vec3,
    dv: Vec3,
    normal: Vec3,
    plane: Vec3,
    gamma: f64,
    min_dist: f64,
) -> f64 {
    let s0 = normal.dot(v - plane) - min_dist;
    let s1 = s0 + normal.dot(dv);
    if !s0.is_finite() || !s1.is_finite() || !gamma.is_finite() {
        return 0.0;
    }
    if s0 < 0.0 {
        return if s1 >= s0 { 1.0 } else { 0.0 };
    }
    if s1 >= 0.0 {
        return 1.0;
    }
    ((s0 / (s0 - s1)) * gamma).clamp(0.0, 1.0)
}

#[inline]
fn expand_box(lo: Vec3, hi: Vec3, motion: f64, extra_pad: f64) -> (Vec3, Vec3) {
    let scale = 1.0_f64
        .max(lo.x.abs().max(lo.y.abs()).max(lo.z.abs()))
        .max(hi.x.abs().max(hi.y.abs()).max(hi.z.abs()));
    let ext = hi - lo;
    let extent = ext.x.max(ext.y).max(ext.z);
    let pad = (motion + 24.0 * separation_eps(scale) + 0.01 * extent + extra_pad) * MARGIN_SCALE
        + 1.0e-5 * scale;
    let p = Vec3::new(pad, pad, pad);
    (lo - p, hi + p)
}

#[inline]
fn pad_box(b: (Vec3, Vec3), extra_pad: f64) -> (Vec3, Vec3) {
    if extra_pad <= 0.0 {
        return b;
    }
    let p = Vec3::new(extra_pad, extra_pad, extra_pad) * MARGIN_SCALE;
    (b.0 - p, b.1 + p)
}

#[inline]
fn aabbs_separated(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.1.x < b.0.x
        || b.1.x < a.0.x
        || a.1.y < b.0.y
        || b.1.y < a.0.y
        || a.1.z < b.0.z
        || b.1.z < a.0.z
}

#[inline]
fn min3(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    Vec3::new(
        a.x.min(b.x).min(c.x),
        a.y.min(b.y).min(c.y),
        a.z.min(b.z).min(c.z),
    )
}

#[inline]
fn max3(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    Vec3::new(
        a.x.max(b.x).max(c.x),
        a.y.max(b.y).max(c.y),
        a.z.max(b.z).max(c.z),
    )
}

#[inline]
fn min2(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z))
}

#[inline]
fn max2(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z))
}

/// Cached broad-phase snapshot for per-vertex Divide-and-Truncate (DAT) projection.
#[derive(Clone, Debug)]
pub struct DatSnapshot {
    reference: Vec<Vec3>,
    pairs: Vec<Pair>,
    query_radius: f64,
    gamma: f64,
    has_cloth_vert_pairs: bool,
    has_cloth_tri_pairs: bool,
    has_cloth_edge_pairs: bool,
}

/// Output of one per-vertex DAT projection step.
#[derive(Clone, Debug)]
pub struct DatProjection {
    /// Truncated per-vertex displacements `actual_dx[i]` (`actual_x[i] - current[i]`).
    pub applied_dx: Vec<Vec3>,
    /// Whether any vertex was clipped by a separating plane or budget sphere.
    pub clipped: bool,
    /// Whether any vertex hit the snapshot budget sphere (caller must refresh [`DatSnapshot`]).
    pub needs_refresh: bool,
}

#[cfg(feature = "parallel")]
const DAT_PAR_MIN_PAIRS: usize = 512;
#[cfg(feature = "parallel")]
const DAT_PAR_TARGET_CHUNK: usize = 256;

#[inline]
#[allow(clippy::too_many_arguments)]
fn eval_dat_pair(
    pair: Pair,
    contact: &Contact,
    current: &[Vec3],
    dx: &[Vec3],
    vert_boxes: &[(Vec3, Vec3)],
    cloth_tri_boxes: &[(Vec3, Vec3)],
    cloth_edge_boxes: &[(Vec3, Vec3)],
    gamma: f64,
    on_clip: &mut impl FnMut(usize, f64),
) {
    let cloth = &contact.cloth;
    let body = &contact.body;
    let pair_thickness = contact.pair_thickness(pair);
    let mut clip = |v: usize, pos: Vec3, dv: Vec3, nrm: Vec3, dp: DivisionPlane| {
        let t = plane_truncation_t(pos, dv, nrm, dp.plane, gamma, dp.margin);
        on_clip(v, t);
    };

    match pair {
        Pair::VertexTri { cv, bt } => {
            if dx[cv].norm2() == 0.0 {
                return;
            }
            let b_box = contact.body_tri_box(bt);
            let b_exp = expand_box(b_box.0, b_box.1, 0.0, pair_thickness);
            if aabbs_separated(vert_boxes[cv], b_exp) {
                return;
            }
            let btri = body.triangles[bt].map(|i| body.vertices[i]);
            if let Some(dp) =
                vt_division_plane(current[cv], dx[cv], btri, [Vec3::ZERO; 3], pair_thickness)
            {
                clip(cv, current[cv], dx[cv], dp.normal, dp);
            }
        }
        Pair::TriVertex { ct, bv } => {
            let t = cloth.triangles[ct];
            if dx[t[0]].norm2() == 0.0 && dx[t[1]].norm2() == 0.0 && dx[t[2]].norm2() == 0.0 {
                return;
            }
            let pv = body.vertices[bv];
            let b_exp = expand_box(pv, pv, 0.0, pair_thickness);
            if aabbs_separated(b_exp, cloth_tri_boxes[ct]) {
                return;
            }
            let ctri = t.map(|i| current[i]);
            let dtri = t.map(|i| dx[i]);
            if let Some(dp) = vt_division_plane(pv, Vec3::ZERO, ctri, dtri, pair_thickness) {
                let neg_n = -dp.normal;
                for k in 0..3 {
                    clip(t[k], ctri[k], dtri[k], neg_n, dp);
                }
            }
        }
        Pair::EdgeEdge { ce, be } => {
            let e = cloth.edges[ce];
            if dx[e[0]].norm2() == 0.0 && dx[e[1]].norm2() == 0.0 {
                return;
            }
            let b_box = contact.body_edge_box(be);
            let b_exp = expand_box(b_box.0, b_box.1, 0.0, pair_thickness);
            if aabbs_separated(cloth_edge_boxes[ce], b_exp) {
                return;
            }
            let cea = e.map(|i| current[i]);
            let dea = e.map(|i| dx[i]);
            let beb = body.edges[be].map(|i| body.vertices[i]);
            if let Some(dp) = ee_division_plane(cea, dea, beb, [Vec3::ZERO; 2], pair_thickness) {
                for k in 0..2 {
                    clip(e[k], cea[k], dea[k], dp.normal, dp);
                }
            }
        }
        Pair::SelfVertexTri { cv, ct } => {
            let t = cloth.triangles[ct];
            if dx[cv].norm2() == 0.0
                && dx[t[0]].norm2() == 0.0
                && dx[t[1]].norm2() == 0.0
                && dx[t[2]].norm2() == 0.0
            {
                return;
            }
            let t_exp = pad_box(cloth_tri_boxes[ct], pair_thickness);
            if aabbs_separated(vert_boxes[cv], t_exp) {
                return;
            }
            let ctri = t.map(|i| current[i]);
            let dtri = t.map(|i| dx[i]);
            if let Some(dp) = vt_division_plane(current[cv], dx[cv], ctri, dtri, pair_thickness) {
                clip(cv, current[cv], dx[cv], dp.normal, dp);
                let neg_n = -dp.normal;
                for k in 0..3 {
                    clip(t[k], ctri[k], dtri[k], neg_n, dp);
                }
            }
        }
        Pair::SelfEdgeEdge { a, b } => {
            let ea_idx = cloth.edges[a];
            let eb_idx = cloth.edges[b];
            if dx[ea_idx[0]].norm2() == 0.0
                && dx[ea_idx[1]].norm2() == 0.0
                && dx[eb_idx[0]].norm2() == 0.0
                && dx[eb_idx[1]].norm2() == 0.0
            {
                return;
            }
            let b_exp = pad_box(cloth_edge_boxes[b], pair_thickness);
            if aabbs_separated(cloth_edge_boxes[a], b_exp) {
                return;
            }
            let cea = ea_idx.map(|i| current[i]);
            let dea = ea_idx.map(|i| dx[i]);
            let ceb = eb_idx.map(|i| current[i]);
            let deb = eb_idx.map(|i| dx[i]);
            if let Some(dp) = ee_division_plane(cea, dea, ceb, deb, pair_thickness) {
                for k in 0..2 {
                    clip(ea_idx[k], cea[k], dea[k], dp.normal, dp);
                }
                let neg_n = -dp.normal;
                for k in 0..2 {
                    clip(eb_idx[k], ceb[k], deb[k], neg_n, dp);
                }
            }
        }
    }
}

impl DatSnapshot {
    /// Builds a fresh deterministic broad-phase candidate snapshot around `reference`.
    #[must_use]
    pub fn build(contact: &Contact, reference: &[Vec3], query_radius: f64, gamma: f64) -> Self {
        let query_radius = if query_radius.is_finite() {
            query_radius.max(0.0)
        } else {
            0.0
        };
        let gamma = if gamma.is_finite() {
            gamma.clamp(0.05, 1.0)
        } else {
            DEFAULT_DAT_GAMMA
        };
        let pairs = contact.dat_candidates(reference, query_radius);
        let mut has_cloth_vert_pairs = false;
        let mut has_cloth_tri_pairs = false;
        let mut has_cloth_edge_pairs = false;
        for &pair in &pairs {
            match pair {
                Pair::VertexTri { .. } => has_cloth_vert_pairs = true,
                Pair::TriVertex { .. } => has_cloth_tri_pairs = true,
                Pair::EdgeEdge { .. } | Pair::SelfEdgeEdge { .. } => has_cloth_edge_pairs = true,
                Pair::SelfVertexTri { .. } => {
                    has_cloth_vert_pairs = true;
                    has_cloth_tri_pairs = true;
                }
            }
        }
        Self {
            reference: reference.to_vec(),
            pairs,
            query_radius,
            gamma,
            has_cloth_vert_pairs,
            has_cloth_tri_pairs,
            has_cloth_edge_pairs,
        }
    }

    /// Safe travel radius around `reference` within which the cached candidate set stays complete.
    #[inline]
    #[must_use]
    pub fn budget_radius(&self) -> f64 {
        0.5 * self.gamma * self.query_radius
    }

    /// Number of cached broad-phase candidate pairs.
    #[must_use]
    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }

    /// Projects candidate displacements `dx` from `current` using per-vertex DAT planar truncation
    /// and the snapshot budget sphere (zero heap mutations to `contact`).
    #[must_use]
    pub fn project(&self, contact: &Contact, current: &[Vec3], dx: &[Vec3]) -> DatProjection {
        let n = current.len();
        let mut fractions = vec![1.0_f64; n];

        // Precompute only the cloth primitive AABB arrays actually referenced by cached pairs.
        let cloth = &contact.cloth;
        let mut vert_boxes = Vec::new();
        if self.has_cloth_vert_pairs {
            vert_boxes.reserve(n);
            for i in 0..n {
                vert_boxes.push(expand_box(current[i], current[i], dx[i].norm(), 0.0));
            }
        }
        let mut cloth_tri_boxes = Vec::new();
        if self.has_cloth_tri_pairs {
            cloth_tri_boxes.reserve(cloth.triangles.len());
            for &[a, b, c] in &cloth.triangles {
                let lo = min3(current[a], current[b], current[c]);
                let hi = max3(current[a], current[b], current[c]);
                let motion = dx[a].norm2().max(dx[b].norm2()).max(dx[c].norm2()).sqrt();
                cloth_tri_boxes.push(expand_box(lo, hi, motion, 0.0));
            }
        }
        let mut cloth_edge_boxes = Vec::new();
        if self.has_cloth_edge_pairs {
            cloth_edge_boxes.reserve(cloth.edges.len());
            for &[a, b] in &cloth.edges {
                let lo = min2(current[a], current[b]);
                let hi = max2(current[a], current[b]);
                let motion = dx[a].norm2().max(dx[b].norm2()).sqrt();
                cloth_edge_boxes.push(expand_box(lo, hi, motion, 0.0));
            }
        }

        let eval_serial = |fractions: &mut [f64]| {
            let mut apply = |v: usize, t: f64| {
                if t < fractions[v] {
                    fractions[v] = t;
                }
            };
            for &pair in &self.pairs {
                eval_dat_pair(
                    pair,
                    contact,
                    current,
                    dx,
                    &vert_boxes,
                    &cloth_tri_boxes,
                    &cloth_edge_boxes,
                    self.gamma,
                    &mut apply,
                );
            }
        };

        #[cfg(feature = "parallel")]
        {
            let threads = rayon::current_num_threads();
            if self.pairs.len() >= DAT_PAR_MIN_PAIRS && threads >= 2 {
                // Partition into bounded deterministic chunks, collecting only non-trivial
                // `t < 1.0` clips per chunk and reducing in ascending chunk order so `1T == NT`
                // produces identical IEEE-754 bits with zero per-chunk `O(n)` buffers.
                let n_tasks = (self.pairs.len() / DAT_PAR_TARGET_CHUNK).clamp(2, threads * 2);
                let chunk_size = self.pairs.len().div_ceil(n_tasks);
                let chunks: Vec<&[Pair]> = self.pairs.chunks(chunk_size).collect();
                let chunk_clips: Vec<Vec<(usize, f64)>> =
                    crate::par::map_tasks(chunks.len(), |idx| {
                        let mut local = Vec::new();
                        let mut collect = |v: usize, t: f64| {
                            if t < 1.0 {
                                local.push((v, t));
                            }
                        };
                        for &pair in chunks[idx] {
                            eval_dat_pair(
                                pair,
                                contact,
                                current,
                                dx,
                                &vert_boxes,
                                &cloth_tri_boxes,
                                &cloth_edge_boxes,
                                self.gamma,
                                &mut collect,
                            );
                        }
                        local
                    });
                for clips in chunk_clips {
                    for (v, t) in clips {
                        if t < fractions[v] {
                            fractions[v] = t;
                        }
                    }
                }
            } else {
                eval_serial(&mut fractions);
            }
        }
        #[cfg(not(feature = "parallel"))]
        eval_serial(&mut fractions);

        // Apply per-vertex fractions and snapshot travel-budget sphere (`_apply_truncation`).
        let radius = self.budget_radius();
        let radius_sq = radius * radius;
        let refresh_radius = radius * (1.0 - 1.0e-6);
        let refresh_radius_sq = refresh_radius * refresh_radius;
        let mut applied_dx = Vec::with_capacity(n);
        let mut clipped = false;
        let mut needs_refresh = false;

        for i in 0..n {
            let frac = fractions[i];
            if frac < 1.0 {
                clipped = true;
            }
            let dir = dx[i] * frac;
            let offset = current[i] - self.reference[i];
            let a = dir.norm2();
            let mut budget = 1.0_f64;
            let cand_dist_sq = (offset + dir).norm2();
            if cand_dist_sq > radius_sq && a > 0.0 {
                let b = 2.0 * offset.dot(dir);
                let c = offset.norm2() - radius_sq;
                let disc = (b * b - 4.0 * a * c).max(0.0).sqrt();
                // Cancellation-free quadratic root for outward steps.
                let root = if b >= 0.0 {
                    -2.0 * c / (b + disc).max(1.0e-30)
                } else {
                    (-b + disc) / (2.0 * a).max(1.0e-30)
                };
                budget = root.clamp(0.0, 1.0);
                clipped = true;
            }
            let step = dir * budget;
            if budget < 1.0 || cand_dist_sq >= refresh_radius_sq {
                needs_refresh = true;
            }
            applied_dx.push(step);
        }

        DatProjection {
            applied_dx,
            clipped,
            needs_refresh,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contact::{Body, ContactParams};

    fn grid_mesh(nx: usize, ny: usize, spacing: f64, z: f64) -> (Vec<Vec3>, Vec<[usize; 3]>) {
        let mut verts = Vec::with_capacity(nx * ny);
        for j in 0..ny {
            for i in 0..nx {
                verts.push(Vec3::new(i as f64 * spacing, j as f64 * spacing, z));
            }
        }
        let mut tris = Vec::with_capacity(2 * (nx - 1) * (ny - 1));
        for j in 0..(ny - 1) {
            for i in 0..(nx - 1) {
                let a = j * nx + i;
                let b = a + 1;
                let c = a + nx;
                let d = c + 1;
                tris.push([a, b, d]);
                tris.push([a, d, c]);
            }
        }
        (verts, tris)
    }

    fn build_two_layer_contact() -> (Contact, Contact, Vec<Vec3>, Vec<Vec3>) {
        // 8x8 body plane at z = 0, and two stacked 8x8 cloth sheets at z = 0.005 and z = 0.011
        // so both cloth-vs-body (VT/TV/EE) and cloth-vs-cloth (SelfVT/SelfEE) generate >512 pairs.
        let spacing = 0.02;
        let (body_v, body_t) = grid_mesh(8, 8, spacing, 0.0);
        let body = Body::new(body_v.clone(), body_t.clone(), 0.01).expect("valid body mesh");
        let body_only_mesh = Body::new(body_v, body_t, 0.01).expect("valid body mesh");

        let (mut cloth_v, mut cloth_t) = grid_mesh(8, 8, spacing, 0.005);
        let layer_offset = cloth_v.len();
        let (top_v, top_t) = grid_mesh(8, 8, spacing, 0.011);
        cloth_v.extend(top_v);
        cloth_t.extend(
            top_t
                .into_iter()
                .map(|[a, b, c]| [a + layer_offset, b + layer_offset, c + layer_offset]),
        );

        let params = ContactParams {
            dhat: 2.0e-3,
            thickness: 1.0e-3,
            kappa: 10.0,
            mu: 0.2,
            eps_v: 1.0e-3,
        };
        let body_only = Contact::new(body_only_mesh, params, cloth_t.clone(), |a, b| {
            (cloth_v[a] - cloth_v[b]).norm()
        });
        let contact = Contact::new(body, params, cloth_t, |a, b| {
            (cloth_v[a] - cloth_v[b]).norm()
        })
        .with_self_contact(&cloth_v, params)
        .expect("valid self-contact start");

        // Downward + slight lateral step large enough to clip both layers against body and each other.
        let dx: Vec<Vec3> = (0..cloth_v.len())
            .map(|i| {
                let phase = ((i % 7) as f64 - 3.0) * 1.5e-4;
                if i < layer_offset {
                    Vec3::new(phase, -phase, -0.008)
                } else {
                    Vec3::new(-phase, phase, -0.010)
                }
            })
            .collect();
        (body_only, contact, cloth_v, dx)
    }

    #[test]
    fn dat_project_lazy_flags_and_thread_count_invariance() {
        let (body_only, contact, cloth_v, dx) = build_two_layer_contact();

        // Far-above body-only query: zero pairs -> all three AABB cache flags stay false.
        let far_v: Vec<Vec3> = cloth_v
            .iter()
            .map(|&p| p + Vec3::new(0.0, 0.0, 5.0))
            .collect();
        let empty_snap = DatSnapshot::build(&body_only, &far_v, 0.002, DEFAULT_DAT_GAMMA);
        assert_eq!(empty_snap.pair_count(), 0);
        assert!(!empty_snap.has_cloth_vert_pairs);
        assert!(!empty_snap.has_cloth_tri_pairs);
        assert!(!empty_snap.has_cloth_edge_pairs);
        let far_proj = empty_snap.project(&body_only, &far_v, &dx);
        assert!(far_proj.clipped, "step exceeds tiny budget radius");
        assert!(far_proj.needs_refresh);

        // Dense contact + self-contact query: >512 pairs covering all cloth primitive types.
        let snap = DatSnapshot::build(&contact, &cloth_v, 0.04, DEFAULT_DAT_GAMMA);
        assert!(
            snap.pair_count() >= 512,
            "expected >= 512 candidate pairs to exercise parallel chunking, got {}",
            snap.pair_count()
        );
        assert!(snap.has_cloth_vert_pairs);
        assert!(snap.has_cloth_tri_pairs);
        assert!(snap.has_cloth_edge_pairs);

        let proj_a = snap.project(&contact, &cloth_v, &dx);
        assert!(
            proj_a.clipped,
            "expected planar truncation on downward step"
        );
        let proj_b = snap.project(&contact, &cloth_v, &dx);
        assert_eq!(proj_a.clipped, proj_b.clipped);
        assert_eq!(proj_a.needs_refresh, proj_b.needs_refresh);
        for (a, b) in proj_a.applied_dx.iter().zip(&proj_b.applied_dx) {
            assert_eq!(a.x.to_bits(), b.x.to_bits());
            assert_eq!(a.y.to_bits(), b.y.to_bits());
            assert_eq!(a.z.to_bits(), b.z.to_bits());
        }

        #[cfg(feature = "parallel")]
        {
            let run_on = |threads: usize| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .expect("rayon pool")
                    .install(|| snap.project(&contact, &cloth_v, &dx))
            };
            let p1 = run_on(1);
            let p3 = run_on(3);
            let p4 = run_on(4);
            for (label, other) in [("3T", &p3), ("4T", &p4)] {
                assert_eq!(p1.clipped, other.clipped, "{label} clipped mismatch");
                assert_eq!(
                    p1.needs_refresh, other.needs_refresh,
                    "{label} needs_refresh mismatch"
                );
                for (i, (a, b)) in p1.applied_dx.iter().zip(&other.applied_dx).enumerate() {
                    assert_eq!(a.x.to_bits(), b.x.to_bits(), "{label} dx[{i}].x mismatch");
                    assert_eq!(a.y.to_bits(), b.y.to_bits(), "{label} dx[{i}].y mismatch");
                    assert_eq!(a.z.to_bits(), b.z.to_bits(), "{label} dx[{i}].z mismatch");
                }
            }
        }
    }

    #[test]
    fn plane_truncation_t_fails_closed_on_non_finite_inputs() {
        let v = Vec3::new(0.0, 0.0, 0.01);
        let normal = Vec3::new(0.0, 0.0, 1.0);
        let plane = Vec3::ZERO;
        assert_eq!(
            plane_truncation_t(
                v,
                Vec3::new(0.0, 0.0, f64::NAN),
                normal,
                plane,
                DEFAULT_DAT_GAMMA,
                1e-3,
            ),
            0.0
        );
        assert_eq!(
            plane_truncation_t(
                v,
                Vec3::new(0.0, 0.0, f64::NEG_INFINITY),
                normal,
                plane,
                DEFAULT_DAT_GAMMA,
                1e-3,
            ),
            0.0
        );
        assert_eq!(
            plane_truncation_t(v, Vec3::new(0.0, 0.0, -0.02), normal, plane, f64::NAN, 1e-3,),
            0.0
        );
        // Finite approaching step still truncates cleanly to gamma * s0 / (s0 - s1).
        let t = plane_truncation_t(
            v,
            Vec3::new(0.0, 0.0, -0.018),
            normal,
            plane,
            DEFAULT_DAT_GAMMA,
            1e-3,
        );
        assert!((t - 0.5 * DEFAULT_DAT_GAMMA).abs() < 1e-12);
    }
}
