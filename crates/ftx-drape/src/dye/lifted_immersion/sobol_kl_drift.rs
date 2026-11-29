//! Deterministic 17-D Sobol quasi-Monte-Carlo sequence mapped via Box–Muller
//! (`DetMath`) into 1 systematic arc-length drift coordinate `eps_k` plus 15
//! Karhunen–Loève Brownian **sine** modes satisfying `W(0) = 0` and
//! `E[W(s) W(t)] = min(s, t)` (`FS-K12`).

use super::DetMath;

/// Number of Karhunen–Loève Brownian sine eigenfunctions per drift realization.
pub const KL_BROWNIAN_MODES: usize = 15;

/// One deterministic drift realization for 1D-to-3D immersion field programming.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriftScenario {
    /// Systematic proportional stretch/slip bias `eps_k in [-eps_max, +eps_max]`.
    pub systematic_eps: f64,
    /// 15 standard-normal Karhunen–Loève Brownian sine mode coefficients `z_1 .. z_15`.
    pub kl_modes: [f64; KL_BROWNIAN_MODES],
}

/// Evaluates the 15-mode Karhunen–Loève Brownian sine basis at normalized arc coordinate
/// `t in [0, 1]`:
/// `phi_m(t) = sqrt(2) * sin((m - 0.5) * pi * t) / ((m - 0.5) * pi)` for `m = 1..=15`.
///
/// Satisfies `phi_m(0) = 0` identically (exact anchored start `W(0) = 0`) and
/// `sum_{m=1}^{inf} phi_m(s) phi_m(t) = min(s, t)`.
#[must_use]
pub fn brownian_sine_basis<M: DetMath>(t_unit: f64) -> [f64; KL_BROWNIAN_MODES] {
    let t = t_unit.clamp(0.0, 1.0);
    let sqrt2 = M::sqrt(2.0);
    let pi = core::f64::consts::PI;
    let mut out = [0.0_f64; KL_BROWNIAN_MODES];
    for (idx, slot) in out.iter_mut().enumerate() {
        let freq = (idx as f64 + 0.5) * pi;
        *slot = (sqrt2 * M::sin(freq * t)) / freq;
    }
    out
}

/// Evaluates the Brownian random-walk displacement `W_k(t) = sum_m z_{k,m} * phi_m(t)` at `t in [0, 1]`.
#[must_use]
pub fn eval_brownian_walk<M: DetMath>(scenario: &DriftScenario, t_unit: f64) -> f64 {
    let basis = brownian_sine_basis::<M>(t_unit);
    let mut acc = 0.0_f64;
    for m in 0..KL_BROWNIAN_MODES {
        acc += scenario.kl_modes[m] * basis[m];
    }
    acc
}

/// Generates `n_scenarios` deterministic Sobol-KL drift realizations using 17 Sobol dimensions:
/// dim 0 -> `systematic_eps = (2*u_0 - 1) * eps_max`, dims 1..=16 -> 8 Box–Muller pairs yielding
/// 15 independent `N(0, 1)` KL sine-mode coefficients.
#[must_use]
pub fn generate_sobol_kl_scenarios<M: DetMath>(
    n_scenarios: usize,
    eps_max: f64,
) -> Vec<DriftScenario> {
    let dir = build_sobol_direction_numbers();
    let mut out = Vec::with_capacity(n_scenarios);
    let two_pi = 2.0 * core::f64::consts::PI;

    for k in 0..n_scenarios {
        // Start at Sobol index 1 so no point hits the degenerate origin u = 0.
        let index = (k as u32) + 1;
        let u = sobol_point(index, &dir);

        let systematic_eps = (2.0 * u[0] - 1.0) * eps_max;
        let mut kl_modes = [0.0_f64; KL_BROWNIAN_MODES];

        for pair in 0..8 {
            let u1 = u[1 + 2 * pair].clamp(1e-12, 1.0 - 1e-12);
            let u2 = u[2 + 2 * pair].clamp(1e-12, 1.0 - 1e-12);
            let r = M::sqrt(-2.0 * M::ln(u1));
            let theta = two_pi * u2;
            let z0 = r * M::cos(theta);
            let z1 = r * M::sin(theta);
            let i0 = 2 * pair;
            let i1 = i0 + 1;
            if i0 < KL_BROWNIAN_MODES {
                kl_modes[i0] = z0;
            }
            if i1 < KL_BROWNIAN_MODES {
                kl_modes[i1] = z1;
            }
        }
        out.push(DriftScenario {
            systematic_eps,
            kl_modes,
        });
    }
    out
}

const SOBOL_DIMS: usize = 17;
const SOBOL_BITS: usize = 32;

/// Joe & Kuo (2008) primitive polynomials `(degree s, middle-bit coefficients a, initial m_i)`
/// for Sobol dimensions 1..17 (dimension 0 is van der Corput base 2).
fn build_sobol_direction_numbers() -> [[u32; SOBOL_BITS]; SOBOL_DIMS] {
    // Each entry for dim d >= 1: (s, a, &[m_1, ..., m_s]) from Joe & Kuo new-joe-kuo-6.21201.
    const PARAMS: [(usize, u32, &[u32]); SOBOL_DIMS - 1] = [
        (1, 0, &[1]),
        (2, 1, &[1, 3]),
        (3, 1, &[1, 3, 1]),
        (3, 2, &[1, 1, 1]),
        (4, 1, &[1, 1, 3, 3]),
        (4, 4, &[1, 3, 5, 13]),
        (5, 2, &[1, 1, 5, 5, 17]),
        (5, 4, &[1, 1, 5, 5, 5]),
        (5, 7, &[1, 1, 7, 11, 19]),
        (5, 11, &[1, 1, 5, 1, 1]),
        (5, 13, &[1, 1, 1, 3, 11]),
        (5, 14, &[1, 3, 5, 5, 31]),
        (6, 1, &[1, 3, 3, 9, 7, 49]),
        (6, 13, &[1, 1, 1, 15, 21, 21]),
        (6, 16, &[1, 3, 1, 13, 27, 49]),
        (6, 19, &[1, 1, 1, 15, 7, 5]),
    ];

    let mut v = [[0u32; SOBOL_BITS]; SOBOL_DIMS];
    // Dimension 0: standard van der Corput base 2
    for (bit, slot) in v[0].iter_mut().enumerate().take(SOBOL_BITS) {
        *slot = 1u32 << (31 - bit);
    }

    for (idx, &(s, a, m_init)) in PARAMS.iter().enumerate() {
        let d = idx + 1;
        let mut m = [0u32; SOBOL_BITS];
        m[..s].copy_from_slice(&m_init[..s]);
        for i in s..SOBOL_BITS {
            let mut val = m[i - s] ^ (m[i - s] << s);
            for k in 1..s {
                if ((a >> (s - 1 - k)) & 1) != 0 {
                    val ^= m[i - k] << k;
                }
            }
            m[i] = val;
        }
        for bit in 0..SOBOL_BITS {
            v[d][bit] = m[bit] << (31 - bit);
        }
    }
    v
}

fn sobol_point(index: u32, dir: &[[u32; SOBOL_BITS]; SOBOL_DIMS]) -> [f64; SOBOL_DIMS] {
    let gray = index ^ (index >> 1);
    let mut out = [0.0_f64; SOBOL_DIMS];
    let inv_2_32 = 1.0 / 4_294_967_296.0;
    for d in 0..SOBOL_DIMS {
        let mut x = 0u32;
        let mut g = gray;
        let mut bit = 0usize;
        while g != 0 && bit < SOBOL_BITS {
            if (g & 1) != 0 {
                x ^= dir[d][bit];
            }
            g >>= 1;
            bit += 1;
        }
        out[d] = (f64::from(x)) * inv_2_32;
    }
    out
}
