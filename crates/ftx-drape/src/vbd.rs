//! Multilevel coarse-subspace Vertex Block Descent (VBD) infrastructure and deterministic
//! `3×3` symmetric SPD linear algebra for FrankenTextiles cloth solves.
//!
//! Provides two closely related building blocks for stiff cloth (`tri_ke = 10,000 N/m`):
//! 1. **Exact `3×3` SPD diagonal block inversion and inverse square root** ([`sym3_solve_spd`],
//!    [`sym3_inv_sqrt_spd`]), used both by colored VBD vertex-block sweeps and by optional
//!    Jacobi diagonal-Hessian whitening (`D^{-1/2} g -> NeDO -> D^{-1/2} dx`).
//! 2. **Smoothed-aggregation multilevel coarse subspace** ([`VbdStructure`],
//!    [`dense_cholesky_solve`]), generalizing a 3-DOF rigid-translation coarse correction into
//!    `k = 1..=32` spatially contiguous smoothed clusters solved via exact dense `3k × 3k`
//!    Cholesky factorization with zero sparse matrix allocation or fill-in.
//!
//! # Determinism & No-Claim Boundaries
//! - Pure IEEE-754 `+`, `-`, `*`, `/`, `.sqrt()`, and [`ftx_core::det::hypot`] only — zero
//!   platform `libm` calls, zero hash-map iteration, bit-identical across native and `wasm32`.
//! - Physics accuracy is certified only when polished to `Solver::tol` (or explicitly reported
//!   with exact residual under `NedoPolish::FixedIterations`). Never a garment fit claim.

use ftx_core::{Vec3, det};

use crate::cloth::ClothModel;

/// Maximum number of smoothed coarse clusters supporting any single vertex (`O(1)` per vertex).
pub const MAX_COARSE_SUPPORT: usize = 4;

/// Maximum allowed number of coarse subspace blocks (`3 * 32 = 96` coarse DOFs -> 36 KiB dense).
pub const MAX_COARSE_BLOCKS: usize = 32;

/// Small sparse support of one vertex in the smoothed-aggregation coarse basis `P`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CoarseSupport {
    /// Number of active entries in `entries[..count]` (`0..=4`).
    pub count: usize,
    /// Sorted `(cluster_index, weight)` pairs whose weights sum to `1.0` on free vertices.
    pub entries: [(u8, f64); MAX_COARSE_SUPPORT],
}

impl CoarseSupport {
    /// Active `(cluster_index, weight)` pairs for this vertex.
    #[inline]
    #[must_use]
    pub fn slice(&self) -> &[(u8, f64)] {
        &self.entries[..self.count]
    }
}

/// Cached deterministic topology, vertex coloring, incident-element maps, and smoothed-aggregation
/// coarse subspace for [`crate::NewtonStrategy::SubspaceVbd`].
#[derive(Clone, Debug)]
pub struct VbdStructure {
    /// Vertex count of the underlying [`ClothModel`].
    pub num_verts: usize,
    /// Graph-colored vertex buckets; vertices in the same bucket share no membrane, hinge, panel,
    /// or elastic element, and appear in strictly ascending vertex index order.
    pub colors: Vec<Vec<usize>>,
    /// Per-vertex incident membrane triangles `(elem_idx, local_slot 0..3)`.
    pub vert_membranes: Vec<Vec<(usize, u8)>>,
    /// Per-vertex incident scalar hinges `(hinge_idx, local_slot 0..4)`.
    pub vert_hinges: Vec<Vec<(usize, u8)>>,
    /// Per-vertex incident panel bending patches `(patch_idx, local_slot)`.
    pub vert_panels: Vec<Vec<(usize, u8)>>,
    /// Per-vertex incident elastic segments `(elastic_idx, local_slot 0..2)`.
    pub vert_elastics: Vec<Vec<(usize, u8)>>,
    /// Actual number of coarse subspace clusters `k` (`0..=MAX_COARSE_BLOCKS`).
    pub coarse_count: usize,
    /// Smoothed-aggregation coarse basis weights per vertex (`len == num_verts`).
    pub coarse_weights: Vec<CoarseSupport>,
}

impl VbdStructure {
    /// Builds deterministic graph coloring, vertex-element incidence lists, and a
    /// smoothed-aggregation coarse subspace with up to `requested_blocks` clusters.
    #[must_use]
    pub fn build(model: &ClothModel, free: &[Option<usize>], requested_blocks: usize) -> Self {
        let n = model.rest.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut vert_membranes: Vec<Vec<(usize, u8)>> = vec![Vec::new(); n];
        let mut vert_hinges: Vec<Vec<(usize, u8)>> = vec![Vec::new(); n];
        let mut vert_panels: Vec<Vec<(usize, u8)>> = vec![Vec::new(); n];
        let mut vert_elastics: Vec<Vec<(usize, u8)>> = vec![Vec::new(); n];

        let mut add_clique = |vs: &[usize]| {
            for (ia, &a) in vs.iter().enumerate() {
                for &b in &vs[ia + 1..] {
                    if a != b {
                        adj[a].push(b);
                        adj[b].push(a);
                    }
                }
            }
        };

        for (i, e) in model.membranes.iter().enumerate() {
            add_clique(&e.v);
            for (slot, &v) in e.v.iter().enumerate() {
                vert_membranes[v].push((i, slot as u8));
            }
        }
        for (i, h) in model.hinges.iter().enumerate() {
            add_clique(&h.v);
            for (slot, &v) in h.v.iter().enumerate() {
                vert_hinges[v].push((i, slot as u8));
            }
        }
        for (i, p) in model.panel_bending_patches().iter().enumerate() {
            add_clique(&p.v);
            for (slot, &v) in p.v.iter().enumerate() {
                vert_panels[v].push((i, slot as u8));
            }
        }
        for (i, e) in model.elastics.iter().enumerate() {
            add_clique(&e.v);
            for (slot, &v) in e.v.iter().enumerate() {
                vert_elastics[v].push((i, slot as u8));
            }
        }

        for nbrs in &mut adj {
            nbrs.sort_unstable();
            nbrs.dedup();
        }

        // Deterministic greedy coloring in ascending vertex index order.
        let mut color_of = vec![usize::MAX; n];
        let mut max_color = 0usize;
        let mut used = Vec::new();
        for v in 0..n {
            // Skip completely fixed vertices from VBD sweeps.
            if (0..3).all(|k| free[3 * v + k].is_none()) {
                continue;
            }
            used.clear();
            for &u in &adj[v] {
                let c = color_of[u];
                if c != usize::MAX {
                    used.push(c);
                }
            }
            used.sort_unstable();
            used.dedup();
            let mut chosen = 0usize;
            for &c in &used {
                if c == chosen {
                    chosen += 1;
                } else {
                    break;
                }
            }
            color_of[v] = chosen;
            max_color = max_color.max(chosen + 1);
        }

        let mut colors = vec![Vec::new(); max_color];
        for (v, &c) in color_of.iter().enumerate() {
            if c != usize::MAX {
                colors[c].push(v);
            }
        }

        // Build deterministic smoothed-aggregation coarse subspace over vertices with >=1 free DOF.
        let free_verts: Vec<usize> = (0..n)
            .filter(|&v| (0..3).any(|k| free[3 * v + k].is_some()))
            .collect();
        let (coarse_count, coarse_weights) = if free_verts.is_empty() {
            (0, vec![CoarseSupport::default(); n])
        } else {
            let target_k = requested_blocks
                .clamp(1, MAX_COARSE_BLOCKS)
                .min(free_verts.len());
            build_smoothed_coarse_basis(model, &adj, &free_verts, target_k)
        };

        Self {
            num_verts: n,
            colors,
            vert_membranes,
            vert_hinges,
            vert_panels,
            vert_elastics,
            coarse_count,
            coarse_weights,
        }
    }

    /// Accumulates an element's local gradient `grad` (`3 * vs.len()`) and symmetric local Hessian
    /// `hess` (`(3 * vs.len())^2`) into the dense `3 * coarse_count` coarse gradient `g_c` and
    /// `3 * coarse_count × 3 * coarse_count` coarse Hessian `h_c`.
    pub fn accumulate_coarse_element(
        &self,
        vs: &[usize],
        grad: &[f64],
        hess: &[f64],
        free: &[Option<usize>],
        g_c: &mut [f64],
        h_c: &mut [f64],
    ) {
        let m = 3 * self.coarse_count;
        let ld = 3 * vs.len();
        if m == 0 || ld == 0 {
            return;
        }
        for (ia, &va) in vs.iter().enumerate() {
            let sup_a = self.coarse_weights[va].slice();
            if sup_a.is_empty() {
                continue;
            }
            let mask_a = [
                free[3 * va].is_some(),
                free[3 * va + 1].is_some(),
                free[3 * va + 2].is_some(),
            ];
            for &(ca, wa) in sup_a {
                let row0 = 3 * (ca as usize);
                for k in 0..3 {
                    if mask_a[k] {
                        g_c[row0 + k] += wa * grad[3 * ia + k];
                    }
                }
            }
            for (ib, &vb) in vs.iter().enumerate() {
                let sup_b = self.coarse_weights[vb].slice();
                if sup_b.is_empty() {
                    continue;
                }
                let mask_b = [
                    free[3 * vb].is_some(),
                    free[3 * vb + 1].is_some(),
                    free[3 * vb + 2].is_some(),
                ];
                for &(ca, wa) in sup_a {
                    let row0 = 3 * (ca as usize);
                    for &(cb, wb) in sup_b {
                        let col0 = 3 * (cb as usize);
                        let w_ab = wa * wb;
                        for (r, &is_free_r) in mask_a.iter().enumerate() {
                            if !is_free_r {
                                continue;
                            }
                            let hr = (3 * ia + r) * ld + 3 * ib;
                            let dst_row = (row0 + r) * m + col0;
                            for (c, &is_free_c) in mask_b.iter().enumerate() {
                                if is_free_c {
                                    h_c[dst_row + c] += w_ab * hess[hr + c];
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Accumulates a nodal gradient `g_v` and `3×3` symmetric diagonal block `h_v` at vertex `v`
    /// into `(g_c, h_c)` (used for inertia and nodal terms).
    pub fn accumulate_coarse_nodal(
        &self,
        v: usize,
        g_v: [f64; 3],
        h_v: [[f64; 3]; 3],
        free: &[Option<usize>],
        g_c: &mut [f64],
        h_c: &mut [f64],
    ) {
        let m = 3 * self.coarse_count;
        if m == 0 {
            return;
        }
        let sup = self.coarse_weights[v].slice();
        if sup.is_empty() {
            return;
        }
        let mask = [
            free[3 * v].is_some(),
            free[3 * v + 1].is_some(),
            free[3 * v + 2].is_some(),
        ];
        for &(ca, wa) in sup {
            let row0 = 3 * (ca as usize);
            for k in 0..3 {
                if mask[k] {
                    g_c[row0 + k] += wa * g_v[k];
                }
            }
            for &(cb, wb) in sup {
                let col0 = 3 * (cb as usize);
                let w_ab = wa * wb;
                for r in 0..3 {
                    if !mask[r] {
                        continue;
                    }
                    let dst_row = (row0 + r) * m + col0;
                    for c in 0..3 {
                        if mask[c] {
                            h_c[dst_row + c] += w_ab * h_v[r][c];
                        }
                    }
                }
            }
        }
    }

    /// Accumulates a rank-1 contact Hessian term `scale * (P^T d) (P^T d)^T` and gradient
    /// `grad_scale * (P^T d)` from up to 4 cloth stencil slots directly into `(g_c, h_c)`.
    #[allow(clippy::too_many_arguments)]
    pub fn accumulate_coarse_rank1(
        &self,
        cloth_verts: [Option<usize>; 4],
        d: &[f64; 12],
        grad_scale: f64,
        hess_scale: f64,
        free: &[Option<usize>],
        g_c: &mut [f64],
        h_c: &mut [f64],
    ) {
        let m = 3 * self.coarse_count;
        if m == 0 {
            return;
        }
        // Collect at most 4 * 4 = 16 touched coarse clusters in a tiny stack array.
        let mut touched_clusters = [0u8; 16];
        let mut touched_vecs = [[0.0_f64; 3]; 16];
        let mut nt = 0usize;

        for (slot, maybe_v) in cloth_verts.iter().enumerate() {
            let Some(v) = *maybe_v else {
                continue;
            };
            let sup = self.coarse_weights[v].slice();
            if sup.is_empty() {
                continue;
            }
            let dv = [
                if free[3 * v].is_some() {
                    d[3 * slot]
                } else {
                    0.0
                },
                if free[3 * v + 1].is_some() {
                    d[3 * slot + 1]
                } else {
                    0.0
                },
                if free[3 * v + 2].is_some() {
                    d[3 * slot + 2]
                } else {
                    0.0
                },
            ];
            for &(cid, w) in sup {
                let found = touched_clusters[..nt].iter().position(|&c| c == cid);
                let idx = if let Some(existing) = found {
                    existing
                } else {
                    let i = nt;
                    touched_clusters[i] = cid;
                    touched_vecs[i] = [0.0; 3];
                    nt += 1;
                    i
                };
                touched_vecs[idx][0] += w * dv[0];
                touched_vecs[idx][1] += w * dv[1];
                touched_vecs[idx][2] += w * dv[2];
            }
        }

        if nt == 0 {
            return;
        }
        if grad_scale != 0.0 {
            for idx in 0..nt {
                let row0 = 3 * (touched_clusters[idx] as usize);
                for k in 0..3 {
                    g_c[row0 + k] += grad_scale * touched_vecs[idx][k];
                }
            }
        }
        if hess_scale > 0.0 {
            for ia in 0..nt {
                let row0 = 3 * (touched_clusters[ia] as usize);
                let va = touched_vecs[ia];
                for ib in 0..nt {
                    let col0 = 3 * (touched_clusters[ib] as usize);
                    let vb = touched_vecs[ib];
                    for (r, &va_r) in va.iter().enumerate() {
                        let s = hess_scale * va_r;
                        let dst_row = (row0 + r) * m + col0;
                        for (c, &vb_c) in vb.iter().enumerate() {
                            h_c[dst_row + c] += s * vb_c;
                        }
                    }
                }
            }
        }
    }

    /// Prolongates a coarse displacement vector `q` (`len == 3 * coarse_count`) to full nodal
    /// world displacements `dx = P q`, strictly zeroing fixed DOFs.
    #[must_use]
    pub fn prolongate(&self, q: &[f64], free: &[Option<usize>]) -> Vec<Vec3> {
        let mut dx = vec![Vec3::ZERO; self.num_verts];
        for (v, dst) in dx.iter_mut().enumerate() {
            let sup = self.coarse_weights[v].slice();
            if sup.is_empty() {
                continue;
            }
            let mut acc = [0.0_f64; 3];
            for &(cid, w) in sup {
                let base = 3 * (cid as usize);
                acc[0] += w * q[base];
                acc[1] += w * q[base + 1];
                acc[2] += w * q[base + 2];
            }
            *dst = Vec3::new(
                if free[3 * v].is_some() { acc[0] } else { 0.0 },
                if free[3 * v + 1].is_some() {
                    acc[1]
                } else {
                    0.0
                },
                if free[3 * v + 2].is_some() {
                    acc[2]
                } else {
                    0.0
                },
            );
        }
        dx
    }
}

/// Deterministic recursive longest-axis bisection on 2D rest coordinates + 2-pass smoothed
/// aggregation over the 1-ring element graph, keeping up to `MAX_COARSE_SUPPORT = 4` largest
/// cluster weights per free vertex normalized to exact partition of unity.
fn build_smoothed_coarse_basis(
    model: &ClothModel,
    adj: &[Vec<usize>],
    free_verts: &[usize],
    target_k: usize,
) -> (usize, Vec<CoarseSupport>) {
    let n = model.rest.len();
    let mut is_free = vec![false; n];
    for &v in free_verts {
        is_free[v] = true;
    }

    // Partition free_verts into up to `target_k` spatially contiguous buckets.
    let mut buckets: Vec<Vec<usize>> = vec![free_verts.to_vec()];
    while buckets.len() < target_k {
        // Choose the largest bucket with >= 2 vertices (tie-break: earliest index).
        let Some((split_idx, _)) = buckets
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() >= 2)
            .max_by(|(ia, a), (ib, b)| a.len().cmp(&b.len()).then_with(|| ib.cmp(ia)))
        else {
            break;
        };
        let mut b = buckets.swap_remove(split_idx);
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
        for &v in &b {
            let p = model.rest[v];
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
        let split_x = (max_x - min_x) >= (max_y - min_y);
        b.sort_by(|&va, &vb| {
            let ca = if split_x {
                model.rest[va].x
            } else {
                model.rest[va].y
            };
            let cb = if split_x {
                model.rest[vb].x
            } else {
                model.rest[vb].y
            };
            ca.total_cmp(&cb).then_with(|| va.cmp(&vb))
        });
        let mid = b.len() / 2;
        let right = b.split_off(mid);
        buckets.push(b);
        buckets.push(right);
    }

    // Canonical bucket order by minimum vertex index so cluster IDs are 100% deterministic.
    for b in &mut buckets {
        b.sort_unstable();
    }
    buckets.sort_by_key(|b| b[0]);
    let k = buckets.len();

    let mut supports = vec![CoarseSupport::default(); n];
    for (cid, bucket) in buckets.iter().enumerate() {
        for &v in bucket {
            supports[v] = CoarseSupport {
                count: 1,
                entries: [(cid as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
            };
        }
    }

    if k <= 1 {
        return (k, supports);
    }

    // Two passes of damped 1-ring graph averaging (`0.5 * self + 0.5 * mean(free_neighbors)`)
    // spread transitions smoothly over 2–3 rings while preserving exact constant rigid modes.
    let mut next = vec![CoarseSupport::default(); n];
    let mut acc = vec![0.0_f64; k];
    for _pass in 0..2 {
        for &v in free_verts {
            acc.fill(0.0);
            for &(cid, w) in supports[v].slice() {
                acc[cid as usize] += 0.5 * w;
            }
            let mut free_nbr_count = 0usize;
            for &u in &adj[v] {
                if is_free[u] {
                    free_nbr_count += 1;
                }
            }
            if free_nbr_count > 0 {
                let scale = 0.5 / (free_nbr_count as f64);
                for &u in &adj[v] {
                    if is_free[u] {
                        for &(cid, w) in supports[u].slice() {
                            acc[cid as usize] += scale * w;
                        }
                    }
                }
            } else {
                for &(cid, w) in supports[v].slice() {
                    acc[cid as usize] += 0.5 * w;
                }
            }

            // Retain up to MAX_COARSE_SUPPORT largest weights, sorted by cluster ID, renormalized.
            let mut pairs: Vec<(u8, f64)> = acc
                .iter()
                .enumerate()
                .filter(|(_, w)| **w > 1e-12)
                .map(|(cid, &w)| (cid as u8, w))
                .collect();
            pairs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            pairs.truncate(MAX_COARSE_SUPPORT);
            pairs.sort_by_key(|p| p.0);
            let sum: f64 = pairs.iter().map(|p| p.1).sum();
            let mut sup = CoarseSupport::default();
            if sum > 0.0 {
                sup.count = pairs.len();
                for (i, &(cid, w)) in pairs.iter().enumerate() {
                    sup.entries[i] = (cid, w / sum);
                }
            }
            next[v] = sup;
        }
        std::mem::swap(&mut supports, &mut next);
    }

    (k, supports)
}

/// Deterministic stack-only cyclic Jacobi eigendecomposition of a symmetric `3×3` matrix.
///
/// Returns `(eigenvalues, eigenvectors_columns)` where `a ≈ V diag(λ) Vᵀ` and `V` is stored
/// row-major (`V[row][col]` is row `row` of eigenvector `col`). Uses only `+`, `-`, `*`, `/`,
/// `.sqrt()`, and [`det::hypot`] for exact native/`wasm32` bit-identity.
#[must_use]
pub fn sym3_eigh(a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut m = [
        [
            a[0][0],
            0.5 * (a[0][1] + a[1][0]),
            0.5 * (a[0][2] + a[2][0]),
        ],
        [
            0.5 * (a[0][1] + a[1][0]),
            a[1][1],
            0.5 * (a[1][2] + a[2][1]),
        ],
        [
            0.5 * (a[0][2] + a[2][0]),
            0.5 * (a[1][2] + a[2][1]),
            a[2][2],
        ],
    ];
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    let mut max_abs = 0.0_f64;
    for row in &m {
        for &val in row {
            if !val.is_finite() {
                return ([f64::NAN; 3], v);
            }
            max_abs = max_abs.max(val.abs());
        }
    }
    let scale_all = if max_abs > 0.0 && !(1e-150..=1e150).contains(&max_abs) {
        max_abs
    } else {
        1.0
    };
    if scale_all != 1.0 {
        for row in &mut m {
            for val in row.iter_mut() {
                *val /= scale_all;
            }
        }
    }

    for _sweep in 0..24 {
        let mut rotated = false;
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            let apq = m[p][q];
            let scale = (m[p][p].abs() + m[q][q].abs()).max(f64::MIN_POSITIVE);
            if apq.abs() <= 1e-15 * scale {
                continue;
            }
            rotated = true;
            let theta = (m[q][q] - m[p][p]) / (2.0 * apq);
            let hypot_theta = if theta.abs() > 1e150 {
                det::hypot(1.0, theta)
            } else {
                (1.0 + theta * theta).sqrt()
            };
            let t = if theta >= 0.0 {
                1.0 / (theta + hypot_theta)
            } else {
                -1.0 / (-theta + hypot_theta)
            };
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = c * t;

            let mpp = m[p][p];
            let mqq = m[q][q];
            m[p][p] = mpp - t * apq;
            m[q][q] = mqq + t * apq;
            m[p][q] = 0.0;
            m[q][p] = 0.0;
            let r = 3 - p - q;
            let mrp = m[r][p];
            let mrq = m[r][q];
            m[r][p] = c * mrp - s * mrq;
            m[p][r] = m[r][p];
            m[r][q] = s * mrp + c * mrq;
            m[q][r] = m[r][q];

            for vrow in &mut v {
                let vp = vrow[p];
                let vq = vrow[q];
                vrow[p] = c * vp - s * vq;
                vrow[q] = s * vp + c * vq;
            }
        }
        if !rotated {
            break;
        }
    }

    (
        [
            m[0][0] * scale_all,
            m[1][1] * scale_all,
            m[2][2] * scale_all,
        ],
        v,
    )
}

/// Computes the exact symmetric SPD inverse square root `D^{-1/2}` and square root `D^{+1/2}`
/// of a `3×3` diagonal Hessian block `h`, clamping eigenvalues below `floor` (`> 0`).
#[must_use]
pub fn sym3_inv_sqrt_spd(h: [[f64; 3]; 3], floor: f64) -> ([[f64; 3]; 3], [[f64; 3]; 3]) {
    let min_lam = floor.max(1e-12);
    let (evals, v) = sym3_eigh(h);
    let mut inv_sqrt = [[0.0_f64; 3]; 3];
    let mut sqrt_m = [[0.0_f64; 3]; 3];
    for k in 0..3 {
        let lam = if evals[k].is_finite() {
            evals[k].max(min_lam)
        } else {
            min_lam
        };
        let s = lam.sqrt();
        let inv_s = 1.0 / s;
        for r in 0..3 {
            for c in 0..3 {
                let vv = v[r][k] * v[c][k];
                inv_sqrt[r][c] += inv_s * vv;
                sqrt_m[r][c] += s * vv;
            }
        }
    }
    (inv_sqrt, sqrt_m)
}

/// Solves `H_spd * x = rhs` for a `3×3` symmetric Hessian block `h` with eigenvalue floor `floor`.
#[must_use]
pub fn sym3_solve_spd(h: [[f64; 3]; 3], rhs: [f64; 3], floor: f64) -> [f64; 3] {
    let min_lam = floor.max(1e-12);
    let (evals, v) = sym3_eigh(h);
    let mut out = [0.0_f64; 3];
    for k in 0..3 {
        let lam = if evals[k].is_finite() {
            evals[k].max(min_lam)
        } else {
            min_lam
        };
        let proj = (v[0][k] * rhs[0] + v[1][k] * rhs[1] + v[2][k] * rhs[2]) / lam;
        out[0] += v[0][k] * proj;
        out[1] += v[1][k] * proj;
        out[2] += v[2][k] * proj;
    }
    out
}

/// Multiplies a `3×3` matrix `a` by `v`.
#[inline]
#[must_use]
pub fn sym3_matvec(a: [[f64; 3]; 3], v: Vec3) -> Vec3 {
    Vec3::new(
        a[0][0] * v.x + a[0][1] * v.y + a[0][2] * v.z,
        a[1][0] * v.x + a[1][1] * v.y + a[1][2] * v.z,
        a[2][0] * v.x + a[2][1] * v.y + a[2][2] * v.z,
    )
}

/// Solves an `n × n` symmetric positive-semidefinite dense linear system `(A + reg I) x = rhs`
/// via deterministic lower-triangular Cholesky (`L Lᵀ`), escalating tiny diagonal regularization
/// only if a pivot is non-positive (returns `None` on non-finite inputs or breakdown).
#[must_use]
pub fn dense_cholesky_solve(a: &[f64], rhs: &[f64], n: usize) -> Option<Vec<f64>> {
    if n == 0 || a.len() != n * n || rhs.len() != n {
        return None;
    }
    let mut max_diag = 0.0_f64;
    for i in 0..n {
        let d = a[i * n + i];
        if !d.is_finite() || !rhs[i].is_finite() {
            return None;
        }
        max_diag = max_diag.max(d.abs());
    }
    let base_reg = (max_diag * 1e-10).max(1e-12);
    let mut l = vec![0.0_f64; n * n];
    let mut reg = base_reg;

    let mut factored = false;
    for _attempt in 0..10 {
        l.fill(0.0);
        let mut ok = true;
        for i in 0..n {
            for j in 0..=i {
                let mut sum = 0.5 * (a[i * n + j] + a[j * n + i]);
                if i == j {
                    sum += reg;
                }
                for k in 0..j {
                    sum -= l[i * n + k] * l[j * n + k];
                }
                if i == j {
                    if !sum.is_finite() || sum <= 1e-30 * max_diag.max(1.0) {
                        ok = false;
                        break;
                    }
                    l[i * n + j] = sum.sqrt();
                } else {
                    l[i * n + j] = sum / l[j * n + j];
                }
            }
            if !ok {
                break;
            }
        }
        if ok {
            factored = true;
            break;
        }
        reg *= 10.0;
    }
    if !factored {
        return None;
    }

    // Forward substitution: L y = rhs
    let mut y = vec![0.0_f64; n];
    for i in 0..n {
        let mut sum = rhs[i];
        for k in 0..i {
            sum -= l[i * n + k] * y[k];
        }
        y[i] = sum / l[i * n + i];
    }

    // Backward substitution: Lᵀ x = y
    let mut x = vec![0.0_f64; n];
    for i in (0..n).rev() {
        let mut sum = y[i];
        for k in (i + 1)..n {
            sum -= l[k * n + i] * x[k];
        }
        x[i] = sum / l[i * n + i];
        if !x[i].is_finite() {
            return None;
        }
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth::grid;
    use crate::elements::Membrane;
    use ftx_core::Vec2;

    #[test]
    fn sym3_inv_sqrt_and_solve_match_exact_spd_algebra() {
        let h = [
            [12_000.0, 1_500.0, -400.0],
            [1_500.0, 8_500.0, 900.0],
            [-400.0, 900.0, 450.0],
        ];
        let (inv_s, s) = sym3_inv_sqrt_spd(h, 1e-6);
        let v = Vec3::new(1.2, -0.7, 0.35);
        let roundtrip = sym3_matvec(inv_s, sym3_matvec(s, v));
        assert!((roundtrip - v).norm() < 1e-12);

        // inv_s * h * inv_s must equal I_3 (exact spectral whitening!)
        let e0 = sym3_matvec(
            inv_s,
            sym3_matvec(h, sym3_matvec(inv_s, Vec3::new(1.0, 0.0, 0.0))),
        );
        let e1 = sym3_matvec(
            inv_s,
            sym3_matvec(h, sym3_matvec(inv_s, Vec3::new(0.0, 1.0, 0.0))),
        );
        let e2 = sym3_matvec(
            inv_s,
            sym3_matvec(h, sym3_matvec(inv_s, Vec3::new(0.0, 0.0, 1.0))),
        );
        assert!((e0 - Vec3::new(1.0, 0.0, 0.0)).norm() < 1e-11);
        assert!((e1 - Vec3::new(0.0, 1.0, 0.0)).norm() < 1e-11);
        assert!((e2 - Vec3::new(0.0, 0.0, 1.0)).norm() < 1e-11);

        let rhs = [3.5, -2.1, 0.8];
        let sol = sym3_solve_spd(h, rhs, 1e-6);
        let check = sym3_matvec(h, Vec3::new(sol[0], sol[1], sol[2]));
        assert!((check - Vec3::new(rhs[0], rhs[1], rhs[2])).norm() < 1e-9);
    }

    #[test]
    fn dense_cholesky_recovers_spd_solution() {
        let n = 6;
        let mut a = vec![0.0; n * n];
        for i in 0..n {
            a[i * n + i] = 10.0 + (i as f64);
            if i + 1 < n {
                a[i * n + (i + 1)] = -2.0;
                a[(i + 1) * n + i] = -2.0;
            }
        }
        let expected = [1.0, -0.5, 2.0, -1.5, 0.25, 3.0];
        let mut rhs = vec![0.0; n];
        for i in 0..n {
            for j in 0..n {
                rhs[i] += a[i * n + j] * expected[j];
            }
        }
        let sol = dense_cholesky_solve(&a, &rhs, n).expect("cholesky solve");
        for (got, exp) in sol.iter().zip(expected) {
            assert!((got - exp).abs() < 1e-8, "got={got} exp={exp}");
        }
    }

    #[test]
    fn vbd_coloring_is_conflict_free_and_coarse_basis_forms_partition_of_unity() {
        let (rest, tris) = grid(0.25, 0.25, 8, 8, Vec2::ZERO);
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(10_000.0, 10_000.0, 0.25, 4_000.0, 1.0),
            2e-5,
            0.25,
        )
        .unwrap();
        let n = model.rest.len();
        let mut free = vec![None; 3 * n];
        let mut next = 0usize;
        for v in 9..n {
            for k in 0..3 {
                free[3 * v + k] = Some(next);
                next += 1;
            }
        }

        let vbd = VbdStructure::build(&model, &free, 16);
        assert_eq!(vbd.coarse_count, 16);

        // Verify no two vertices sharing a triangle or hinge have the same color.
        let mut color_of = vec![usize::MAX; n];
        for (c, bucket) in vbd.colors.iter().enumerate() {
            for &v in bucket {
                assert_eq!(color_of[v], usize::MAX);
                color_of[v] = c;
            }
        }
        for e in &model.membranes {
            for a in 0..3 {
                for b in (a + 1)..3 {
                    if color_of[e.v[a]] != usize::MAX && color_of[e.v[b]] != usize::MAX {
                        assert_ne!(color_of[e.v[a]], color_of[e.v[b]]);
                    }
                }
            }
        }
        for h in &model.hinges {
            for a in 0..4 {
                for b in (a + 1)..4 {
                    if color_of[h.v[a]] != usize::MAX && color_of[h.v[b]] != usize::MAX {
                        assert_ne!(color_of[h.v[a]], color_of[h.v[b]]);
                    }
                }
            }
        }

        // Verify exact partition of unity on all free vertices and zero on pinned vertices.
        for (v, cw) in vbd.coarse_weights.iter().enumerate().take(n) {
            let sup = cw.slice();
            if v < 9 {
                assert!(
                    sup.is_empty(),
                    "pinned vertex {v} must have zero coarse support"
                );
            } else {
                let sum: f64 = sup.iter().map(|p| p.1).sum();
                assert!(
                    (sum - 1.0).abs() < 1e-12,
                    "free vertex {v} weight sum={sum}"
                );
            }
        }
    }
}
