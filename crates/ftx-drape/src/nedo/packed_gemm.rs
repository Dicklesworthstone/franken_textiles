//! Pure-safe (`#![forbid(unsafe_code)]`), pre-packed register-tiled `f32` GEMM (`MR = 4, NR = 8`)
//! with fused in-register activation/residual epilogues and branchless deterministic `f32`
//! activations (`SiLU`, `GELU`, `tanh`).
//!
//! Provenance: adapted to safe slice-based pre-packed form from
//! `/dp/frankentts/crates/ftts-kernels/src/packed_gemm.rs` (`MR = 4, NR = 8` ascending-`k`
//! register-tiled `f32` GEMM, itself ported from `franken_numpy`), combined with the row-split
//! thread-invariance invariant from `/dp/frankentorch/crates/ft-kernel-cpu/src/lib.rs` (commit
//! `d971cc5d`) and Doctrine #3 from `/dp/franken_ocr/src/simd/scalar.rs` (tight bounds-free scalar
//! micro-tiles and branchless IEEE-754 `f32` polynomials that LLVM auto-vectorizes across x86_64
//! SSE2/AVX2, arm64 NEON, and `wasm32` SIMD128 without hand-written intrinsics).
//!
//! # Exactness & Determinism
//!
//! Every output element `(row, col)` accumulates over ascending `depth in 0..k` via strict
//! IEEE-754 `f32` multiply-and-add (`acc += x * w`), bit-identical to the scalar reference dot
//! product regardless of row count `m`, tile boundary, or Rayon chunk partitioning.

/// Output rows held simultaneously in registers (`4 × 8 = 32` `f32` accumulators = 8 XMM / 4 YMM / 8 v128).
pub const MR: usize = 4;
/// Output columns held simultaneously in registers (2 full v128 lanes / 1 AVX2 lane of `f32`).
pub const NR: usize = 8;

const EPILOGUE_NONE: u8 = 0;
const EPILOGUE_ADD_RESIDUAL: u8 = 1;
const EPILOGUE_SILU: u8 = 2;
const EPILOGUE_GELU: u8 = 3;

/// Branchless, pure-IEEE-754 `f32` `exp(z)` for `z <= 0.0` (`<= 3 ULP`, zero `libm`/`rintf` calls,
/// auto-vectorizable on SSE2/AVX2/NEON/WASM128, bit-identical across targets, NaN-preserving).
///
/// Uses the `1.5 * 2^23` magic-constant rounding trick to compute `round_ties_even(z * log2(e))`
/// without calling `rintf` (which would block auto-vectorization on portable x86-64 SSE2), paired
/// with Cody-Waite `ln(2)` split (`LN2_HI` exact to 16 mantissa bits) and a degree-6 polynomial.
#[inline(always)]
pub(crate) fn exp_neg_f32_det(z: f32) -> f32 {
    const MAGIC: f32 = 12_582_912.0_f32; // 1.5 * 2^23 = 0x4b40_0000
    const MAGIC_BITS: u32 = 0x4b40_0000;
    const LOG2_E: f32 = std::f32::consts::LOG2_E;
    const LN2_HI: f32 = f32::from_bits(0x3f31_7200); // 0.693145751953125 (exact for |k| <= 128)
    const LN2_LO: f32 = f32::from_bits(0x35bf_be8e); // 1.428606765330187e-6

    // Branchless clamp preserving NaN (`NaN < -87.0` and `NaN > 0.0` are both false).
    let zc = if z < -87.0_f32 { -87.0_f32 } else { z };
    let zc = if zc > 0.0_f32 { 0.0_f32 } else { zc };

    let t = zc * LOG2_E + MAGIC;
    let k = t - MAGIC;
    let r = (zc - k * LN2_HI) - k * LN2_LO;

    let mut p = 1.0_f32 / 720.0_f32;
    p = p * r + (1.0_f32 / 120.0_f32);
    p = p * r + (1.0_f32 / 24.0_f32);
    p = p * r + (1.0_f32 / 6.0_f32);
    p = p * r + 0.5_f32;
    p = p * r + 1.0_f32;
    p = p * r + 1.0_f32;

    let exp_bits = t.to_bits().wrapping_sub(MAGIC_BITS).wrapping_add(127) << 23;
    let res = f32::from_bits(exp_bits) * p;
    if z < -87.0_f32 { 0.0_f32 } else { res }
}

/// Branchless pure-`f32` `SiLU(x) = x / (1 + exp(-x))` (`<= 1 ULP` over `[-20, 20]`, NaN-safe,
/// auto-vectorizable and bit-identical across x86_64/arm64/wasm32).
#[inline(always)]
pub(crate) fn silu_f32(x: f32) -> f32 {
    let e = exp_neg_f32_det(-x.abs());
    let inv = 1.0_f32 / (1.0_f32 + e);
    let sig = if x >= 0.0_f32 { inv } else { e * inv };
    x * sig
}

/// Branchless pure-`f32` exact `GELU(x) = 0.5 * x * (1 + erf(x / sqrt(2)))` via Abramowitz &
/// Stegun 7.1.26 expressed directly in `erfc(|x|/sqrt(2))` to avoid negative-tail cancellation
/// (`|err| <= 4.8e-7` over `[-20, 20]`, NaN-safe, auto-vectorizable and bit-identical).
#[inline(always)]
pub(crate) fn gelu_f32(x: f32) -> f32 {
    let a = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    // `9.5^2 = 90.25 > 87.0`, so `exp_neg_f32_det` flushes cleanly to exact `0.0` for `|x| >= 13.4`
    // (avoiding `x * erfc(6.0)` blowing up on large negative inputs like `-1e30`) while preserving NaN.
    let ac = if a > 9.5_f32 { 9.5_f32 } else { a };
    let t = 1.0_f32 / (1.0_f32 + 0.327_591_1_f32 * ac);
    let poly = ((((1.061_405_4_f32 * t - 1.453_152_f32) * t + 1.421_413_7_f32) * t
        - 0.284_496_74_f32)
        * t
        + 0.254_829_6_f32)
        * t;
    let erfc_a = poly * exp_neg_f32_det(-(ac * ac));
    let factor = if x >= 0.0_f32 {
        1.0_f32 - 0.5_f32 * erfc_a
    } else {
        0.5_f32 * erfc_a
    };
    x * factor
}

/// Branchless pure-`f32` `tanh(x)` (`|err| <= 1.2e-7`, NaN-safe, auto-vectorizable).
#[inline(always)]
pub(crate) fn tanh_f32_det(x: f32) -> f32 {
    let a = x.abs();
    let ac = if a > 10.0_f32 { 10.0_f32 } else { a };
    let e = exp_neg_f32_det(-2.0_f32 * ac);
    let big = (1.0_f32 - e) / (1.0_f32 + e);
    let a2 = ac * ac;
    let small = ac * (1.0_f32 + a2 * (-1.0_f32 / 3.0_f32 + a2 * (2.0_f32 / 15.0_f32)));
    let mag = if ac < 0.0625_f32 { small } else { big };
    mag.copysign(x)
}

#[inline(always)]
fn apply_epilogue_elem<const EPILOGUE: u8>(val: f32, dst: &mut f32) {
    match EPILOGUE {
        EPILOGUE_ADD_RESIDUAL => *dst += val,
        EPILOGUE_SILU => *dst = silu_f32(val),
        EPILOGUE_GELU => *dst = gelu_f32(val),
        _ => *dst = val,
    }
}

#[cfg(feature = "frankentorch")]
use super::ft_facade::FtWeight;

/// Pre-packed linear layer `y[m, n] = x[m, k] @ W[n, k]^T + bias[n]`.
///
/// Full `NR`-column groups are pre-packed once at weight load time into `k`-major `[n/NR, k, NR]`
/// panels so inference streams contiguous `NR`-wide slices with zero runtime repacking and zero
/// heap allocation. When the opt-in `frankentorch` feature is enabled, layers with `k, n >= 32`
/// also retain a pre-transposed `[k, n]` weight block for runtime-dispatched AVX2+FMA `sgemm`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackedLinear {
    n: usize,
    k: usize,
    n_full: usize,
    /// `n_full / NR` contiguous panels, each of length `k * NR` in `[depth * NR + col]` order.
    panels: Vec<f32>,
    /// Remainder output rows (`n - n_full`, always `0` for `W = 96` / `4W = 384`), `[rem, k]`.
    tail: Vec<f32>,
    bias: Vec<f32>,
    #[cfg(feature = "frankentorch")]
    ft: Option<FtWeight>,
}

impl PackedLinear {
    /// Packs row-major `[n, k]` `weight` and `[n]` `bias` into `k`-major `NR = 8` panels.
    ///
    /// # Panics
    /// Panics if `weight.len() != n * k` or `bias.len() != n`.
    #[must_use]
    pub fn pack(weight: &[f32], bias: &[f32], n: usize, k: usize) -> Self {
        assert_eq!(weight.len(), n * k, "PackedLinear weight must be [n, k]");
        assert_eq!(bias.len(), n, "PackedLinear bias must be [n]");
        let n_panels = n / NR;
        let n_full = n_panels * NR;
        let mut panels = vec![0.0_f32; n_panels * k * NR];
        for p in 0..n_panels {
            let panel = &mut panels[p * k * NR..(p + 1) * k * NR];
            let j0 = p * NR;
            for col in 0..NR {
                let src = &weight[(j0 + col) * k..(j0 + col + 1) * k];
                for (depth, &val) in src.iter().enumerate() {
                    panel[depth * NR + col] = val;
                }
            }
        }
        let tail = weight[n_full * k..].to_vec();
        #[cfg(feature = "frankentorch")]
        let ft = FtWeight::maybe_from_row_major(weight, n, k);
        Self {
            n,
            k,
            n_full,
            panels,
            tail,
            bias: bias.to_vec(),
            #[cfg(feature = "frankentorch")]
            ft,
        }
    }

    /// Pre-folds an upstream `LayerNorm` affine transform (`y_c = gamma_c * z_c + beta_c`) into
    /// this linear layer in `f64` before packing (`W'_oc = W_oc * gamma_c`, `b'_o = b_o + sum_c W_oc * beta_c`),
    /// matching `zhojyu/nedo/nedo/nn/fused.py::_pack_weight`/`_pack_bias`.
    ///
    /// # Panics
    /// Panics if slice dimensions disagree.
    #[must_use]
    pub fn pack_with_folded_norm(
        weight: &[f32],
        bias: &[f32],
        gamma: &[f32],
        beta: &[f32],
        n: usize,
        k: usize,
    ) -> Self {
        assert_eq!(weight.len(), n * k);
        assert_eq!(bias.len(), n);
        assert_eq!(gamma.len(), k);
        assert_eq!(beta.len(), k);
        let mut folded_w = vec![0.0_f32; n * k];
        let mut folded_b = vec![0.0_f32; n];
        for o in 0..n {
            let w_row = &weight[o * k..(o + 1) * k];
            let dst_row = &mut folded_w[o * k..(o + 1) * k];
            let mut b_acc = f64::from(bias[o]);
            for c in 0..k {
                let w_f64 = f64::from(w_row[c]);
                dst_row[c] = (w_f64 * f64::from(gamma[c])) as f32;
                b_acc += w_f64 * f64::from(beta[c]);
            }
            folded_b[o] = b_acc as f32;
        }
        Self::pack(&folded_w, &folded_b, n, k)
    }

    /// Output feature count `n`.
    #[inline]
    #[must_use]
    pub const fn out_features(&self) -> usize {
        self.n
    }

    /// Input feature count `k`.
    #[inline]
    #[must_use]
    pub const fn in_features(&self) -> usize {
        self.k
    }

    /// Bias vector `[n]`.
    #[inline]
    #[must_use]
    pub fn bias(&self) -> &[f32] {
        &self.bias
    }

    /// Pre-transposed FrankenTorch weight handle (present for layers with `k, n >= 32` when the
    /// `frankentorch` feature is enabled).
    #[cfg(feature = "frankentorch")]
    #[inline]
    pub(crate) fn ft_weight(&self) -> Option<&FtWeight> {
        self.ft.as_ref()
    }

    /// Computes `out[m, n] = x[m, k] @ W^T + bias` (overwrite mode).
    ///
    /// # Panics
    /// Panics if `x.len() != m * k` or `out.len() != m * n`.
    pub fn matmul(&self, x: &[f32], m: usize, out: &mut [f32]) {
        self.matmul_impl::<EPILOGUE_NONE>(x, m, out);
    }

    /// Computes `out[m, n] += x[m, k] @ W^T + bias` (fused residual-add mode).
    ///
    /// # Panics
    /// Panics if `x.len() != m * k` or `out.len() != m * n`.
    pub fn matmul_add_residual(&self, x: &[f32], m: usize, out: &mut [f32]) {
        self.matmul_impl::<EPILOGUE_ADD_RESIDUAL>(x, m, out);
    }

    /// Computes `out[m, n] = SiLU(x[m, k] @ W^T + bias)` with the activation fused in registers.
    ///
    /// # Panics
    /// Panics if `x.len() != m * k` or `out.len() != m * n`.
    pub fn matmul_silu(&self, x: &[f32], m: usize, out: &mut [f32]) {
        self.matmul_impl::<EPILOGUE_SILU>(x, m, out);
    }

    /// Computes `out[m, n] = GELU(x[m, k] @ W^T + bias)` with the activation fused in registers.
    ///
    /// # Panics
    /// Panics if `x.len() != m * k` or `out.len() != m * n`.
    pub fn matmul_gelu(&self, x: &[f32], m: usize, out: &mut [f32]) {
        self.matmul_impl::<EPILOGUE_GELU>(x, m, out);
    }

    fn matmul_impl<const EPILOGUE: u8>(&self, x: &[f32], m: usize, out: &mut [f32]) {
        let k = self.k;
        let n = self.n;
        assert_eq!(x.len(), m * k, "PackedLinear input length mismatch");
        assert_eq!(out.len(), m * n, "PackedLinear output length mismatch");
        if m == 0 || n == 0 {
            return;
        }

        let n_panels = self.n_full / NR;
        let m_full = m - (m % MR);

        for p in 0..n_panels {
            let j0 = p * NR;
            let panel = &self.panels[p * k * NR..(p + 1) * k * NR];
            let bias_arr: [f32; NR] = self.bias[j0..j0 + NR].try_into().expect("NR bias slice");
            let w_chunks = &panel.as_chunks::<NR>().0[..k];

            let mut i0 = 0;
            while i0 < m_full {
                accumulate_tile_mr4::<EPILOGUE>(
                    &x[i0 * k..(i0 + MR) * k],
                    w_chunks,
                    &bias_arr,
                    k,
                    n,
                    j0,
                    &mut out[i0 * n..(i0 + MR) * n],
                );
                i0 += MR;
            }
            for row in m_full..m {
                accumulate_tile_1::<EPILOGUE>(
                    &x[row * k..(row + 1) * k],
                    w_chunks,
                    &bias_arr,
                    &mut out[row * n + j0..row * n + j0 + NR],
                );
            }
        }

        // Tail columns (`n % NR`, e.g. 3-channel direction/scale output heads).
        if self.n_full < n {
            let rem = n - self.n_full;
            for row in 0..m {
                let x_row = &x[row * k..(row + 1) * k];
                let out_row = &mut out[row * n..(row + 1) * n];
                for t in 0..rem {
                    let col = self.n_full + t;
                    let w_row = &self.tail[t * k..(t + 1) * k];
                    let mut acc = 0.0_f32;
                    for (&xv, &wv) in x_row.iter().zip(w_row) {
                        acc += xv * wv;
                    }
                    apply_epilogue_elem::<EPILOGUE>(acc + self.bias[col], &mut out_row[col]);
                }
            }
        }
    }
}

/// Bounds-check-free `MR = 4, NR = 8` register-tiled micro-kernel with fused epilogue.
///
/// Pre-slicing `x0..x3` and `w_chunks` to exact length `k` allows LLVM to eliminate all inner-loop
/// bounds checks and vectorize the `NR = 8` inner FMA/mul-add lanes cleanly across SSE2, AVX2,
/// NEON, and WASM128 while preserving bit-exact ascending-`k` accumulation.
#[inline]
fn accumulate_tile_mr4<const EPILOGUE: u8>(
    x_rows: &[f32],
    w_chunks: &[[f32; NR]],
    bias: &[f32; NR],
    k: usize,
    n: usize,
    j0: usize,
    out_rows: &mut [f32],
) {
    let x0 = &x_rows[..k];
    let x1 = &x_rows[k..2 * k];
    let x2 = &x_rows[2 * k..3 * k];
    let x3 = &x_rows[3 * k..4 * k];
    let mut acc0 = [0.0_f32; NR];
    let mut acc1 = [0.0_f32; NR];
    let mut acc2 = [0.0_f32; NR];
    let mut acc3 = [0.0_f32; NR];

    for depth in 0..k {
        let w = &w_chunks[depth];
        let a0 = x0[depth];
        let a1 = x1[depth];
        let a2 = x2[depth];
        let a3 = x3[depth];
        for c in 0..NR {
            let wc = w[c];
            acc0[c] += a0 * wc;
            acc1[c] += a1 * wc;
            acc2[c] += a2 * wc;
            acc3[c] += a3 * wc;
        }
    }

    let accs = [&acc0, &acc1, &acc2, &acc3];
    for (row, slots) in accs.iter().enumerate() {
        let dst = &mut out_rows[row * n + j0..row * n + j0 + NR];
        for c in 0..NR {
            apply_epilogue_elem::<EPILOGUE>(slots[c] + bias[c], &mut dst[c]);
        }
    }
}

#[inline]
fn accumulate_tile_1<const EPILOGUE: u8>(
    x_row: &[f32],
    w_chunks: &[[f32; NR]],
    bias: &[f32; NR],
    dst: &mut [f32],
) {
    let mut acc = [0.0_f32; NR];
    for (&a0, w) in x_row.iter().zip(w_chunks) {
        for c in 0..NR {
            acc[c] += a0 * w[c];
        }
    }
    for c in 0..NR {
        apply_epilogue_elem::<EPILOGUE>(acc[c] + bias[c], &mut dst[c]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_core::det;

    fn scalar_ref(x: &[f32], w: &[f32], b: &[f32], m: usize, k: usize, n: usize) -> Vec<f32> {
        let mut out = vec![0.0_f32; m * n];
        for r in 0..m {
            for c in 0..n {
                let mut acc = 0.0_f32;
                for d in 0..k {
                    acc += x[r * k + d] * w[c * k + d];
                }
                out[r * n + c] = acc + b[c];
            }
        }
        out
    }

    fn det_vec(len: usize, seed: u64) -> Vec<f32> {
        let mut s = seed | 1;
        (0..len)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                ((s >> 40) as f32 / 2048.0) - 0.5
            })
            .collect()
    }

    #[test]
    fn packed_matches_scalar_bit_for_bit() {
        for (idx, &(m, k, n)) in [
            (1, 9, 96),
            (4, 9, 96),
            (7, 96, 384),
            (16, 384, 96),
            (5, 96, 3),
            (13, 17, 13),
        ]
        .iter()
        .enumerate()
        {
            let x = det_vec(m * k, 0x100 + idx as u64);
            let w = det_vec(n * k, 0x200 + idx as u64);
            let b = det_vec(n, 0x300 + idx as u64);
            let packed = PackedLinear::pack(&w, &b, n, k);
            let want = scalar_ref(&x, &w, &b, m, k, n);

            let mut got = vec![0.0_f32; m * n];
            packed.matmul(&x, m, &mut got);
            for (i, (a, e)) in got.iter().zip(&want).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    e.to_bits(),
                    "matmul shape ({m},{k},{n}) elem {i}: {a} vs {e}"
                );
            }

            let mut got_silu = vec![0.0_f32; m * n];
            packed.matmul_silu(&x, m, &mut got_silu);
            for (i, (&a, &e)) in got_silu.iter().zip(&want).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    silu_f32(e).to_bits(),
                    "matmul_silu shape ({m},{k},{n}) elem {i}"
                );
            }

            let mut got_gelu = vec![0.0_f32; m * n];
            packed.matmul_gelu(&x, m, &mut got_gelu);
            for (i, (&a, &e)) in got_gelu.iter().zip(&want).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    gelu_f32(e).to_bits(),
                    "matmul_gelu shape ({m},{k},{n}) elem {i}"
                );
            }

            let base = det_vec(m * n, 0x400 + idx as u64);
            let mut got_res = base.clone();
            packed.matmul_add_residual(&x, m, &mut got_res);
            for (i, ((&a, &e), &b0)) in got_res.iter().zip(&want).zip(&base).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    (b0 + e).to_bits(),
                    "matmul_add_residual shape ({m},{k},{n}) elem {i}"
                );
            }
        }
    }

    #[test]
    fn branchless_f32_activations_match_f64_reference_and_preserve_nan() {
        let mut max_silu = 0.0_f64;
        let mut max_gelu = 0.0_f64;
        let mut max_tanh = 0.0_f64;
        for step in -2000..=2000 {
            let x = (step as f32) * 0.01_f32;
            let xd = f64::from(x);
            let ref_silu = xd / (1.0 + det::exp(-xd));
            let ref_gelu = 0.5 * xd * (1.0 + det::erf(xd * std::f64::consts::FRAC_1_SQRT_2));
            let ref_tanh = det::tanh(xd);
            max_silu = max_silu.max((f64::from(silu_f32(x)) - ref_silu).abs());
            max_gelu = max_gelu.max((f64::from(gelu_f32(x)) - ref_gelu).abs());
            max_tanh = max_tanh.max((f64::from(tanh_f32_det(x)) - ref_tanh).abs());
        }
        assert!(max_silu < 3e-6, "max silu err {max_silu}");
        assert!(max_gelu < 1e-6, "max gelu err {max_gelu}");
        assert!(max_tanh < 5e-7, "max tanh err {max_tanh}");

        assert!(silu_f32(f32::NAN).is_nan());
        assert!(gelu_f32(f32::NAN).is_nan());
        assert!(tanh_f32_det(f32::NAN).is_nan());
        assert_eq!(exp_neg_f32_det(0.0), 1.0);
        assert_eq!(exp_neg_f32_det(-1000.0), 0.0);
        assert_eq!(silu_f32(-1e30), 0.0);
        assert_eq!(gelu_f32(-1e30), 0.0);
    }
}
