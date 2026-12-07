//! Single-chokepoint FrankenTorch (`ft-kernel-cpu`) GEMM facade for NeDO neural inference.
//!
//! Only this module imports `ft_core` / `ft_kernel_cpu` (following the single-chokepoint rule).
//! Routes large NeDO tile GEMMs (`m >= 8, k >= 32, n >= 32` — 98.9% of `LearnedOptimizer` FLOPs)
//! through [`ft_kernel_cpu::matmul_tensor_contiguous_f32_into`] on pre-transposed `[K, N]` weights
//! and worker-resident reusable output buffers (`reused_output == true`), unlocking runtime-dispatched
//! AVX2+FMA (`matrixmultiply::sgemm` `KernelFmaAvx2`) plus automatic MXCSR denormal-flush restoration
//! (`set_mxcsr_default`) on portable `x86-64` binaries while keeping `ftx-drape` `#![forbid(unsafe_code)]`.
//!
//! # Equivalence Tier
//! Hardware FMA (`KernelFmaAvx2`) rounds once per multiply-add rather than twice; outputs stay
//! thread-count-invariant (fixed k-accumulation per element regardless of row tiling) and match
//! pinned PyTorch `2026-12-05.pt` within `<= 1e-5` (verified by `nedo_conformance --features frankentorch`),
//! while differing at the `~1e-6` ULP level from the pure-safe SSE2/WASM kernel.

use ft_core::{DType, Device, TensorMeta};

/// Minimum `(k, n)` dimensions routed to FrankenTorch `sgemm_reused_output`; smaller layers
/// (`enc0` with `k=9`, `dir2`/`scale2` with `n=3`) run directly on `PackedLinear` with zero
/// packing overhead.
pub(crate) const FT_MIN_KN: usize = 32;

/// Pre-transposed `[K, N]` weight matrix and pre-built `TensorMeta` for zero-alloc steady-state
/// `ft_kernel_cpu::matmul_tensor_contiguous_f32_into` calls.
#[derive(Clone, Debug)]
pub(crate) struct FtWeight {
    k: usize,
    n: usize,
    weight_t: Vec<f32>,
    rhs_meta: TensorMeta,
}

impl PartialEq for FtWeight {
    fn eq(&self, other: &Self) -> bool {
        self.k == other.k && self.n == other.n && self.weight_t == other.weight_t
    }
}

impl FtWeight {
    /// Builds a pre-transposed `[k, n]` weight matrix from row-major `[n, k]` weights when the
    /// shape clears [`FT_MIN_KN`].
    #[must_use]
    pub(crate) fn maybe_from_row_major(weight_nk: &[f32], n: usize, k: usize) -> Option<Self> {
        if k < FT_MIN_KN || n < FT_MIN_KN {
            return None;
        }
        debug_assert_eq!(weight_nk.len(), n * k);
        let mut weight_t = vec![0.0_f32; k * n];
        for o in 0..n {
            let src = &weight_nk[o * k..(o + 1) * k];
            for d in 0..k {
                weight_t[d * n + o] = src[d];
            }
        }
        let rhs_meta = TensorMeta::from_shape(vec![k, n], DType::F32, Device::Cpu);
        Some(Self {
            k,
            n,
            weight_t,
            rhs_meta,
        })
    }

    /// Computes `out[m, n] = x[m, k] @ W^T` into a reusable worker-local `Vec<f32>` without
    /// reallocating or re-zeroing on steady-state tiles (`reused_output == true`).
    #[inline]
    pub(crate) fn matmul_into(
        &self,
        x: &[f32],
        m: usize,
        lhs_cache: &FtTileMeta,
        out: &mut Vec<f32>,
    ) {
        debug_assert_eq!(x.len(), m * self.k);
        if let Some(meta) = lhs_cache.get(m, self.k) {
            ft_kernel_cpu::matmul_tensor_contiguous_f32_into(
                out,
                x,
                &self.weight_t,
                meta,
                &self.rhs_meta,
            )
            .expect("validated NeDO FrankenTorch GEMM shapes");
        } else {
            let meta = TensorMeta::from_shape(vec![m, self.k], DType::F32, Device::Cpu);
            ft_kernel_cpu::matmul_tensor_contiguous_f32_into(
                out,
                x,
                &self.weight_t,
                &meta,
                &self.rhs_meta,
            )
            .expect("validated NeDO FrankenTorch GEMM shapes");
        }
    }
}

/// Per-worker cached `TensorMeta` descriptors for full vertex tiles (`m == tile_v`, `k in {w, 4*w}`),
/// avoiding per-tile `Vec<usize>` heap allocations inside the hot loop.
pub(crate) struct FtTileMeta {
    tile_v: usize,
    w: usize,
    meta_w: TensorMeta,
    meta_4w: TensorMeta,
}

impl FtTileMeta {
    #[must_use]
    pub(crate) fn new(tile_v: usize, w: usize) -> Self {
        Self {
            tile_v,
            w,
            meta_w: TensorMeta::from_shape(vec![tile_v, w], DType::F32, Device::Cpu),
            meta_4w: TensorMeta::from_shape(vec![tile_v, 4 * w], DType::F32, Device::Cpu),
        }
    }

    #[inline]
    fn get(&self, m: usize, k: usize) -> Option<&TensorMeta> {
        if m == self.tile_v {
            if k == self.w {
                return Some(&self.meta_w);
            }
            if k == 4 * self.w {
                return Some(&self.meta_4w);
            }
        }
        None
    }
}

/// Chooses an L2-resident, load-balanced vertex tile height for FrankenTorch `sgemm` calls.
///
/// Balances three hardware constraints simultaneously:
/// 1. Amortizes `matrixmultiply::sgemm`'s per-call `B` panel packing across `32..=168` rows.
/// 2. Keeps per-worker `mlp_4w` (`tile_v * 4 * w * 4 B`) within `<= 256 KiB` (fits inside L2
///    alongside packed `B`).
/// 3. Keeps every tile call strictly below `ft_kernel_cpu`'s `PAR_MIN_FLOPS` (`16.78M` FMAs) so
///    outer 2-dispatch tile parallelism never triggers nested Rayon contention, and rounds tile
///    count to an integer multiple of `rayon::current_num_threads()` so no worker idles on a
///    short final wave.
#[must_use]
pub(crate) fn choose_ft_tile_v(n: usize, w: usize) -> usize {
    let threads = rayon::current_num_threads().max(1);
    let max_by_l2 = (65_536 / (4 * w).max(1)).max(16);
    let max_by_flops = (14_000_000 / (4 * w * w).max(1)).max(16);
    let cap = (max_by_l2.min(max_by_flops) / 8 * 8).max(16);
    let tiles_per_thread = n.div_ceil(threads * cap).max(1);
    let total_tiles = threads * tiles_per_thread;
    let per_tile = n.div_ceil(total_tiles).div_ceil(8) * 8;
    per_tile.clamp(16, cap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nedo::packed_gemm::PackedLinear;

    #[test]
    fn ft_weight_matches_packed_linear_and_preserves_default_mxcsr() {
        let m = 32;
        let k = 96;
        let n = 384;
        let x: Vec<f32> = (0..m * k)
            .map(|i| (((i * 17) % 97) as f32 - 48.0) * 0.02)
            .collect();
        let w: Vec<f32> = (0..n * k)
            .map(|i| (((i * 31) % 89) as f32 - 44.0) * 0.02)
            .collect();
        let b = vec![0.0_f32; n];

        let packed = PackedLinear::pack(&w, &b, n, k);
        let mut ref_out = vec![0.0_f32; m * n];
        packed.matmul(&x, m, &mut ref_out);

        let ft_w = FtWeight::maybe_from_row_major(&w, n, k).expect("large enough for ft");
        let cache = FtTileMeta::new(m, k);
        let mut ft_out = vec![0.0_f32; m * n];
        ft_w.matmul_into(&x, m, &cache, &mut ft_out);

        // Verify MXCSR FTZ/DAZ restoration prevents denormal-flush leaks into cloth physics!
        assert_eq!(
            ft_kernel_cpu::read_mxcsr(),
            0x1f80,
            "FrankenTorch sgemm must restore default MXCSR (0x1F80)"
        );

        let max_err = ref_out
            .iter()
            .zip(&ft_out)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_err < 1e-5,
            "FtWeight vs PackedLinear max_err {max_err} >= 1e-5"
        );
    }
}
