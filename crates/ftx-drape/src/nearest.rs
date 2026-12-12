//! Nearest point on a triangle soup: an axis-aligned bounding-box tree searched branch-and-bound, giving
//! the closest point, that triangle's unit normal and the signed distance `(p − q)·n` the start state
//! uses to keep cloth outside the body (spec 04 §4.1).
//!
//! Ties: when the nearest feature is an edge or vertex shared by several triangles (equal distances to
//! 1e-12 relative), the triangle whose normal best aligns with `p − q` wins, so the signed distance is
//! the true distance outside a convex crease. (Blender's BVH, which the reference uses, keeps whichever
//! tied triangle its traversal meets first.)

use ftx_core::{Refusal, RefusalCode, Vec3};

use crate::distance::point_triangle_closest;

#[derive(Clone, Debug)]
struct Node {
    lo: Vec3,
    hi: Vec3,
    /// Leaf: `order[start..end]`; inner: children `left`, `right`.
    start: usize,
    end: usize,
    left: usize,
    right: usize,
}

/// A static triangle soup with an AABB tree for nearest-point queries.
#[derive(Clone, Debug)]
pub struct NearestTree {
    vertices: Vec<Vec3>,
    triangles: Vec<[usize; 3]>,
    /// Connected-component representative ID per triangle (shared-vertex union-find).
    component: Vec<u32>,
    /// True iff `triangles` contains two or more vertex-disconnected shell components
    /// (e.g., a trimmed wrist/ankle cap opposite a separate convex hand/foot hull).
    has_multiple_components: bool,
    order: Vec<usize>,
    nodes: Vec<Node>,
}

/// The nearest point of the soup to a query point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    /// Closest point on the surface.
    pub point: Vec3,
    /// Unit normal of the triangle it lies on.
    pub normal: Vec3,
    /// That triangle's index.
    pub triangle: usize,
    /// Distance to the query point.
    pub distance: f64,
}

const LEAF: usize = 4;

fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold(
        (
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        ),
        |(lo, hi), p| {
            (
                Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z)),
                Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z)),
            )
        },
    )
}

fn box_distance2(p: Vec3, lo: Vec3, hi: Vec3) -> f64 {
    let d = |v: f64, a: f64, b: f64| {
        if v < a {
            a - v
        } else if v > b {
            v - b
        } else {
            0.0
        }
    };
    let (dx, dy, dz) = (d(p.x, lo.x, hi.x), d(p.y, lo.y, hi.y), d(p.z, lo.z, hi.z));
    dx * dx + dy * dy + dz * dz
}

/// Shared face selection for the collision tree and the displayed-skin index.
/// At a common edge the closest point alone does not determine the outward normal.
pub(crate) struct NearestSearch {
    distance2: f64,
    signed: f64,
    point: Vec3,
    normal: Vec3,
    triangle: usize,
}

impl NearestSearch {
    const TIE: f64 = 1e-12;

    pub(crate) fn new() -> Self {
        Self {
            distance2: f64::INFINITY,
            signed: f64::NEG_INFINITY,
            point: Vec3::ZERO,
            normal: Vec3::ZERO,
            triangle: 0,
        }
    }

    pub(crate) fn consider(&mut self, p: Vec3, t: usize, [a, b, c]: [Vec3; 3]) {
        let (w, _) = point_triangle_closest(p, a, b, c);
        let q = a * w[0] + b * w[1] + c * w[2];
        let d2 = (p - q).norm2();
        if d2 > self.distance2 * (1.0 + Self::TIE) {
            return;
        }
        let normal = (b - a).cross(c - a).normalized();
        let sd = (p - q).dot(normal);
        if d2 < self.distance2 * (1.0 - Self::TIE) || sd > self.signed {
            self.distance2 = d2.min(self.distance2);
            self.signed = sd;
            self.point = q;
            self.normal = normal;
            self.triangle = t;
        }
    }

    pub(crate) fn finish(self, p: Vec3) -> Nearest {
        Nearest {
            point: self.point,
            normal: self.normal,
            triangle: self.triangle,
            distance: if self.distance2.is_infinite() {
                f64::INFINITY
            } else {
                (p - self.point).norm()
            },
        }
    }
}

impl NearestTree {
    /// Builds the tree (median splits on the longest axis of the triangle centroids).
    ///
    /// # Errors
    /// [`RefusalCode::DegenerateGeometry`] for no triangles or an index out of range;
    /// [`RefusalCode::NonFinite`] for a non-finite vertex.
    pub fn new(vertices: Vec<Vec3>, triangles: Vec<[usize; 3]>) -> Result<Self, Refusal> {
        if triangles.is_empty() || triangles.iter().flatten().any(|&i| i >= vertices.len()) {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "the surface is empty or indexes a missing vertex",
            ));
        }
        if vertices.iter().any(|v| !v.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "the surface has a non-finite vertex",
            ));
        }
        let centroid: Vec<Vec3> = triangles
            .iter()
            .map(|t| (vertices[t[0]] + vertices[t[1]] + vertices[t[2]]) / 3.0)
            .collect();
        let (component, has_multiple_components) = triangle_components(vertices.len(), &triangles);
        let mut tree = Self {
            order: (0..triangles.len()).collect(),
            vertices,
            triangles,
            component,
            has_multiple_components,
            nodes: Vec::new(),
        };
        tree.build(0, tree.triangles.len(), &centroid);
        Ok(tree)
    }

    /// The same immutable outward-oriented surface used by nearest-point start projections.
    pub(crate) fn surface(&self) -> (&[Vec3], &[[usize; 3]]) {
        (&self.vertices, &self.triangles)
    }

    fn build(&mut self, start: usize, end: usize, centroid: &[Vec3]) -> usize {
        let (lo, hi) = bounds(
            self.order[start..end]
                .iter()
                .flat_map(|&t| self.triangles[t].map(|v| self.vertices[v])),
        );
        let id = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            start,
            end,
            left: 0,
            right: 0,
        });
        if end - start > LEAF {
            let (clo, chi) = bounds(self.order[start..end].iter().map(|&t| centroid[t]));
            let ext = chi - clo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z {
                0
            } else if ext.y >= ext.z {
                1
            } else {
                2
            };
            let key = |t: usize| {
                let c = centroid[t];
                [c.x, c.y, c.z][axis]
            };
            self.order[start..end].sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
            let mid = start + (end - start) / 2;
            let left = self.build(start, mid, centroid);
            let right = self.build(mid, end, centroid);
            self.nodes[id].left = left;
            self.nodes[id].right = right;
        }
        id
    }

    /// The nearest point of the surface to `p`.
    #[must_use]
    pub fn nearest(&self, p: Vec3) -> Nearest {
        let mut best = NearestSearch::new();
        let mut stack = vec![0usize];
        while let Some(id) = stack.pop() {
            let n = &self.nodes[id];
            if box_distance2(p, n.lo, n.hi) > best.distance2 * (1.0 + NearestSearch::TIE) {
                continue;
            }
            if n.end - n.start <= LEAF {
                for &t in &self.order[n.start..n.end] {
                    best.consider(p, t, self.triangles[t].map(|v| self.vertices[v]));
                }
                continue;
            }
            let (l, r) = (n.left, n.right);
            let (dl, dr) = (
                box_distance2(p, self.nodes[l].lo, self.nodes[l].hi),
                box_distance2(p, self.nodes[r].lo, self.nodes[r].hi),
            );
            // Push the farther child first so the nearer is searched first.
            if dl <= dr {
                stack.push(r);
                stack.push(l);
            } else {
                stack.push(l);
                stack.push(r);
            }
        }
        best.finish(p)
    }

    /// Signed distance `(p − q)·n` to the nearest triangle (positive outside an outward-wound surface).
    #[must_use]
    pub fn signed_distance(&self, p: Vec3) -> f64 {
        let n = self.nearest(p);
        (p - n.point).dot(n.normal)
    }

    /// Moves every point closer than `clearance` (signed) back out to `q + n·clearance`, in order.
    /// When the surface has multiple disconnected shell components and that direct offset lands
    /// inside a *different* component (such as across the 0.35 mm slit between a trimmed
    /// wrist/ankle cap and a separate convex hand/foot hull), escapes laterally out of the slit
    /// instead of teleporting the vertex into the opposing shell. Same-component anatomical
    /// creases (armpits, crotch) retain the exact direct projection.
    pub fn push_out(&self, points: &mut [Vec3], clearance: f64) {
        for p in points.iter_mut() {
            let n = self.nearest(*p);
            if (*p - n.point).dot(n.normal) >= clearance {
                continue;
            }
            let cand = n.point + n.normal * clearance;
            if !self.has_multiple_components {
                *p = cand;
                continue;
            }
            let n2 = self.nearest(cand);
            let cand_sd = (cand - n2.point).dot(n2.normal);
            if cand_sd >= 0.0 || self.component[n.triangle] == self.component[n2.triangle] {
                *p = cand;
                continue;
            }
            let mut dirs = [Vec3::ZERO; 4];
            let n_dirs;
            if n.normal.dot(n2.normal) < -0.5 {
                let slit_n = (n.normal - n2.normal).normalized();
                let rel = *p - n.point;
                let lat = rel - slit_n * rel.dot(slit_n);
                let dir = if lat.norm() > 1e-9 {
                    lat.normalized()
                } else {
                    let [a, b, c] = self.triangles[n.triangle].map(|v| self.vertices[v]);
                    let radial = (a + b + c) * (1.0 / 3.0) - n.point;
                    let r_lat = radial - slit_n * radial.dot(slit_n);
                    if r_lat.norm() > 1e-9 {
                        r_lat.normalized()
                    } else {
                        let ref_ax = if slit_n.x.abs() < 0.9 {
                            Vec3::new(1.0, 0.0, 0.0)
                        } else {
                            Vec3::new(0.0, 1.0, 0.0)
                        };
                        slit_n.cross(ref_ax).normalized()
                    }
                };
                let ortho = slit_n.cross(dir).normalized();
                dirs = [dir, -dir, ortho, -ortho];
                n_dirs = 4;
            } else {
                let sum = n.normal + n2.normal;
                let dir = if sum.norm() > 1e-9 {
                    sum.normalized()
                } else {
                    n.normal
                };
                dirs[0] = dir;
                dirs[1] = -dir;
                n_dirs = 2;
            }
            // Pick the shortest displacement reaching `clearance` (breaking ties by larger signed
            // distance); if no ray reaches `clearance`, keep the highest signed distance found.
            let mut best = cand;
            let mut best_sd = cand_sd;
            let mut best_clear_step = u32::MAX;
            for step_dir in &dirs[..n_dirs] {
                for step in 1u32..=8 {
                    if step > best_clear_step {
                        break;
                    }
                    let trial = *p + *step_dir * (clearance * 0.5 * f64::from(step));
                    let sd = self.signed_distance(trial);
                    if sd >= clearance {
                        if step < best_clear_step || (step == best_clear_step && sd > best_sd) {
                            best = trial;
                            best_sd = sd;
                            best_clear_step = step;
                        }
                        break;
                    } else if best_clear_step == u32::MAX && sd > best_sd {
                        best = trial;
                        best_sd = sd;
                    }
                }
            }
            *p = best;
        }
    }
}

/// Computes a deterministic connected-component ID per triangle using shared-vertex union-find.
fn triangle_components(n_verts: usize, triangles: &[[usize; 3]]) -> (Vec<u32>, bool) {
    let mut parent: Vec<usize> = (0..n_verts).collect();
    let find = |parent: &mut [usize], mut x: usize| -> usize {
        while parent[x] != x {
            let p = parent[x];
            parent[x] = parent[p];
            x = p;
        }
        x
    };
    let union = |parent: &mut [usize], a: usize, b: usize| {
        let ra = find(parent, a);
        let rb = find(parent, b);
        if ra != rb {
            if ra < rb {
                parent[rb] = ra;
            } else {
                parent[ra] = rb;
            }
        }
    };
    for &[a, b, c] in triangles {
        union(&mut parent, a, b);
        union(&mut parent, b, c);
    }
    let mut comp = Vec::with_capacity(triangles.len());
    let mut first: Option<u32> = None;
    let mut multi = false;
    for &[a, _, _] in triangles {
        let r = find(&mut parent, a) as u32;
        match first {
            None => first = Some(r),
            Some(f) if f != r => multi = true,
            _ => {}
        }
        comp.push(r);
    }
    (comp, multi)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against brute force on a closed box surface: same distance for scattered points, signed
    /// distance positive outside and negative inside.
    #[test]
    fn nearest_matches_brute_force() {
        let v: Vec<Vec3> = (0..8)
            .map(|i| {
                Vec3::new(
                    f64::from(i & 1) * 0.3,
                    f64::from((i >> 1) & 1) * 0.2,
                    f64::from((i >> 2) & 1) * 0.5,
                )
            })
            .collect();
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let tris: Vec<[usize; 3]> = quads
            .iter()
            .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
            .collect();
        let tree = NearestTree::new(v.clone(), tris.clone()).unwrap();
        let mut seed = 12_345u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..500 {
            let p = Vec3::new(rnd() - 0.3, rnd() * 0.8 - 0.3, rnd() * 1.1 - 0.3);
            let brute = tris
                .iter()
                .map(|t| {
                    let (w, _) = point_triangle_closest(p, v[t[0]], v[t[1]], v[t[2]]);
                    (p - (v[t[0]] * w[0] + v[t[1]] * w[1] + v[t[2]] * w[2])).norm()
                })
                .fold(f64::INFINITY, f64::min);
            let n = tree.nearest(p);
            assert!((n.distance - brute).abs() < 1e-15, "{p:?}");
        }
        assert!(tree.signed_distance(Vec3::new(0.15, 0.1, 0.6)) > 0.0);
        assert!(tree.signed_distance(Vec3::new(0.15, 0.1, 0.25)) < 0.0);
    }

    #[test]
    fn push_out_escapes_opposing_cap_slit_radially_without_entering_body() {
        // Two closed boxes separated by a 0.35 mm slit along z (modelling a trimmed wrist cap
        // opposite a convex hand hull proximal cap). A point just outside the rim of the slit
        // previously got teleported 4.45 mm straight inside the opposing box.
        let mut verts = Vec::new();
        let mut tris = Vec::new();
        let add_box = |verts: &mut Vec<Vec3>, tris: &mut Vec<[usize; 3]>, z0: f64, z1: f64| {
            let base = verts.len();
            let r = 0.025;
            for &(x, y, z) in &[
                (-r, -r, z0),
                (r, -r, z0),
                (r, r, z0),
                (-r, r, z0),
                (-r, -r, z1),
                (r, -r, z1),
                (r, r, z1),
                (-r, r, z1),
            ] {
                verts.push(Vec3::new(x, y, z));
            }
            for q in [
                [0, 3, 2, 1],
                [4, 5, 6, 7],
                [0, 1, 5, 4],
                [1, 2, 6, 5],
                [2, 3, 7, 6],
                [3, 0, 4, 7],
            ] {
                tris.push([base + q[0], base + q[1], base + q[2]]);
                tris.push([base + q[0], base + q[2], base + q[3]]);
            }
        };
        add_box(&mut verts, &mut tris, -0.05, 0.0);
        add_box(&mut verts, &mut tris, 0.00035, 0.05);
        let tree = NearestTree::new(verts, tris).unwrap();

        // Point sitting 0.1 mm past the wrist cap rim, right in front of the 0.35 mm slit.
        let mut pts = vec![
            Vec3::new(0.024, 0.0, 0.00015),
            Vec3::new(0.026, 0.0, 0.00015),
        ];
        tree.push_out(&mut pts, 0.0048);
        for p in &pts {
            let sd = tree.signed_distance(*p);
            assert!(
                sd >= 0.0047,
                "vertex {p:?} must escape outside both boxes with >= 4.7 mm clearance, got sd={sd}"
            );
        }
    }

    #[test]
    fn push_out_keeps_direct_projection_in_single_component_concave_crease() {
        // Two connected planes meeting at a sharp concave V-crease (one connected shell, modelling
        // an armpit or crotch fold narrower than `clearance`), where `cand = q + n * clearance`
        // crosses the opposite wall of the same shell. Same-component creases must retain the
        // exact direct `q + n * clearance` projection rather than jumping laterally out of the fold.
        let verts = vec![
            Vec3::new(0.0, -0.05, 0.0),     // 0: hinge bottom
            Vec3::new(0.0, 0.05, 0.0),      // 1: hinge top
            Vec3::new(0.001, -0.05, 0.05),  // 2: right wall bottom
            Vec3::new(0.001, 0.05, 0.05),   // 3: right wall top
            Vec3::new(-0.001, -0.05, 0.05), // 4: left wall bottom
            Vec3::new(-0.001, 0.05, 0.05),  // 5: left wall top
        ];
        // Outward normals point into the V-groove (right wall toward -x, left wall toward +x).
        let tris = vec![[0, 1, 3], [0, 3, 2], [0, 4, 5], [0, 5, 1]];
        let tree = NearestTree::new(verts, tris).unwrap();
        assert!(!tree.has_multiple_components);

        let p0 = Vec3::new(0.0002, 0.0, 0.02);
        let n = tree.nearest(p0);
        let expected = n.point + n.normal * 0.008;
        let mut pts = vec![p0];
        tree.push_out(&mut pts, 0.008);
        assert_eq!(pts[0], expected);
    }
}
