//! Single-chokepoint FrankenTorch (`ft-kernel-cpu`) GEMM facade for NeDO neural inference and
//! supernodal sparse LDLT Schur-complement updates.
//!
//! Only this module imports `ft_core` / `ft_kernel_cpu` (following the single-chokepoint rule).
//! Routes large NeDO tile GEMMs (`k >= 32, n >= 32` — 98.9% of `LearnedOptimizer` FLOPs)
//! through [`ft_kernel_cpu::matmul_tensor_contiguous_f32_into`] on pre-transposed `[K, N]` weights
//! and worker-resident reusable output buffers (`reused_output == true`), unlocking runtime-dispatched
//! AVX2+FMA (`matrixmultiply::sgemm` `KernelFmaAvx2`) plus automatic MXCSR denormal-flush restoration
//! (`set_mxcsr_default`) on portable `x86-64` binaries while keeping `ftx-drape` `#![forbid(unsafe_code)]`.
//!
//! # Zero-Allocation Steady State
//! Worker tile scratch buffers (`feat`, `buf_w`, full + tail `tmp_w` / `mlp_4w`, cached `TensorMeta`)
//! are kept in a bounded per-thread cache (`<= 2 MiB` per thread) via [`with_worker_tile`],
//! eliminating per-call heap allocations and zero-fills on both full tiles and uneven mesh tail
//! tiles while keeping buffers hot in each core's private L2 cache across Stage 1, Stage 2, and
//! consecutive NeDO iterations.
//!
//! # Equivalence Tier
//! Hardware FMA (`KernelFmaAvx2`) rounds once per multiply-add rather than twice; outputs stay
//! thread-count-invariant (fixed k-accumulation per element regardless of row tiling) and match
//! pinned PyTorch `2026-12-05.pt` within `<= 1e-5` (verified by `nedo_conformance --features frankentorch`),
//! while differing at the `~1e-6` ULP level from the pure-safe SSE2/WASM kernel.

use std::cell::RefCell;
use std::sync::Once;

use ft_core::{DType, Device, TensorMeta};

use super::weights::INPUT_DIM;

static FT_POOL_INIT: Once = Once::new();

/// Applies FrankenTorch's physical-core global Rayon pool policy (`min(16, physical_cores)`) once
/// per process before the first parallel NeDO dispatch, avoiding SMT hyperthread contention on
/// AVX2+FMA GEMMs while always deferring to explicit `RAYON_NUM_THREADS` / `FT_RAYON_WIDTH`.
#[inline]
pub(crate) fn ensure_pool_configured() {
    FT_POOL_INIT.call_once(|| {
        let _ = ft_kernel_cpu::pool::configure_global_pool();
    });
}

/// Minimum `(k, n)` dimensions routed to FrankenTorch `sgemm_reused_output`; smaller layers
/// (`enc0` with `k=9`, `dir2`/`scale2` with `n=3`) run directly on `PackedLinear` with zero
/// packing overhead.
pub(crate) const FT_MIN_KN: usize = 32;

/// Upper cap on cached `f32` elements retained per worker thread (~2 MiB). Covers full + uneven
/// tail tile buffers up to `W = 96, tile_v = 432` (`<= 457k` floats = `1.74 MiB`) while bounding
/// thread-local RAM for huge synthetic widths.
const MAX_CACHED_FLOATS: usize = 524_288;

/// Upper cap on cached `f64` elements retained per worker thread for sparse LDLT Schur-complement
/// `dgemm_bt` blocks (~2 MiB, covers `64 × 4096` blocks with zero steady-state allocations).
const MAX_SCHUR_CACHED_F64: usize = 262_144;

thread_local! {
    static FT_SCHUR_F64_CACHE: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static FT_SCHUR_PACK_CACHE: RefCell<(Vec<f64>, Vec<f64>)> =
        const { RefCell::new((Vec::new(), Vec::new())) };
}

/// Runs `f` with worker-local reusable `(l_rm, w_rm)` `Vec<f64>` pack buffers sized for
/// `(l_len, w_len)` elements, avoiding per-front heap allocations during sparse LDLT trailing
/// and Schur-complement updates.
#[inline]
pub(crate) fn with_schur_pack_f64_scratch<R>(
    l_len: usize,
    w_len: usize,
    f: impl FnOnce(&mut [f64], &mut [f64]) -> R,
) -> R {
    let mut f_opt = Some(f);
    if l_len.saturating_add(w_len) <= MAX_SCHUR_CACHED_F64 {
        let res = FT_SCHUR_PACK_CACHE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                let (l_buf, w_buf) = &mut *guard;
                if l_buf.len() < l_len {
                    l_buf.resize(l_len, 0.0);
                }
                if w_buf.len() < w_len {
                    w_buf.resize(w_len, 0.0);
                }
                f_opt
                    .take()
                    .map(|func| func(&mut l_buf[..l_len], &mut w_buf[..w_len]))
            } else {
                None
            }
        });
        if let Some(val) = res {
            return val;
        }
    }
    let mut l_fresh = vec![0.0_f64; l_len];
    let mut w_fresh = vec![0.0_f64; w_len];
    f_opt.take().expect("closure not yet invoked")(&mut l_fresh, &mut w_fresh)
}

/// Runs `f` with a worker-local reusable `Vec<f64>` scratch buffer with capacity for at least
/// `needed` elements (avoiding per-block heap allocations and redundant zero-fills before
/// [`dgemm_bt_into`], which sets the exact output length per chunk).
#[inline]
pub(crate) fn with_schur_f64_scratch<R>(needed: usize, f: impl FnOnce(&mut Vec<f64>) -> R) -> R {
    let mut f_opt = Some(f);
    if needed <= MAX_SCHUR_CACHED_F64 {
        let res = FT_SCHUR_F64_CACHE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if guard.capacity() < needed {
                    let additional = needed.saturating_sub(guard.len());
                    guard.reserve(additional);
                }
                f_opt.take().map(|func| func(&mut guard))
            } else {
                None
            }
        });
        if let Some(val) = res {
            return val;
        }
    }
    let mut fresh = Vec::with_capacity(needed);
    f_opt.take().expect("closure not yet invoked")(&mut fresh)
}

/// Computes `out[m, n] = lhs[m, k] @ rhs_nk[n, k]^T` in `f64` via FrankenTorch's runtime-dispatched
/// AVX2+FMA `dgemm_bt` (`matrixmultiply::dgemm` with automatic MXCSR `0x1F80` restoration), reusing
/// `out` without reallocating or re-zeroing when `out.len() == m * n`.
#[inline]
pub(crate) fn dgemm_bt_into(
    out: &mut Vec<f64>,
    m: usize,
    k: usize,
    n: usize,
    lhs: &[f64],
    rhs_nk: &[f64],
) {
    debug_assert_eq!(lhs.len(), m * k);
    debug_assert_eq!(rhs_nk.len(), n * k);
    ft_kernel_cpu::matmul_rhs_transposed_contiguous_f64_into(out, m, k, n, lhs, rhs_nk)
        .expect("validated FrankenTorch f64 dgemm_bt shapes");
}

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
    /// shape clears [`FT_MIN_KN`], using FrankenTorch's AVX2 8×8 blocked transpose.
    #[must_use]
    pub(crate) fn maybe_from_row_major(weight_nk: &[f32], n: usize, k: usize) -> Option<Self> {
        if k < FT_MIN_KN || n < FT_MIN_KN {
            return None;
        }
        // Configure the physical-core global Rayon pool early (at weight load time, before
        // downstream body fitting or meshing can lazily initialize Rayon to logical SMT threads).
        ensure_pool_configured();
        debug_assert_eq!(weight_nk.len(), n * k);
        let weight_t = ft_kernel_cpu::transpose_2d_f32(weight_nk, n, k);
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

/// Per-worker cached `TensorMeta` descriptors for both full vertex tiles (`m == tile_v`) and the
/// uneven mesh tail tile (`m == tail_m`, when `tail_m > 0`) for `k in {w, 4*w}`, eliminating every
/// per-tile `Vec<usize>` heap allocation inside the hot loop.
pub(crate) struct FtTileMeta {
    tile_v: usize,
    tail_m: usize,
    w: usize,
    meta_w: TensorMeta,
    meta_4w: TensorMeta,
    tail_meta_w: Option<TensorMeta>,
    tail_meta_4w: Option<TensorMeta>,
}

impl FtTileMeta {
    #[must_use]
    pub(crate) fn new(tile_v: usize, tail_m: usize, w: usize) -> Self {
        let (tail_meta_w, tail_meta_4w) = if tail_m > 0 && tail_m != tile_v {
            (
                Some(TensorMeta::from_shape(
                    vec![tail_m, w],
                    DType::F32,
                    Device::Cpu,
                )),
                Some(TensorMeta::from_shape(
                    vec![tail_m, 4 * w],
                    DType::F32,
                    Device::Cpu,
                )),
            )
        } else {
            (None, None)
        };
        Self {
            tile_v,
            tail_m,
            w,
            meta_w: TensorMeta::from_shape(vec![tile_v, w], DType::F32, Device::Cpu),
            meta_4w: TensorMeta::from_shape(vec![tile_v, 4 * w], DType::F32, Device::Cpu),
            tail_meta_w,
            tail_meta_4w,
        }
    }

    #[inline]
    fn ensure(&mut self, tile_v: usize, tail_m: usize, w: usize) {
        if self.tile_v != tile_v || self.tail_m != tail_m || self.w != w {
            *self = Self::new(tile_v, tail_m, w);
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
        } else if m == self.tail_m {
            if k == self.w {
                return self.tail_meta_w.as_ref();
            }
            if k == 4 * self.w {
                return self.tail_meta_4w.as_ref();
            }
        }
        None
    }
}

/// Unified worker-local L2-resident tile workspace shared across Stage 1, Stage 2, and repeated
/// NeDO iterations (zero allocations and zero redundant zero-fills in steady state).
///
/// Separate full-tile (`tmp_w`, `mlp_4w`) and uneven-tail (`tail_tmp_w`, `tail_mlp_4w`) output
/// buffers ensure `ft_kernel_cpu::matmul_tensor_contiguous_f32_into` sees `out.len() == out_numel`
/// (`reused_output == true`) on **every** call — preventing truncate/resize zero-fills whenever a
/// worker alternates between full tiles and the mesh tail tile.
pub(crate) struct FtWorkerTile {
    tile_v: usize,
    tail_m: usize,
    pub feat: Vec<f32>,
    pub buf_w: Vec<f32>,
    tmp_w: Vec<f32>,
    mlp_4w: Vec<f32>,
    tail_tmp_w: Vec<f32>,
    tail_mlp_4w: Vec<f32>,
    pub meta: FtTileMeta,
}

impl FtWorkerTile {
    fn new(tile_v: usize, tail_m: usize, w: usize) -> Self {
        let has_tail = tail_m > 0 && tail_m != tile_v;
        Self {
            tile_v,
            tail_m: if has_tail { tail_m } else { 0 },
            feat: vec![0.0_f32; tile_v * INPUT_DIM],
            buf_w: vec![0.0_f32; tile_v * w],
            tmp_w: vec![0.0_f32; tile_v * w],
            mlp_4w: vec![0.0_f32; tile_v * 4 * w],
            tail_tmp_w: if has_tail {
                vec![0.0_f32; tail_m * w]
            } else {
                Vec::new()
            },
            tail_mlp_4w: if has_tail {
                vec![0.0_f32; tail_m * 4 * w]
            } else {
                Vec::new()
            },
            meta: FtTileMeta::new(tile_v, tail_m, w),
        }
    }

    fn prepare(&mut self, tile_v: usize, tail_m: usize, w: usize) {
        let has_tail = tail_m > 0 && tail_m != tile_v;
        let norm_tail = if has_tail { tail_m } else { 0 };
        let feat_len = tile_v * INPUT_DIM;
        let w_len = tile_v * w;
        let w4_len = tile_v * 4 * w;
        if self.feat.len() < feat_len {
            self.feat.resize(feat_len, 0.0);
        }
        if self.buf_w.len() < w_len {
            self.buf_w.resize(w_len, 0.0);
        }
        if self.tmp_w.len() != w_len {
            self.tmp_w.resize(w_len, 0.0);
        }
        if self.mlp_4w.len() != w4_len {
            self.mlp_4w.resize(w4_len, 0.0);
        }
        if has_tail {
            let tw_len = tail_m * w;
            let tw4_len = tail_m * 4 * w;
            if self.tail_tmp_w.len() != tw_len {
                self.tail_tmp_w.resize(tw_len, 0.0);
            }
            if self.tail_mlp_4w.len() != tw4_len {
                self.tail_mlp_4w.resize(tw4_len, 0.0);
            }
        }
        self.tile_v = tile_v;
        self.tail_m = norm_tail;
        self.meta.ensure(tile_v, tail_m, w);
    }

    /// Runs `weight.matmul_into` taking external `x[m, k]` and writing into the length-matched
    /// `[m, w]` reusable output buffer (`reused_output == true` for both full and tail tiles).
    #[inline]
    pub(crate) fn matmul_w(&mut self, weight: &FtWeight, x: &[f32], m: usize) -> &mut [f32] {
        let out = if m == self.tail_m && self.tail_m > 0 {
            &mut self.tail_tmp_w
        } else {
            &mut self.tmp_w
        };
        weight.matmul_into(x, m, &self.meta, out);
        out.as_mut_slice()
    }

    /// Runs `weight.matmul_into` taking `self.buf_w[..m * w]` as LHS and writing into the
    /// length-matched `[m, w]` reusable output buffer, returning `(out, buf_w)` via split field
    /// borrow so callers can immediately standardize `out` back into `buf_w`.
    #[inline]
    pub(crate) fn matmul_from_buf_to_w_with_buf(
        &mut self,
        weight: &FtWeight,
        m: usize,
        w: usize,
    ) -> (&[f32], &mut [f32]) {
        let out = if m == self.tail_m && self.tail_m > 0 {
            &mut self.tail_tmp_w
        } else {
            &mut self.tmp_w
        };
        weight.matmul_into(&self.buf_w[..m * w], m, &self.meta, out);
        (&out[..m * w], &mut self.buf_w[..m * w])
    }

    /// Runs `weight.matmul_into` taking `self.buf_w[..m * w]` as LHS and writing into the
    /// length-matched `[m, 4*w]` reusable output buffer (`reused_output == true` for full & tail).
    #[inline]
    pub(crate) fn matmul_from_buf_to_4w(
        &mut self,
        weight: &FtWeight,
        m: usize,
        w: usize,
    ) -> &mut [f32] {
        let out = if m == self.tail_m && self.tail_m > 0 {
            &mut self.tail_mlp_4w
        } else {
            &mut self.mlp_4w
        };
        weight.matmul_into(&self.buf_w[..m * w], m, &self.meta, out);
        out.as_mut_slice()
    }

    /// Runs `weight.matmul_into` taking the length-matched `[m, 4*w]` reusable MLP buffer as LHS
    /// and writing into the length-matched `[m, w]` reusable output buffer.
    #[inline]
    pub(crate) fn matmul_from_4w_to_w(
        &mut self,
        weight: &FtWeight,
        m: usize,
        w4: usize,
    ) -> &mut [f32] {
        let use_tail = m == self.tail_m && self.tail_m > 0;
        let (x, out) = if use_tail {
            (&self.tail_mlp_4w[..m * w4], &mut self.tail_tmp_w)
        } else {
            (&self.mlp_4w[..m * w4], &mut self.tmp_w)
        };
        weight.matmul_into(x, m, &self.meta, out);
        out.as_mut_slice()
    }
}

thread_local! {
    static FT_WORKER_CACHE: RefCell<Option<FtWorkerTile>> = const { RefCell::new(None) };
}

/// Runs `f` with a worker-local reusable [`FtWorkerTile`] sized for `(tile_v, tail_m, w)`,
/// avoiding per-step heap allocations when within [`MAX_CACHED_FLOATS`].
#[inline]
pub(crate) fn with_worker_tile<R>(
    tile_v: usize,
    tail_m: usize,
    w: usize,
    f: impl FnOnce(&mut FtWorkerTile) -> R,
) -> R {
    let mut f_opt = Some(f);
    let tail_floats = if tail_m > 0 && tail_m != tile_v {
        tail_m * (5 * w)
    } else {
        0
    };
    let total_floats = tile_v * (INPUT_DIM + 6 * w) + tail_floats;
    if total_floats <= MAX_CACHED_FLOATS {
        let res = FT_WORKER_CACHE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                let tile = guard.get_or_insert_with(|| FtWorkerTile::new(tile_v, tail_m, w));
                tile.prepare(tile_v, tail_m, w);
                f_opt.take().map(|func| func(tile))
            } else {
                None
            }
        });
        if let Some(val) = res {
            return val;
        }
    }
    let mut fresh = FtWorkerTile::new(tile_v, tail_m, w);
    f_opt.take().expect("closure not yet invoked")(&mut fresh)
}

/// Chooses an L2-resident, load-balanced vertex tile height for FrankenTorch `sgemm` calls.
///
/// Balances four hardware constraints simultaneously:
/// 1. Amortizes `matrixmultiply::sgemm`'s per-call `B` panel packing across up to `432` rows at
///    `W = 96` (keeping realistic 121–1728-vertex garment meshes at 1 tile/thread on 4 cores, and
///    2500-vertex meshes at 2 L2-resident tiles/thread with `tile_v = 320`).
/// 2. Keeps per-worker `mlp_4w` (`tile_v * 4 * w * 4 B`) near L2 capacity (`<= 672 KiB` peak,
///    `<= 512 KiB` for `N = 2500`).
/// 3. Keeps every tile call strictly below `ft_kernel_cpu`'s `PAR_MIN_FLOPS` (`16.78M` FMAs) and
///    `TALL_MIN_ROWS` (`1024`) even at `MAX_WIDTH = 512`, preventing nested Rayon contention.
/// 4. Rounds tile count to an integer multiple of `rayon::current_num_threads()` (and caps at `n`
///    for small meshes `n < 16` so cached `TensorMeta` still hits).
#[must_use]
pub(crate) fn choose_ft_tile_v(n: usize, w: usize) -> usize {
    let threads = rayon::current_num_threads().max(1);
    let max_by_l2 = (172_032 / (4 * w).max(1)).max(8);
    let max_by_flops = (16_000_000 / (4 * w * w).max(1)).max(8);
    let cap = (max_by_l2.min(max_by_flops).min(1016) / 8 * 8).max(8);
    let tiles_per_thread = n.div_ceil(threads * cap).max(1);
    let total_tiles = threads * tiles_per_thread;
    let per_tile = n.div_ceil(total_tiles).div_ceil(8) * 8;
    per_tile.clamp(8, cap).min(n.max(1))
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
        let cache = FtTileMeta::new(m, 9, k);
        assert!(cache.get(9, k).is_some());
        assert!(cache.get(9, 4 * k).is_some());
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

    #[test]
    fn choose_ft_tile_v_bounds_small_meshes_and_max_width() {
        assert_eq!(choose_ft_tile_v(5, 96), 5);
        assert_eq!(choose_ft_tile_v(1, 96), 1);
        let max_w_tile = choose_ft_tile_v(1000, 512);
        assert!(
            (max_w_tile as u128) * 4 * 512 * 512 < (1u128 << 24),
            "MAX_WIDTH tile {max_w_tile} must stay strictly below ft-kernel-cpu PAR_MIN_FLOPS"
        );
    }

    #[test]
    fn worker_tile_preserves_reused_output_lengths_across_full_and_tail_tiles() {
        let k = 32;
        let w4 = 4 * k;
        let w_sq = vec![0.01_f32; k * k];
        let w_up = vec![0.01_f32; w4 * k];
        let w_dn = vec![0.01_f32; k * w4];
        let ft_sq = FtWeight::maybe_from_row_major(&w_sq, k, k).unwrap();
        let ft_up = FtWeight::maybe_from_row_major(&w_up, w4, k).unwrap();
        let ft_dn = FtWeight::maybe_from_row_major(&w_dn, k, w4).unwrap();

        with_worker_tile(16, 5, k, |tile| {
            let (out_full, buf_full) = tile.matmul_from_buf_to_w_with_buf(&ft_sq, 16, k);
            assert_eq!(out_full.len(), 16 * k);
            assert_eq!(buf_full.len(), 16 * k);
            let (out_tail, buf_tail) = tile.matmul_from_buf_to_w_with_buf(&ft_sq, 5, k);
            assert_eq!(out_tail.len(), 5 * k);
            assert_eq!(buf_tail.len(), 5 * k);
            let up_full = tile.matmul_from_buf_to_4w(&ft_up, 16, k);
            assert_eq!(up_full.len(), 16 * w4);
            let up_tail = tile.matmul_from_buf_to_4w(&ft_up, 5, k);
            assert_eq!(up_tail.len(), 5 * w4);
            let dn_full = tile.matmul_from_4w_to_w(&ft_dn, 16, w4);
            assert_eq!(dn_full.len(), 16 * k);
            let dn_tail = tile.matmul_from_4w_to_w(&ft_dn, 5, w4);
            assert_eq!(dn_tail.len(), 5 * k);
            // Both full and tail Vec lengths must remain exact so steady-state sgemm hits reused_output.
            assert_eq!(tile.tmp_w.len(), 16 * k);
            assert_eq!(tile.tail_tmp_w.len(), 5 * k);
            assert_eq!(tile.mlp_4w.len(), 16 * w4);
            assert_eq!(tile.tail_mlp_4w.len(), 5 * w4);
        });
    }

    #[test]
    fn dgemm_bt_f64_matches_reference_and_preserves_default_mxcsr() {
        let (m, k, n) = (24, 18, 36);
        let a: Vec<f64> = (0..m * k)
            .map(|i| (((i * 29) % 101) as f64 - 50.0) * 0.03)
            .collect();
        let b: Vec<f64> = (0..n * k)
            .map(|i| (((i * 43) % 97) as f64 - 48.0) * 0.03)
            .collect();
        let mut expected = vec![0.0_f64; m * n];
        for i in 0..m {
            for j in 0..n {
                let mut acc = 0.0_f64;
                for d in 0..k {
                    acc += a[i * k + d] * b[j * k + d];
                }
                expected[i * n + j] = acc;
            }
        }
        with_schur_f64_scratch(m * n, |out| {
            dgemm_bt_into(out, m, k, n, &a, &b);
            assert_eq!(
                ft_kernel_cpu::read_mxcsr(),
                0x1f80,
                "FrankenTorch dgemm_bt must restore default MXCSR (0x1F80)"
            );
            let max_err = expected
                .iter()
                .zip(out.iter())
                .map(|(x, y)| (x - y).abs())
                .fold(0.0_f64, f64::max);
            assert!(max_err < 1e-12, "dgemm_bt_into max_err {max_err} >= 1e-12");
        });
    }

    #[test]
    fn schur_pack_scratch_reuses_buffers_and_handles_over_cap() {
        let ptr1 = with_schur_pack_f64_scratch(256, 128, |l, w| {
            assert_eq!(l.len(), 256);
            assert_eq!(w.len(), 128);
            l[0] = 1.25;
            w[0] = -2.5;
            (l.as_ptr(), w.as_ptr())
        });
        let ptr2 = with_schur_pack_f64_scratch(128, 64, |l, w| {
            assert_eq!(l.len(), 128);
            assert_eq!(w.len(), 64);
            (l.as_ptr(), w.as_ptr())
        });
        assert_eq!(ptr1, ptr2, "sub-cap pack scratch must reuse TLS Vecs");

        // Over-cap sizes still work via fallback allocation without mutating TLS cache bounds.
        with_schur_pack_f64_scratch(MAX_SCHUR_CACHED_F64, 16, |l, w| {
            assert_eq!(l.len(), MAX_SCHUR_CACHED_F64);
            assert_eq!(w.len(), 16);
        });
    }
}
