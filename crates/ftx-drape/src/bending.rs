//! Grain-frame orthotropic quadratic panel bending. Each six-node patch reproduces quadratic
//! polynomials exactly and annihilates affine maps. Under quasi-isometry its vector Hessian is the
//! second fundamental form times the surface normal. The explicit normal-projected alternative
//! excludes tangential second derivatives, with exact current-normal derivatives. Neither model
//! supplies empirical textile parameters or a conforming shell discretization.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode, Vec2, Vec3};
use ftx_pattern::material_bending::BendingTensor;

use crate::elements::{Local, MembraneElement};

mod normal;
mod rate;
pub(crate) use normal::{KNIT_WING_ONLY_MASK, KnitWingSplits, knit_pair_is_split};
pub(crate) use rate::PanelRateState;

fn bad(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::DegenerateGeometry, message).repair(
        "refine the source panel mesh; directional bending requires a resolved quadratic patch",
    )
}

/// A fixed rest-space curvature stencil integrated over one source triangle's full area.
/// The last three vertices extend the first triangle. Solver indices may repeat after seam welding.
#[derive(Clone, Debug, PartialEq)]
pub struct BendingPatch {
    /// Six solver vertices, in the same order as the local gradient and Hessian.
    pub v: [usize; 6],
    weights: [[f64; 6]; 3],
    gram: [[f64; 6]; 6],
    area: f64,
    tensor: BendingTensor,
    tangents: [[f64; 6]; 2],
}

fn quadratic(p: Vec2) -> [f64; 3] {
    [0.5 * p.x * p.x, 0.5 * p.y * p.y, p.x * p.y]
}

// Affine interpolation at a candidate, and the quadratic residual after that interpolation.
fn residual(base: [Vec2; 3], p: Vec2) -> ([f64; 3], [f64; 3]) {
    let (a, b, r) = (base[1] - base[0], base[2] - base[0], p - base[0]);
    let det = a.cross(b);
    let (u, v) = (r.cross(b) / det, a.cross(r) / det);
    let bary = [1.0 - u - v, u, v];
    let q = quadratic(p);
    let row = std::array::from_fn(|j| {
        q[j] - (0..3).map(|i| bary[i] * quadratic(base[i])[j]).sum::<f64>()
    });
    (row, bary)
}

fn inverse(a: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    if a.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    let mut b = [[0.0; 6]; 3];
    let norm = a
        .iter()
        .map(|r| r.iter().map(|x| x.abs()).sum::<f64>())
        .fold(0.0, f64::max);
    if !norm.is_finite() || norm == 0.0 {
        return None;
    }
    for i in 0..3 {
        b[i][..3].copy_from_slice(&a[i]);
        b[i][i + 3] = 1.0;
    }
    for j in 0..3 {
        let pivot = (j..3).max_by(|&i, &k| b[i][j].abs().total_cmp(&b[k][j].abs()))?;
        b.swap(j, pivot);
        let d = b[j][j];
        if !d.is_finite() || d.abs() < 1e-12 * norm {
            return None;
        }
        for entry in &mut b[j] {
            *entry /= d;
        }
        for i in 0..3 {
            if i != j {
                let v = b[i][j];
                for k in 0..6 {
                    b[i][k] -= v * b[j][k];
                }
            }
        }
    }
    let out: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| b[i][j + 3]));
    if out.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    let inv_norm = out
        .iter()
        .map(|r| r.iter().map(|x| x.abs()).sum::<f64>())
        .fold(0.0, f64::max);
    (inv_norm.is_finite() && norm * inv_norm <= 1e6).then_some(out)
}

impl BendingPatch {
    /// The immutable tensor, preferred shape and kinematics bound to this exact stencil.
    #[must_use]
    pub fn tensor(&self) -> BendingTensor {
        self.tensor
    }

    /// Reference triangle area in square metres; plastic work/storage uses this, not deformed area.
    #[must_use]
    pub fn reference_area(&self) -> f64 {
        self.area
    }

    /// Construct in the source panel's material coordinates (metres), with +u along grain.
    /// The represented area is the first triangle's rest area, not the six-node convex hull.
    ///
    /// # Errors
    /// Non-finite, degenerate or ill-conditioned quadratic rest geometry, or coefficient overflow.
    pub fn new(v: [usize; 6], rest: [Vec2; 6], tensor: BendingTensor) -> Result<Self, Refusal> {
        if rest.iter().any(|p| !p.is_finite()) {
            return Err(bad("non-finite bending rest coordinates"));
        }
        let origin = rest[0];
        let scale = (rest[1] - origin).norm().max((rest[2] - origin).norm());
        let area = 0.5 * (rest[1] - origin).cross(rest[2] - origin).abs();
        if !scale.is_finite() || !area.is_finite() || scale <= 0.0 || area <= 0.0 {
            return Err(bad("degenerate bending triangle"));
        }
        let points = rest.map(|p| (p - origin) / scale);
        let base = [points[0], points[1], points[2]];
        let rows = std::array::from_fn(|i| residual(base, points[i + 3]).0);
        let inv = inverse(rows).ok_or_else(|| {
            bad("bending patch cannot resolve independent warp/weft/twist curvatures")
        })?;
        let mut weights = [[0.0; 6]; 3];
        for k in 0..3 {
            // Engineering curvature doubles the mixed derivative, exactly as the tensor contract.
            let factor = if k == 2 { 2.0 } else { 1.0 };
            for j in 0..3 {
                let c = inv[k][j] * factor / (scale * scale);
                weights[k][j + 3] = c;
                let bary = residual(base, points[j + 3]).1;
                for i in 1..3 {
                    weights[k][i] -= c * bary[i];
                }
            }
            weights[k][0] = -weights[k][1..].iter().sum::<f64>();
        }
        let d = tensor.matrix();
        let mut gram = [[0.0; 6]; 6];
        for i in 0..6 {
            for j in 0..=i {
                let mut value = 0.0;
                for k in 0..3 {
                    for l in 0..3 {
                        value += weights[k][i] * d[k][l] * weights[l][j];
                    }
                }
                gram[i][j] = area * value;
                gram[j][i] = gram[i][j];
            }
        }
        if weights
            .iter()
            .flatten()
            .chain(gram.iter().flatten())
            .any(|v| !v.is_finite())
        {
            return Err(bad("bending coefficient overflow"));
        }
        let tangents = if tensor.uses_normal() {
            normal::tangent_weights(base, scale, &weights)?
        } else {
            [[0.0; 6]; 2]
        };
        Ok(Self {
            v,
            weights,
            gram,
            area,
            tensor,
            tangents,
        })
    }

    /// Vector-valued [x_uu,x_vv,2x_uv], in 1/m. Absolute positions cancel before accumulation.
    #[must_use]
    pub fn curvature(&self, x: &[Vec3]) -> [Vec3; 3] {
        std::array::from_fn(|k| {
            (1..6).fold(Vec3::ZERO, |acc, i| {
                acc + (x[self.v[i]] - x[self.v[0]]) * self.weights[k][i]
            })
        })
    }

    /// Panel energy in joules, objective under rigid rotations and zero for affine flat maps.
    #[must_use]
    pub fn energy(&self, x: &[Vec3]) -> f64 {
        if self.tensor.uses_normal() {
            return self.normal_energy(x);
        }
        let c = self.curvature(x);
        let d = self.tensor.matrix();
        let mut e = 0.0;
        for i in 0..3 {
            for j in 0..3 {
                e += d[i][j] * c[i].dot(c[j]);
            }
        }
        0.5 * self.area * e
    }

    /// Exact energy/gradient/Hessian. Only the vector-Hessian model is PSD by construction;
    /// the normal-projected model includes geometric stiffness and may require Newton projection.
    #[must_use]
    pub fn local(&self, x: &[Vec3]) -> Local<18, 324> {
        if self.tensor.uses_normal() {
            return self.normal_local(x);
        }
        let c = self.curvature(x);
        let d = self.tensor.matrix();
        let moment: [Vec3; 3] =
            std::array::from_fn(|i| (0..3).fold(Vec3::ZERO, |acc, j| acc + c[j] * d[i][j]));
        let mut grad = [0.0; 18];
        let mut hess = [0.0; 324];
        for i in 0..6 {
            let g =
                (0..3).fold(Vec3::ZERO, |acc, k| acc + moment[k] * self.weights[k][i]) * self.area;
            for k in 0..3 {
                grad[3 * i + k] = g[k];
            }
            for j in 0..6 {
                for k in 0..3 {
                    hess[(3 * i + k) * 18 + 3 * j + k] = self.gram[i][j];
                }
            }
        }
        Local {
            energy: self.energy(x),
            grad,
            hess,
            psd: true,
        }
    }

    /// The actual curvature kinematics selected for this source triangle.
    #[must_use]
    pub fn model(&self) -> &'static str {
        self.tensor.model()
    }
}

fn choose(base: [usize; 3], rest: &[Vec2], candidates: &BTreeSet<usize>) -> Option<[usize; 6]> {
    let origin = rest[base[0]];
    let scale = (rest[base[1]] - origin)
        .norm()
        .max((rest[base[2]] - origin).norm());
    let points = base.map(|i| (rest[i] - origin) / scale);
    let mut orthogonal = Vec::<[f64; 3]>::new();
    let mut chosen = Vec::new();
    for _ in 0..3 {
        let mut best = None;
        let mut score = 0.0;
        for &i in candidates {
            if base.contains(&i) || chosen.contains(&i) {
                continue;
            }
            let p = (rest[i] - origin) / scale;
            let (mut row, _) = residual(points, p);
            for q in &orthogonal {
                let dot = row.iter().zip(q).map(|(a, b)| a * b).sum::<f64>();
                for k in 0..3 {
                    row[k] -= dot * q[k];
                }
            }
            let n = row.iter().map(|x| x * x).sum::<f64>().sqrt();
            // Prefer independent local information, not a distant high-magnitude quadratic.
            let s = n / (1.0 + p.norm2());
            if s > score && s.is_finite() {
                score = s;
                best = Some((i, row.map(|v| v / n)));
            }
        }
        if score < 1e-9 {
            return None;
        }
        let (i, q) = best?;
        chosen.push(i);
        orthogonal.push(q);
    }
    Some([base[0], base[1], base[2], chosen[0], chosen[1], chosen[2]])
}

/// Build patches on UNWELDED source connectivity. A seam, slit or separate layer is not a neighbor
/// merely because vertices coincide in 3D or become welded. Boundary patches extend inward.
pub(crate) fn build(
    rest: &[Vec2],
    tris: &[[usize; 3]],
    weld: &[usize],
    laws: &[Option<BendingTensor>],
) -> Result<Vec<BendingPatch>, Refusal> {
    if tris.len() != laws.len()
        || rest.len() != weld.len()
        || rest.iter().any(|p| !p.is_finite())
        || tris.iter().flatten().any(|&i| i >= rest.len())
    {
        return Err(bad("invalid source connectivity for panel bending"));
    }
    let mut edges = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let mut neighbors = vec![Vec::new(); tris.len()];
    for uses in edges.values() {
        match uses.as_slice() {
            [a, b] => {
                if laws[*a].is_some() != laws[*b].is_some() {
                    return Err(bad(
                        "one connected source panel cannot mix scalar hinges and tensor patches; split at an explicit seam",
                    ));
                }
                neighbors[*a].push(*b);
                neighbors[*b].push(*a);
            }
            [_] => {}
            _ => return Err(bad("non-manifold source panel")),
        }
    }
    let mut patches = Vec::new();
    for (i, law) in laws.iter().enumerate() {
        let Some(law) = law else {
            continue;
        };
        let mut visited = BTreeSet::from([i]);
        let mut frontier = vec![i];
        let mut candidates = BTreeSet::new();
        let mut patch = None;
        const MAX_PATCH_RINGS: usize = 6;
        for _ in 0..MAX_PATCH_RINGS {
            let mut next = Vec::new();
            for t in frontier {
                for &other in &neighbors[t] {
                    if visited.insert(other) {
                        next.push(other);
                        candidates.extend(tris[other]);
                    }
                }
            }
            if let Some(v) = choose(tris[i], rest, &candidates)
                && let Ok(p) = BendingPatch::new(v.map(|j| weld[j]), v.map(|j| rest[j]), *law)
            {
                patch = Some(p);
                break;
            }
            if next.is_empty() || candidates.len() > 96 {
                break;
            }
            frontier = next;
        }
        patches.push(patch.ok_or_else(|| bad(format!("source triangle {i} lacks a well-conditioned six-node panel bending patch within six edge rings")))?);
    }
    Ok(patches)
}

fn choose_from_chart(
    base: [usize; 3],
    chart: &BTreeMap<usize, Vec2>,
    candidates: &BTreeSet<usize>,
) -> Option<[usize; 6]> {
    let origin = *chart.get(&base[0])?;
    let p1 = *chart.get(&base[1])?;
    let p2 = *chart.get(&base[2])?;
    let scale = (p1 - origin).norm().max((p2 - origin).norm());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let points = [Vec2::ZERO, (p1 - origin) / scale, (p2 - origin) / scale];
    let mut orthogonal = Vec::<[f64; 3]>::new();
    let mut chosen = Vec::new();
    for _ in 0..3 {
        let mut best = None;
        let mut score = 0.0;
        for &i in candidates {
            if base.contains(&i) || chosen.contains(&i) {
                continue;
            }
            let Some(&ci) = chart.get(&i) else {
                continue;
            };
            let p = (ci - origin) / scale;
            let (mut row, _) = residual(points, p);
            for q in &orthogonal {
                let dot = row.iter().zip(q).map(|(a, b)| a * b).sum::<f64>();
                for k in 0..3 {
                    row[k] -= dot * q[k];
                }
            }
            let n = row.iter().map(|x| x * x).sum::<f64>().sqrt();
            let s = n / (1.0 + p.norm2());
            if s > score && s.is_finite() {
                score = s;
                best = Some((i, row.map(|v| v / n)));
            }
        }
        if score < 1e-9 {
            return None;
        }
        let (i, q) = best?;
        chosen.push(i);
        orthogonal.push(q);
    }
    Some([base[0], base[1], base[2], chosen[0], chosen[1], chosen[2]])
}

/// Hinge-unfolds `next_tri` isometrically across its shared edge with `cur_tri` into `chart`,
/// preserving all 3D edge lengths and placing the opposite vertex strictly on the opposite side of
/// the shared edge from `cur_tri`'s third vertex (`FTX-K09`).
fn unfold_triangle_across_edge(
    rest_3d: &[Vec3],
    cur_tri: [usize; 3],
    next_tri: [usize; 3],
    chart: &mut BTreeMap<usize, Vec2>,
) -> bool {
    let mut shared = Vec::with_capacity(2);
    let mut vc_cur = None;
    for &v in &cur_tri {
        if next_tri.contains(&v) {
            shared.push(v);
        } else {
            vc_cur = Some(v);
        }
    }
    let vd_next = next_tri.iter().copied().find(|v| !cur_tri.contains(v));
    let (Some(vc), Some(vd)) = (vc_cur, vd_next) else {
        return false;
    };
    if shared.len() != 2 {
        return false;
    }
    if chart.contains_key(&vd) {
        return true;
    }
    let (va, vb) = (shared[0], shared[1]);
    let (Some(&pa), Some(&pb), Some(&pc)) = (chart.get(&va), chart.get(&vb), chart.get(&vc)) else {
        return false;
    };
    let e3 = rest_3d[vb] - rest_3d[va];
    let l_ab = e3.norm();
    let e2 = pb - pa;
    let l_ab_2d = e2.norm();
    if !l_ab.is_finite() || l_ab <= 1e-15 || !l_ab_2d.is_finite() || l_ab_2d <= 1e-15 {
        return false;
    }
    let e3_hat = e3 / l_ab;
    let d3 = rest_3d[vd] - rest_3d[va];
    let s = d3.dot(e3_hat);
    let perp3 = d3 - e3_hat * s;
    let h = perp3.norm();
    if !s.is_finite() || !h.is_finite() {
        return false;
    }
    let e2_hat = e2 / l_ab_2d;
    let mut n2 = Vec2::new(-e2_hat.y, e2_hat.x);
    // Keep `vd` strictly on the opposite side of `(pa, pb)` from `pc` to prevent chart foldover.
    if (pc - pa).dot(n2) > 0.0 {
        n2 = n2 * -1.0;
    }
    let pd = pa + e2_hat * s + n2 * h;
    if !pd.is_finite() {
        return false;
    }
    chart.insert(vd, pd);
    true
}

/// Build quadratic curvature patches using per-triangle local isometric 1-ring tangent charts
/// unfolded from a curved/non-Euclidean 3D rest surface `rest_3d` (`FTX-K09`).
///
/// Respects unwelded source seams identically to [`build`]: curvature support never jumps a seam
/// or mixes scalar hinges and tensor patches inside one connected panel.
pub(crate) fn build_local_isometric(
    rest_3d: &[Vec3],
    tris: &[[usize; 3]],
    weld: &[usize],
    laws: &[Option<BendingTensor>],
    grain_dirs: Option<&[Vec3]>,
) -> Result<Vec<BendingPatch>, Refusal> {
    if tris.len() != laws.len()
        || rest_3d.len() != weld.len()
        || grain_dirs.is_some_and(|g| g.len() != tris.len())
        || rest_3d.iter().any(|p| !p.is_finite())
        || tris.iter().flatten().any(|&i| i >= rest_3d.len())
    {
        return Err(bad(
            "invalid 3D source connectivity for non-Euclidean local-isometric panel bending",
        ));
    }
    let mut edges = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let mut neighbors = vec![Vec::new(); tris.len()];
    for uses in edges.values() {
        match uses.as_slice() {
            [a, b] => {
                if laws[*a].is_some() != laws[*b].is_some() {
                    return Err(bad(
                        "one connected source panel cannot mix scalar hinges and tensor patches; split at an explicit seam",
                    ));
                }
                neighbors[*a].push(*b);
                neighbors[*b].push(*a);
            }
            [_] => {}
            _ => return Err(bad("non-manifold source panel")),
        }
    }
    let mut patches = Vec::new();
    for (i, law) in laws.iter().enumerate() {
        let Some(law) = law else {
            continue;
        };
        let base = tris[i];
        let base_2d =
            MembraneElement::tri_rest_from_3d(base.map(|v| rest_3d[v]), grain_dirs.map(|g| g[i]))?;
        let mut chart = BTreeMap::<usize, Vec2>::new();
        for k in 0..3 {
            chart.insert(base[k], base_2d[k]);
        }
        let mut visited = BTreeSet::from([i]);
        let mut frontier = vec![i];
        let mut candidates = BTreeSet::new();
        let mut patch = None;
        const MAX_PATCH_RINGS: usize = 6;
        for _ in 0..MAX_PATCH_RINGS {
            let mut next = Vec::new();
            for t in frontier {
                for &other in &neighbors[t] {
                    if visited.insert(other)
                        && unfold_triangle_across_edge(rest_3d, tris[t], tris[other], &mut chart)
                    {
                        next.push(other);
                        candidates.extend(tris[other]);
                    }
                }
            }
            if let Some(v) = choose_from_chart(base, &chart, &candidates)
                && let Ok(p) = BendingPatch::new(v.map(|j| weld[j]), v.map(|j| chart[&j]), *law)
            {
                patch = Some(p);
                break;
            }
            if next.is_empty() || candidates.len() > 96 {
                break;
            }
            frontier = next;
        }
        patches.push(patch.ok_or_else(|| {
            bad(format!(
                "non-Euclidean source triangle {i} lacks a well-conditioned local isometric six-node bending patch within six edge rings"
            ))
        })?);
    }
    Ok(patches)
}

// Unfold a neighboring intrinsic triangle without supplying an artificial 3D rest embedding.
fn unfold_intrinsic_triangle(
    current: [usize; 3],
    next: [usize; 3],
    rest: [Vec2; 3],
    chart: &mut BTreeMap<usize, Vec2>,
) -> bool {
    let shared: Vec<_> = current
        .iter()
        .copied()
        .filter(|v| next.contains(v))
        .collect();
    let Some(opposite) = next.iter().position(|v| !current.contains(v)) else {
        return false;
    };
    let Some(&previous) = current.iter().find(|v| !next.contains(v)) else {
        return false;
    };
    let [a, b] = shared.as_slice() else {
        return false;
    };
    if chart.contains_key(&next[opposite]) {
        return true;
    }
    let (Some(&pa), Some(&pb), Some(&pc)) = (chart.get(a), chart.get(b), chart.get(&previous))
    else {
        return false;
    };
    let ia = next.iter().position(|v| v == a).unwrap();
    let ib = next.iter().position(|v| v == b).unwrap();
    let edge = rest[ib] - rest[ia];
    let length = edge.norm();
    let placed = pb - pa;
    let placed_length = placed.norm();
    if !length.is_finite()
        || length <= 0.0
        || !placed_length.is_finite()
        || (placed_length - length).abs() > 1e-8 * length
    {
        return false;
    }
    let direction = edge / length;
    let delta = rest[opposite] - rest[ia];
    let along = delta.dot(direction);
    let height = direction.cross(delta).abs();
    let tangent = placed / placed_length;
    let mut normal = Vec2::new(-tangent.y, tangent.x);
    if (pc - pa).dot(normal) > 0.0 {
        normal = normal * -1.0;
    }
    let point = pa + tangent * along + normal * height;
    if !point.is_finite() || height <= 0.0 {
        return false;
    }
    chart.insert(next[opposite], point);
    true
}

/// Build local bending charts from the exact membrane rest triangles. Shared edge lengths must
/// agree; each patch unfolds a bounded neighborhood in its central triangle's material frame.
/// Intrinsic Gaussian curvature does not require a fabricated globally flat or 3D rest surface.
pub(crate) fn build_intrinsic(
    tris: &[[usize; 3]],
    rest: &[[Vec2; 3]],
    weld: &[usize],
    laws: &[Option<BendingTensor>],
) -> Result<Vec<BendingPatch>, Refusal> {
    if tris.len() != rest.len()
        || tris.len() != laws.len()
        || tris.iter().flatten().any(|&v| v >= weld.len())
        || rest.iter().flatten().any(|p| !p.is_finite())
    {
        return Err(bad("invalid intrinsic panel-bending source geometry"));
    }
    let mut edges = BTreeMap::<(usize, usize), Vec<(usize, f64)>>::new();
    for (i, t) in tris.iter().enumerate() {
        if MembraneElement::new(*t, rest[i]).is_none() {
            return Err(bad("degenerate intrinsic panel-bending rest triangle"));
        }
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let length = (rest[i][k] - rest[i][(k + 1) % 3]).norm();
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((i, length));
        }
    }
    let mut neighbors = vec![Vec::new(); tris.len()];
    for uses in edges.values() {
        match *uses.as_slice() {
            [(a, la), (b, lb)] => {
                if !la.is_finite() || !lb.is_finite() || (la - lb).abs() > 1e-8 * la.max(lb) {
                    return Err(bad(
                        "intrinsic rest triangles disagree on a shared edge length",
                    ));
                }
                if laws[a].is_some() != laws[b].is_some() {
                    return Err(bad(
                        "one connected source panel cannot mix scalar hinges and tensor patches; split at an explicit seam",
                    ));
                }
                neighbors[a].push(b);
                neighbors[b].push(a);
            }
            [_] => {}
            _ => return Err(bad("non-manifold intrinsic source panel")),
        }
    }
    let mut patches = Vec::new();
    for (i, law) in laws.iter().enumerate() {
        let Some(law) = law else { continue };
        let base = tris[i];
        let mut chart: BTreeMap<_, _> = base.into_iter().zip(rest[i]).collect();
        let mut visited = BTreeSet::from([i]);
        let mut frontier = vec![i];
        let mut candidates = BTreeSet::new();
        let mut patch = None;
        const MAX_PATCH_RINGS: usize = 6;
        for _ in 0..MAX_PATCH_RINGS {
            let mut next = Vec::new();
            for t in frontier {
                for &other in &neighbors[t] {
                    if visited.insert(other)
                        && unfold_intrinsic_triangle(tris[t], tris[other], rest[other], &mut chart)
                    {
                        next.push(other);
                        candidates.extend(tris[other]);
                    }
                }
            }
            if let Some(v) = choose_from_chart(base, &chart, &candidates)
                && let Ok(p) = BendingPatch::new(v.map(|j| weld[j]), v.map(|j| chart[&j]), *law)
            {
                patch = Some(p);
                break;
            }
            if next.is_empty() || candidates.len() > 96 {
                break;
            }
            frontier = next;
        }
        patches.push(patch.ok_or_else(|| bad(format!("intrinsic source triangle {i} lacks a well-conditioned six-node bending patch within six edge rings")))?);
    }
    Ok(patches)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest() -> [Vec2; 6] {
        [(0., 0.), (1., 0.), (0., 1.), (1., 1.), (2., 0.), (0., 2.)].map(|(x, y)| Vec2::new(x, y))
    }
    fn tensor() -> BendingTensor {
        BendingTensor::new(2.0, 5.0, 0.4, 3.0).unwrap()
    }
    fn patch() -> BendingPatch {
        BendingPatch::new([0, 1, 2, 3, 4, 5], rest(), tensor()).unwrap()
    }
    fn surface() -> Vec<Vec3> {
        rest()
            .iter()
            .map(|p| {
                Vec3::new(
                    p.x,
                    p.y,
                    0.01 * p.x * p.x + 0.02 * p.y * p.y - 0.015 * p.x * p.y,
                )
            })
            .collect()
    }
    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} != {b}");
    }

    #[test]
    fn independent_quadratic_curvatures_and_twist_energy() {
        let p = patch();
        let x = surface();
        let c = p.curvature(&x);
        for (a, b) in c.iter().zip([0.02, 0.04, -0.03]) {
            close(a.z, b, 1e-15);
            close(a.x, 0.0, 1e-15);
            close(a.y, 0.0, 1e-15);
        }
        let exact = 0.25
            * (2.0 * 0.02 * 0.02 + 5.0 * 0.04 * 0.04 + 2.0 * 0.4 * 0.02 * 0.04 + 3.0 * 0.03 * 0.03);
        close(p.energy(&x), exact, 1e-15);
        let flat: Vec<_> = rest()
            .iter()
            .map(|p| Vec3::new(2.0 * p.x + 0.3 * p.y, -p.x + p.y, 0.5 * p.x))
            .collect();
        close(p.energy(&flat), 0.0, 1e-28);
        let rotated: Vec<_> = x
            .iter()
            .map(|p| Vec3::new(p.z + 10.0, p.y - 5.0, -p.x + 3.0))
            .collect();
        close(p.energy(&rotated), exact, 1e-13);
    }

    #[test]
    fn exact_nodal_derivatives_and_nonnegative_quadratic_form() {
        let p = patch();
        let x = surface();
        let l = p.local(&x);
        let eps = 1e-5;
        for i in 0..18 {
            let mut plus = x.clone();
            let mut minus = x.clone();
            let delta = [
                Vec3::new(eps, 0., 0.),
                Vec3::new(0., eps, 0.),
                Vec3::new(0., 0., eps),
            ][i % 3];
            plus[i / 3] += delta;
            minus[i / 3] -= delta;
            close(
                l.grad[i],
                (p.energy(&plus) - p.energy(&minus)) / (2.0 * eps),
                1e-9,
            );
            let (lp, lm) = (p.local(&plus), p.local(&minus));
            for j in 0..18 {
                close(
                    l.hess[j * 18 + i],
                    (lp.grad[j] - lm.grad[j]) / (2.0 * eps),
                    1e-8,
                );
            }
        }
        for seed in 0..40 {
            let d: [f64; 18] = std::array::from_fn(|i| ((i * 13 + seed * 7) % 29) as f64 - 14.0);
            let value = (0..18)
                .map(|i| {
                    (0..18)
                        .map(|j| d[i] * l.hess[i * 18 + j] * d[j])
                        .sum::<f64>()
                })
                .sum::<f64>();
            assert!(value >= -1e-9);
        }
    }

    #[test]
    fn boundaries_refine_inward_and_source_slits_are_not_bridged() {
        let (rest, tris) = crate::cloth::grid(0.1, 0.1, 5, 5, Vec2::ZERO);
        let weld: Vec<_> = (0..rest.len()).collect();
        let laws = vec![Some(tensor()); tris.len()];
        let patches = build(&rest, &tris, &weld, &laws).unwrap();
        assert_eq!(patches.len(), tris.len());
        let x: Vec<_> = rest
            .iter()
            .map(|p| Vec3::new(p.x, p.y, p.x * p.x / 2.0))
            .collect();
        for p in patches {
            let c = p.curvature(&x);
            close(c[0].z, 1.0, 1e-10);
            close(c[1].z, 0.0, 1e-10);
            close(c[2].z, 0.0, 1e-10);
        }
        // Two geometrically touching, disconnected one-triangle panels cannot borrow support.
        let rest = vec![
            Vec2::ZERO,
            Vec2::new(1., 0.),
            Vec2::new(0., 1.),
            Vec2::new(1., 0.),
            Vec2::new(1., 1.),
            Vec2::new(0., 1.),
        ];
        assert!(
            build(
                &rest,
                &[[0, 1, 2], [3, 4, 5]],
                &[0, 1, 2, 1, 3, 2],
                &[Some(tensor()); 2]
            )
            .is_err()
        );
    }

    #[test]
    fn unresolved_and_nonfinite_patches_refuse_instead_of_defaulting() {
        let mut r = rest();
        r[5] = r[4];
        assert!(BendingPatch::new([0, 1, 2, 3, 4, 5], r, tensor()).is_err());
        r = rest();
        r[5].x = f64::NAN;
        assert!(BendingPatch::new([0, 1, 2, 3, 4, 5], r, tensor()).is_err());
        assert!(
            inverse([[1.0, 0.0, f64::NAN], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]).is_none(),
            "inverse must reject non-finite entries instead of absorbing NaN in row-sum norms"
        );
    }

    #[test]
    fn narrow_two_wale_shoulder_tip_resolves_intrinsic_patch_while_pure_strip_refuses() {
        // Two-column tip at courses 2..=3 over a three-column shoulder base at courses 0..=1:
        // the cornermost tip triangle needs 4 edge rings to reach the third column (wale 2).
        let pts = [
            Vec2::new(0.0, 0.0), // 0: (c=0, w=0)
            Vec2::new(0.0, 1.0), // 1: (c=0, w=1)
            Vec2::new(0.0, 2.0), // 2: (c=0, w=2)
            Vec2::new(1.0, 0.0), // 3: (c=1, w=0)
            Vec2::new(1.0, 1.0), // 4: (c=1, w=1)
            Vec2::new(1.0, 2.0), // 5: (c=1, w=2)
            Vec2::new(2.0, 0.0), // 6: (c=2, w=0)
            Vec2::new(2.0, 1.0), // 7: (c=2, w=1)
            Vec2::new(3.0, 0.0), // 8: (c=3, w=0)
            Vec2::new(3.0, 1.0), // 9: (c=3, w=1)
        ];
        let tris = [
            [0, 1, 4],
            [0, 4, 3],
            [1, 2, 5],
            [1, 5, 4],
            [3, 4, 7],
            [3, 7, 6],
            [6, 7, 9],
            [6, 9, 8],
        ];
        let rest: Vec<[Vec2; 3]> = tris.iter().map(|t| t.map(|v| pts[v])).collect();
        let weld: Vec<usize> = (0..pts.len()).collect();
        let laws = vec![Some(tensor()); tris.len()];
        let rest_3d: Vec<_> = pts.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let x: Vec<_> = pts
            .iter()
            .map(|p| Vec3::new(p.x, p.y, 0.5 * (p.x * p.x + p.y * p.y)))
            .collect();
        for patches in [
            build(&pts, &tris, &weld, &laws).unwrap(),
            build_local_isometric(&rest_3d, &tris, &weld, &laws, None).unwrap(),
            build_intrinsic(&tris, &rest, &weld, &laws).unwrap(),
        ] {
            assert_eq!(patches.len(), tris.len());
            for p in patches {
                let c = p.curvature(&x);
                close(c[0].z, 1.0, 1e-9);
                close(c[1].z, 1.0, 1e-9);
                close(c[2].z, 0.0, 1e-9);
            }
        }

        // A pure 2-column strip with no third column anywhere must still refuse in all three builders.
        let strip_tris = [
            [0, 1, 4],
            [0, 4, 3],
            [3, 4, 7],
            [3, 7, 6],
            [6, 7, 9],
            [6, 9, 8],
        ];
        let strip_rest: Vec<[Vec2; 3]> = strip_tris.iter().map(|t| t.map(|v| pts[v])).collect();
        let strip_laws = vec![Some(tensor()); strip_tris.len()];
        assert!(build(&pts, &strip_tris, &weld, &strip_laws).is_err());
        assert!(build_local_isometric(&rest_3d, &strip_tris, &weld, &strip_laws, None).is_err());
        assert!(build_intrinsic(&strip_tris, &strip_rest, &weld, &strip_laws).is_err());
    }
}
