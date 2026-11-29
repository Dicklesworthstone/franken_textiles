//! Deterministic cross-ISA golden digest vector for `fs-optics::kernel` (`FS-K08`).
//!
//! Normalizes `-0.0 -> +0.0` before hashing with both FNV-1a 64-bit and pure-Rust
//! FIPS 180-4 SHA-256 (zero external imports).

use super::DetMath;
use super::colorimetry::{CieLab, CieXyz, ciede2000_exact, ciede2000_sq_smooth_grad, xyz_to_lab};
use super::fiber::{FiberOpticsParams, evaluate_fiber_glint_xyz};
use super::fresnel_spectral::{
    SpectralGrid, WHITEPOINT_D65, beer_lambert, cauchy_ior, fresnel_conductor, fresnel_dielectric,
    lift_rgb,
};
use super::kubelka_munk::{
    MultiColorantKmSpec, kubelka_munk_finite_slab_and_grad, kubelka_munk_r_inf,
    kubelka_munk_r_inf_dx, saunderson_correct,
};

/// Pinned FNV-1a 64-bit digest of the canonical `fs-optics::kernel` workload.
pub const OPTICS_KERNEL_GOLDEN_FNV64: u64 = 0xe16f_99bc_92c5_dcb5;

/// Pinned FIPS 180-4 SHA-256 digest of the canonical `fs-optics::kernel` workload.
pub const OPTICS_KERNEL_GOLDEN_SHA256: [u8; 32] = [
    0x18, 0x1b, 0xa0, 0x01, 0x6a, 0x8a, 0x20, 0xfc, 0xf3, 0xd5, 0xf9, 0x35, 0xa6, 0x4e, 0x41, 0x5d,
    0x78, 0xd6, 0x70, 0xcb, 0xb3, 0x70, 0x35, 0x25, 0x7f, 0x80, 0xf1, 0x40, 0xc0, 0x44, 0xaf, 0xf2,
];

/// Computes canonical `(fnv1a_64, sha256)` digests over all `fs-optics::kernel` laws.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn compute_golden_digests<M: DetMath>() -> (u64, [u8; 32]) {
    let mut bytes = Vec::with_capacity(2048);
    let push_f64 = |buf: &mut Vec<u8>, v: f64| {
        let norm = if v == 0.0 { 0.0 } else { v };
        buf.extend_from_slice(&norm.to_bits().to_le_bytes());
    };

    // 1. Fresnel dielectric & conductor + Cauchy + Beer-Lambert + Jakob-Hanika lift
    if let Ok(fd) = fresnel_dielectric::<M>(0.7, 1.0, 1.52) {
        push_f64(&mut bytes, fd.reflectance);
        push_f64(&mut bytes, fd.transmitted_cosine);
    }
    if let Ok(fc) = fresnel_conductor::<M>(1.0, 0.27, 2.95, 0.65) {
        push_f64(&mut bytes, fc);
    }
    if let Ok(n_c) = cauchy_ior(550.0, 1.5046, 0.0042, 0.0) {
        push_f64(&mut bytes, n_c);
    }
    if let Ok(bl) = beer_lambert::<M>(120.0, 0.005) {
        push_f64(&mut bytes, bl);
    }
    let lifted = lift_rgb::<M>([0.63, 0.065, 0.05]);
    for c in lifted.c {
        push_f64(&mut bytes, c);
    }
    for v in lifted.rgb::<M>() {
        push_f64(&mut bytes, v);
    }

    // 2. Kubelka-Munk infinite, finite slab across u in [1e-6, 1e3], Saunderson & multi-colorant
    for &x in &[1e-5, 0.1, 1.5, 25.0] {
        if let Ok(r) = kubelka_munk_r_inf::<M>(x) {
            push_f64(&mut bytes, r);
        }
        if let Ok(dr) = kubelka_munk_r_inf_dx::<M>(x) {
            push_f64(&mut bytes, dr);
        }
    }
    for &h in &[1e-6, 0.01, 0.25, 2.0, 50.0] {
        if let Ok((r, dk, ds)) = kubelka_munk_finite_slab_and_grad::<M>(1.2, 8.0, h, 0.15) {
            push_f64(&mut bytes, r);
            push_f64(&mut bytes, dk);
            push_f64(&mut bytes, ds);
        }
    }
    if let Ok(rs) = saunderson_correct(0.65, 0.04, 0.45) {
        push_f64(&mut bytes, rs);
    }

    let grid = SpectralGrid::Nodes31D65;
    let n_lam = grid.len();
    let k_sub = vec![0.02; n_lam];
    let s_sub = vec![4.0; n_lam];
    let mut k_c = vec![0.0; n_lam];
    let mut k_m = vec![0.0; n_lam];
    for l in 0..n_lam {
        let lam = grid.wavelength_nm(l);
        let tc = (lam - 630.0) / 55.0;
        let tm = (lam - 535.0) / 45.0;
        k_c[l] = 8.0 * M::exp(-0.5 * tc * tc);
        k_m[l] = 7.5 * M::exp(-0.5 * tm * tm);
    }
    let km_spec = MultiColorantKmSpec {
        grid,
        k_sub,
        s_sub,
        k_primaries: vec![k_c, k_m],
        s_primaries: vec![vec![0.0; n_lam], vec![0.0; n_lam]],
        saunderson_r1: 0.04,
        saunderson_r2: 0.45,
        finite_slab: None,
    };
    if let Ok((xyz, jac)) = km_spec.concentrations_to_xyz_and_jac::<M>(&[0.35, 0.20]) {
        for v in xyz {
            push_f64(&mut bytes, v);
        }
        for row in jac {
            for v in row {
                push_f64(&mut bytes, v);
            }
        }
    }

    // 3. Dual-lobe cylindrical fiber glint
    let fiber = FiberOpticsParams {
        grid,
        ior: 1.54,
        roughness_r_rad: 0.18,
        roughness_trt_rad: 0.35,
        surface_tilt_rad: 0.03,
        diameter_m: 2.0e-5,
        sigma_a: vec![1500.0; n_lam],
    };
    if let Ok(glint) = evaluate_fiber_glint_xyz::<M>(&fiber, 0.3, -0.25, 0.4) {
        for v in glint.total_xyz {
            push_f64(&mut bytes, v);
        }
    }

    // 4. CIE Lab + exact CIEDE2000 + smooth CIEDE2000 & gradient (including neutral gray!)
    if let Ok((lab, j_lab)) = xyz_to_lab::<M>(
        CieXyz {
            x: 0.35,
            y: 0.38,
            z: 0.29,
        },
        WHITEPOINT_D65,
    ) {
        push_f64(&mut bytes, lab.l);
        push_f64(&mut bytes, lab.a);
        push_f64(&mut bytes, lab.b);
        for row in j_lab {
            for v in row {
                push_f64(&mut bytes, v);
            }
        }
    }
    let de = ciede2000_exact::<M>(
        CieLab {
            l: 50.0,
            a: 2.6772,
            b: -79.7751,
        },
        CieLab {
            l: 50.0,
            a: 0.0,
            b: -82.7485,
        },
    );
    push_f64(&mut bytes, de);
    if let Ok((sq, g)) = ciede2000_sq_smooth_grad::<M>(
        CieLab {
            l: 92.0,
            a: 0.0,
            b: 0.0,
        },
        CieLab {
            l: 65.0,
            a: 18.0,
            b: -24.0,
        },
        1e-4,
    ) {
        push_f64(&mut bytes, sq);
        for v in g {
            push_f64(&mut bytes, v);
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
