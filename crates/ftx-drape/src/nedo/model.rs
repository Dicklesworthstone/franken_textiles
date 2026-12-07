//! Deterministic pure-Rust mega-fused forward pass of `LearnedOptimizer`
//! (`zhojyu/nedo/nedo/nn/network.py`).
//!
//! # Mega-Fused Hyper-Kernel Architecture
//! - **2-stage L1-resident vertex-tile pipeline** (`TILE_V = 16` vertices/tile): NeDO (`D = 1`)
//!   has only ONE cross-vertex data dependency (`norm1 -> 1-ring CSR mean`); every other op is
//!   strictly vertex-local. Collapsing the 12 per-layer passes into `1 + D` parallel vertex-tile
//!   dispatches eliminates the `[N, 4W]` heap buffer completely and keeps the `16 × 4W` MLP
//!   activation tile (`24 KiB` at `W = 96`) resident in L1d cache between `mlp0_folded` and `mlp2`.
//! - **Pre-packed register-tiled GEMM** ([`super::packed_gemm::PackedLinear`]) with pre-folded
//!   `LayerNorm` affine weights (`zhojyu/nedo/nedo/nn/fused.py`) and fused in-register `SiLU` /
//!   `GELU` / residual-add epilogues.
//! - **Branchless deterministic `f32` activations** (`exp_neg_f32_det`, `silu_f32`, `gelu_f32`,
//!   `tanh_f32_det`) and native `f32` `LayerNorm` / CSR neighbor mean (matching PyTorch `float32`
//!   and `/dp/frankentorch`'s `layer_norm_forward_f32`), keeping native debug, native release,
//!   `--features parallel`, and `wasm32-unknown-unknown` bit-identical.

use std::ops::Range;

use ftx_core::{Refusal, RefusalCode, Vec3, det};

#[cfg(feature = "frankentorch")]
use super::ft_facade::{choose_ft_tile_v, ensure_pool_configured, with_worker_tile};
use super::graph::MeshGraph;
use super::packed_gemm::tanh_f32_det;
#[cfg(feature = "frankentorch")]
use super::packed_gemm::{gelu_f32, silu_f32};
use super::weights::{INPUT_DIM, NedoWeights};
use crate::par;

const F32_TINY: f64 = f32::MIN_POSITIVE as f64; // 2^-126 = 1.1754943508222875e-38
/// Exact `sqrt(f32::MIN_POSITIVE) = 2^-63`, matching upstream `sqrt(clamp(mean(g^2), min=tiny))`.
const F32_TINY_SQRT: f64 = f64::from_bits((1023 - 63) << 52);
/// Vertices processed per L1-resident mega-fused tile (exact multiple of `MR = 4` and `SGEMM MR = 8`).
/// At `W = 96`, the `mlp_4w` tile (`16 × 384 × 4 B = 24 KiB`) + `buf_w` (`6 KiB`) fits inside a
/// 32 KiB L1 data cache while yielding 8 tiles at `N = 121` for clean 4–8T load balancing.
const TILE_V: usize = 16;
/// Stack-backed tile width threshold (covers the pinned `W = 96` checkpoint with zero worker allocs).
const STACK_W: usize = 96;

/// Coordinate-frame adapter between FrankenTextiles (z-up, wearer facing `-y`) and NeDO's
/// upstream checkpoint training convention (y-up, gravity along `-y`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxisFrame {
    /// Exact zero-rounding SO(3) rotation (`det = +1`): `(x, y, z)_ftx <-> (x, z, -y)_nedo`,
    /// mapping FrankenTextiles's `-z` gravity cleanly onto NeDO's `-y` training axis while
    /// preserving Euclidean norms, dot products, and gradient RMS bit-identically.
    #[default]
    YUpCanonical,
    /// Identity mapping `(x, y, z) <-> (x, y, z)` for direct upstream parity oracle fixtures.
    Identity,
}

impl AxisFrame {
    /// Maps a 3D vector from FrankenTextiles world coordinates into the network's input frame.
    #[inline]
    #[must_use]
    pub const fn to_network(self, v: Vec3) -> [f64; 3] {
        match self {
            Self::YUpCanonical => [v.x, v.z, -v.y],
            Self::Identity => [v.x, v.y, v.z],
        }
    }

    /// Maps a 3D vector from the network's output frame back into FrankenTextiles world coordinates.
    #[inline]
    #[must_use]
    pub const fn from_network(self, v: [f64; 3]) -> Vec3 {
        match self {
            Self::YUpCanonical => Vec3::new(v[0], -v[2], v[1]),
            Self::Identity => Vec3::new(v[0], v[1], v[2]),
        }
    }

    /// Maps a per-vertex free-DOF mask `[free_x, free_y, free_z]` into the network's input frame.
    #[inline]
    #[must_use]
    pub const fn free_to_network(self, free: [bool; 3]) -> [bool; 3] {
        match self {
            Self::YUpCanonical => [free[0], free[2], free[1]],
            Self::Identity => free,
        }
    }
}

/// Recurrent optimizer state carried across NeDO iterations and time steps.
///
/// Supports both single-garment (`component_ranges = [0..N]`) and multi-layer outfit solves
/// (one independent `log_scale` per component range, matching Paper Algorithm 1).
#[derive(Clone, Debug, PartialEq)]
pub struct NedoHistory {
    /// Masked raw gradients from the previous iteration (in the network's canonical frame).
    pub last_gradient: Vec<[f64; 3]>,
    /// Actual applied (post-truncation) displacements from the previous iteration (network frame).
    pub last_update: Vec<[f64; 3]>,
    /// Per-component multiplicative log-step scales `[lx, ly, lz]`.
    pub log_scale: Vec<[f64; 3]>,
    /// Contiguous non-overlapping vertex ranges partitioning `0..num_verts`.
    component_ranges: Vec<Range<usize>>,
}

impl NedoHistory {
    /// Allocates zeroed initial history for `num_verts` vertices as a single component.
    #[must_use]
    pub fn zeros(num_verts: usize, initial_scale: f64) -> Self {
        let log_s = det::ln(initial_scale.max(F32_TINY));
        Self {
            last_gradient: vec![[0.0; 3]; num_verts],
            last_update: vec![[0.0; 3]; num_verts],
            log_scale: vec![[log_s; 3]],
            // Intentional single-component partition covering 0..num_verts.
            component_ranges: std::iter::once(0..num_verts).collect(),
        }
    }

    /// Allocates zeroed initial history partitioned into independent component vertex ranges
    /// (e.g., separate garments in a multi-layer outfit).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] if ranges do not form a non-empty partition of `0..num_verts`.
    pub fn zeros_with_components(
        num_verts: usize,
        initial_scale: f64,
        ranges: Vec<Range<usize>>,
    ) -> Result<Self, Refusal> {
        validate_component_ranges(num_verts, &ranges)?;
        let log_s = det::ln(initial_scale.max(F32_TINY));
        let count = ranges.len();
        Ok(Self {
            last_gradient: vec![[0.0; 3]; num_verts],
            last_update: vec![[0.0; 3]; num_verts],
            log_scale: vec![[log_s; 3]; count],
            component_ranges: ranges,
        })
    }

    /// Vertex count of this history state.
    #[must_use]
    pub fn num_verts(&self) -> usize {
        self.last_gradient.len()
    }

    /// Component vertex ranges partitioning `0..num_verts`.
    #[must_use]
    pub fn component_ranges(&self) -> &[Range<usize>] {
        &self.component_ranges
    }

    /// Updates `last_update` with the actual post-truncation displacement (in FrankenTextiles world
    /// coordinates), converted into `frame`.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] on length mismatch.
    pub fn record_applied_update(
        &mut self,
        applied_world: &[Vec3],
        frame: AxisFrame,
    ) -> Result<(), Refusal> {
        if applied_world.len() != self.last_update.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "applied update length must match NeDO history vertex count",
            ));
        }
        for (dst, &u) in self.last_update.iter_mut().zip(applied_world) {
            *dst = frame.to_network(u);
        }
        Ok(())
    }

    /// Zeroes `last_update` while retaining `log_scale` and `last_gradient`.
    pub fn clear_last_update(&mut self) {
        self.last_update.fill([0.0; 3]);
    }

    /// Damps every component's `log_scale` by `delta`, clamping above `ln(f32::MIN_POSITIVE)`.
    pub fn damp_log_scale(&mut self, delta: f64) {
        let floor = det::ln(F32_TINY);
        for ls in &mut self.log_scale {
            for axis in ls.iter_mut() {
                *axis = (*axis + delta).max(floor);
            }
        }
    }
}

/// Validates that `ranges` partition `0..num_verts` cleanly without gaps or overlaps.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] on empty ranges or non-contiguous partition.
pub fn validate_component_ranges(num_verts: usize, ranges: &[Range<usize>]) -> Result<(), Refusal> {
    if ranges.is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "NeDO component ranges must not be empty",
        ));
    }
    let mut cursor = 0usize;
    for r in ranges {
        if r.start != cursor || r.end < r.start || r.end > num_verts {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "NeDO component range {}..{} must contiguously partition 0..{num_verts}",
                    r.start, r.end
                ),
            ));
        }
        if r.is_empty() && num_verts > 0 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "NeDO component range must be non-empty",
            ));
        }
        cursor = r.end;
    }
    if cursor != num_verts {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!("NeDO component ranges ended at {cursor}, expected {num_verts}"),
        ));
    }
    Ok(())
}

/// Preallocated scratch buffers reused across NeDO iterations (zero steady-state heap allocations;
/// `[N, 4W]` MLP activations live strictly in L1-resident vertex tiles rather than heap RAM).
///
/// Cloning produces an empty [`NedoScratch::default()`] because every field is purely ephemeral
/// per-iteration scratch: transactional `Solver::clone()` snapshots never copy megabytes of dead
/// buffers, while `Solver::run_transactional_trial` transfers live buffers directly into the trial.
#[derive(Debug, Default)]
pub struct NedoScratch {
    raw_grad: Vec<[f64; 3]>,
    free_net: Vec<[bool; 3]>,
    vert_comp: Vec<usize>,
    hidden: Vec<f32>,
    aux_w: Vec<f32>,
    norm_out: Vec<f32>,
    dir_raw: Vec<f32>,
    pooled_f64: Vec<f64>,
    pooled_f32: Vec<f32>,
    scale_mid: Vec<f32>,
}

impl Clone for NedoScratch {
    #[inline]
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl NedoScratch {
    /// Ensures every internal buffer is sized for `(num_verts, width)`.
    pub fn ensure(&mut self, num_verts: usize, width: usize) {
        let nw = num_verts * width;
        if self.raw_grad.len() != num_verts {
            self.raw_grad.resize(num_verts, [0.0; 3]);
            self.free_net.resize(num_verts, [false; 3]);
            self.vert_comp.resize(num_verts, 0);
            self.dir_raw.resize(num_verts * 3, 0.0);
        }
        if self.hidden.len() != nw {
            self.hidden.resize(nw, 0.0);
            self.aux_w.resize(nw, 0.0);
            self.norm_out.resize(nw, 0.0);
        }
        if self.pooled_f64.len() != width {
            self.pooled_f64.resize(width, 0.0);
            self.pooled_f32.resize(width, 0.0);
            self.scale_mid.resize(width, 0.0);
        }
    }
}

/// Per-worker L1-resident tile workspace for Stage 1 (zero heap allocation for `W <= 96`).
#[allow(clippy::large_enum_variant)]
enum Stage1Tile {
    Stack {
        feat: [f32; TILE_V * INPUT_DIM],
        mid: [f32; TILE_V * STACK_W],
    },
    Heap {
        feat: [f32; TILE_V * INPUT_DIM],
        mid: Vec<f32>,
    },
}

impl Stage1Tile {
    fn new(w: usize) -> Self {
        if w <= STACK_W {
            Self::Stack {
                feat: [0.0_f32; TILE_V * INPUT_DIM],
                mid: [0.0_f32; TILE_V * STACK_W],
            }
        } else {
            Self::Heap {
                feat: [0.0_f32; TILE_V * INPUT_DIM],
                mid: vec![0.0_f32; TILE_V * w],
            }
        }
    }

    #[inline]
    fn slices(&mut self, m: usize, w: usize) -> (&mut [f32], &mut [f32]) {
        match self {
            Self::Stack { feat, mid } => (&mut feat[..m * INPUT_DIM], &mut mid[..m * w]),
            Self::Heap { feat, mid } => (&mut feat[..m * INPUT_DIM], &mut mid[..m * w]),
        }
    }
}

/// Per-worker L1-resident tile workspace for Stage 2 (`30 KiB` total at `W = 96`, zero heap
/// allocation for `W <= 96`).
#[allow(clippy::large_enum_variant)]
enum Stage2Tile {
    Stack {
        buf_w: [f32; TILE_V * STACK_W],
        mlp_4w: [f32; TILE_V * 4 * STACK_W],
    },
    Heap {
        buf_w: Vec<f32>,
        mlp_4w: Vec<f32>,
    },
}

impl Stage2Tile {
    fn new(w: usize) -> Self {
        if w <= STACK_W {
            Self::Stack {
                buf_w: [0.0_f32; TILE_V * STACK_W],
                mlp_4w: [0.0_f32; TILE_V * 4 * STACK_W],
            }
        } else {
            Self::Heap {
                buf_w: vec![0.0_f32; TILE_V * w],
                mlp_4w: vec![0.0_f32; TILE_V * 4 * w],
            }
        }
    }

    #[inline]
    fn slices(&mut self, m: usize, w: usize) -> (&mut [f32], &mut [f32]) {
        let mw = m * w;
        let m4w = mw * 4;
        match self {
            Self::Stack { buf_w, mlp_4w } => (&mut buf_w[..mw], &mut mlp_4w[..m4w]),
            Self::Heap { buf_w, mlp_4w } => (&mut buf_w[..mw], &mut mlp_4w[..m4w]),
        }
    }
}

#[inline(always)]
fn soft_clip(v: f64) -> f32 {
    // Clamp in f64 before f32 cast so extreme unnormalized ratios (e.g. 1e12) saturate cleanly
    // to +-10.0 without casting to f32::INFINITY (`tanh(10.0) == 1.0` in f32).
    let scaled = (v * 0.1).clamp(-10.0, 10.0) as f32;
    10.0_f32 * tanh_f32_det(scaled)
}

/// Standardize `src` to zero-mean / unit-variance in native `f32` (matching PyTorch `float32`
/// `F.layer_norm` and `/dp/frankentorch`'s `layer_norm_forward_f32`, without affine `γ, β`, which
/// are pre-folded into the downstream `PackedLinear` layer in `f64`).
#[inline]
fn standardize_row_f32(src: &[f32], eps: f32, dst: &mut [f32]) {
    let inv_w = 1.0_f32 / (src.len() as f32);
    let mut sum = 0.0_f32;
    for &x in src {
        sum += x;
    }
    let mean = sum * inv_w;
    let mut var_sum = 0.0_f32;
    for &x in src {
        let d = x - mean;
        var_sum += d * d;
    }
    let inv_std = 1.0_f32 / (var_sum * inv_w + eps).sqrt();
    for (d, &s) in dst.iter_mut().zip(src) {
        *d = (s - mean) * inv_std;
    }
}

/// Full `LayerNorm(x; γ, β, eps)` in native `f32` used before graph neighbor aggregation (`norm1`).
#[inline]
fn layer_norm_affine_row_f32(src: &[f32], gamma: &[f32], beta: &[f32], eps: f32, dst: &mut [f32]) {
    let inv_w = 1.0_f32 / (src.len() as f32);
    let mut sum = 0.0_f32;
    for &x in src {
        sum += x;
    }
    let mean = sum * inv_w;
    let mut var_sum = 0.0_f32;
    for &x in src {
        let d = x - mean;
        var_sum += d * d;
    }
    let inv_std = 1.0_f32 / (var_sum * inv_w + eps).sqrt();
    for (((d, &s), &g), &b) in dst.iter_mut().zip(src).zip(gamma).zip(beta) {
        *d = ((s - mean) * inv_std) * g + b;
    }
}

/// Reduces an 8-lane SIMD accumulator deterministically in fixed lane order.
#[cfg(feature = "frankentorch")]
#[inline(always)]
fn hsum8_f32(a: [f32; 8]) -> f32 {
    ((a[0] + a[4]) + (a[1] + a[5])) + ((a[2] + a[6]) + (a[3] + a[7]))
}

#[cfg(feature = "frankentorch")]
#[allow(clippy::too_many_arguments)]
#[inline]
fn bias_and_layer_norm_affine_rows_f32(
    tmp: &[f32],
    bias: &[f32],
    gamma: &[f32],
    beta: &[f32],
    eps: f32,
    w: usize,
    hidden_dst: &mut [f32],
    aux_dst: &mut [f32],
) {
    let inv_w = 1.0_f32 / (w as f32);
    let n8 = (w / 8) * 8;
    for ((t_row, h_row), a_row) in tmp
        .chunks_exact(w)
        .zip(hidden_dst.chunks_exact_mut(w))
        .zip(aux_dst.chunks_exact_mut(w))
    {
        let mut s8 = [0.0_f32; 8];
        let mut j = 0;
        while j < n8 {
            let t = &t_row[j..j + 8];
            let b = &bias[j..j + 8];
            let h = &mut h_row[j..j + 8];
            for k in 0..8 {
                let v = t[k] + b[k];
                h[k] = v;
                s8[k] += v;
            }
            j += 8;
        }
        let mut sum = hsum8_f32(s8);
        for k in n8..w {
            let v = t_row[k] + bias[k];
            h_row[k] = v;
            sum += v;
        }
        let mean = sum * inv_w;
        let mut v8 = [0.0_f32; 8];
        j = 0;
        while j < n8 {
            let h = &h_row[j..j + 8];
            for k in 0..8 {
                let d = h[k] - mean;
                v8[k] += d * d;
            }
            j += 8;
        }
        let mut var_sum = hsum8_f32(v8);
        for &v in &h_row[n8..w] {
            let d = v - mean;
            var_sum += d * d;
        }
        let inv_std = 1.0_f32 / (var_sum * inv_w + eps).sqrt();
        j = 0;
        while j < n8 {
            let h = &h_row[j..j + 8];
            let g = &gamma[j..j + 8];
            let b = &beta[j..j + 8];
            let a = &mut a_row[j..j + 8];
            for k in 0..8 {
                a[k] = ((h[k] - mean) * inv_std) * g[k] + b[k];
            }
            j += 8;
        }
        for k in n8..w {
            a_row[k] = ((h_row[k] - mean) * inv_std) * gamma[k] + beta[k];
        }
    }
}

/// Fused residual-add + bias + standardization with 8-way lane-parallel reductions (zero-alloc
/// tile adaptation of `/dp/frankentorch`'s `add_layer_norm_forward_f32` pattern).
#[cfg(feature = "frankentorch")]
#[inline]
fn add_bias_residual_and_standardize_rows_f32(
    tmp: &[f32],
    bias: &[f32],
    eps: f32,
    w: usize,
    hidden_inout: &mut [f32],
    z_dst: &mut [f32],
) {
    let inv_w = 1.0_f32 / (w as f32);
    let n8 = (w / 8) * 8;
    for ((t_row, h_row), z_row) in tmp
        .chunks_exact(w)
        .zip(hidden_inout.chunks_exact_mut(w))
        .zip(z_dst.chunks_exact_mut(w))
    {
        let mut s8 = [0.0_f32; 8];
        let mut j = 0;
        while j < n8 {
            let t = &t_row[j..j + 8];
            let b = &bias[j..j + 8];
            let h = &mut h_row[j..j + 8];
            for k in 0..8 {
                let v = h[k] + (t[k] + b[k]);
                h[k] = v;
                s8[k] += v;
            }
            j += 8;
        }
        let mut sum = hsum8_f32(s8);
        for k in n8..w {
            let v = h_row[k] + (t_row[k] + bias[k]);
            h_row[k] = v;
            sum += v;
        }
        let mean = sum * inv_w;
        let mut v8 = [0.0_f32; 8];
        j = 0;
        while j < n8 {
            let h = &h_row[j..j + 8];
            for k in 0..8 {
                let d = h[k] - mean;
                v8[k] += d * d;
            }
            j += 8;
        }
        let mut var_sum = hsum8_f32(v8);
        for &v in &h_row[n8..w] {
            let d = v - mean;
            var_sum += d * d;
        }
        let inv_std = 1.0_f32 / (var_sum * inv_w + eps).sqrt();
        j = 0;
        while j < n8 {
            let h = &h_row[j..j + 8];
            let z = &mut z_row[j..j + 8];
            for k in 0..8 {
                z[k] = (h[k] - mean) * inv_std;
            }
            j += 8;
        }
        for k in n8..w {
            z_row[k] = (h_row[k] - mean) * inv_std;
        }
    }
}

/// Final-block fused residual-add + bias + standardization with read-only `hidden_in`:
/// materializes `hidden_in + (tmp + bias)` directly into `z_dst` and normalizes in place (mirror
/// of `/dp/frankentorch`'s `add_layer_norm_forward_f32`), eliminating the dead writeback to
/// `scratch.hidden` on the last block.
#[cfg(feature = "frankentorch")]
#[inline]
fn add_bias_residual_and_standardize_readonly_rows_f32(
    tmp: &[f32],
    bias: &[f32],
    hidden_in: &[f32],
    eps: f32,
    w: usize,
    z_dst: &mut [f32],
) {
    let inv_w = 1.0_f32 / (w as f32);
    let n8 = (w / 8) * 8;
    for ((t_row, h_row), z_row) in tmp
        .chunks_exact(w)
        .zip(hidden_in.chunks_exact(w))
        .zip(z_dst.chunks_exact_mut(w))
    {
        let mut s8 = [0.0_f32; 8];
        let mut j = 0;
        while j < n8 {
            let t = &t_row[j..j + 8];
            let b = &bias[j..j + 8];
            let h = &h_row[j..j + 8];
            let z = &mut z_row[j..j + 8];
            for k in 0..8 {
                let v = h[k] + (t[k] + b[k]);
                z[k] = v;
                s8[k] += v;
            }
            j += 8;
        }
        let mut sum = hsum8_f32(s8);
        for k in n8..w {
            let v = h_row[k] + (t_row[k] + bias[k]);
            z_row[k] = v;
            sum += v;
        }
        let mean = sum * inv_w;
        let mut v8 = [0.0_f32; 8];
        j = 0;
        while j < n8 {
            let z = &z_row[j..j + 8];
            for k in 0..8 {
                let d = z[k] - mean;
                v8[k] += d * d;
            }
            j += 8;
        }
        let mut var_sum = hsum8_f32(v8);
        for &v in &z_row[n8..w] {
            let d = v - mean;
            var_sum += d * d;
        }
        let inv_std = 1.0_f32 / (var_sum * inv_w + eps).sqrt();
        j = 0;
        while j < n8 {
            for v in &mut z_row[j..j + 8] {
                *v = (*v - mean) * inv_std;
            }
            j += 8;
        }
        for v in &mut z_row[n8..w] {
            *v = (*v - mean) * inv_std;
        }
    }
}

#[cfg(feature = "frankentorch")]
#[allow(clippy::too_many_arguments)]
#[inline]
fn add_bias_residual_and_layer_norm_affine_rows_f32(
    tmp: &[f32],
    bias: &[f32],
    gamma: &[f32],
    beta: &[f32],
    eps: f32,
    w: usize,
    hidden_inout: &mut [f32],
    aux_dst: &mut [f32],
) {
    let inv_w = 1.0_f32 / (w as f32);
    let n8 = (w / 8) * 8;
    for ((t_row, h_row), a_row) in tmp
        .chunks_exact(w)
        .zip(hidden_inout.chunks_exact_mut(w))
        .zip(aux_dst.chunks_exact_mut(w))
    {
        let mut s8 = [0.0_f32; 8];
        let mut j = 0;
        while j < n8 {
            let t = &t_row[j..j + 8];
            let b = &bias[j..j + 8];
            let h = &mut h_row[j..j + 8];
            for k in 0..8 {
                let v = h[k] + (t[k] + b[k]);
                h[k] = v;
                s8[k] += v;
            }
            j += 8;
        }
        let mut sum = hsum8_f32(s8);
        for k in n8..w {
            let v = h_row[k] + (t_row[k] + bias[k]);
            h_row[k] = v;
            sum += v;
        }
        let mean = sum * inv_w;
        let mut v8 = [0.0_f32; 8];
        j = 0;
        while j < n8 {
            let h = &h_row[j..j + 8];
            for k in 0..8 {
                let d = h[k] - mean;
                v8[k] += d * d;
            }
            j += 8;
        }
        let mut var_sum = hsum8_f32(v8);
        for &v in &h_row[n8..w] {
            let d = v - mean;
            var_sum += d * d;
        }
        let inv_std = 1.0_f32 / (var_sum * inv_w + eps).sqrt();
        j = 0;
        while j < n8 {
            let h = &h_row[j..j + 8];
            let g = &gamma[j..j + 8];
            let b = &beta[j..j + 8];
            let a = &mut a_row[j..j + 8];
            for k in 0..8 {
                a[k] = ((h[k] - mean) * inv_std) * g[k] + b[k];
            }
            j += 8;
        }
        for k in n8..w {
            a_row[k] = ((h_row[k] - mean) * inv_std) * gamma[k] + beta[k];
        }
    }
}

#[cfg(feature = "frankentorch")]
#[inline]
fn add_bias_gelu_inplace_f32(buf: &mut [f32], bias: &[f32], cols: usize) {
    let n8 = (cols / 8) * 8;
    for row in buf.chunks_exact_mut(cols) {
        let mut j = 0;
        while j < n8 {
            let r = &mut row[j..j + 8];
            let b = &bias[j..j + 8];
            for k in 0..8 {
                r[k] = gelu_f32(r[k] + b[k]);
            }
            j += 8;
        }
        for k in n8..cols {
            row[k] = gelu_f32(row[k] + bias[k]);
        }
    }
}

#[cfg(feature = "frankentorch")]
#[inline]
fn add_bias_silu_inplace_f32(buf: &mut [f32], bias: &[f32], cols: usize) {
    let n8 = (cols / 8) * 8;
    for row in buf.chunks_exact_mut(cols) {
        let mut j = 0;
        while j < n8 {
            let r = &mut row[j..j + 8];
            let b = &bias[j..j + 8];
            for k in 0..8 {
                r[k] = silu_f32(r[k] + b[k]);
            }
            j += 8;
        }
        for k in n8..cols {
            row[k] = silu_f32(row[k] + bias[k]);
        }
    }
}

/// 1-ring CSR neighbor mean for vertices `v0..v0+m` in native `f32`, writing directly into
/// L1-resident `mean_tile[m * w]`.
///
/// Register-tiles 8 channels at a time across all neighbors of each vertex before writing once to
/// `mean_tile`, preserving the exact ascending-neighbor IEEE-754 summation order (0 ULP diff).
#[inline]
fn csr_neighbor_mean_tile_f32(
    graph: &MeshGraph,
    normed: &[f32],
    v0: usize,
    m: usize,
    w: usize,
    mean_tile: &mut [f32],
) {
    let n8 = (w / 8) * 8;
    for (local_v, dst) in mean_tile[..m * w].chunks_exact_mut(w).enumerate() {
        let i = v0 + local_v;
        let nbrs = graph.neighbors(i);
        let inv_deg = graph.inv_degree(i) as f32;
        if let Some((&first, rest)) = nbrs.split_first() {
            let f_base = (first as usize) * w;
            let mut j = 0;
            while j < n8 {
                let f_slice = &normed[f_base + j..f_base + j + 8];
                let mut acc = [
                    f_slice[0], f_slice[1], f_slice[2], f_slice[3], f_slice[4], f_slice[5],
                    f_slice[6], f_slice[7],
                ];
                for &nbr in rest {
                    let base = (nbr as usize) * w + j;
                    let s = &normed[base..base + 8];
                    for k in 0..8 {
                        acc[k] += s[k];
                    }
                }
                let out = &mut dst[j..j + 8];
                for k in 0..8 {
                    out[k] = acc[k] * inv_deg;
                }
                j += 8;
            }
            for k in n8..w {
                let mut acc = normed[f_base + k];
                for &nbr in rest {
                    acc += normed[(nbr as usize) * w + k];
                }
                dst[k] = acc * inv_deg;
            }
        } else {
            dst.fill(0.0_f32);
        }
    }
}

fn free_rms_range(raw_grad: &[[f64; 3]], free_net: &[[bool; 3]], range: Range<usize>) -> f64 {
    let mut peak = 0.0_f64;
    let mut free_count = 0usize;
    for i in range.clone() {
        for a in 0..3 {
            if free_net[i][a] {
                free_count += 1;
                let av = raw_grad[i][a].abs();
                if av > peak {
                    peak = av;
                }
            }
        }
    }
    let scale_div = if peak > 0.0 { peak } else { 1.0 };
    let mut sq_sum = 0.0_f64;
    for i in range {
        for &g in &raw_grad[i] {
            let s = g / scale_div;
            sq_sum += s * s;
        }
    }
    let count = free_count.max(1) as f64;
    (peak * (sq_sum / count).sqrt()).max(F32_TINY_SQRT)
}

/// Runs one deterministic `LearnedOptimizer` forward pass over `gradient_world`, updating
/// `history.last_gradient`, `history.log_scale`, and returning the raw predicted displacements
/// (in FrankenTextiles world coordinates).
///
/// Callers that truncate the update (via DAT/ACCD) MUST subsequently call
/// [`NedoHistory::record_applied_update`] with the actual applied displacement so the next
/// iteration receives truncated displacement history (matching `nedo/solver/solver.py:163`).
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] on shape mismatch; [`RefusalCode::NonFinite`] if any input
/// gradient, predicted log-scale, or predicted update is non-finite.
pub fn forward_step(
    weights: &NedoWeights,
    graph: &MeshGraph,
    gradient_world: &[Vec3],
    free_mask_world: &[[bool; 3]],
    frame: AxisFrame,
    history: &mut NedoHistory,
    scratch: &mut NedoScratch,
) -> Result<Vec<Vec3>, Refusal> {
    let n = graph.num_verts();
    if gradient_world.len() != n || free_mask_world.len() != n || history.num_verts() != n {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "NeDO forward_step length mismatch: graph={n}, grad={}, free={}, history={}",
                gradient_world.len(),
                free_mask_world.len(),
                history.num_verts()
            ),
        ));
    }
    if n == 0 {
        return Ok(Vec::new());
    }

    let w = weights.width();
    let eps = weights.layer_norm_eps() as f32;
    scratch.ensure(n, w);

    // 1. Rotate gradients & free-DOF masks into canonical network frame, masking fixed axes to 0.
    for i in 0..n {
        let g = gradient_world[i];
        if !g.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                format!("NeDO input gradient at vertex {i} is non-finite"),
            ));
        }
        let g_net = frame.to_network(g);
        let f_net = frame.free_to_network(free_mask_world[i]);
        scratch.free_net[i] = f_net;
        scratch.raw_grad[i] = [
            if f_net[0] { g_net[0] } else { 0.0 },
            if f_net[1] { g_net[1] } else { 0.0 },
            if f_net[2] { g_net[2] } else { 0.0 },
        ];
    }

    // 2. Per-component overflow-safe RMS and previous update scales (kept in f64 for wide dynamic range).
    let num_comp = history.component_ranges.len();
    let mut comp_rms = Vec::with_capacity(num_comp);
    let mut comp_upd_scale = Vec::with_capacity(num_comp);
    for c in 0..num_comp {
        let range = history.component_ranges[c].clone();
        comp_rms.push(free_rms_range(
            &scratch.raw_grad,
            &scratch.free_net,
            range.clone(),
        ));
        for slot in &mut scratch.vert_comp[range] {
            *slot = c;
        }
        let ls = history.log_scale[c];
        let mut us = [0.0_f64; 3];
        for a in 0..3 {
            let e = det::exp(ls[a]);
            if !e.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("NeDO history log_scale overflowed exp({})", ls[a]),
                ));
            }
            us[a] = e.max(F32_TINY);
        }
        comp_upd_scale.push(us);
    }

    // 3–4. Run Stage 1 (encoder + norm1) and Stage 2 (graph blocks + output norm + direction head).
    // When `--features frankentorch` is enabled and `W >= FT_MIN_KN` (true for the pinned W=96
    // model), route the 5 heavy GEMMs (98.9% of FLOPs) through `ft_facade` (runtime-dispatched
    // AVX2+FMA `sgemm_reused_output` + MXCSR restore) using L2-resident load-balanced tiles.
    #[cfg(feature = "frankentorch")]
    let ran_ft = if let (Some(enc2_ft), Some(dir0_ft)) =
        (weights.enc2.ft_weight(), weights.dir0_folded.ft_weight())
    {
        ensure_pool_configured();
        let tile_v = choose_ft_tile_v(n, w);
        let tail_m = n % tile_v;
        let tile_w = tile_v * w;
        let tile_dir = tile_v * 3;
        {
            let raw_grad = &scratch.raw_grad;
            let free_net = &scratch.free_net;
            let vert_comp = &scratch.vert_comp;
            let last_grad = &history.last_gradient;
            let last_upd = &history.last_update;
            let enc0 = &weights.enc0;
            let enc2_bias = weights.enc2.bias();
            let blk0 = &weights.blocks[0];

            par::for_each_chunk_zip2_init_mut(
                &mut scratch.hidden,
                tile_w,
                &mut scratch.aux_w,
                tile_w,
                || (),
                |(), chunk_idx, hidden_chunk, aux_chunk| {
                    let m = hidden_chunk.len() / w;
                    let v0 = chunk_idx * tile_v;
                    with_worker_tile(tile_v, tail_m, w, |tile| {
                        {
                            let feat_slice = &mut tile.feat[..m * INPUT_DIM];
                            let mid_slice = &mut tile.buf_w[..m * w];

                            for (local_v, feat) in feat_slice
                                .as_chunks_mut::<INPUT_DIM>()
                                .0
                                .iter_mut()
                                .enumerate()
                            {
                                let i = v0 + local_v;
                                let c = vert_comp[i];
                                let inv_rms = 1.0 / comp_rms[c];
                                let us = comp_upd_scale[c];
                                let inv_us = [1.0 / us[0], 1.0 / us[1], 1.0 / us[2]];
                                let fm = free_net[i];
                                for a in 0..3 {
                                    feat[a] = soft_clip(raw_grad[i][a] * inv_rms);
                                    let lg = if fm[a] { last_grad[i][a] } else { 0.0 };
                                    let lu = if fm[a] { last_upd[i][a] } else { 0.0 };
                                    feat[3 + a] = soft_clip(lg * inv_rms);
                                    feat[6 + a] = soft_clip(lu * inv_us[a]);
                                }
                            }

                            enc0.matmul_silu(feat_slice, m, mid_slice);
                        }
                        let (tmp_w, _) = tile.matmul_from_buf_to_w_with_buf(enc2_ft, m, w);
                        bias_and_layer_norm_affine_rows_f32(
                            tmp_w,
                            enc2_bias,
                            &blk0.norm1_w,
                            &blk0.norm1_b,
                            eps,
                            w,
                            hidden_chunk,
                            aux_chunk,
                        );
                    });
                },
            );
        }

        let num_blocks = weights.blocks.len();
        for b in 0..num_blocks {
            let blk = &weights.blocks[b];
            let next_blk = weights.blocks.get(b + 1);
            let norm_in = &scratch.aux_w;
            let proj_ft = blk.proj.ft_weight().expect("proj ft_weight when W >= 32");
            let mlp0_ft = blk
                .mlp0_folded
                .ft_weight()
                .expect("mlp0 ft_weight when W >= 32");
            let mlp2_ft = blk.mlp2.ft_weight().expect("mlp2 ft_weight when W >= 32");
            let w4 = 4 * w;

            if let Some(nb) = next_blk {
                par::for_each_chunk_zip2_init_mut(
                    &mut scratch.hidden,
                    tile_w,
                    &mut scratch.norm_out,
                    tile_w,
                    || (),
                    |(), chunk_idx, hidden_chunk, next_aux_chunk| {
                        let m = hidden_chunk.len() / w;
                        let v0 = chunk_idx * tile_v;
                        with_worker_tile(tile_v, tail_m, w, |tile| {
                            csr_neighbor_mean_tile_f32(
                                graph,
                                norm_in,
                                v0,
                                m,
                                w,
                                &mut tile.buf_w[..m * w],
                            );
                            let (tmp_w, buf_w) = tile.matmul_from_buf_to_w_with_buf(proj_ft, m, w);
                            add_bias_residual_and_standardize_rows_f32(
                                tmp_w,
                                blk.proj.bias(),
                                eps,
                                w,
                                hidden_chunk,
                                buf_w,
                            );
                            let mlp_4w = tile.matmul_from_buf_to_4w(mlp0_ft, m, w);
                            add_bias_gelu_inplace_f32(
                                &mut mlp_4w[..m * w4],
                                blk.mlp0_folded.bias(),
                                w4,
                            );
                            let tmp_w = tile.matmul_from_4w_to_w(mlp2_ft, m, w4);
                            add_bias_residual_and_layer_norm_affine_rows_f32(
                                &tmp_w[..m * w],
                                blk.mlp2.bias(),
                                &nb.norm1_w,
                                &nb.norm1_b,
                                eps,
                                w,
                                hidden_chunk,
                                next_aux_chunk,
                            );
                        });
                    },
                );
                std::mem::swap(&mut scratch.aux_w, &mut scratch.norm_out);
            } else {
                let dir0_bias = weights.dir0_folded.bias();
                let dir2 = &weights.dir2;
                par::for_each_chunk_zip3_init_mut(
                    &mut scratch.hidden,
                    tile_w,
                    &mut scratch.norm_out,
                    tile_w,
                    &mut scratch.dir_raw,
                    tile_dir,
                    || (),
                    |(), chunk_idx, hidden_chunk, norm_out_chunk, dir_raw_chunk| {
                        let m = hidden_chunk.len() / w;
                        let v0 = chunk_idx * tile_v;
                        with_worker_tile(tile_v, tail_m, w, |tile| {
                            csr_neighbor_mean_tile_f32(
                                graph,
                                norm_in,
                                v0,
                                m,
                                w,
                                &mut tile.buf_w[..m * w],
                            );
                            let (tmp_w, buf_w) = tile.matmul_from_buf_to_w_with_buf(proj_ft, m, w);
                            add_bias_residual_and_standardize_rows_f32(
                                tmp_w,
                                blk.proj.bias(),
                                eps,
                                w,
                                hidden_chunk,
                                buf_w,
                            );
                            let mlp_4w = tile.matmul_from_buf_to_4w(mlp0_ft, m, w);
                            add_bias_gelu_inplace_f32(
                                &mut mlp_4w[..m * w4],
                                blk.mlp0_folded.bias(),
                                w4,
                            );
                            let tmp_w = tile.matmul_from_4w_to_w(mlp2_ft, m, w4);
                            add_bias_residual_and_standardize_readonly_rows_f32(
                                &tmp_w[..m * w],
                                blk.mlp2.bias(),
                                hidden_chunk,
                                eps,
                                w,
                                norm_out_chunk,
                            );
                            let tmp_w = tile.matmul_w(dir0_ft, norm_out_chunk, m);
                            add_bias_silu_inplace_f32(&mut tmp_w[..m * w], dir0_bias, w);
                            dir2.matmul(&tmp_w[..m * w], m, dir_raw_chunk);
                        });
                    },
                );
            }
        }
        true
    } else {
        false
    };
    #[cfg(not(feature = "frankentorch"))]
    let ran_ft = false;

    if !ran_ft {
        // 3. MEGA-FUSED STAGE 1 (pure-safe L1-tiled kernel, 1 parallel dispatch):
        //    features[m, 9] -> enc0+SiLU -> mid[m, W] (L1) -> enc2 -> hidden[m, W] -> blk[0].norm1 -> aux_w[m, W].
        {
            let raw_grad = &scratch.raw_grad;
            let free_net = &scratch.free_net;
            let vert_comp = &scratch.vert_comp;
            let last_grad = &history.last_gradient;
            let last_upd = &history.last_update;
            let enc0 = &weights.enc0;
            let enc2 = &weights.enc2;
            let blk0 = &weights.blocks[0];
            let tile_w = TILE_V * w;

            par::for_each_chunk_zip2_init_mut(
                &mut scratch.hidden,
                tile_w,
                &mut scratch.aux_w,
                tile_w,
                || Stage1Tile::new(w),
                |tile, chunk_idx, hidden_chunk, aux_chunk| {
                    let m = hidden_chunk.len() / w;
                    let v0 = chunk_idx * TILE_V;
                    let (feat_tile, mid_tile) = tile.slices(m, w);

                    for (local_v, feat) in feat_tile
                        .as_chunks_mut::<INPUT_DIM>()
                        .0
                        .iter_mut()
                        .enumerate()
                    {
                        let i = v0 + local_v;
                        let c = vert_comp[i];
                        let inv_rms = 1.0 / comp_rms[c];
                        let us = comp_upd_scale[c];
                        let inv_us = [1.0 / us[0], 1.0 / us[1], 1.0 / us[2]];
                        let fm = free_net[i];
                        for a in 0..3 {
                            feat[a] = soft_clip(raw_grad[i][a] * inv_rms);
                            let lg = if fm[a] { last_grad[i][a] } else { 0.0 };
                            let lu = if fm[a] { last_upd[i][a] } else { 0.0 };
                            feat[3 + a] = soft_clip(lg * inv_rms);
                            feat[6 + a] = soft_clip(lu * inv_us[a]);
                        }
                    }

                    enc0.matmul_silu(feat_tile, m, mid_tile);
                    enc2.matmul(mid_tile, m, hidden_chunk);

                    for (h_row, a_row) in hidden_chunk
                        .chunks_exact(w)
                        .zip(aux_chunk.chunks_exact_mut(w))
                    {
                        layer_norm_affine_row_f32(h_row, &blk0.norm1_w, &blk0.norm1_b, eps, a_row);
                    }
                },
            );
        }

        // 4. MEGA-FUSED STAGE 2 (pure-safe L1-tiled kernel, 1 parallel dispatch per block):
        let num_blocks = weights.blocks.len();
        for b in 0..num_blocks {
            let blk = &weights.blocks[b];
            let next_blk = weights.blocks.get(b + 1);
            let tile_w = TILE_V * w;
            let tile_dir = TILE_V * 3;
            let norm_in = &scratch.aux_w;

            if let Some(nb) = next_blk {
                par::for_each_chunk_zip2_init_mut(
                    &mut scratch.hidden,
                    tile_w,
                    &mut scratch.norm_out,
                    tile_w,
                    || Stage2Tile::new(w),
                    |tile, chunk_idx, hidden_chunk, next_aux_chunk| {
                        let m = hidden_chunk.len() / w;
                        let v0 = chunk_idx * TILE_V;
                        let (buf_w, mlp_4w) = tile.slices(m, w);

                        csr_neighbor_mean_tile_f32(graph, norm_in, v0, m, w, buf_w);
                        blk.proj.matmul_add_residual(buf_w, m, hidden_chunk);
                        for (h_row, z_row) in
                            hidden_chunk.chunks_exact(w).zip(buf_w.chunks_exact_mut(w))
                        {
                            standardize_row_f32(h_row, eps, z_row);
                        }
                        blk.mlp0_folded.matmul_gelu(buf_w, m, mlp_4w);
                        blk.mlp2.matmul_add_residual(mlp_4w, m, hidden_chunk);
                        for (h_row, a_row) in hidden_chunk
                            .chunks_exact(w)
                            .zip(next_aux_chunk.chunks_exact_mut(w))
                        {
                            layer_norm_affine_row_f32(h_row, &nb.norm1_w, &nb.norm1_b, eps, a_row);
                        }
                    },
                );
                std::mem::swap(&mut scratch.aux_w, &mut scratch.norm_out);
            } else {
                let dir0 = &weights.dir0_folded;
                let dir2 = &weights.dir2;
                par::for_each_chunk_zip3_init_mut(
                    &mut scratch.hidden,
                    tile_w,
                    &mut scratch.norm_out,
                    tile_w,
                    &mut scratch.dir_raw,
                    tile_dir,
                    || Stage2Tile::new(w),
                    |tile, chunk_idx, hidden_chunk, norm_out_chunk, dir_raw_chunk| {
                        let m = hidden_chunk.len() / w;
                        let v0 = chunk_idx * TILE_V;
                        let (buf_w, mlp_4w) = tile.slices(m, w);

                        csr_neighbor_mean_tile_f32(graph, norm_in, v0, m, w, buf_w);
                        blk.proj.matmul_add_residual(buf_w, m, hidden_chunk);
                        for (h_row, z_row) in
                            hidden_chunk.chunks_exact(w).zip(buf_w.chunks_exact_mut(w))
                        {
                            standardize_row_f32(h_row, eps, z_row);
                        }
                        blk.mlp0_folded.matmul_gelu(buf_w, m, mlp_4w);
                        blk.mlp2.matmul_add_residual(mlp_4w, m, hidden_chunk);

                        for (h_row, n_row) in hidden_chunk
                            .chunks_exact(w)
                            .zip(norm_out_chunk.chunks_exact_mut(w))
                        {
                            standardize_row_f32(h_row, eps, n_row);
                        }
                        dir0.matmul_silu(norm_out_chunk, m, buf_w);
                        dir2.matmul(buf_w, m, dir_raw_chunk);
                    },
                );
            }
        }
    }

    // 5. Per-component canonical f64 mean pool of standardized `norm_out` -> scale0_folded -> SiLU -> scale2.
    //    Notice: `mean_i(γ ⊙ z_i + β) = γ ⊙ mean_i(z_i) + β`, so pre-folding `output_norm` into
    //    `scale0_folded` is algebraically exact (`zhojyu/nedo/nedo/nn/fused.py:250-251`).
    let mut new_scales = Vec::with_capacity(num_comp);
    let mut scale_out = [0.0_f32; 3];
    for c in 0..num_comp {
        let range = history.component_ranges[c].clone();
        let inv_count = 1.0 / (range.len() as f64);
        scratch.pooled_f64.fill(0.0);
        for i in range {
            let row = &scratch.norm_out[i * w..(i + 1) * w];
            for (acc, &v) in scratch.pooled_f64.iter_mut().zip(row) {
                *acc += f64::from(v);
            }
        }
        for (dst, &acc) in scratch.pooled_f32.iter_mut().zip(&scratch.pooled_f64) {
            *dst = (acc * inv_count) as f32;
        }
        weights
            .scale0_folded
            .matmul_silu(&scratch.pooled_f32, 1, &mut scratch.scale_mid);
        weights.scale2.matmul(&scratch.scale_mid, 1, &mut scale_out);

        let mut new_ls = [0.0_f64; 3];
        let mut exp_ls = [0.0_f64; 3];
        for a in 0..3 {
            let ctrl = 2.0 * det::tanh(0.5 * f64::from(scale_out[a])) - 1.0;
            let ls = history.log_scale[c][a] + ctrl;
            let sc = det::exp(ls);
            if !ls.is_finite() || !sc.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("NeDO scale head produced non-finite log_scale {ls}"),
                ));
            }
            new_ls[a] = ls;
            exp_ls[a] = sc;
        }
        history.log_scale[c] = new_ls;
        new_scales.push(exp_ls);
    }

    // 6. Combine exp(log_scale) * tanh(dir_raw), update history, rotate back to world frame.
    let mut updates_world = Vec::with_capacity(n);
    for i in 0..n {
        let sc = new_scales[scratch.vert_comp[i]];
        let d0 = f64::from(tanh_f32_det(scratch.dir_raw[3 * i]));
        let d1 = f64::from(tanh_f32_det(scratch.dir_raw[3 * i + 1]));
        let d2 = f64::from(tanh_f32_det(scratch.dir_raw[3 * i + 2]));
        let upd_net = [sc[0] * d0, sc[1] * d1, sc[2] * d2];
        if !upd_net[0].is_finite() || !upd_net[1].is_finite() || !upd_net[2].is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                format!("NeDO predicted update at vertex {i} is non-finite"),
            ));
        }
        history.last_gradient[i] = scratch.raw_grad[i];
        history.last_update[i] = upd_net;
        updates_world.push(frame.from_network(upd_net));
    }

    Ok(updates_world)
}
