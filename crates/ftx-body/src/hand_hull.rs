//! Exact-predicate 3D convex hand enclosures and forearm-frame hand clearance diagnostics
//! (`ftx-default-bolero-collider-hand-pose-2ilu`).
//!
//! Used by [`crate::drape::HandCollider::Convex`] to enclose each hand strictly distal to the
//! wrist cut plane in a watertight, self-intersection-free convex polyhedron while keeping
//! `body.display` untouched, and by [`hand_section_diagnostics`] to report maximum radial reach
//! and 2D convex-hull hand girth perpendicular to each forearm axis.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::exact::{Sign, orient2d, orient3d};
use ftx_core::{Refusal, RefusalCode, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::landmarks::BodyFrames;
use crate::model::{AnnyModel, PosedBody};

/// Per-side hand geometry measurements in the posed forearm wrap frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandSideDiagnostics {
    /// Maximum radial distance from the forearm axis among hand vertices distal to the wrist (mm).
    pub max_radial_reach_mm: f64,
    /// Maximum 2D convex-hull enclosing perimeter of axial hand slices perpendicular to the forearm (mm).
    pub max_convex_girth_mm: f64,
    /// Axial extent of the hand beyond the wrist joint along the forearm axis (mm).
    pub distal_extent_mm: f64,
    /// Number of displayed hand vertices sampled distal to the wrist.
    pub vertex_count: usize,
}

/// Combined left/right hand clearance measurements for a posed body.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandClearanceDiagnostics {
    /// Left hand diagnostics in the `arm_L` forearm frame.
    pub left: HandSideDiagnostics,
    /// Right hand diagnostics in the `arm_R` forearm frame.
    pub right: HandSideDiagnostics,
}

fn deg(msg: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::DegenerateGeometry, msg)
}

/// Exact-predicate 2D convex hull (Andrew's monotone chain with `ftx_core::exact::orient2d`),
/// returning hull vertices in strict counter-clockwise order with collinear boundary interiors removed.
pub(crate) fn convex_hull_2d(points: &[Vec2]) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = points
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() <= 2 {
        return pts;
    }
    let mut lower: Vec<Vec2> = Vec::with_capacity(pts.len());
    for p in &pts {
        while lower.len() >= 2 {
            let a = lower[lower.len() - 2];
            let b = lower[lower.len() - 1];
            if orient2d([a.x, a.y], [b.x, b.y], [p.x, p.y]) != Sign::Positive {
                lower.pop();
            } else {
                break;
            }
        }
        lower.push(*p);
    }
    let mut upper: Vec<Vec2> = Vec::with_capacity(pts.len());
    for p in pts.iter().rev() {
        while upper.len() >= 2 {
            let a = upper[upper.len() - 2];
            let b = upper[upper.len() - 1];
            if orient2d([a.x, a.y], [b.x, b.y], [p.x, p.y]) != Sign::Positive {
                upper.pop();
            } else {
                break;
            }
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Exact-predicate 3D convex hull of `points` using Shewchuk's `orient3d`.
///
/// Returns `(vertices, triangles)` where every triangle is strictly non-degenerate, outward-wound
/// (for any interior point `q`, `orient3d(a, b, c, q) == Sign::Positive`), and every input point
/// lies inside or on the closed polyhedron.
///
/// # Errors
/// [`RefusalCode::DegenerateGeometry`] if fewer than 4 non-coplanar finite points are provided.
pub(crate) fn convex_hull_3d(points: &[Vec3]) -> Result<(Vec<Vec3>, Vec<[usize; 3]>), Refusal> {
    if points.iter().any(|p| !p.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "convex hull input contains a non-finite coordinate",
        ));
    }
    // Deterministic lexicographic deduplication.
    let mut pts: Vec<Vec3> = points.to_vec();
    pts.sort_by(|a, b| {
        a.x.total_cmp(&b.x)
            .then_with(|| a.y.total_cmp(&b.y))
            .then_with(|| a.z.total_cmp(&b.z))
    });
    pts.dedup();
    if pts.len() < 4 {
        return Err(deg("3D convex hull requires at least four distinct points"));
    }

    let arr = |i: usize| [pts[i].x, pts[i].y, pts[i].z];

    // 1. Pick extreme pair (i0, i1).
    let i0 = 0usize;
    let i1 = (1..pts.len())
        .max_by(|&a, &b| {
            (pts[a] - pts[i0])
                .norm2()
                .total_cmp(&(pts[b] - pts[i0]).norm2())
                .then_with(|| a.cmp(&b))
        })
        .ok_or_else(|| deg("convex hull has no distinct second point"))?;
    if (pts[i1] - pts[i0]).norm2() <= 1e-24 {
        return Err(deg("convex hull points are coincident"));
    }

    // 2. Pick i2 maximizing triangle area with (i0, i1).
    let e01 = pts[i1] - pts[i0];
    let i2 = (0..pts.len())
        .filter(|&i| i != i0 && i != i1)
        .max_by(|&a, &b| {
            let aa = e01.cross(pts[a] - pts[i0]).norm2();
            let bb = e01.cross(pts[b] - pts[i0]).norm2();
            aa.total_cmp(&bb).then_with(|| a.cmp(&b))
        })
        .ok_or_else(|| deg("convex hull has no third point"))?;
    let normal012 = e01.cross(pts[i2] - pts[i0]);
    if normal012.norm2() <= 1e-24 {
        return Err(deg("convex hull points are collinear"));
    }

    // 3. Pick i3 maximizing signed distance from plane (i0, i1, i2).
    let i3 = (0..pts.len())
        .filter(|&i| i != i0 && i != i1 && i != i2)
        .max_by(|&a, &b| {
            let da = (pts[a] - pts[i0]).dot(normal012).abs();
            let db = (pts[b] - pts[i0]).dot(normal012).abs();
            da.total_cmp(&db).then_with(|| a.cmp(&b))
        })
        .ok_or_else(|| deg("convex hull has no fourth point"))?;
    let init_sign = orient3d(arr(i0), arr(i1), arr(i2), arr(i3));
    if init_sign == Sign::Zero {
        return Err(deg("convex hull points are coplanar"));
    }

    // Orient initial tetrahedron strictly outward (`orient3d(a, b, c, opposite) == Sign::Positive`).
    let (a, b, c, d) = if init_sign == Sign::Positive {
        (i0, i1, i2, i3)
    } else {
        (i0, i2, i1, i3)
    };
    let mut faces: Vec<[usize; 3]> = vec![[a, b, c], [a, d, b], [b, d, c], [c, d, a]];
    debug_assert_eq!(orient3d(arr(a), arr(b), arr(c), arr(d)), Sign::Positive);
    debug_assert_eq!(orient3d(arr(a), arr(d), arr(b), arr(c)), Sign::Positive);
    debug_assert_eq!(orient3d(arr(b), arr(d), arr(c), arr(a)), Sign::Positive);
    debug_assert_eq!(orient3d(arr(c), arr(d), arr(a), arr(b)), Sign::Positive);

    // 4. Incremental beneath-beyond with exact coplanar horizon merging.
    for p in 0..pts.len() {
        if p == a || p == b || p == c || p == d {
            continue;
        }
        let pa = arr(p);
        let mut strictly_outside = false;
        let mut signs = Vec::with_capacity(faces.len());
        for &f in &faces {
            let s = orient3d(arr(f[0]), arr(f[1]), arr(f[2]), pa);
            if s == Sign::Negative {
                strictly_outside = true;
            }
            signs.push(s);
        }
        if !strictly_outside {
            // Point lies inside or on the boundary of the current closed convex hull.
            continue;
        }
        // Mark all faces on the closed visible side (`Sign::Negative` or `Sign::Zero`) as removed.
        // Every horizon edge separates a removed face from a `Sign::Positive` kept face, so `p`
        // cannot be collinear with any horizon edge and every new face `(u, v, p)` is strictly
        // non-degenerate and outward-wound.
        let mut kept: Vec<[usize; 3]> = Vec::with_capacity(faces.len());
        let mut removed_edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        for (&f, s) in faces.iter().zip(signs) {
            if s == Sign::Positive {
                kept.push(f);
            } else {
                for k in 0..3 {
                    removed_edges.insert((f[k], f[(k + 1) % 3]));
                }
            }
        }
        // Horizon directed edges are directed edges of removed faces whose reverse is NOT removed.
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        for &(u, v) in &removed_edges {
            if !removed_edges.contains(&(v, u)) {
                horizon.push((u, v));
            }
        }
        if horizon.len() < 3 {
            return Err(deg(
                "convex hull horizon collapsed during incremental update",
            ));
        }
        for (u, v) in horizon {
            kept.push([u, v, p]);
        }
        faces = kept;
    }

    // Compact used vertices deterministically.
    let mut remap: BTreeMap<usize, usize> = BTreeMap::new();
    let mut out_verts: Vec<Vec3> = Vec::new();
    let mut out_tris: Vec<[usize; 3]> = Vec::with_capacity(faces.len());
    for f in faces {
        let tri = f.map(|old| {
            *remap.entry(old).or_insert_with(|| {
                let idx = out_verts.len();
                out_verts.push(pts[old]);
                idx
            })
        });
        out_tris.push(tri);
    }

    // Verify manifoldness and positive volume using a component-local origin so large world
    // translations cannot reverse `vol6` via catastrophic cancellation.
    let mut dir_edges: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let origin = out_verts[0];
    let mut vol6 = 0.0;
    for &[i, j, k] in &out_tris {
        let a = out_verts[i] - origin;
        let b = out_verts[j] - origin;
        let c = out_verts[k] - origin;
        vol6 += a.dot(b.cross(c));
        for (u, v) in [(i, j), (j, k), (k, i)] {
            *dir_edges.entry((u, v)).or_default() += 1;
        }
    }
    if vol6 <= 0.0
        || dir_edges
            .iter()
            .any(|(&(u, v), &cnt)| cnt != 1 || dir_edges.get(&(v, u)) != Some(&1))
    {
        return Err(deg(
            "3D convex hull failed closed outward manifold verification",
        ));
    }
    Ok((out_verts, out_tris))
}

/// Build the outward Newell normal of a closed 3D vertex ring, oriented along `hint_dir`.
pub(crate) fn ring_normal(verts: &[Vec3], ring: &[usize], hint_dir: Vec3) -> Result<Vec3, Refusal> {
    let mut n = Vec3::ZERO;
    for i in 0..ring.len() {
        let a = verts[ring[i]];
        let b = verts[ring[(i + 1) % ring.len()]];
        n += Vec3::new(
            (a.y - b.y) * (a.z + b.z),
            (a.z - b.z) * (a.x + b.x),
            (a.x - b.x) * (a.y + b.y),
        );
    }
    let len = n.norm();
    let mut unit = if len > 1e-12 && len.is_finite() {
        n / len
    } else {
        let hlen = hint_dir.norm();
        if !(hlen > 1e-12 && hlen.is_finite()) {
            return Err(deg("cannot determine outward wrist plane normal"));
        }
        hint_dir / hlen
    };
    if unit.dot(hint_dir) < 0.0 {
        unit = -unit;
    }
    Ok(unit)
}

/// Build a closed, strictly non-intersecting 3D convex hand enclosure for one side (`wrist.R` or
/// `wrist.L`) on an explicit separation plane `s = s_cut` distal to the trimmed forearm cap.
pub(crate) fn build_convex_hand_component_on_plane(
    ring_center: Vec3,
    n_distal: Vec3,
    s_cut: f64,
    wrist_ring_verts: &[Vec3],
    hand_verts: &[Vec3],
    gap_m: f64,
) -> Result<(Vec<Vec3>, Vec<[usize; 3]>), Refusal> {
    if wrist_ring_verts.len() < 3 || hand_verts.len() < 4 {
        return Err(deg(
            "convex hand collider requires a valid wrist ring and at least four hand vertices",
        ));
    }
    let helper = if n_distal.x.abs() < 0.8 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let u_axis = n_distal.cross(helper).normalized();
    let v_axis = n_distal.cross(u_axis).normalized();

    let mut cut_2d: Vec<Vec2> = Vec::with_capacity(wrist_ring_verts.len() + hand_verts.len());
    let mut hull_pts: Vec<Vec3> = Vec::with_capacity(hand_verts.len() + 32);

    for &v in wrist_ring_verts {
        let d = v - ring_center;
        cut_2d.push(Vec2::new(d.dot(u_axis), d.dot(v_axis)));
    }
    let mut max_distal = s_cut;
    for &v in hand_verts {
        let d = v - ring_center;
        let s = d.dot(n_distal);
        max_distal = max_distal.max(s);
        if s >= s_cut {
            hull_pts.push(v);
        } else {
            cut_2d.push(Vec2::new(d.dot(u_axis), d.dot(v_axis)));
        }
    }
    if max_distal <= s_cut + 1e-4 {
        return Err(deg(
            "hand vertices do not extend past the wrist separation plane",
        ));
    }

    let cut_hull = convex_hull_2d(&cut_2d);
    if cut_hull.len() < 3 {
        return Err(deg(
            "wrist cut cross-section collapsed to fewer than three hull points",
        ));
    }
    let mut cut_centroid_2d = Vec2::new(0.0, 0.0);
    for &p in &cut_hull {
        cut_centroid_2d += p;
        hull_pts.push(ring_center + n_distal * s_cut + u_axis * p.x + v_axis * p.y);
    }
    cut_centroid_2d = cut_centroid_2d / cut_hull.len() as f64;
    let apex_s = s_cut - (gap_m * 0.1).min(0.0001);
    hull_pts.push(
        ring_center + n_distal * apex_s + u_axis * cut_centroid_2d.x + v_axis * cut_centroid_2d.y,
    );

    convex_hull_3d(&hull_pts)
}

/// Build a closed, strictly non-intersecting 3D convex hand enclosure for one side (`wrist.R` or
/// `wrist.L`), separated cleanly distal to the wrist-capped forearm collider by `gap_m`.
#[cfg(test)]
pub(crate) fn build_convex_hand_component(
    forearm_verts: &[Vec3],
    wrist_ring_verts: &[Vec3],
    hand_verts: &[Vec3],
    gap_m: f64,
) -> Result<(Vec<Vec3>, Vec<[usize; 3]>), Refusal> {
    if wrist_ring_verts.len() < 3 || hand_verts.len() < 4 {
        return Err(deg(
            "convex hand collider requires a valid wrist ring and at least four hand vertices",
        ));
    }
    let ring_center = wrist_ring_verts
        .iter()
        .copied()
        .fold(Vec3::ZERO, |a, b| a + b)
        / wrist_ring_verts.len() as f64;
    let hand_center =
        hand_verts.iter().copied().fold(Vec3::ZERO, |a, b| a + b) / hand_verts.len() as f64;
    let hint = hand_center - ring_center;
    let ring_indices: Vec<usize> = (0..wrist_ring_verts.len()).collect();
    let n_distal = ring_normal(wrist_ring_verts, &ring_indices, hint)?;
    let mut s_forearm_max = f64::NEG_INFINITY;
    for &v in wrist_ring_verts {
        s_forearm_max = s_forearm_max.max((v - ring_center).dot(n_distal));
    }
    for &v in forearm_verts {
        let d = v - ring_center;
        if d.norm2() <= 0.065 * 0.065 {
            let s = d.dot(n_distal);
            let radial2 = (d - n_distal * s).norm2();
            if radial2 <= 0.045 * 0.045 && s <= s_forearm_max + 0.025 {
                s_forearm_max = s_forearm_max.max(s);
            }
        }
    }
    build_convex_hand_component_on_plane(
        ring_center,
        n_distal,
        s_forearm_max + gap_m,
        wrist_ring_verts,
        hand_verts,
        gap_m,
    )
}

/// Measure hand radial reach and 2D convex-hull cross-sectional girth along each forearm axis
/// (`arm_L` and `arm_R`) for structured sleeve-donning diagnostics.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] if the model lacks `wrist.L/R` or `lowerarm02.L/R`, or
/// [`RefusalCode::DegenerateGeometry`] if the arm frame is degenerate.
pub fn hand_section_diagnostics(
    model: &AnnyModel,
    posed: &PosedBody,
    frames: &BodyFrames,
) -> Result<HandClearanceDiagnostics, Refusal> {
    let data = model.data();
    let k = data.header.counts.influences;
    let parents = &data.header.labels.bone_parents;
    if posed.vertices.len() != data.header.counts.vertices || k == 0 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "posed vertices do not match model counts",
        ));
    }

    let measure_side = |side: &str, arm_part: &str| -> Result<HandSideDiagnostics, Refusal> {
        let wrist_name = format!("wrist.{side}");
        let wrist_bone = model.bone_index(&wrist_name).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("hand diagnostics require bone {wrist_name}"),
            )
        })?;
        let mut in_hand = vec![false; parents.len()];
        in_hand[wrist_bone] = true;
        for j in wrist_bone + 1..parents.len() {
            if let Ok(p) = usize::try_from(parents[j])
                && in_hand[p]
            {
                in_hand[j] = true;
            }
        }
        let arm_frame = frames.frame(arm_part).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("hand diagnostics require body frame {arm_part}"),
            )
        })?;
        let wrist_pos = posed.bone_poses[wrist_bone].t;
        // `arm_frame.up` points proximally (wrist -> shoulder), so distal is `-arm_frame.up`.
        let distal = (-arm_frame.up).normalized();
        let u_ax = arm_frame.front.normalized();
        let v_ax = arm_frame.lat.normalized();

        let mut samples: Vec<(f64, Vec2)> = Vec::new();
        let mut max_radial_m = 0.0_f64;
        let mut max_distal_m = 0.0_f64;
        for (v_idx, &p) in posed.vertices.iter().enumerate() {
            let row = &data.vertex_bone_weights[v_idx * k..(v_idx + 1) * k];
            let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
            let dom = data.vertex_bone_indices[v_idx * k + best] as usize;
            if !in_hand[dom] {
                continue;
            }
            let rel = p - wrist_pos;
            let s = rel.dot(distal);
            if s < 0.0 {
                continue;
            }
            let u = rel.dot(u_ax);
            let v = rel.dot(v_ax);
            let r = (u * u + v * v).sqrt();
            max_radial_m = max_radial_m.max(r);
            max_distal_m = max_distal_m.max(s);
            samples.push((s, Vec2::new(u, v)));
        }

        // Axial slice convex-hull perimeters in 2 mm sliding bands (4 mm thick) along the hand.
        let mut max_girth_m = 0.0_f64;
        let step = 0.002;
        let half_band = 0.003;
        let mut s = 0.0;
        while s <= max_distal_m {
            let slice: Vec<Vec2> = samples
                .iter()
                .filter(|&&(ps, _)| (ps - s).abs() <= half_band)
                .map(|&(_, uv)| uv)
                .collect();
            if slice.len() >= 3 {
                let hull = convex_hull_2d(&slice);
                if hull.len() >= 3 {
                    let perim: f64 = (0..hull.len())
                        .map(|i| (hull[(i + 1) % hull.len()] - hull[i]).norm())
                        .sum();
                    max_girth_m = max_girth_m.max(perim);
                }
            }
            s += step;
        }
        Ok(HandSideDiagnostics {
            max_radial_reach_mm: max_radial_m * 1000.0,
            max_convex_girth_mm: max_girth_m * 1000.0,
            distal_extent_mm: max_distal_m * 1000.0,
            vertex_count: samples.len(),
        })
    };

    Ok(HandClearanceDiagnostics {
        left: measure_side("L", "arm_L")?,
        right: measure_side("R", "arm_R")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convex_hull_3d_encloses_cube_with_coplanar_face_points() {
        let mut pts = Vec::new();
        for &x in &[0.0, 0.5, 1.0] {
            for &y in &[0.0, 0.5, 1.0] {
                for &z in &[0.0, 0.5, 1.0] {
                    pts.push(Vec3::new(x, y, z));
                }
            }
        }
        let (verts, tris) = convex_hull_3d(&pts).unwrap();
        assert_eq!(verts.len(), 8);
        assert_eq!(tris.len(), 12);
        let vol6: f64 = tris
            .iter()
            .map(|&[i, j, k]| verts[i].dot(verts[j].cross(verts[k])))
            .sum();
        assert!((vol6 / 6.0 - 1.0).abs() < 1e-12);
        // Translating a small polyhedron far from the origin must still pass local-origin volume verification.
        let far_pts: Vec<Vec3> = pts
            .iter()
            .map(|&p| p * 0.01 + Vec3::new(1e5, -2e5, 3e5))
            .collect();
        let (far_verts, far_tris) = convex_hull_3d(&far_pts).unwrap();
        assert_eq!(far_verts.len(), 8);
        assert_eq!(far_tris.len(), 12);
        // Every input point must lie inside or on every face.
        for p in &pts {
            let pa = [p.x, p.y, p.z];
            for &[i, j, k] in &tris {
                let s = orient3d(
                    [verts[i].x, verts[i].y, verts[i].z],
                    [verts[j].x, verts[j].y, verts[j].z],
                    [verts[k].x, verts[k].y, verts[k].z],
                    pa,
                );
                assert_ne!(s, Sign::Negative, "point {p:?} outside face");
            }
        }
    }

    #[test]
    fn convex_hand_component_encloses_distal_cloud_and_clears_forearm() {
        let mut ring = Vec::new();
        let mut forearm = Vec::new();
        for i in 0..12 {
            let a = 2.0 * std::f64::consts::PI * i as f64 / 12.0;
            let (s, c) = a.sin_cos();
            ring.push(Vec3::new(0.02 * c, 0.02 * s, 0.0));
            forearm.push(Vec3::new(0.02 * c, 0.02 * s, -0.05));
            forearm.push(Vec3::new(0.02 * c, 0.02 * s, 0.0));
        }
        let mut hand = Vec::new();
        for i in 0..12 {
            let a = 2.0 * std::f64::consts::PI * i as f64 / 12.0;
            let (s, c) = a.sin_cos();
            hand.push(Vec3::new(0.022 * c, 0.018 * s, 0.01));
            hand.push(Vec3::new(0.025 * c, 0.015 * s, 0.05));
        }
        // Protruding thumb tip
        hand.push(Vec3::new(0.055, 0.01, 0.04));
        let (verts, tris) = build_convex_hand_component(&forearm, &ring, &hand, 0.0005).unwrap();
        assert!(verts.iter().all(|v| v.z > 0.0003));
        for p in &hand {
            if p.z >= 0.0005 {
                let pa = [p.x, p.y, p.z];
                for &[i, j, k] in &tris {
                    let s = orient3d(
                        [verts[i].x, verts[i].y, verts[i].z],
                        [verts[j].x, verts[j].y, verts[j].z],
                        [verts[k].x, verts[k].y, verts[k].z],
                        pa,
                    );
                    assert_ne!(s, Sign::Negative);
                }
            }
        }
    }
}
