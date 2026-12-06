//! Pure-safe (`#![forbid(unsafe_code)]`), pre-packed register-tiled `f32` GEMM (`MR = 4, NR = 8`).
//!
//! Provenance: adapted to safe slice-based pre-packed form from
//! `/dp/frankentts/crates/ftts-kernels/src/packed_gemm.rs` (`MR = 4, NR = 8` ascending-`k`
//! register-tiled `f32` GEMM, itself ported from `franken_numpy`), combined with the row-split
//! thread-invariance invariant from `/dp/frankentorch/crates/ft-kernel-cpu/src/lib.rs` (commit
//! `3f2a2cf6`) and Doctrine #3 from `/dp/franken_ocr/src/simd/scalar.rs` (tight scalar micro-tiles
//! that LLVM auto-vectorizes across x86_64, arm64, and `wasm32` without hand-written intrinsics).
//!
//! # Exactness & Determinism
//!
//! Every output element `(row, col)` accumulates over ascending `depth in 0..k` via strict
//! IEEE-754 `f32` multiply-and-add (`acc += x * w`), bit-identical to the scalar reference dot
//! product regardless of row count `m`, tile boundary, or Rayon chunk partitioning.

/// Output rows held simultaneously in registers (`4 × 8 = 32` `f32` accumulators = 8 v128 regs).
pub const MR: usize = 4;
/// Output columns held simultaneously in registers (2 full v128 lanes / 1 AVX2 lane of `f32`).
pub const NR: usize = 8;

/// Pre-packed linear layer `y[m, n] = x[m, k] @ W[n, k]^T + bias[n]`.
///
/// Full `NR`-column groups are pre-packed once at weight load time into `k`-major `[n/NR, k, NR]`
/// panels so inference streams contiguous `NR`-wide slices with zero runtime repacking and zero
/// heap allocation.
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
        Self {
            n,
            k,
            n_full,
            panels,
            tail,
            bias: bias.to_vec(),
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

    /// Computes `out[m, n] = x[m, k] @ W^T + bias` (overwrite mode).
    ///
    /// # Panics
    /// Panics if `x.len() != m * k` or `out.len() != m * n`.
    pub fn matmul(&self, x: &[f32], m: usize, out: &mut [f32]) {
        self.matmul_impl::<false>(x, m, out);
    }

    /// Computes `out[m, n] += x[m, k] @ W^T + bias` (fused residual-add mode).
    ///
    /// # Panics
    /// Panics if `x.len() != m * k` or `out.len() != m * n`.
    pub fn matmul_add_residual(&self, x: &[f32], m: usize, out: &mut [f32]) {
        self.matmul_impl::<true>(x, m, out);
    }

    fn matmul_impl<const ADD_RESIDUAL: bool>(&self, x: &[f32], m: usize, out: &mut [f32]) {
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

            let mut i0 = 0;
            while i0 < m_full {
                accumulate_tile::<MR, ADD_RESIDUAL>(
                    &x[i0 * k..(i0 + MR) * k],
                    panel,
                    &bias_arr,
                    k,
                    n,
                    j0,
                    &mut out[i0 * n..(i0 + MR) * n],
                );
                i0 += MR;
            }
            for row in m_full..m {
                accumulate_tile::<1, ADD_RESIDUAL>(
                    &x[row * k..(row + 1) * k],
                    panel,
                    &bias_arr,
                    k,
                    n,
                    j0,
                    &mut out[row * n..(row + 1) * n],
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
                    for depth in 0..k {
                        acc += x_row[depth] * w_row[depth];
                    }
                    let val = acc + self.bias[col];
                    if ADD_RESIDUAL {
                        out_row[col] += val;
                    } else {
                        out_row[col] = val;
                    }
                }
            }
        }
    }
}

#[inline]
fn accumulate_tile<const ROWS: usize, const ADD_RESIDUAL: bool>(
    x_rows: &[f32],
    panel: &[f32],
    bias: &[f32; NR],
    k: usize,
    n: usize,
    j0: usize,
    out_rows: &mut [f32],
) {
    let mut acc = [[0.0_f32; NR]; ROWS];
    for (depth, w_chunk) in panel.chunks_exact(NR).enumerate().take(k) {
        let w: &[f32; NR] = w_chunk.try_into().expect("NR weight chunk");
        for (row, slots) in acc.iter_mut().enumerate() {
            let xv = x_rows[row * k + depth];
            for c in 0..NR {
                slots[c] += xv * w[c];
            }
        }
    }
    for (row, slots) in acc.iter().enumerate() {
        let dst = &mut out_rows[row * n + j0..row * n + j0 + NR];
        if ADD_RESIDUAL {
            for c in 0..NR {
                dst[c] += slots[c] + bias[c];
            }
        } else {
            for c in 0..NR {
                dst[c] = slots[c] + bias[c];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let mut got = vec![0.0_f32; m * n];
            packed.matmul(&x, m, &mut got);
            let want = scalar_ref(&x, &w, &b, m, k, n);
            for (i, (a, e)) in got.iter().zip(&want).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    e.to_bits(),
                    "shape ({m},{k},{n}) elem {i}: {a} vs {e}"
                );
            }
        }
    }
}
