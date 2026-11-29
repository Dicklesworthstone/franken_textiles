//! Extracted shared spectral, Fresnel, Cauchy dispersion, Beer–Lambert, CIE 1931
//! color matching, multi-illuminant quadrature, and Jakob–Hanika spectral uplift
//! laws (`FS-K08`).
//!
//! Preserves `fs-render/src/spectral.rs` (`Midpoint80IlluminantE`, `xyz_e_to_d65`,
//! `xyz_to_linear_srgb`, `linear_srgb_to_xyz`, `LiftedSpectrum`, `lift_rgb`),
//! `fs-render/src/dielectric.rs::fresnel_dielectric`, and
//! `fs-render/src/conductor.rs::fresnel_conductor` bit-for-bit when bound to
//! `fs_math::det`.

use super::{DetMath, OpticsError, check_finite};

/// Lower visible wavelength bound (nm) matching `fs-render`.
pub const LAMBDA_MIN: f64 = 380.0;
/// Upper visible wavelength bound (nm) matching `fs-render`.
pub const LAMBDA_MAX: f64 = 780.0;
/// Fixed midpoint quadrature bin count matching `fs-render` (`80 x 5 nm`).
pub const QUAD_BINS: usize = 80;

/// Standard CIE D65 2° whitepoint `[X_n, Y_n, Z_n]` (`Y_n = 1.0`).
pub const WHITEPOINT_D65: [f64; 3] = [0.950_47, 1.0, 1.088_83];
/// Standard CIE D50 2° whitepoint `[X_n, Y_n, Z_n]` (`Y_n = 1.0`).
pub const WHITEPOINT_D50: [f64; 3] = [0.964_22, 1.0, 0.825_21];
/// Standard CIE F2 (cool white fluorescent) 2° whitepoint `[X_n, Y_n, Z_n]`.
pub const WHITEPOINT_F2: [f64; 3] = [0.991_87, 1.0, 0.673_95];
/// Equal-energy illuminant E whitepoint `[1.0, 1.0, 1.0]`.
pub const WHITEPOINT_E: [f64; 3] = [1.0, 1.0, 1.0];

/// CIE D65 relative spectral power distribution at 31 nodes (`400..=700 nm`, 10 nm step).
pub const D65_SPD_31: [f64; 31] = [
    82.7549, 91.4860, 93.4318, 86.6823, 104.8650, 117.0080, 117.8120, 114.8610, 115.9230, 108.8110,
    109.3540, 107.8020, 104.7900, 107.6890, 104.4050, 104.0460, 100.0000, 96.3342, 95.7880,
    88.6856, 90.0062, 89.5991, 87.6987, 83.2886, 83.6992, 80.0268, 80.2146, 82.2778, 78.2842,
    69.7213, 71.6091,
];

/// CIE D50 relative spectral power distribution at 31 nodes (`400..=700 nm`, 10 nm step).
pub const D50_SPD_31: [f64; 31] = [
    49.31, 56.51, 60.03, 57.82, 74.82, 87.25, 90.61, 91.37, 95.11, 91.96, 95.72, 96.61, 97.13,
    102.10, 100.75, 102.32, 100.00, 97.74, 98.92, 93.50, 97.69, 99.27, 99.04, 95.72, 98.86, 95.67,
    98.19, 103.00, 99.13, 87.38, 91.60,
];

/// CIE F2 relative spectral power distribution at 31 nodes (`400..=700 nm`, 10 nm step).
pub const F2_SPD_31: [f64; 31] = [
    3.19, 4.62, 5.19, 11.75, 38.25, 11.00, 11.82, 13.08, 13.81, 14.35, 15.05, 15.86, 17.34, 21.14,
    29.36, 54.05, 59.35, 76.50, 100.00, 92.60, 81.90, 68.50, 53.70, 39.20, 26.80, 17.50, 11.10,
    6.90, 4.30, 2.60, 1.60,
];

/// Supported deterministic spectral integration grids and illuminants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpectralGrid {
    /// `80 x 5 nm` midpoint grid on `[380, 780] nm` under equal-energy illuminant E
    /// (bit-exact `fs-render` convention).
    Midpoint80IlluminantE,
    /// `31` nodes on `[400, 700] nm` (`10 nm` spacing) under CIE D65.
    Nodes31D65,
    /// `31` nodes on `[400, 700] nm` (`10 nm` spacing) under CIE D50.
    Nodes31D50,
    /// `31` nodes on `[400, 700] nm` (`10 nm` spacing) under CIE F2.
    Nodes31F2,
    /// `81` nodes on `[380, 780] nm` (`5 nm` spacing) under interpolated CIE D65.
    Nodes81D65,
}

impl SpectralGrid {
    /// Number of discrete quadrature wavelengths in this grid.
    #[must_use]
    pub const fn len(self) -> usize {
        match self {
            Self::Midpoint80IlluminantE => QUAD_BINS,
            Self::Nodes31D65 | Self::Nodes31D50 | Self::Nodes31F2 => 31,
            Self::Nodes81D65 => 81,
        }
    }

    /// Always false; every grid has positive node count.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        false
    }

    /// Wavelength (nm) at node index `k < self.len()`.
    #[must_use]
    pub fn wavelength_nm(self, k: usize) -> f64 {
        match self {
            Self::Midpoint80IlluminantE => {
                let dl = (LAMBDA_MAX - LAMBDA_MIN) / QUAD_BINS as f64;
                LAMBDA_MIN + (k as f64 + 0.5) * dl
            }
            Self::Nodes31D65 | Self::Nodes31D50 | Self::Nodes31F2 => 400.0 + 10.0 * (k as f64),
            Self::Nodes81D65 => LAMBDA_MIN + 5.0 * (k as f64),
        }
    }

    /// Reference illuminant SPD at node index `k`.
    #[must_use]
    pub fn illuminant_spd(self, k: usize) -> f64 {
        match self {
            Self::Midpoint80IlluminantE => 1.0,
            Self::Nodes31D65 => D65_SPD_31[k],
            Self::Nodes31D50 => D50_SPD_31[k],
            Self::Nodes31F2 => F2_SPD_31[k],
            Self::Nodes81D65 => {
                let lam = self.wavelength_nm(k);
                if lam <= 400.0 {
                    // Smooth violet tail extrapolated conservatively from 400/410 nm slope
                    (D65_SPD_31[0] - (400.0 - lam) * 1.65).max(40.0)
                } else if lam >= 700.0 {
                    (D65_SPD_31[30] - (lam - 700.0) * 0.25).max(45.0)
                } else {
                    let pos = (lam - 400.0) / 10.0;
                    let i0 = (pos.floor() as usize).min(29);
                    let frac = pos - (i0 as f64);
                    D65_SPD_31[i0] * (1.0 - frac) + D65_SPD_31[i0 + 1] * frac
                }
            }
        }
    }

    /// Reference whitepoint `[X_n, Y_n, Z_n]` of the grid's illuminant (evaluated directly
    /// with the grid's own CIE 1931 quadrature so a perfect `R = 1` reflector maps exactly
    /// to this whitepoint, ensuring `L* = 100, a* = 0, b* = 0`).
    #[must_use]
    pub fn whitepoint<M: DetMath>(self) -> [f64; 3] {
        let mut wx = 0.0;
        let mut wy = 0.0;
        let mut wz = 0.0;
        for k in 0..self.len() {
            let lam = self.wavelength_nm(k);
            let spd = self.illuminant_spd(k);
            wx += spd * cie_x::<M>(lam);
            wy += spd * cie_y::<M>(lam);
            wz += spd * cie_z::<M>(lam);
        }
        let inv_y = 1.0 / wy;
        [wx * inv_y, 1.0, wz * inv_y]
    }

    /// Integrate discrete reflectance samples `r_lambda` (length == `self.len()`) into
    /// linear CIE XYZ normalized so `R == 1` has `Y == 1`.
    pub fn reflectance_to_xyz<M: DetMath>(self, r_lambda: &[f64]) -> Result<[f64; 3], OpticsError> {
        if r_lambda.len() != self.len() {
            return Err(OpticsError::DimensionMismatch {
                expected: self.len(),
                got: r_lambda.len(),
            });
        }
        let mut x = 0.0;
        let mut y = 0.0;
        let mut z = 0.0;
        let mut y_norm = 0.0;
        for (k, &r) in r_lambda.iter().enumerate() {
            check_finite("r_lambda", r)?;
            let lam = self.wavelength_nm(k);
            let spd = self.illuminant_spd(k);
            let cx = spd * cie_x::<M>(lam);
            let cy = spd * cie_y::<M>(lam);
            let cz = spd * cie_z::<M>(lam);
            x += r * cx;
            y += r * cy;
            z += r * cz;
            y_norm += cy;
        }
        let inv_y = 1.0 / y_norm;
        Ok([x * inv_y, y * inv_y, z * inv_y])
    }
}

fn lobe<M: DetMath>(lambda: f64, mu: f64, sigma_l: f64, sigma_r: f64) -> f64 {
    let sigma = if lambda < mu { sigma_l } else { sigma_r };
    let t = (lambda - mu) / sigma;
    M::exp(-0.5 * t * t)
}

/// Wyman–Sloan–Shirley CIE 1931 2° `x̄(λ)` analytic fit (bit-exact with `fs-render`).
#[must_use]
pub fn cie_x<M: DetMath>(lambda: f64) -> f64 {
    1.056 * lobe::<M>(lambda, 599.8, 37.9, 31.0) + 0.362 * lobe::<M>(lambda, 442.0, 16.0, 26.7)
        - 0.065 * lobe::<M>(lambda, 501.1, 20.4, 26.2)
}

/// Wyman–Sloan–Shirley CIE 1931 2° `ȳ(λ)` analytic fit (bit-exact with `fs-render`).
#[must_use]
pub fn cie_y<M: DetMath>(lambda: f64) -> f64 {
    0.821 * lobe::<M>(lambda, 568.8, 46.9, 40.5) + 0.286 * lobe::<M>(lambda, 530.9, 16.3, 31.1)
}

/// Wyman–Sloan–Shirley CIE 1931 2° `z̄(λ)` analytic fit (bit-exact with `fs-render`).
#[must_use]
pub fn cie_z<M: DetMath>(lambda: f64) -> f64 {
    1.217 * lobe::<M>(lambda, 437.0, 11.8, 36.0) + 0.681 * lobe::<M>(lambda, 459.0, 26.0, 13.8)
}

/// `∫ ȳ dλ` over `[380, 780] nm` with `80 x 5 nm` midpoint quadrature (bit-exact with `fs-render`).
#[must_use]
pub fn y_integral<M: DetMath>() -> f64 {
    let mut acc = 0.0;
    let dl = (LAMBDA_MAX - LAMBDA_MIN) / QUAD_BINS as f64;
    for k in 0..QUAD_BINS {
        let lambda = LAMBDA_MIN + (k as f64 + 0.5) * dl;
        acc += cie_y::<M>(lambda) * dl;
    }
    acc
}

/// XYZ of a reflectance/radiance spectrum under illuminant E using `80 x 5 nm` midpoint
/// quadrature normalized so `S ≡ 1` maps to `Y = 1` (bit-exact with `fs-render`).
#[must_use]
pub fn xyz_of_spectrum<M: DetMath>(s: impl Fn(f64) -> f64) -> [f64; 3] {
    let dl = (LAMBDA_MAX - LAMBDA_MIN) / QUAD_BINS as f64;
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    for k in 0..QUAD_BINS {
        let lambda = LAMBDA_MIN + (k as f64 + 0.5) * dl;
        let v = s(lambda);
        x += v * cie_x::<M>(lambda) * dl;
        y += v * cie_y::<M>(lambda) * dl;
        z += v * cie_z::<M>(lambda) * dl;
    }
    let kn = 1.0 / y_integral::<M>();
    [x * kn, y * kn, z * kn]
}

/// Bradford chromatic adaptation from illuminant E to CIE D65 (bit-exact with `fs-render`).
#[must_use]
pub fn xyz_e_to_d65(xyz: [f64; 3]) -> [f64; 3] {
    const M_BRADFORD: [[f64; 3]; 3] = [
        [0.895_1, 0.266_4, -0.161_4],
        [-0.750_2, 1.713_5, 0.036_7],
        [0.038_9, -0.068_5, 1.029_6],
    ];
    let mul = |m: &[[f64; 3]; 3], v: [f64; 3]| {
        [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ]
    };
    let cone_e = mul(&M_BRADFORD, [1.0, 1.0, 1.0]);
    let cone_d65 = mul(&M_BRADFORD, WHITEPOINT_D65);
    let cone = mul(&M_BRADFORD, xyz);
    let adapted = [
        cone[0] * cone_d65[0] / cone_e[0],
        cone[1] * cone_d65[1] / cone_e[1],
        cone[2] * cone_d65[2] / cone_e[2],
    ];
    let d = det3(&M_BRADFORD);
    let col = |k: usize| -> [f64; 3] {
        let mut id = [0.0; 3];
        id[k] = 1.0;
        [
            det3(&col_replaced(&M_BRADFORD, 0, &id)) / d,
            det3(&col_replaced(&M_BRADFORD, 1, &id)) / d,
            det3(&col_replaced(&M_BRADFORD, 2, &id)) / d,
        ]
    };
    let (i0, i1, i2) = (col(0), col(1), col(2));
    [
        i0[0] * adapted[0] + i1[0] * adapted[1] + i2[0] * adapted[2],
        i0[1] * adapted[0] + i1[1] * adapted[1] + i2[1] * adapted[2],
        i0[2] * adapted[0] + i1[2] * adapted[1] + i2[2] * adapted[2],
    ]
}

/// D65 CIE XYZ → linear sRGB (bit-exact with `fs-render`).
#[must_use]
pub fn xyz_to_linear_srgb(xyz: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = xyz;
    [
        3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z,
        -0.969_266_0 * x + 1.876_010_8 * y + 0.041_556_0 * z,
        0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z,
    ]
}

/// Linear sRGB → D65 CIE XYZ (bit-exact with `fs-render`).
#[must_use]
pub fn linear_srgb_to_xyz(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb;
    [
        0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b,
        0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b,
        0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b,
    ]
}

/// Jakob–Hanika bounded sigmoid-of-quadratic reflectance spectrum (`S(λ) in (0, 1)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiftedSpectrum {
    /// Quadratic polynomial coefficients `[c0, c1, c2]` over normalized wavelength `t = (λ-380)/400`.
    pub c: [f64; 3],
}

impl LiftedSpectrum {
    /// Evaluate reflectance in `(0, 1)` at wavelength `lambda` (nm).
    #[must_use]
    pub fn eval<M: DetMath>(&self, lambda: f64) -> f64 {
        let t = (lambda - LAMBDA_MIN) / (LAMBDA_MAX - LAMBDA_MIN);
        let p = (self.c[0] * t + self.c[1]) * t + self.c[2];
        0.5 + 0.5 * p / M::sqrt(1.0 + p * p)
    }

    /// Linear-sRGB round trip under illuminant E + Bradford D65 adaptation (bit-exact with `fs-render`).
    #[must_use]
    pub fn rgb<M: DetMath>(&self) -> [f64; 3] {
        xyz_to_linear_srgb(xyz_e_to_d65(xyz_of_spectrum::<M>(|l| self.eval::<M>(l))))
    }
}

/// Deterministic multi-start Gauss–Newton RGB → [`LiftedSpectrum`] uplift (bit-exact with `fs-render`).
#[must_use]
pub fn lift_rgb<M: DetMath>(rgb: [f64; 3]) -> LiftedSpectrum {
    let target = [
        rgb[0].clamp(0.0, 1.0),
        rgb[1].clamp(0.0, 1.0),
        rgb[2].clamp(0.0, 1.0),
    ];
    let mean = (target[0] + target[1] + target[2]) / 3.0;
    let p0 = inv_sigmoid::<M>(mean.clamp(0.004, 0.996));
    let starts = [[0.0, 0.0, p0], [8.0, -8.0, p0], [-8.0, 8.0, p0]];
    let mut best: Option<([f64; 3], f64)> = None;
    for start in starts {
        let (c, r2) = gauss_newton::<M>(start, target);
        if best.as_ref().is_none_or(|&(_, b)| r2 < b) {
            best = Some((c, r2));
        }
    }
    let (c, _) = best.unwrap_or(([0.0, 0.0, p0], f64::INFINITY));
    LiftedSpectrum { c }
}

fn inv_sigmoid<M: DetMath>(s: f64) -> f64 {
    let q = 2.0 * s - 1.0;
    q / M::sqrt((1.0 - q * q).max(1e-12))
}

fn gauss_newton<M: DetMath>(mut c: [f64; 3], target: [f64; 3]) -> ([f64; 3], f64) {
    let dl = (LAMBDA_MAX - LAMBDA_MIN) / QUAD_BINS as f64;
    let kn = 1.0 / y_integral::<M>();
    let mut damping = 1e-8_f64;
    let mut r2_prev = f64::INFINITY;
    for _ in 0..40 {
        let mut xyz = [0.0_f64; 3];
        let mut jxyz = [[0.0_f64; 3]; 3];
        for k in 0..QUAD_BINS {
            let lambda = LAMBDA_MIN + (k as f64 + 0.5) * dl;
            let t = (lambda - LAMBDA_MIN) / (LAMBDA_MAX - LAMBDA_MIN);
            let p = (c[0] * t + c[1]) * t + c[2];
            let root = M::sqrt(1.0 + p * p);
            let s = 0.5 + 0.5 * p / root;
            let dsdp = 0.5 / (root * root * root);
            let cmf = [cie_x::<M>(lambda), cie_y::<M>(lambda), cie_z::<M>(lambda)];
            let basis = [t * t, t, 1.0];
            for a in 0..3 {
                xyz[a] += s * cmf[a] * dl * kn;
                for b in 0..3 {
                    jxyz[a][b] += dsdp * basis[b] * cmf[a] * dl * kn;
                }
            }
        }
        let rgb = xyz_to_linear_srgb(xyz_e_to_d65(xyz));
        let r = [rgb[0] - target[0], rgb[1] - target[1], rgb[2] - target[2]];
        let r2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        if r2 < r2_prev {
            damping = (damping * 0.25).max(1e-12);
        } else {
            damping = (damping * 8.0).min(1.0);
        }
        r2_prev = r2;
        let mut j = [[0.0_f64; 3]; 3];
        for b in 0..3 {
            let col = xyz_to_linear_srgb(xyz_e_to_d65([jxyz[0][b], jxyz[1][b], jxyz[2][b]]));
            for a in 0..3 {
                j[a][b] = col[a];
            }
        }
        for (a, row) in j.iter_mut().enumerate() {
            row[a] += damping;
        }
        let d = det3(&j);
        if d.abs() < 1e-18 {
            break;
        }
        let rhs = [-r[0], -r[1], -r[2]];
        c[0] += det3(&col_replaced(&j, 0, &rhs)) / d;
        c[1] += det3(&col_replaced(&j, 1, &rhs)) / d;
        c[2] += det3(&col_replaced(&j, 2, &rhs)) / d;
    }
    let s = LiftedSpectrum { c };
    let rgb = s.rgb::<M>();
    let r = [rgb[0] - target[0], rgb[1] - target[1], rgb[2] - target[2]];
    (c, r[0] * r[0] + r[1] * r[1] + r[2] * r[2])
}

/// Homogeneous Beer–Lambert transmittance `exp(-sigma * length)`.
pub fn beer_lambert<M: DetMath>(sigma: f64, length: f64) -> Result<f64, OpticsError> {
    check_finite("sigma", sigma)?;
    check_finite("length", length)?;
    if sigma < 0.0 || length < 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "Beer-Lambert attenuation sigma and path length must be non-negative",
        });
    }
    Ok(M::exp(-sigma * length))
}

/// Cauchy dispersion law `n(lambda) = a + b / lambda_um^2 + c / lambda_um^4` (`lambda_nm > 0`).
pub fn cauchy_ior(lambda_nm: f64, a: f64, b_um2: f64, c_um4: f64) -> Result<f64, OpticsError> {
    check_finite("lambda_nm", lambda_nm)?;
    check_finite("a", a)?;
    check_finite("b_um2", b_um2)?;
    check_finite("c_um4", c_um4)?;
    if lambda_nm <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "wavelength must be strictly positive",
        });
    }
    let lam_um = lambda_nm * 1e-3;
    let inv_l2 = 1.0 / (lam_um * lam_um);
    let n = a + b_um2 * inv_l2 + c_um4 * inv_l2 * inv_l2;
    if !n.is_finite() || n < 1.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "Cauchy refractive index must be finite and >= 1.0",
        });
    }
    Ok(n)
}

/// Exact unpolarized dielectric Fresnel evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FresnelDielectricEval {
    /// Power reflectance in `[0, 1]`.
    pub reflectance: f64,
    /// Transmitted ray cosine in `[0, 1]`, or `0.0` under total internal reflection.
    pub transmitted_cosine: f64,
    /// True when Snell's law has no real transmitted ray (`sin^2(theta_t) >= 1`).
    pub total_internal_reflection: bool,
}

/// Snell transmitted cosine (`None` on total internal reflection).
pub fn snell_cos_t<M: DetMath>(
    incident_cosine: f64,
    eta_i: f64,
    eta_t: f64,
) -> Result<Option<f64>, OpticsError> {
    check_finite("incident_cosine", incident_cosine)?;
    check_finite("eta_i", eta_i)?;
    check_finite("eta_t", eta_t)?;
    if !(0.0..=1.0).contains(&incident_cosine) || eta_i <= 0.0 || eta_t <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "Snell requires cos_i in [0, 1] and positive refractive indices",
        });
    }
    let eta = eta_i / eta_t;
    let sin2_t = eta * eta * (1.0 - incident_cosine * incident_cosine).max(0.0);
    if sin2_t >= 1.0 {
        Ok(None)
    } else {
        Ok(Some(M::sqrt((1.0 - sin2_t).max(0.0))))
    }
}

/// Exact unpolarized dielectric Fresnel (matches `fs-render/src/dielectric.rs:409-454`).
pub fn fresnel_dielectric<M: DetMath>(
    incident_cosine: f64,
    eta_i: f64,
    eta_t: f64,
) -> Result<FresnelDielectricEval, OpticsError> {
    check_finite("incident_cosine", incident_cosine)?;
    check_finite("eta_i", eta_i)?;
    check_finite("eta_t", eta_t)?;
    if !(0.0..=1.0).contains(&incident_cosine) || eta_i <= 0.0 || eta_t <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "dielectric Fresnel requires cos_i in [0, 1] and positive refractive indices",
        });
    }
    if (eta_i - eta_t).abs() == 0.0 {
        return Ok(FresnelDielectricEval {
            reflectance: 0.0,
            transmitted_cosine: incident_cosine,
            total_internal_reflection: false,
        });
    }
    let Some(transmitted_cosine) = snell_cos_t::<M>(incident_cosine, eta_i, eta_t)? else {
        return Ok(FresnelDielectricEval {
            reflectance: 1.0,
            transmitted_cosine: 0.0,
            total_internal_reflection: true,
        });
    };
    let parallel_num = eta_t * incident_cosine - eta_i * transmitted_cosine;
    let parallel_den = eta_t * incident_cosine + eta_i * transmitted_cosine;
    let perp_num = eta_i * incident_cosine - eta_t * transmitted_cosine;
    let perp_den = eta_i * incident_cosine + eta_t * transmitted_cosine;
    if parallel_den <= 0.0 || perp_den <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "degenerate dielectric Fresnel denominator",
        });
    }
    let parallel = parallel_num / parallel_den;
    let perp = perp_num / perp_den;
    #[allow(clippy::manual_midpoint)]
    let reflectance = 0.5 * (parallel * parallel + perp * perp);
    Ok(FresnelDielectricEval {
        reflectance: reflectance.clamp(0.0, 1.0),
        transmitted_cosine,
        total_internal_reflection: false,
    })
}

/// Exact unpolarized conductor Fresnel for complex index `n_t - i k_t`
/// (matches `fs-render/src/conductor.rs:369-412`).
pub fn fresnel_conductor<M: DetMath>(
    incident_eta: f64,
    transmitted_eta: f64,
    transmitted_k: f64,
    incidence_cosine: f64,
) -> Result<f64, OpticsError> {
    check_finite("incident_eta", incident_eta)?;
    check_finite("transmitted_eta", transmitted_eta)?;
    check_finite("transmitted_k", transmitted_k)?;
    check_finite("incidence_cosine", incidence_cosine)?;
    if incident_eta <= 0.0
        || transmitted_eta <= 0.0
        || transmitted_k <= 0.0
        || !(0.0..=1.0).contains(&incidence_cosine)
    {
        return Err(OpticsError::InvalidParameter {
            detail: "conductor Fresnel requires positive eta/k and cos_i in [0, 1]",
        });
    }
    if incidence_cosine == 0.0 {
        return Ok(1.0);
    }
    let cosine = incidence_cosine;
    let rel_re = transmitted_eta / incident_eta;
    let rel_im = -transmitted_k / incident_eta;
    // rel^2
    let r2_re = rel_re * rel_re - rel_im * rel_im;
    let r2_im = 2.0 * rel_re * rel_im;
    let r2_norm2 = r2_re * r2_re + r2_im * r2_im;
    let sin2 = 1.0 - cosine * cosine;
    // 1 - sin2 / rel^2
    let z_re = 1.0 - sin2 * r2_re / r2_norm2;
    let z_im = sin2 * r2_im / r2_norm2;
    // principal complex sqrt(z)
    let mag = M::sqrt(z_re * z_re + z_im * z_im);
    let tc_re = M::sqrt(((mag + z_re) * 0.5).max(0.0));
    let tc_im_mag = M::sqrt(((mag - z_re) * 0.5).max(0.0));
    let tc_im = if z_im < 0.0 { -tc_im_mag } else { tc_im_mag };

    let c_div = |a: (f64, f64), b: (f64, f64)| -> (f64, f64) {
        let den = b.0 * b.0 + b.1 * b.1;
        ((a.0 * b.0 + a.1 * b.1) / den, (a.1 * b.0 - a.0 * b.1) / den)
    };
    let c_mul = |a: (f64, f64), b: (f64, f64)| -> (f64, f64) {
        (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
    };

    let rel_c = (rel_re * cosine, rel_im * cosine);
    let par = c_div(
        (rel_c.0 - tc_re, rel_c.1 - tc_im),
        (rel_c.0 + tc_re, rel_c.1 + tc_im),
    );
    let rel_tc = c_mul((rel_re, rel_im), (tc_re, tc_im));
    let perp = c_div(
        (cosine - rel_tc.0, -rel_tc.1),
        (cosine + rel_tc.0, rel_tc.1),
    );
    let par2 = par.0 * par.0 + par.1 * par.1;
    let perp2 = perp.0 * perp.0 + perp.1 * perp.1;
    #[allow(clippy::manual_midpoint)]
    let reflectance = 0.5 * (par2 + perp2);
    Ok(reflectance.clamp(0.0, 1.0))
}

fn det3(m: &[[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn col_replaced(m: &[[f64; 3]; 3], col: usize, v: &[f64; 3]) -> [[f64; 3]; 3] {
    let mut out = *m;
    for r in 0..3 {
        out[r][col] = v[r];
    }
    out
}
