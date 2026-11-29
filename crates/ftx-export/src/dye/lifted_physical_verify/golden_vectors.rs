//! Deterministic cross-ISA golden digest vector for `fs-fab::kernel::physical_verify`
//! (`FS-K11`).

use super::DetMath;
use super::accumulator_buffer::{
    AccumulatorSpec, IntakeTimelineEvent, verify_accumulator_timeline,
};
use super::span_strain::{SpanSegment, verify_span_strains};
use super::tension_capstan::{CapstanCascadeSpec, GuidePinContact, verify_capstan_cascade};
use super::thermal_dwell::{ThermalDwellSpec, verify_thermal_dwell};

/// Pinned FNV-1a 64-bit digest of `fs-fab::kernel::physical_verify`.
pub const PHYSICAL_VERIFY_GOLDEN_FNV64: u64 = 0x62eb_b3fb_c68a_1101;

/// Pinned FIPS 180-4 SHA-256 digest of `fs-fab::kernel::physical_verify`.
pub const PHYSICAL_VERIFY_GOLDEN_SHA256: [u8; 32] = [
    0xb7, 0x63, 0x50, 0xd8, 0x40, 0xde, 0xb7, 0x1f, 0x80, 0xcf, 0x09, 0x68, 0x07, 0xd3, 0xe7, 0xd6,
    0xf3, 0xa6, 0x1c, 0x42, 0x29, 0x3d, 0x99, 0x5a, 0x1a, 0x4d, 0xbb, 0xa6, 0x8b, 0xfb, 0x61, 0xb5,
];

/// Computes canonical `(fnv1a_64, sha256)` digests over all 4 physical verifier kernels.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn compute_golden_digests<M: DetMath>() -> (u64, [u8; 32]) {
    let mut bytes = Vec::with_capacity(512);
    let push_f64 = |buf: &mut Vec<u8>, v: f64| {
        let norm = if v == 0.0 { 0.0 } else { v };
        buf.extend_from_slice(&norm.to_bits().to_le_bytes());
    };

    let cap = CapstanCascadeSpec {
        inlet_tension_n: 0.40,
        pins: vec![
            GuidePinContact {
                friction_mu: 0.22,
                wrap_angle_rad: core::f64::consts::FRAC_PI_2,
                is_wet_zone: false,
            },
            GuidePinContact {
                friction_mu: 0.30,
                wrap_angle_rad: 1.047_197_551_196_597_6,
                is_wet_zone: true,
            },
            GuidePinContact {
                friction_mu: 0.20,
                wrap_angle_rad: core::f64::consts::FRAC_PI_4,
                is_wet_zone: false,
            },
        ],
        dry_tenacity_n: Some(12.0),
        wet_retention_ratio: Some(0.75),
        safety_factor: 0.5,
    };
    if let Ok(r) = verify_capstan_cascade::<M>(&cap) {
        for &t in &r.tensions_n {
            push_f64(&mut bytes, t);
        }
        push_f64(&mut bytes, r.dry_margin_frac);
        push_f64(&mut bytes, r.wet_margin_frac);
    }

    let spans = [
        SpanSegment {
            start_m: [0.0, 0.0, 0.0],
            end_m: [0.005, 0.002, 0.0],
            rest_length_m: 0.0052,
        },
        SpanSegment {
            start_m: [0.0, 0.0, 0.0],
            end_m: [0.008, 0.003, 0.001],
            rest_length_m: 0.0082,
        },
    ];
    if let Ok(sr) = verify_span_strains::<M>(&spans, Some(0.25), 0.5) {
        push_f64(&mut bytes, sr.max_strain);
        push_f64(&mut bytes, sr.admissible_strain);
    }

    let th = ThermalDwellSpec {
        oven_length_m: 1.2,
        oven_temp_c: 130.0,
        glass_transition_tg_c: Some(165.0),
        tg_creep_margin_c: 15.0,
        tau_fix_min_s: Some(4.0),
        tau_scorch_max_s: Some(45.0),
        applicator_to_feeder_path_m: 1.4,
        ramp_length_m: 0.8,
        startup_leader_m: 1.6,
        shutdown_trailer_m: 1.6,
        segment_speed_bands_m_s: vec![(0.05, 0.20), (0.08, 0.25)],
    };
    if let Ok(tr) = verify_thermal_dwell(&th) {
        push_f64(&mut bytes, tr.min_dwell_observed_s);
        push_f64(&mut bytes, tr.max_dwell_observed_s);
        push_f64(&mut bytes, tr.required_sacrificial_m);
    }

    let acc = AccumulatorSpec {
        capacity_m: 4.0,
        min_fill_frac: 0.05,
        max_fill_frac: 0.95,
        initial_buffer_m: 2.0,
        target_buffer_m: 2.0,
        nominal_supply_m_s: 0.12,
        kp_s_inv: 0.4,
        v_supply_min_m_s: 0.04,
        v_supply_max_m_s: 0.24,
        max_substep_s: 0.02,
    };
    let events = [
        IntakeTimelineEvent {
            duration_s: 4.0,
            intake_speed_m_s: 0.16,
        },
        IntakeTimelineEvent {
            duration_s: 2.0,
            intake_speed_m_s: 0.0,
        },
        IntakeTimelineEvent {
            duration_s: 5.0,
            intake_speed_m_s: 0.12,
        },
    ];
    if let Ok(ar) = verify_accumulator_timeline(&acc, &events) {
        push_f64(&mut bytes, ar.min_buffer_m);
        push_f64(&mut bytes, ar.max_buffer_m);
        push_f64(&mut bytes, ar.final_buffer_m);
        push_f64(&mut bytes, ar.total_supplied_m);
        push_f64(&mut bytes, ar.total_consumed_m);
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
