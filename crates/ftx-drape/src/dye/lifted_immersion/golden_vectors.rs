//! Deterministic cross-ISA golden digest vector for `fs-fab::kernel::immersion_inverse`
//! (`FS-K12`).

use super::DetMath;
use super::ImmersionError;
use super::bertsekas_lbfgs::BertsekasLbfgsConfig;
use super::forward_adjoint::{
    ImmersionInverseConfig, ImmersionScenario, ImmersionStage1, solve_immersion_inverse,
};
use super::horizons::coherent_open_loop_horizons;
use super::sobol_kl_drift::{DriftScenario, eval_brownian_walk};

/// Pinned FNV-1a 64-bit digest of `fs-fab::kernel::immersion_inverse`.
pub const IMMERSION_INVERSE_GOLDEN_FNV64: u64 = 0xce2c_5155_ee97_70ef;

/// Pinned FIPS 180-4 SHA-256 digest of `fs-fab::kernel::immersion_inverse`.
pub const IMMERSION_INVERSE_GOLDEN_SHA256: [u8; 32] = [
    0xda, 0x10, 0x52, 0x3e, 0xbd, 0x20, 0x92, 0x6c, 0x26, 0x30, 0x22, 0x68, 0x7d, 0xc2, 0x8b, 0xe0,
    0x46, 0x83, 0x95, 0xe0, 0x81, 0xf5, 0x72, 0x33, 0x40, 0xac, 0xed, 0x43, 0xe0, 0x37, 0xe8, 0x8e,
];

struct GoldenBlurStage1 {
    alpha: f64,
}

impl ImmersionStage1 for GoldenBlurStage1 {
    fn forward(&self, u: &[f64]) -> Result<Vec<f64>, ImmersionError> {
        let n = u.len();
        let mut out = vec![0.0_f64; n];
        for i in 0..n {
            let l = if i > 0 { u[i - 1] } else { u[i] };
            let r = if i + 1 < n { u[i + 1] } else { u[i] };
            out[i] = (1.0 - 2.0 * self.alpha) * u[i] + self.alpha * (l + r);
        }
        Ok(out)
    }

    fn vjp(
        &self,
        _u: &[f64],
        _state: &[f64],
        adj_state: &[f64],
    ) -> Result<Vec<f64>, ImmersionError> {
        let n = adj_state.len();
        let mut out = vec![0.0_f64; n];
        for i in 0..n {
            out[i] += (1.0 - 2.0 * self.alpha) * adj_state[i];
            if i > 0 {
                out[i - 1] += self.alpha * adj_state[i];
            } else {
                out[i] += self.alpha * adj_state[i];
            }
            if i + 1 < n {
                out[i + 1] += self.alpha * adj_state[i];
            } else {
                out[i] += self.alpha * adj_state[i];
            }
        }
        Ok(out)
    }
}

struct GoldenDriftScenario<M: DetMath> {
    target: Vec<f64>,
    walk_amp: f64,
    _marker: core::marker::PhantomData<M>,
}

impl<M: DetMath> ImmersionScenario for GoldenDriftScenario<M> {
    fn eval_and_vjp(
        &self,
        state: &[f64],
        scenario: &DriftScenario,
    ) -> Result<(f64, Vec<f64>), ImmersionError> {
        let n = state.len();
        let mut loss = 0.0_f64;
        let mut adj = vec![0.0_f64; n];
        let inv_n = 1.0 / (n as f64);

        for i in 0..n {
            let t = (i as f64) / ((n - 1).max(1) as f64);
            let s_warped = ((i as f64) * (1.0 + scenario.systematic_eps)
                + self.walk_amp * eval_brownian_walk::<M>(scenario, t))
            .clamp(0.0, (n - 1) as f64);
            let i0 = (s_warped.floor() as usize).min(n - 1);
            let i1 = (i0 + 1).min(n - 1);
            let frac = s_warped - (i0 as f64);
            let pred = (1.0 - frac) * state[i0] + frac * state[i1];
            let err = pred - self.target[i];
            loss += 0.5 * inv_n * err * err;
            let d = inv_n * err;
            adj[i0] += (1.0 - frac) * d;
            adj[i1] += frac * d;
        }
        Ok((loss, adj))
    }
}

/// Computes canonical `(fnv1a_64, sha256)` golden digests over `fs-fab::kernel::immersion_inverse`.
#[must_use]
pub fn compute_golden_digests<M: DetMath>() -> (u64, [u8; 32]) {
    let mut bytes = Vec::with_capacity(512);
    let push_f64 = |buf: &mut Vec<u8>, v: f64| {
        let norm = if v == 0.0 { 0.0 } else { v };
        buf.extend_from_slice(&norm.to_bits().to_le_bytes());
    };

    let (h_circ, h_flat) = coherent_open_loop_horizons::<M>(0.001, 0.01);
    bytes.extend_from_slice(&(h_circ as u64).to_le_bytes());
    bytes.extend_from_slice(&(h_flat as u64).to_le_bytes());

    let n = 16usize;
    let target: Vec<f64> = (0..n)
        .map(|i| if (4..12).contains(&i) { 0.85 } else { 0.10 })
        .collect();
    let stage1 = GoldenBlurStage1 { alpha: 0.18 };
    let scen = GoldenDriftScenario::<M> {
        target,
        walk_amp: 0.35,
        _marker: core::marker::PhantomData,
    };
    let cfg = ImmersionInverseConfig {
        n_cells: n,
        n_channels: 1,
        n_scenarios: 16,
        systematic_eps_max: 0.015,
        cvar_alpha: 0.85,
        cvar_tau: 0.01,
        beta_sob: 0.005,
        beta_purge: 0.002,
        huber_eps_sw: 0.02,
        lbfgs: BertsekasLbfgsConfig {
            max_iters: 35,
            ..BertsekasLbfgsConfig::default()
        },
    };
    let u0 = vec![0.0_f64; n];
    let u_max = vec![1.0_f64; n];
    if let Ok(sol) = solve_immersion_inverse::<M, _, _>(&stage1, &scen, &u0, &u_max, &cfg) {
        push_f64(&mut bytes, sol.initial_objective);
        push_f64(&mut bytes, sol.final_objective);
        push_f64(&mut bytes, sol.eta_opt);
        for &u in &sol.u_opt {
            push_f64(&mut bytes, u);
        }
    }

    (fnv1a_64(&bytes), sha256(&bytes))
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[allow(clippy::too_many_lines)]
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.as_chunks::<64>().0 {
        for (i, wi) in w.iter_mut().take(16).enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *wi = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
