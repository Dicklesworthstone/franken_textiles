//! Deterministic pure-Rust forward pass of `LearnedOptimizer` (`zhojyu/nedo/nedo/nn/network.py`).
//!
//! Uses pre-packed `MR = 4, NR = 8` register-tiled `f32` GEMM ([`super::packed_gemm::PackedLinear`],
//! lifted in safe form from `/dp/frankentts`), pre-folded `LayerNorm` affine weights
//! (`zhojyu/nedo/nedo/nn/fused.py`), zero-allocation steady-state scratch buffers, and
//! [`ftx_core::det`] transcendentals (`tanh`, `exp`, `erf`, `ln`) so native debug, native release,
//! `--features parallel`, and `wasm32-unknown-unknown` produce bit-identical updates.

use std::ops::Range;

use ftx_core::{Refusal, RefusalCode, Vec3, det};

use super::graph::MeshGraph;
use super::weights::{INPUT_DIM, MAX_WIDTH, NedoWeights};
use crate::par;

const F32_TINY: f64 = f32::MIN_POSITIVE as f64; // 1.1754943508222875e-38
const INV_SQRT2: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// Vertex chunk size for parallel row-split GEMM (multiple of `packed_gemm::MR = 4`).
const VERT_CHUNK: usize = 64;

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

/// Preallocated scratch buffers reused across NeDO iterations (zero steady-state heap allocations).
#[derive(Clone, Debug, Default)]
pub struct NedoScratch {
    raw_grad: Vec<[f64; 3]>,
    free_net: Vec<[bool; 3]>,
    vert_comp: Vec<usize>,
    features: Vec<f32>,
    hidden: Vec<f32>,
    aux_w: Vec<f32>,
    mean_w: Vec<f32>,
    mlp_4w: Vec<f32>,
    dir_raw: Vec<f32>,
    pooled_f64: Vec<f64>,
    pooled_f32: Vec<f32>,
    scale_mid: Vec<f32>,
}

impl NedoScratch {
    /// Ensures every internal buffer is sized for `(num_verts, width)`.
    pub fn ensure(&mut self, num_verts: usize, width: usize) {
        let nw = num_verts * width;
        let n4w = nw * 4;
        if self.raw_grad.len() != num_verts {
            self.raw_grad.resize(num_verts, [0.0; 3]);
            self.free_net.resize(num_verts, [false; 3]);
            self.vert_comp.resize(num_verts, 0);
            self.features.resize(num_verts * INPUT_DIM, 0.0);
            self.dir_raw.resize(num_verts * 3, 0.0);
        }
        if self.hidden.len() != nw {
            self.hidden.resize(nw, 0.0);
            self.aux_w.resize(nw, 0.0);
            self.mean_w.resize(nw, 0.0);
        }
        if self.mlp_4w.len() != n4w {
            self.mlp_4w.resize(n4w, 0.0);
        }
        if self.pooled_f64.len() != width {
            self.pooled_f64.resize(width, 0.0);
            self.pooled_f32.resize(width, 0.0);
            self.scale_mid.resize(width, 0.0);
        }
    }
}

#[inline]
fn soft_clip(v: f64) -> f32 {
    (10.0 * det::tanh(v * 0.1)) as f32
}

#[inline]
fn silu_f32(x: f32) -> f32 {
    let xd = f64::from(x);
    let y = if xd >= 0.0 {
        xd / (1.0 + det::exp(-xd))
    } else {
        let e = det::exp(xd);
        xd * (e / (1.0 + e))
    };
    y as f32
}

/// Fast deterministic `erf(x)` via Abramowitz & Stegun 7.1.26 (`|err| <= 1.5e-7`, giving
/// `|GELU err| <= 2.2e-7` — ~1 ULP in `f32`, ~80x faster than 106-bit `det::erf` double-double
/// series while remaining 100% pure-safe, zero-`libm`, and bit-identical across x86_64/arm64/wasm32).
#[inline]
fn erf_as7126_f64(x: f64) -> f64 {
    let a = x.abs();
    let y = if a >= 6.0 {
        1.0
    } else {
        let t = 1.0 / (1.0 + 0.327_591_1 * a);
        let poly =
            ((((1.061_405_429 * t - 1.453_152_027) * t + 1.421_413_741) * t - 0.284_496_736) * t
                + 0.254_829_592)
                * t;
        1.0 - poly * det::exp(-(a * a))
    };
    if x.is_sign_negative() { -y } else { y }
}

#[inline]
fn gelu_f32(x: f32) -> f32 {
    let xd = f64::from(x);
    (0.5 * xd * (1.0 + erf_as7126_f64(xd * INV_SQRT2))) as f32
}

/// Standardize `src` to zero-mean / unit-variance (without affine `γ, β`, which are pre-folded
/// into the downstream `PackedLinear` layer in `f64`).
#[inline]
fn standardize_row(src: &[f32], eps: f64, dst: &mut [f32]) {
    let w = src.len();
    let inv_w = 1.0 / (w as f64);
    let mut sum = 0.0_f64;
    for &x in src {
        sum += f64::from(x);
    }
    let mean = sum * inv_w;
    let mut var_sum = 0.0_f64;
    for &x in src {
        let d = f64::from(x) - mean;
        var_sum += d * d;
    }
    let inv_std = 1.0 / (var_sum * inv_w + eps).sqrt();
    for (s, d) in src.iter().zip(dst.iter_mut()) {
        *d = ((f64::from(*s) - mean) * inv_std) as f32;
    }
}

/// Full `LayerNorm(x; γ, β, eps)` used before graph neighbor aggregation (`norm1`).
#[inline]
fn layer_norm_affine_row(src: &[f32], gamma: &[f32], beta: &[f32], eps: f64, dst: &mut [f32]) {
    let w = src.len();
    let inv_w = 1.0 / (w as f64);
    let mut sum = 0.0_f64;
    for &x in src {
        sum += f64::from(x);
    }
    let mean = sum * inv_w;
    let mut var_sum = 0.0_f64;
    for &x in src {
        let d = f64::from(x) - mean;
        var_sum += d * d;
    }
    let inv_std = 1.0 / (var_sum * inv_w + eps).sqrt();
    for c in 0..w {
        let z = (f64::from(src[c]) - mean) * inv_std;
        dst[c] = (z * f64::from(gamma[c]) + f64::from(beta[c])) as f32;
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
    let mean_sq = (sq_sum / count).max(F32_TINY);
    (peak * mean_sq.sqrt()).max(F32_TINY)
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
    let w4 = 4 * w;
    let eps = weights.layer_norm_eps();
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

    // 2. Per-component overflow-safe RMS and previous update scales.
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

    // 3. Build 9-channel soft-clipped features `[N, 9]`.
    {
        let raw_grad = &scratch.raw_grad;
        let free_net = &scratch.free_net;
        let vert_comp = &scratch.vert_comp;
        let last_grad = &history.last_gradient;
        let last_upd = &history.last_update;
        par::for_each_chunk_mut(
            &mut scratch.features,
            VERT_CHUNK * INPUT_DIM,
            |chunk_idx, out| {
                let start_v = chunk_idx * VERT_CHUNK;
                for (local_v, feat) in out.as_chunks_mut::<INPUT_DIM>().0.iter_mut().enumerate() {
                    let i = start_v + local_v;
                    let c = vert_comp[i];
                    let rms = comp_rms[c];
                    let us = comp_upd_scale[c];
                    let fm = free_net[i];
                    for a in 0..3 {
                        feat[a] = soft_clip(raw_grad[i][a] / rms);
                        let lg = if fm[a] { last_grad[i][a] } else { 0.0 };
                        let lu = if fm[a] { last_upd[i][a] } else { 0.0 };
                        feat[3 + a] = soft_clip(lg / rms);
                        feat[6 + a] = soft_clip(lu / us[a]);
                    }
                }
            },
        );
    }

    // 4. Input encoder: features[N, 9] -> enc0 -> SiLU -> aux_w[N, W] -> enc2 -> hidden[N, W].
    {
        let feat_ref = &scratch.features;
        let enc0 = &weights.enc0;
        par::for_each_chunk_mut(&mut scratch.aux_w, VERT_CHUNK * w, |chunk_idx, out| {
            let m = out.len() / w;
            let v0 = chunk_idx * VERT_CHUNK;
            enc0.matmul(&feat_ref[v0 * INPUT_DIM..(v0 + m) * INPUT_DIM], m, out);
            for val in out.iter_mut() {
                *val = silu_f32(*val);
            }
        });
    }
    {
        let mid_ref = &scratch.aux_w;
        let enc2 = &weights.enc2;
        par::for_each_chunk_mut(&mut scratch.hidden, VERT_CHUNK * w, |chunk_idx, out| {
            let m = out.len() / w;
            let v0 = chunk_idx * VERT_CHUNK;
            enc2.matmul(&mid_ref[v0 * w..(v0 + m) * w], m, out);
        });
    }

    // 5. Depth x MeanGraphBlock.
    for blk in &weights.blocks {
        // 5a. LayerNorm1(hidden) -> aux_w
        {
            let hidden_ref = &scratch.hidden;
            par::for_each_chunk_mut(&mut scratch.aux_w, VERT_CHUNK * w, |chunk_idx, out| {
                let start_v = chunk_idx * VERT_CHUNK;
                for (local_v, dst) in out.chunks_exact_mut(w).enumerate() {
                    let i = start_v + local_v;
                    layer_norm_affine_row(
                        &hidden_ref[i * w..(i + 1) * w],
                        &blk.norm1_w,
                        &blk.norm1_b,
                        eps,
                        dst,
                    );
                }
            });
        }

        // 5b. 1-ring CSR neighbor mean(aux_w) -> mean_w (accumulated in f64 in canonical neighbor
        //     order with contiguous channel-major sweeps for L1/SIMD locality).
        {
            let normed_ref = &scratch.aux_w;
            par::for_each_chunk_mut(&mut scratch.mean_w, VERT_CHUNK * w, |chunk_idx, out| {
                let start_v = chunk_idx * VERT_CHUNK;
                let mut acc_buf = [0.0_f64; MAX_WIDTH];
                let acc = &mut acc_buf[..w];
                for (local_v, dst) in out.chunks_exact_mut(w).enumerate() {
                    let i = start_v + local_v;
                    acc.fill(0.0);
                    let nbrs = graph.neighbors(i);
                    let inv_deg = graph.inv_degree(i);
                    for &nbr in nbrs {
                        let src_row = &normed_ref[(nbr as usize) * w..(nbr as usize + 1) * w];
                        for (a, &s) in acc.iter_mut().zip(src_row) {
                            *a += f64::from(s);
                        }
                    }
                    for (d, &a) in dst.iter_mut().zip(acc.iter()) {
                        *d = (a * inv_deg) as f32;
                    }
                }
            });
        }

        // 5c. hidden += proj(mean_w) (fused residual add!), then standardize(hidden) -> aux_w
        //     (norm2.weight & norm2.bias are pre-folded into `blk.mlp0_folded`!).
        {
            let mean_ref = &scratch.mean_w;
            let proj = &blk.proj;
            par::for_each_chunk_mut(&mut scratch.hidden, VERT_CHUNK * w, |chunk_idx, out| {
                let m = out.len() / w;
                let v0 = chunk_idx * VERT_CHUNK;
                proj.matmul_add_residual(&mean_ref[v0 * w..(v0 + m) * w], m, out);
            });
        }
        {
            let hidden_ref = &scratch.hidden;
            par::for_each_chunk_mut(&mut scratch.aux_w, VERT_CHUNK * w, |chunk_idx, out| {
                let start_v = chunk_idx * VERT_CHUNK;
                for (local_v, dst) in out.chunks_exact_mut(w).enumerate() {
                    let i = start_v + local_v;
                    standardize_row(&hidden_ref[i * w..(i + 1) * w], eps, dst);
                }
            });
        }

        // 5d. mlp_4w = GELU(mlp0_folded(aux_w)), then hidden += mlp2(mlp_4w) (fused residual!).
        {
            let z_ref = &scratch.aux_w;
            let mlp0 = &blk.mlp0_folded;
            par::for_each_chunk_mut(&mut scratch.mlp_4w, VERT_CHUNK * w4, |chunk_idx, out| {
                let m = out.len() / w4;
                let v0 = chunk_idx * VERT_CHUNK;
                mlp0.matmul(&z_ref[v0 * w..(v0 + m) * w], m, out);
                for val in out.iter_mut() {
                    *val = gelu_f32(*val);
                }
            });
        }
        {
            let mlp_ref = &scratch.mlp_4w;
            let mlp2 = &blk.mlp2;
            par::for_each_chunk_mut(&mut scratch.hidden, VERT_CHUNK * w, |chunk_idx, out| {
                let m = out.len() / w;
                let v0 = chunk_idx * VERT_CHUNK;
                mlp2.matmul_add_residual(&mlp_ref[v0 * w4..(v0 + m) * w4], m, out);
            });
        }
    }

    // 6. Standardize output_norm(hidden) -> aux_w (affine γ,β pre-folded into dir0_folded & scale0_folded!).
    {
        let hidden_ref = &scratch.hidden;
        par::for_each_chunk_mut(&mut scratch.aux_w, VERT_CHUNK * w, |chunk_idx, out| {
            let start_v = chunk_idx * VERT_CHUNK;
            for (local_v, dst) in out.chunks_exact_mut(w).enumerate() {
                let i = start_v + local_v;
                standardize_row(&hidden_ref[i * w..(i + 1) * w], eps, dst);
            }
        });
    }

    // 7. Direction head: aux_w -> dir0_folded -> SiLU -> mean_w -> dir2 -> tanh -> dir_raw[N, 3].
    {
        let z_ref = &scratch.aux_w;
        let dir0 = &weights.dir0_folded;
        par::for_each_chunk_mut(&mut scratch.mean_w, VERT_CHUNK * w, |chunk_idx, out| {
            let m = out.len() / w;
            let v0 = chunk_idx * VERT_CHUNK;
            dir0.matmul(&z_ref[v0 * w..(v0 + m) * w], m, out);
            for val in out.iter_mut() {
                *val = silu_f32(*val);
            }
        });
    }
    {
        let mid_ref = &scratch.mean_w;
        let dir2 = &weights.dir2;
        par::for_each_chunk_mut(&mut scratch.dir_raw, VERT_CHUNK * 3, |chunk_idx, out| {
            let m = out.len() / 3;
            let v0 = chunk_idx * VERT_CHUNK;
            dir2.matmul(&mid_ref[v0 * w..(v0 + m) * w], m, out);
        });
    }

    // 8. Per-component canonical mean pool of standardized `aux_w` -> scale0_folded -> SiLU -> scale2.
    //    Notice: `mean_i(γ ⊙ z_i + β) = γ ⊙ mean_i(z_i) + β`, so pre-folding `output_norm` into
    //    `scale0_folded` is algebraically exact (same trick as `zhojyu/nedo/nedo/nn/fused.py:250-251`)!
    let mut new_scales = Vec::with_capacity(num_comp);
    let mut scale_out = [0.0_f32; 3];
    for c in 0..num_comp {
        let range = history.component_ranges[c].clone();
        let inv_count = 1.0 / (range.len() as f64);
        scratch.pooled_f64.fill(0.0);
        for i in range {
            let row = &scratch.aux_w[i * w..(i + 1) * w];
            for k in 0..w {
                scratch.pooled_f64[k] += f64::from(row[k]);
            }
        }
        for k in 0..w {
            scratch.pooled_f32[k] = (scratch.pooled_f64[k] * inv_count) as f32;
        }
        weights
            .scale0_folded
            .matmul(&scratch.pooled_f32, 1, &mut scratch.scale_mid);
        for val in &mut scratch.scale_mid {
            *val = silu_f32(*val);
        }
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

    // 9. Combine exp(log_scale) * tanh(dir_raw), update history, rotate back to world frame.
    let mut updates_world = Vec::with_capacity(n);
    for i in 0..n {
        let sc = new_scales[scratch.vert_comp[i]];
        let d0 = det::tanh(f64::from(scratch.dir_raw[3 * i]));
        let d1 = det::tanh(f64::from(scratch.dir_raw[3 * i + 1]));
        let d2 = det::tanh(f64::from(scratch.dir_raw[3 * i + 2]));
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
