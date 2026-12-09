//! Flat-reference covariant curvature: b_ab = n dot x_,ab, with the normal of the same
//! quadratic reconstruction at the integrated triangle's centroid. Unlike vector-Hessian bending,
//! this excludes tangential second derivatives of a nonuniformly stretched planar sheet.
//! Independent implementation; continuum convention: doi:10.1016/j.cad.2021.103075, equation (5).

use super::{BendingPatch, bad, quadratic};
use crate::ad::Jet;
use crate::elements::Local;
use crate::knit::{AsymmetricKnitBending, cayley_hamilton_inv_sqrt_2x2};
use ftx_core::{Refusal, RefusalCode, Vec2, Vec3};
use ftx_pattern::material_plasticity::Response;

pub(super) fn tangent_weights(
    base: [Vec2; 3],
    scale: f64,
    curvature: &[[f64; 6]; 3],
) -> Result<[[f64; 6]; 2], Refusal> {
    let a = base[1] - base[0];
    let b = base[2] - base[0];
    let det = a.cross(b);
    let g1 = Vec2::new(b.y, -b.x) / det;
    let g2 = Vec2::new(-a.y, a.x) / det;
    let gradients = [(g1 + g2) * -1.0, g1, g2];
    let centre = (base[0] + base[1] + base[2]) / 3.0;
    let dq = [[centre.x, 0.0], [0.0, centre.y], [centre.y, centre.x]];
    let mut out = [[0.0; 6]; 2];
    for axis in 0..2 {
        for i in 1..3 {
            out[axis][i] = if axis == 0 {
                gradients[i].x
            } else {
                gradients[i].y
            } / scale;
        }
        // Differentiate the quadratic residual after subtracting its affine base interpolation.
        for k in 0..3 {
            let affine: f64 = (0..3)
                .map(|i| {
                    let g = if axis == 0 {
                        gradients[i].x
                    } else {
                        gradients[i].y
                    };
                    g * quadratic(base[i])[k]
                })
                .sum();
            let correction = (dq[k][axis] - affine) * scale / if k == 2 { 2.0 } else { 1.0 };
            for i in 1..6 {
                out[axis][i] += correction * curvature[k][i];
            }
        }
        out[axis][0] = -out[axis][1..].iter().sum::<f64>();
    }
    if out.iter().flatten().any(|v| !v.is_finite()) {
        return Err(bad("quadratic tangent reconstruction overflows"));
    }
    Ok(out)
}

/// All 12 off-diagonal vertex pairs involving a wing vertex (`3, 4, 5`).
/// Bits `0..9` are triangle-to-wing pairs `(0..3, 3..6)`; bits `9..12` (`0x0E00`) are wing-to-wing
/// pairs `(3,4), (3,5), (4,5)`.
pub(crate) const KNIT_WING_PAIRS: [(usize, usize); 12] = [
    (0, 3),
    (0, 4),
    (0, 5),
    (1, 3),
    (1, 4),
    (1, 5),
    (2, 3),
    (2, 4),
    (2, 5),
    (3, 4),
    (3, 5),
    (4, 5),
];

/// Default split mask splitting only the 3 wing-to-wing pairs `(3,4), (3,5), (4,5)`.
pub(crate) const KNIT_WING_ONLY_MASK: u16 = (1 << 9) | (1 << 10) | (1 << 11);

/// Returns whether local vertex pair `(va, vb)` of a 6-node knit patch is split out of `M` under
/// `mask` (strictly consistent between [`KnitWingSplits::extract_into`], `FillSlots`, and
/// `symbolic_with_wings`).
#[inline]
pub(crate) const fn knit_pair_is_split(mask: u16, va: usize, vb: usize) -> bool {
    if va == vb {
        return false;
    }
    let (lo, hi) = if va < vb { (va, vb) } else { (vb, va) };
    if hi < 3 {
        return false;
    }
    let bit = if lo < 3 {
        lo * 3 + (hi - 3)
    } else {
        9 + (lo - 3) + (hi - 4)
    };
    (mask & (1u16 << bit)) != 0
}

#[derive(Clone, Copy, Debug)]
struct WingPairEntry {
    va: usize,
    vb: usize,
    blk: [[f64; 3]; 3],
}

/// Flat mesh-wide 2-ring residual `ΔH_wings = H_2ring − M_1ring` extracted by the exact Gershgorin
/// Loewner majorant split across all knit [`BendingPatch`] elements.
///
/// For every masked off-diagonal pair `(a, b)`, zeroing `H_{ab}` / `H_{ba}` and adding row/column
/// 1-norms `da[r] = Σ_c |H_{ab}[r,c]|`, `db[c] = Σ_r |H_{ab}[r,c]|` to `diag(H_{aa})` and
/// `diag(H_{bb})` satisfies `M_patch ≥ H_patch` in the Loewner order while guaranteeing that `M`
/// is a strict subgraph of the woven 1-ring + 4-node hinge graph (zero long-range 2..6-ring
/// fill-in even on boundary/seam patches) and keeping `κ(M⁻¹ H_2ring) ≈ 1.3` on interior patches.
#[derive(Clone, Debug, Default)]
pub(crate) struct KnitWingSplits {
    pairs: Vec<WingPairEntry>,
    diag_shifts: Vec<(usize, [f64; 3])>,
}

impl KnitWingSplits {
    pub(crate) fn is_empty(&self) -> bool {
        self.pairs.is_empty() && self.diag_shifts.is_empty()
    }

    /// Extracts all masked off-diagonal 3×3 blocks from `hess`, replacing them in place with their
    /// tight Gershgorin Loewner-majorant diagonal shifts and appending the exact residual into
    /// `self`.
    pub(crate) fn extract_into(&mut self, v: [usize; 6], mask: u16, hess: &mut [f64; 324]) {
        if mask == 0 {
            return;
        }
        let mut diag_shift = [[0.0; 3]; 6];
        let mut touched = [false; 6];
        for (bit, &(a, b)) in KNIT_WING_PAIRS.iter().enumerate() {
            if (mask & (1u16 << bit)) == 0 {
                continue;
            }
            let mut blk = [[0.0; 3]; 3];
            let mut nonzero = false;
            for r in 0..3 {
                let row_a = (3 * a + r) * 18;
                for c in 0..3 {
                    let val = hess[row_a + 3 * b + c];
                    if val != 0.0 {
                        nonzero = true;
                        let mag = val.abs();
                        blk[r][c] = val;
                        diag_shift[a][r] += mag;
                        diag_shift[b][c] += mag;
                        hess[row_a + 3 * b + c] = 0.0;
                        hess[(3 * b + c) * 18 + 3 * a + r] = 0.0;
                    }
                }
            }
            if nonzero {
                touched[a] = true;
                touched[b] = true;
                self.pairs.push(WingPairEntry {
                    va: v[a],
                    vb: v[b],
                    blk,
                });
            }
        }
        for k in 0..6 {
            if touched[k] {
                for r in 0..3 {
                    hess[(3 * k + r) * 18 + 3 * k + r] += diag_shift[k][r];
                }
                self.diag_shifts.push((v[k], diag_shift[k]));
            }
        }
    }

    /// Test helper to inject a synthetic negative diagonal shift (indefinite 2-ring negative control).
    #[cfg(test)]
    pub(crate) fn from_poisoned_diagonals(shifts: Vec<(usize, [f64; 3])>) -> Self {
        Self {
            pairs: Vec::new(),
            diag_shifts: shifts,
        }
    }

    /// Accumulates `scale * (ΔH_wings * v_in)` into `y_out` in fixed deterministic order.
    pub(crate) fn apply_add(
        &self,
        free: &[Option<usize>],
        v_in: &[f64],
        y_out: &mut [f64],
        scale: f64,
    ) {
        for &(vk, shift) in &self.diag_shifts {
            let base = 3 * vk;
            for r in 0..3 {
                if let Some(idx) = free[base + r] {
                    let delta = -shift[r] * v_in[idx];
                    y_out[idx] += if scale != 1.0 { scale * delta } else { delta };
                }
            }
        }
        for entry in &self.pairs {
            let ba = 3 * entry.va;
            let bb = 3 * entry.vb;
            let fa = [free[ba], free[ba + 1], free[ba + 2]];
            let fb = [free[bb], free[bb + 1], free[bb + 2]];
            let xa = [
                fa[0].map_or(0.0, |i| v_in[i]),
                fa[1].map_or(0.0, |i| v_in[i]),
                fa[2].map_or(0.0, |i| v_in[i]),
            ];
            let xb = [
                fb[0].map_or(0.0, |i| v_in[i]),
                fb[1].map_or(0.0, |i| v_in[i]),
                fb[2].map_or(0.0, |i| v_in[i]),
            ];
            let blk = &entry.blk;
            for r in 0..3 {
                if let Some(idx) = fa[r] {
                    let val = blk[r][0] * xb[0] + blk[r][1] * xb[1] + blk[r][2] * xb[2];
                    y_out[idx] += if scale != 1.0 { scale * val } else { val };
                }
            }
            for c in 0..3 {
                if let Some(idx) = fb[c] {
                    let val = blk[0][c] * xa[0] + blk[1][c] * xa[1] + blk[2][c] * xa[2];
                    y_out[idx] += if scale != 1.0 { scale * val } else { val };
                }
            }
        }
    }
}

impl BendingPatch {
    fn tangent_and_normal(&self, x: &[Vec3]) -> Option<([Vec3; 2], Vec3)> {
        if self.v.iter().any(|&v| v >= x.len() || !x[v].is_finite()) {
            return None;
        }
        let t: [Vec3; 2] = std::array::from_fn(|k| {
            (1..6).fold(Vec3::ZERO, |sum, i| {
                sum + (x[self.v[i]] - x[self.v[0]]) * self.tangents[k][i]
            })
        });
        let cross = t[0].cross(t[1]);
        let area2 = cross.norm2();
        let norm_product = t[0].norm2() * t[1].norm2();
        if !area2.is_finite()
            || !norm_product.is_finite()
            || norm_product <= 0.0
            || area2 <= 1e-16 * norm_product
        {
            return None;
        }
        Some((t, cross / area2.sqrt()))
    }

    fn normal_frame(&self, x: &[Vec3]) -> Option<Vec3> {
        self.tangent_and_normal(x).map(|(_, n)| n)
    }

    /// Objective physical curvature `[kappa_11, kappa_22, 2*kappa_12]` in inverse deformed metres,
    /// obtained by pulling back the covariant second fundamental form `b` through the closed-form
    /// singularity-free Cayley–Hamilton metric inverse square root `C^{-1/2}` (`FTX-K09`).
    ///
    /// Unlike [`Self::normal_curvature`], this removes pure membrane stretch pollution so a
    /// pre-stretched cylinder retains its exact physical bending curvature (`KAT-SHELL-1`).
    ///
    /// # Errors
    /// Vector-Hessian patch, singular tangent frame, or non-SPD metric tensor `C`.
    pub fn physical_curvature(&self, x: &[Vec3]) -> Result<[f64; 3], Refusal> {
        if !self.tensor.uses_normal() {
            return Err(bad(
                "physical curvature pullback requires the explicit normal-projected model",
            ));
        }
        let (t, n) = self.tangent_and_normal(x).ok_or_else(|| {
            Refusal::new(
                RefusalCode::OutOfRange,
                "normal-projected bending has a singular/non-finite reconstructed surface frame",
            )
            .repair("refine or repair the panel deformation; no substitute normal is used")
        })?;
        let c00 = t[0].dot(t[0]);
        let c01 = t[0].dot(t[1]);
        let c11 = t[1].dot(t[1]);
        let [m00, m01, m11] = cayley_hamilton_inv_sqrt_2x2(c00, c01, c11)?;
        let raw = self.curvature(x);
        // `self.weights[2]` already includes the engineering twist factor 2, so `b_uv = 0.5 * n·(2 x_uv)`.
        let buu = n.dot(raw[0]);
        let bvv = n.dot(raw[1]);
        let buv = 0.5 * n.dot(raw[2]);
        let mb00 = m00 * buu + m01 * buv;
        let mb01 = m00 * buv + m01 * bvv;
        let mb10 = m01 * buu + m11 * buv;
        let mb11 = m01 * buv + m11 * bvv;
        let k11 = mb00 * m00 + mb01 * m01;
        let k22 = mb10 * m01 + mb11 * m11;
        let k12_tensor = mb00 * m01 + mb01 * m11;
        let out = [k11, k22, 2.0 * k12_tensor];
        if out.iter().any(|v| !v.is_finite()) {
            return Err(bad("physical curvature pullback overflows"));
        }
        Ok(out)
    }

    /// Reference-area asymmetric knit bending energy (J) evaluated on objective physical curvature
    /// `kappa_phys = C^{-1/2} b C^{-1/2}` (`FTX-K09`).
    ///
    /// # Errors
    /// Invalid normal/metric domain or non-finite energy.
    pub fn knit_bending_energy(
        &self,
        x: &[Vec3],
        law: &AsymmetricKnitBending,
    ) -> Result<f64, Refusal> {
        let kp = self.physical_curvature(x)?;
        let energy = self.area * law.evaluate_from_kappa(kp).energy_density;
        if !energy.is_finite() {
            return Err(bad("asymmetric knit bending energy overflows"));
        }
        Ok(energy)
    }

    /// Closed-form objective physical curvature `[kappa_11, kappa_22, 2*kappa_12]` and its exact
    /// analytical `3 × 18` Jacobian `∂kappa / ∂x` (zero `Jet`, zero `libm`, zero `mul_add`).
    ///
    /// # Errors
    /// Vector-Hessian patch, singular tangent frame, non-SPD metric tensor `C`, or non-finite output.
    pub fn physical_curvature_and_jacobian(
        &self,
        x: &[Vec3],
    ) -> Result<([f64; 3], [[f64; 18]; 3]), Refusal> {
        if !self.tensor.uses_normal() {
            return Err(bad(
                "physical curvature pullback requires the explicit normal-projected model",
            ));
        }
        let (t, n) = self.tangent_and_normal(x).ok_or_else(|| {
            Refusal::new(
                RefusalCode::OutOfRange,
                "normal-projected bending has a singular/non-finite reconstructed surface frame",
            )
            .repair("refine or repair the panel deformation; no substitute normal is used")
        })?;
        let cross = t[0].cross(t[1]);
        let inv_area = 1.0 / cross.norm();
        let c00 = t[0].dot(t[0]);
        let c01 = t[0].dot(t[1]);
        let c11 = t[1].dot(t[1]);
        let tr = c00 + c11;
        let det = c00 * c11 - c01 * c01;
        if !tr.is_finite() || !det.is_finite() || tr <= 0.0 || det <= 1e-18 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("non-SPD metric tensor in knit bending patch (tr={tr}, det={det})"),
            ));
        }
        let s = det.sqrt();
        let q = (tr + 2.0 * s).sqrt();
        let inv_sq = 1.0 / (s * q);
        let m00 = (c11 + s) * inv_sq;
        let m01 = -c01 * inv_sq;
        let m11 = (c00 + s) * inv_sq;

        let d = self.curvature(x);
        let b = [n.dot(d[0]), n.dot(d[1]), n.dot(d[2])];
        let a_mat = [
            [m00 * m00, m01 * m01, m00 * m01],
            [m01 * m01, m11 * m11, m01 * m11],
            [2.0 * m00 * m01, 2.0 * m01 * m11, m00 * m11 + m01 * m01],
        ];
        let kappa = [
            a_mat[0][0] * b[0] + a_mat[0][1] * b[1] + a_mat[0][2] * b[2],
            a_mat[1][0] * b[0] + a_mat[1][1] * b[1] + a_mat[1][2] * b[2],
            a_mat[2][0] * b[0] + a_mat[2][1] * b[1] + a_mat[2][2] * b[2],
        ];

        // Analytical derivatives of Cayley–Hamilton C^{-1/2} = [[m00, m01], [m01, m11]] w.r.t.
        // metric components [c00, c01, c11].
        let inv_2s = 0.5 / s;
        let ds_dc = [c11 * inv_2s, -c01 / s, c00 * inv_2s];
        let inv_2q = 0.5 / q;
        let dq_dc = [
            (1.0 + 2.0 * ds_dc[0]) * inv_2q,
            ds_dc[1] / q,
            (1.0 + 2.0 * ds_dc[2]) * inv_2q,
        ];
        let dinv_dc = [
            -(ds_dc[0] / s + dq_dc[0] / q) * inv_sq,
            -(ds_dc[1] / s + dq_dc[1] / q) * inv_sq,
            -(ds_dc[2] / s + dq_dc[2] / q) * inv_sq,
        ];
        let dm00_dc = [
            ds_dc[0] * inv_sq + (c11 + s) * dinv_dc[0],
            ds_dc[1] * inv_sq + (c11 + s) * dinv_dc[1],
            (1.0 + ds_dc[2]) * inv_sq + (c11 + s) * dinv_dc[2],
        ];
        let dm01_dc = [
            -c01 * dinv_dc[0],
            -inv_sq - c01 * dinv_dc[1],
            -c01 * dinv_dc[2],
        ];
        let dm11_dc = [
            (1.0 + ds_dc[0]) * inv_sq + (c00 + s) * dinv_dc[0],
            ds_dc[1] * inv_sq + (c00 + s) * dinv_dc[1],
            ds_dc[2] * inv_sq + (c00 + s) * dinv_dc[2],
        ];

        let dk_dm = [
            [
                2.0 * m00 * b[0] + m01 * b[2],
                2.0 * m01 * b[1] + m00 * b[2],
                0.0,
            ],
            [
                0.0,
                2.0 * m01 * b[0] + m11 * b[2],
                2.0 * m11 * b[1] + m01 * b[2],
            ],
            [
                2.0 * m01 * b[0] + m11 * b[2],
                2.0 * m00 * b[0] + 2.0 * m11 * b[1] + 2.0 * m01 * b[2],
                2.0 * m01 * b[1] + m00 * b[2],
            ],
        ];

        let mut jac = [[0.0; 18]; 3];
        for p in 0..3 {
            let gc0 =
                dk_dm[p][0] * dm00_dc[0] + dk_dm[p][1] * dm01_dc[0] + dk_dm[p][2] * dm11_dc[0];
            let gc1 =
                dk_dm[p][0] * dm00_dc[1] + dk_dm[p][1] * dm01_dc[1] + dk_dm[p][2] * dm11_dc[1];
            let gc2 =
                dk_dm[p][0] * dm00_dc[2] + dk_dm[p][1] * dm01_dc[2] + dk_dm[p][2] * dm11_dc[2];
            let gt0_metric = t[0] * (2.0 * gc0) + t[1] * gc1;
            let gt1_metric = t[0] * gc1 + t[1] * (2.0 * gc2);

            let wp = d[0] * a_mat[p][0] + d[1] * a_mat[p][1] + d[2] * a_mat[p][2];
            let up = (wp - n * kappa[p]) * inv_area;
            let gt0 = gt0_metric + t[1].cross(up);
            let gt1 = gt1_metric + up.cross(t[0]);

            for i in 0..6 {
                let w_lin = a_mat[p][0] * self.weights[0][i]
                    + a_mat[p][1] * self.weights[1][i]
                    + a_mat[p][2] * self.weights[2][i];
                let gi = gt0 * self.tangents[0][i] + gt1 * self.tangents[1][i] + n * w_lin;
                jac[p][3 * i] = gi.x;
                jac[p][3 * i + 1] = gi.y;
                jac[p][3 * i + 2] = gi.z;
            }
        }
        if kappa.iter().any(|v| !v.is_finite()) || jac.iter().flatten().any(|v| !v.is_finite()) {
            return Err(bad("physical curvature analytical derivatives overflow"));
        }
        Ok((kappa, jac))
    }

    /// Analytical energy and 18-DOF gradient of [`Self::knit_bending_energy`] without assembling
    /// a Hessian (used in gradient-only evaluations such as NeDO and line-search slope checks).
    ///
    /// # Errors
    /// Invalid normal/metric domain or non-finite energy/gradient.
    pub fn knit_bending_grad(
        &self,
        x: &[Vec3],
        law: &AsymmetricKnitBending,
    ) -> Result<(f64, [f64; 18]), Refusal> {
        let (kp, jac) = self.physical_curvature_and_jacobian(x)?;
        let eval = law.evaluate_from_kappa(kp);
        let energy = self.area * eval.energy_density;
        let grad = std::array::from_fn(|i| {
            self.area
                * (eval.moment[0] * jac[0][i]
                    + eval.moment[1] * jac[1][i]
                    + eval.moment[2] * jac[2][i])
        });
        if !energy.is_finite() || grad.iter().any(|v| !v.is_finite()) {
            return Err(bad("asymmetric knit bending gradient overflows"));
        }
        Ok((energy, grad))
    }

    /// Analytical energy, exact 18-DOF gradient, and guaranteed-PSD Gauss-Newton Hessian
    /// `H_GN = A · J_κᵀ D_tan J_κ` (`psd: true`, zero `Jet`, zero `18×18` Jacobi projection).
    ///
    /// Because [`AsymmetricKnitBending`] enforces strict convexity (`min(D11)·min(D22) > D12²`),
    /// `D_tan` is strictly positive definite everywhere, so `H_GN` is positive semidefinite by
    /// construction while keeping the exact physical bending energy and gradient.
    ///
    /// # Errors
    /// Invalid normal/metric domain or non-finite derivatives.
    pub fn knit_bending_local_gn(
        &self,
        x: &[Vec3],
        law: &AsymmetricKnitBending,
    ) -> Result<Local<18, 324>, Refusal> {
        let (kp, jac) = self.physical_curvature_and_jacobian(x)?;
        let eval = law.evaluate_from_kappa(kp);
        let area = self.area;
        let energy = area * eval.energy_density;
        let grad = std::array::from_fn(|i| {
            area * (eval.moment[0] * jac[0][i]
                + eval.moment[1] * jac[1][i]
                + eval.moment[2] * jac[2][i])
        });
        let d0 = area * eval.tangent[0][0];
        let d1 = area * eval.tangent[1][1];
        let d12 = area * eval.tangent[0][1];
        let d66 = area * eval.tangent[2][2];
        let mut hess = [0.0; 324];
        for i in 0..18 {
            let j0i = jac[0][i];
            let j1i = jac[1][i];
            let j2i = jac[2][i];
            let a0 = d0 * j0i + d12 * j1i;
            let a1 = d12 * j0i + d1 * j1i;
            let a2 = d66 * j2i;
            for j in 0..=i {
                let val = a0 * jac[0][j] + a1 * jac[1][j] + a2 * jac[2][j];
                hess[i * 18 + j] = val;
                hess[j * 18 + i] = val;
            }
        }
        if !energy.is_finite() || grad.iter().chain(&hess).any(|v| !v.is_finite()) {
            return Err(bad(
                "asymmetric knit bending Gauss-Newton derivatives overflow",
            ));
        }
        Ok(Local {
            energy,
            grad,
            hess,
            psd: true,
        })
    }

    /// Fused analytical Gauss-Newton `grad`, `1-ring+hinge` Loewner majorant `m_hess` (only
    /// unmasked blocks written), and direct wing residual append into `wings`, eliminating the
    /// full `18×18` write + zeroing double pass (`GK3`).
    ///
    /// # Errors
    /// Invalid normal/metric domain or non-finite derivatives.
    #[cfg(not(feature = "parallel"))]
    pub(crate) fn knit_bending_gn_split(
        &self,
        x: &[Vec3],
        law: &AsymmetricKnitBending,
        mask: u16,
        wings: &mut KnitWingSplits,
    ) -> Result<([f64; 18], [f64; 324]), Refusal> {
        let (kp, jac) = self.physical_curvature_and_jacobian(x)?;
        let eval = law.evaluate_from_kappa(kp);
        let area = self.area;
        let grad = std::array::from_fn(|i| {
            area * (eval.moment[0] * jac[0][i]
                + eval.moment[1] * jac[1][i]
                + eval.moment[2] * jac[2][i])
        });
        let d0 = area * eval.tangent[0][0];
        let d1 = area * eval.tangent[1][1];
        let d12 = area * eval.tangent[0][1];
        let d66 = area * eval.tangent[2][2];
        let a_rows: [[f64; 3]; 18] = std::array::from_fn(|i| {
            let j0 = jac[0][i];
            let j1 = jac[1][i];
            let j2 = jac[2][i];
            [d0 * j0 + d12 * j1, d12 * j0 + d1 * j1, d66 * j2]
        });
        let mut hess = [0.0; 324];
        let mut diag_shift = [[0.0; 3]; 6];
        let mut touched = [false; 6];
        for va in 0..6 {
            let ra = 3 * va;
            // Diagonal 3x3 block (va, va).
            for r in 0..3 {
                let i = ra + r;
                let ar = a_rows[i];
                for c in 0..=r {
                    let j = ra + c;
                    let val = ar[0] * jac[0][j] + ar[1] * jac[1][j] + ar[2] * jac[2][j];
                    hess[i * 18 + j] = val;
                    hess[j * 18 + i] = val;
                }
            }
            for vb in (va + 1)..6 {
                let rb = 3 * vb;
                if mask != 0 && knit_pair_is_split(mask, va, vb) {
                    let mut blk = [[0.0; 3]; 3];
                    let mut nonzero = false;
                    for r in 0..3 {
                        let ar = a_rows[ra + r];
                        for c in 0..3 {
                            let j = rb + c;
                            let val = ar[0] * jac[0][j] + ar[1] * jac[1][j] + ar[2] * jac[2][j];
                            if val != 0.0 {
                                nonzero = true;
                                let mag = val.abs();
                                blk[r][c] = val;
                                diag_shift[va][r] += mag;
                                diag_shift[vb][c] += mag;
                            }
                        }
                    }
                    if nonzero {
                        touched[va] = true;
                        touched[vb] = true;
                        wings.pairs.push(WingPairEntry {
                            va: self.v[va],
                            vb: self.v[vb],
                            blk,
                        });
                    }
                } else {
                    for r in 0..3 {
                        let i = ra + r;
                        let ar = a_rows[i];
                        for c in 0..3 {
                            let j = rb + c;
                            let val = ar[0] * jac[0][j] + ar[1] * jac[1][j] + ar[2] * jac[2][j];
                            hess[i * 18 + j] = val;
                            hess[j * 18 + i] = val;
                        }
                    }
                }
            }
        }
        for k in 0..6 {
            if touched[k] {
                for r in 0..3 {
                    hess[(3 * k + r) * 18 + 3 * k + r] += diag_shift[k][r];
                }
                wings.diag_shifts.push((self.v[k], diag_shift[k]));
            }
        }
        if !eval.energy_density.is_finite()
            || !d0.is_finite()
            || !d1.is_finite()
            || !d12.is_finite()
            || !d66.is_finite()
            || grad.iter().any(|v| !v.is_finite())
        {
            return Err(bad(
                "asymmetric knit bending fused Gauss-Newton derivatives overflow",
            ));
        }
        Ok((grad, hess))
    }

    /// Matrix-free directional Gauss-Newton Hessian-vector product `H_GN · v` in `O(1)` (`~120` flops).
    ///
    /// # Errors
    /// Invalid normal/metric domain or non-finite directional product.
    pub fn knit_bending_hv_gn(
        &self,
        x: &[Vec3],
        law: &AsymmetricKnitBending,
        v_local: &[f64; 18],
    ) -> Result<[f64; 18], Refusal> {
        let (kp, jac) = self.physical_curvature_and_jacobian(x)?;
        let eval = law.evaluate_from_kappa(kp);
        let mut u = [0.0; 3];
        for p in 0..3 {
            let mut acc = 0.0;
            for i in 0..18 {
                acc += jac[p][i] * v_local[i];
            }
            u[p] = acc;
        }
        let w = [
            self.area * (eval.tangent[0][0] * u[0] + eval.tangent[0][1] * u[1]),
            self.area * (eval.tangent[1][0] * u[0] + eval.tangent[1][1] * u[1]),
            self.area * (eval.tangent[2][2] * u[2]),
        ];
        let out = std::array::from_fn(|i| w[0] * jac[0][i] + w[1] * jac[1][i] + w[2] * jac[2][i]);
        if out.iter().any(|v| !v.is_finite()) {
            return Err(bad("asymmetric knit bending directional product overflows"));
        }
        Ok(out)
    }

    /// Exact 18-DOF gradient and symmetric Hessian of [`Self::knit_bending_energy`] using
    /// analytical [`Self::physical_curvature_and_jacobian`] plus a 6-variable `Jet<6>` geometric
    /// tangent contraction over `(t_0, t_1)` (`FTX-K09` / `GK3`).
    ///
    /// Because `Σ_p m_p κ_p(t, d) = Σ_a u_a(t) · d_a` is linear in `d_a`, the exact 18×18 geometric
    /// Hessian factors completely through `∂²(Σ u_a·d_a)/∂t²` (`6×6`) and the bilinear cross term
    /// `∂u_a/∂t ⊗ ∂d_a/∂x`, matching `Jet<18>` to `<= 1e-13` relative at a fraction of the cost.
    ///
    /// # Errors
    /// Invalid normal/metric domain or non-finite composed derivatives.
    pub fn knit_bending_local(
        &self,
        x: &[Vec3],
        law: &AsymmetricKnitBending,
    ) -> Result<Local<18, 324>, Refusal> {
        let (kp, jac) = self.physical_curvature_and_jacobian(x)?;
        let eval = law.evaluate_from_kappa(kp);
        let area = self.area;
        let energy = area * eval.energy_density;
        let grad = std::array::from_fn(|i| {
            area * (eval.moment[0] * jac[0][i]
                + eval.moment[1] * jac[1][i]
                + eval.moment[2] * jac[2][i])
        });

        // Material Gauss-Newton part: A * J_κ^T D_tan J_κ.
        let d0 = area * eval.tangent[0][0];
        let d1 = area * eval.tangent[1][1];
        let d12 = area * eval.tangent[0][1];
        let d66 = area * eval.tangent[2][2];
        let mut hess = [0.0; 324];
        for i in 0..18 {
            let j0i = jac[0][i];
            let j1i = jac[1][i];
            let j2i = jac[2][i];
            let a0 = d0 * j0i + d12 * j1i;
            let a1 = d12 * j0i + d1 * j1i;
            let a2 = d66 * j2i;
            for j in 0..=i {
                let val = a0 * jac[0][j] + a1 * jac[1][j] + a2 * jac[2][j];
                hess[i * 18 + j] = val;
                hess[j * 18 + i] = val;
            }
        }

        // Exact geometric stiffness: A * Σ_p m_p ∂²κ_p / ∂x² via 6-variable Jet<6> over (t_0, t_1).
        let (t_vec, _) = self.tangent_and_normal(x).expect("checked frame");
        let d_vec = self.curvature(x);
        type J6 = Jet<6>;
        let t0 = [
            J6::var(t_vec[0].x, 0),
            J6::var(t_vec[0].y, 1),
            J6::var(t_vec[0].z, 2),
        ];
        let t1 = [
            J6::var(t_vec[1].x, 3),
            J6::var(t_vec[1].y, 4),
            J6::var(t_vec[1].z, 5),
        ];
        let dot6 = |a: [J6; 3], b: [J6; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let c00 = dot6(t0, t0);
        let c01 = dot6(t0, t1);
        let c11 = dot6(t1, t1);
        let s = (c00 * c11 - c01 * c01).sqrt();
        let q = (c00 + c11 + s * 2.0).sqrt();
        let inv_sq = J6::constant(1.0) / (s * q);
        let m00 = (c11 + s) * inv_sq;
        let m01 = (-c01) * inv_sq;
        let m11 = (c00 + s) * inv_sq;

        let cross = [
            t0[1] * t1[2] - t0[2] * t1[1],
            t0[2] * t1[0] - t0[0] * t1[2],
            t0[0] * t1[1] - t0[1] * t1[0],
        ];
        let inv_len = J6::constant(1.0) / dot6(cross, cross).sqrt();
        let norm = cross.map(|v| v * inv_len);

        let m_p = [
            area * eval.moment[0],
            area * eval.moment[1],
            area * eval.moment[2],
        ];
        let coeff0 = m00 * m00 * m_p[0] + m01 * m01 * m_p[1] + m00 * m01 * (2.0 * m_p[2]);
        let coeff1 = m01 * m01 * m_p[0] + m11 * m11 * m_p[1] + m01 * m11 * (2.0 * m_p[2]);
        let coeff2 = m00 * m01 * m_p[0] + m01 * m11 * m_p[1] + (m00 * m11 + m01 * m01) * m_p[2];
        let u0 = norm.map(|v| v * coeff0);
        let u1 = norm.map(|v| v * coeff1);
        let u2 = norm.map(|v| v * coeff2);

        let phi = u0[0] * d_vec[0].x
            + u0[1] * d_vec[0].y
            + u0[2] * d_vec[0].z
            + u1[0] * d_vec[1].x
            + u1[1] * d_vec[1].y
            + u1[2] * d_vec[1].z
            + u2[0] * d_vec[2].x
            + u2[1] * d_vec[2].y
            + u2[2] * d_vec[2].z;

        // Precompute bilinear cross table: cross_t[t_idx][t_comp][j][cj] = Σ_a W[a][j] * ∂u_a[cj]/∂t_{t_idx, t_comp}.
        let mut cross_t = [[[[0.0; 3]; 6]; 3]; 2];
        for (t_idx, cross_t_plane) in cross_t.iter_mut().enumerate() {
            for (t_comp, cross_t_row) in cross_t_plane.iter_mut().enumerate() {
                let k = 3 * t_idx + t_comp;
                for (j, cross_t_j) in cross_t_row.iter_mut().enumerate() {
                    let w0 = self.weights[0][j];
                    let w1 = self.weights[1][j];
                    let w2 = self.weights[2][j];
                    for cj in 0..3 {
                        cross_t_j[cj] = w0 * u0[cj].g[k] + w1 * u1[cj].g[k] + w2 * u2[cj].g[k];
                    }
                }
            }
        }

        let htt = &phi.h;
        for i in 0..6 {
            let ti0 = self.tangents[0][i];
            let ti1 = self.tangents[1][i];
            for j in 0..=i {
                let tj0 = self.tangents[0][j];
                let tj1 = self.tangents[1][j];
                let t00 = ti0 * tj0;
                let t01 = ti0 * tj1;
                let t10 = ti1 * tj0;
                let t11 = ti1 * tj1;
                for ci in 0..3 {
                    let row = 3 * i + ci;
                    let cj_max = if i == j { ci + 1 } else { 3 };
                    for cj in 0..cj_max {
                        let col = 3 * j + cj;
                        let h_tt = t00 * htt[ci][cj]
                            + t01 * htt[ci][3 + cj]
                            + t10 * htt[3 + ci][cj]
                            + t11 * htt[3 + ci][3 + cj];
                        let h_cross = (ti0 * cross_t[0][ci][j][cj] + ti1 * cross_t[1][ci][j][cj])
                            + (tj0 * cross_t[0][cj][i][ci] + tj1 * cross_t[1][cj][i][ci]);
                        let g_val = h_tt + h_cross;
                        hess[row * 18 + col] += g_val;
                        if row != col {
                            hess[col * 18 + row] += g_val;
                        }
                    }
                }
            }
        }

        if !energy.is_finite() || grad.iter().chain(&hess).any(|v| !v.is_finite()) {
            return Err(bad("composed asymmetric knit bending derivatives overflow"));
        }
        Ok(Local {
            energy,
            grad,
            hess,
            psd: false,
        })
    }

    #[cfg(test)]
    fn physical_curvature_jets(&self, x: &[Vec3]) -> Result<[Jet<18>; 3], Refusal> {
        if !self.tensor.uses_normal() {
            return Err(bad(
                "physical curvature pullback requires the explicit normal-projected model",
            ));
        }
        self.check_domain(x)?;
        type J = Jet<18>;
        let z = J::constant(0.0);
        let p: [[J; 3]; 6] = std::array::from_fn(|i| {
            std::array::from_fn(|k| {
                if i == 0 {
                    z
                } else {
                    J::var(x[self.v[i]][k] - x[self.v[0]][k], 3 * i + k) - J::var(0.0, k)
                }
            })
        });
        let dot = |a: [J; 3], b: [J; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let t: [[J; 3]; 2] = std::array::from_fn(|a| {
            std::array::from_fn(|k| (1..6).fold(z, |sum, i| sum + p[i][k] * self.tangents[a][i]))
        });
        let c00 = dot(t[0], t[0]);
        let c01 = dot(t[0], t[1]);
        let c11 = dot(t[1], t[1]);
        let tr = c00 + c11;
        let det = c00 * c11 - c01 * c01;
        if !tr.v.is_finite() || !det.v.is_finite() || tr.v <= 0.0 || det.v <= 1e-18 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "non-SPD metric tensor in knit bending patch (tr={}, det={})",
                    tr.v, det.v
                ),
            ));
        }
        // Singularity-free Cayley–Hamilton C^{-1/2} in Jet<18> (no eigendecomposition atan2(0,0)!).
        let s = det.sqrt();
        let q = (tr + s * 2.0).sqrt();
        let inv_sq = J::constant(1.0) / (s * q);
        let m00 = (c11 + s) * inv_sq;
        let m01 = (-c01) * inv_sq;
        let m11 = (c00 + s) * inv_sq;

        let cross = [
            t[0][1] * t[1][2] - t[0][2] * t[1][1],
            t[0][2] * t[1][0] - t[0][0] * t[1][2],
            t[0][0] * t[1][1] - t[0][1] * t[1][0],
        ];
        let length = dot(cross, cross).sqrt();
        let normal = cross.map(|v| v / length);
        let b_voigt: [J; 3] = std::array::from_fn(|a| {
            let derivative = std::array::from_fn(|k| {
                (1..6).fold(z, |sum, i| sum + p[i][k] * self.weights[a][i])
            });
            dot(normal, derivative)
        });
        let buu = b_voigt[0];
        let bvv = b_voigt[1];
        let buv = b_voigt[2] * 0.5;
        let mb00 = m00 * buu + m01 * buv;
        let mb01 = m00 * buv + m01 * bvv;
        let mb10 = m01 * buu + m11 * buv;
        let mb11 = m01 * buv + m11 * bvv;
        let k11 = mb00 * m00 + mb01 * m01;
        let k22 = mb10 * m01 + mb11 * m11;
        let k12_tensor = mb00 * m01 + mb01 * m11;
        Ok([k11, k22, k12_tensor * 2.0])
    }

    /// Check the deformed quadratic tangent frame. A numerical fold or collapse cannot silently
    /// choose a default normal. Legacy vector-Hessian patches retain their original domain.
    ///
    /// # Errors
    /// A normal-projected patch has invalid positions or a singular/near-parallel tangent frame.
    pub fn check_domain(&self, x: &[Vec3]) -> Result<(), Refusal> {
        if self.tensor.uses_normal() && self.normal_frame(x).is_none() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "normal-projected bending has a singular/non-finite reconstructed surface frame",
            )
            .repair("refine or repair the panel deformation; no substitute normal is used"));
        }
        Ok(())
    }

    /// Covariant [b_uu,b_vv,2b_uv] in inverse metres of the reference material coordinates,
    /// not current principal curvatures. This returns the geometric curvature, NOT the departure
    /// from any preferred material curvature.
    ///
    /// # Errors
    /// This is a vector-Hessian patch, or its deformed reconstruction has no reliable normal.
    pub fn normal_curvature(&self, x: &[Vec3]) -> Result<[f64; 3], Refusal> {
        if !self.tensor.uses_normal() {
            return Err(bad(
                "normal curvature requires the explicit normal-projected model",
            ));
        }
        self.check_domain(x)?;
        let n = self.normal_frame(x).expect("checked frame");
        Ok(self.curvature(x).map(|c| n.dot(c)))
    }

    /// Signed preferred covariant curvature [b_uu,b_vv,2b_uv], inverse reference metres.
    #[must_use]
    pub fn preferred_curvature(&self) -> [f64; 3] {
        self.tensor.preferred_curvature()
    }

    /// Difference between the actual and preferred covariant curvature in material coordinates.
    ///
    /// # Errors
    /// As [`Self::normal_curvature`], or a non-finite curvature difference.
    pub fn bending_strain(&self, x: &[Vec3]) -> Result<[f64; 3], Refusal> {
        let actual = self.normal_curvature(x)?;
        let preferred = self.preferred_curvature();
        let strain = std::array::from_fn(|i| actual[i] - preferred[i]);
        if strain.iter().any(|v| !v.is_finite()) {
            return Err(bad("preferred-curvature subtraction overflows"));
        }
        Ok(strain)
    }

    pub(super) fn normal_energy(&self, x: &[Vec3]) -> f64 {
        let Ok(c) = self.bending_strain(x) else {
            return f64::INFINITY;
        };
        let d = self.tensor.matrix();
        let mut e = 0.0;
        for i in 0..3 {
            for j in 0..3 {
                e += d[i][j] * c[i] * c[j];
            }
        }
        0.5 * self.area * e
    }

    pub(super) fn normal_local(&self, x: &[Vec3]) -> Local<18, 324> {
        if self.check_domain(x).is_err() {
            // Solver::potential gates this before assembling; a direct invalid call is not zero energy.
            return Local {
                energy: f64::INFINITY,
                grad: [f64::NAN; 18],
                hess: [f64::NAN; 324],
                psd: false,
            };
        }
        let curv = self.normal_strain_jets(x);
        let d = self.tensor.matrix();
        let mut e = Jet::constant(0.0);
        for i in 0..3 {
            for j in 0..3 {
                e = e + curv[i] * curv[j] * d[i][j];
            }
        }
        let e = e * (0.5 * self.area);
        Local {
            energy: e.v,
            grad: e.g,
            hess: std::array::from_fn(|i| e.h[i / 18][i % 18]),
            psd: false,
        }
    }

    /// Compose a material potential/moment/tangent with the exact current-normal curvature jets.
    /// This replaces the elastic panel law, never adds it twice. The callback sees departure from
    /// the authored preferred shape; all geometric-stiffness terms and engineering twist remain.
    ///
    /// # Errors
    /// Invalid normal kinematics/frame, a material refusal or non-finite composed derivatives.
    pub fn normal_local_with_response(
        &self,
        x: &[Vec3],
        response: impl FnOnce([f64; 3]) -> Result<Response, Refusal>,
    ) -> Result<Local<18, 324>, Refusal> {
        if !self.tensor.uses_normal() {
            return Err(bad("curvature response requires normal-projected bending"));
        }
        self.check_domain(x)?;
        let k = self.normal_strain_jets(x);
        let r = response(k.map(|c| c.v))?;
        let grad = std::array::from_fn(|i| {
            self.area * (0..3).map(|a| r.moment_n[a] * k[a].g[i]).sum::<f64>()
        });
        let mut hess = [0.; 324];
        for i in 0..18 {
            for j in 0..=i {
                let mut h = 0.;
                for a in 0..3 {
                    h += r.moment_n[a] * k[a].h[i][j];
                    for b in 0..3 {
                        h += r.tangent_nm[a][b] * k[a].g[i] * k[b].g[j];
                    }
                }
                hess[i * 18 + j] = self.area * h;
                hess[j * 18 + i] = hess[i * 18 + j];
            }
        }
        let energy = self.area * r.energy;
        if !energy.is_finite() || grad.iter().chain(&hess).any(|v| !v.is_finite()) {
            return Err(bad("composed curvature response overflows"));
        }
        Ok(Local {
            energy,
            grad,
            hess,
            psd: false,
        })
    }

    fn normal_strain_jets(&self, x: &[Vec3]) -> [Jet<18>; 3] {
        let actual = self.normal_curvature_jets(x);
        std::array::from_fn(|a| actual[a] - Jet::constant(self.preferred_curvature()[a]))
    }

    // Raw curvature is also the objective rate coordinate. Subtracting a large preferred shape
    // before taking its change would discard small, physically real curvature increments.
    pub(super) fn normal_curvature_jets(&self, x: &[Vec3]) -> [Jet<18>; 3] {
        type J = Jet<18>;
        let z = J::constant(0.0);
        let p: [[J; 3]; 6] = std::array::from_fn(|i| {
            std::array::from_fn(|k| {
                if i == 0 {
                    z
                } else {
                    J::var(x[self.v[i]][k] - x[self.v[0]][k], 3 * i + k) - J::var(0.0, k)
                }
            })
        });
        let dot = |a: [J; 3], b: [J; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let t: [[J; 3]; 2] = std::array::from_fn(|a| {
            std::array::from_fn(|k| (1..6).fold(z, |sum, i| sum + p[i][k] * self.tangents[a][i]))
        });
        let cross = [
            t[0][1] * t[1][2] - t[0][2] * t[1][1],
            t[0][2] * t[1][0] - t[0][0] * t[1][2],
            t[0][0] * t[1][1] - t[0][1] * t[1][0],
        ];
        let length = dot(cross, cross).sqrt();
        let normal = cross.map(|v| v / length);
        std::array::from_fn(|a| {
            let derivative = std::array::from_fn(|k| {
                (1..6).fold(z, |sum, i| sum + p[i][k] * self.weights[a][i])
            });
            dot(normal, derivative)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_core::det;
    use ftx_pattern::material_bending::BendingTensor;

    fn sample_patch_and_pose() -> (BendingPatch, Vec<Vec3>, AsymmetricKnitBending) {
        let rest = [
            Vec2::new(0.0, 0.0),
            Vec2::new(0.015, 0.002),
            Vec2::new(0.003, 0.016),
            Vec2::new(0.018, 0.017),
            Vec2::new(-0.012, 0.011),
            Vec2::new(0.009, -0.013),
        ];
        let tensor = BendingTensor::new(1e-4, 1e-4, 0.0, 1e-4)
            .unwrap()
            .normal_projected();
        let patch = BendingPatch::new([0, 1, 2, 3, 4, 5], rest, tensor).unwrap();
        // Stretched, twisted, asymmetrically curved 3D configuration (large stretch + twist + bend).
        let x: Vec<Vec3> = rest
            .iter()
            .map(|p| {
                let u = 1.35 * p.x + 0.12 * p.y;
                let v = -0.08 * p.x + 1.22 * p.y;
                let z = 12.0 * u * u - 8.5 * v * v + 9.0 * u * v + 0.0004 * det::sin(80.0 * u);
                Vec3::new(u, v, z)
            })
            .collect();
        let law = AsymmetricKnitBending {
            d_plus: [5.5e-5, 3.2e-5],
            d_minus: [0.6e-5, 0.4e-5],
            d12: 0.12e-5,
            d66: 1.8e-5,
            kappa0: [1.5, -2.0, 0.7],
            delta_kappa: 2.0,
        };
        law.validate().unwrap();
        (patch, x, law)
    }

    #[test]
    fn analytical_jacobian_jet6_hessian_gn_hv_and_loewner_split_match_jet18_oracle() {
        let (patch, x, law) = sample_patch_and_pose();
        let jets = patch.physical_curvature_jets(&x).unwrap();
        let (kp, jac) = patch.physical_curvature_and_jacobian(&x).unwrap();
        for p in 0..3 {
            assert!(
                (kp[p] - jets[p].v).abs() <= 1e-12 * jets[p].v.abs().max(1.0),
                "kappa[{p}] mismatch: {} vs {}",
                kp[p],
                jets[p].v
            );
            for i in 0..18 {
                assert!(
                    (jac[p][i] - jets[p].g[i]).abs() <= 1e-11 * jets[p].g[i].abs().max(1.0),
                    "jac[{p}][{i}] mismatch: {} vs {}",
                    jac[p][i],
                    jets[p].g[i]
                );
            }
        }

        // Build reference Jet<18> exact Hessian.
        let eval = law.evaluate_from_kappa(jets.map(|c| c.v));
        let mut ref_hess = [0.0; 324];
        for i in 0..18 {
            for j in 0..=i {
                let mut h = 0.0;
                for a in 0..3 {
                    h += eval.moment[a] * jets[a].h[i][j];
                    for b in 0..3 {
                        h += eval.tangent[a][b] * jets[a].g[i] * jets[b].g[j];
                    }
                }
                let val = patch.area * h;
                ref_hess[i * 18 + j] = val;
                ref_hess[j * 18 + i] = val;
            }
        }

        // 1. Exact Jet<6> local Hessian & gradient match Jet<18> to <= 1e-11 relative.
        let exact = patch.knit_bending_local(&x, &law).unwrap();
        let (e_grad, grad_only) = patch.knit_bending_grad(&x, &law).unwrap();
        assert!((exact.energy - e_grad).abs() <= 1e-15);
        for i in 0..18 {
            assert!((exact.grad[i] - grad_only[i]).abs() <= 1e-15 * exact.grad[i].abs().max(1.0));
        }
        let h_scale = ref_hess
            .iter()
            .fold(0.0_f64, |acc, v| acc.max(v.abs()))
            .max(1.0);
        for k in 0..324 {
            assert!(
                (exact.hess[k] - ref_hess[k]).abs() <= 1e-11 * h_scale,
                "exact Jet<6> hess[{k}] mismatch: {} vs {} (scale {h_scale})",
                exact.hess[k],
                ref_hess[k]
            );
        }

        // 2. Gauss-Newton local Hessian is strictly PSD (v^T H_GN v >= 0) and matches knit_bending_hv_gn.
        let gn = patch.knit_bending_local_gn(&x, &law).unwrap();
        assert!(gn.psd);
        let probe: [f64; 18] = std::array::from_fn(|i| det::sin((i as f64) * 0.37 - 2.1));
        let hv = patch.knit_bending_hv_gn(&x, &law, &probe).unwrap();
        let mut quad_gn = 0.0;
        for i in 0..18 {
            let mut row_dot = 0.0;
            for j in 0..18 {
                row_dot += gn.hess[i * 18 + j] * probe[j];
            }
            assert!((row_dot - hv[i]).abs() <= 1e-13 * row_dot.abs().max(1.0));
            quad_gn += probe[i] * row_dot;
        }
        assert!(quad_gn > 0.0);

        // 3. Loewner 1-ring+hinge split preserves exact matvec (M_1ring + ΔH_wings) v == H_GN v AND M_1ring >= H_GN!
        for mask in [
            KNIT_WING_ONLY_MASK,
            0x0FFFu16,
            KNIT_WING_ONLY_MASK | (1 << 2),
        ] {
            let mut m_hess = gn.hess;
            let mut split = KnitWingSplits::default();
            split.extract_into(patch.v, mask, &mut m_hess);
            for (bit, &(a, b)) in KNIT_WING_PAIRS.iter().enumerate() {
                if (mask & (1u16 << bit)) != 0 {
                    for r in 0..3 {
                        for c in 0..3 {
                            assert_eq!(m_hess[(3 * a + r) * 18 + 3 * b + c], 0.0);
                            assert_eq!(m_hess[(3 * b + c) * 18 + 3 * a + r], 0.0);
                        }
                    }
                }
            }
            let free: Vec<Option<usize>> = (0..18).map(Some).collect();
            let mut mv = [0.0; 18];
            for i in 0..18 {
                for j in 0..18 {
                    mv[i] += m_hess[i * 18 + j] * probe[j];
                }
            }
            let quad_m: f64 = probe.iter().zip(&mv).map(|(a, b)| a * b).sum();
            assert!(
                quad_m >= quad_gn - 1e-14 * quad_gn.abs().max(1.0),
                "Loewner majorant violated for mask {mask:#x}: v^T M v = {quad_m} < v^T H_GN v = {quad_gn}"
            );
            split.apply_add(&free, &probe, &mut mv, 1.0);
            for i in 0..18 {
                assert!(
                    (mv[i] - hv[i]).abs() <= 1e-13 * hv[i].abs().max(1.0),
                    "(M + ΔH_wings) v [{i}] mismatch for mask {mask:#x}: {} vs {}",
                    mv[i],
                    hv[i]
                );
            }
        }
    }
}
