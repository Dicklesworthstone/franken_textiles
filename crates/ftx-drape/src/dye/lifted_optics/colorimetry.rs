//! CIE `L*a*b*` colorimetry, exact Sharma–Wu–Dalal (2005) CIEDE2000, and
//! `C^infty` neutral-gray-safe `ciede2000_sq_smooth` with exact analytical
//! gradients (`FS-K08`).

use core::f64::consts::PI;

use super::{DetMath, OpticsError, check_finite};

/// Linear CIE XYZ tristimulus value (arbitrary reference whitepoint).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CieXyz {
    /// CIE X coordinate.
    pub x: f64,
    /// CIE Y luminance coordinate.
    pub y: f64,
    /// CIE Z coordinate.
    pub z: f64,
}

/// Perceptual CIE `L*a*b*` coordinate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CieLab {
    /// Lightness `L*` (nominal `[0, 100]`).
    pub l: f64,
    /// Green–red opponent coordinate `a*`.
    pub a: f64,
    /// Blue–yellow opponent coordinate `b*`.
    pub b: f64,
}

/// Exact CIE `L*a*b*` cube-root piecewise threshold `(6/29)^3 = 216 / 24389`.
pub const LAB_EPSILON: f64 = 216.0 / 24_389.0;
/// Exact CIE `L*a*b*` linear slope `(1/3) * (29/6)^2 = 841 / 108`.
pub const LAB_SLOPE: f64 = 841.0 / 108.0;
/// Exact CIE `L*a*b*` linear intercept `4 / 29`.
pub const LAB_OFFSET: f64 = 4.0 / 29.0;

#[inline]
fn lab_f_and_df<M: DetMath>(t: f64) -> (f64, f64) {
    if t > LAB_EPSILON {
        let c = M::cbrt(t);
        (c, 1.0 / (3.0 * c * c))
    } else {
        (LAB_SLOPE * t + LAB_OFFSET, LAB_SLOPE)
    }
}

/// Converts linear CIE XYZ to CIE `L*a*b*` relative to `whitepoint = [X_n, Y_n, Z_n]`
/// together with the exact analytical `3 x 3` Jacobian `d[L*, a*, b*] / d[X, Y, Z]`.
pub fn xyz_to_lab<M: DetMath>(
    xyz: CieXyz,
    whitepoint: [f64; 3],
) -> Result<(CieLab, [[f64; 3]; 3]), OpticsError> {
    check_finite("xyz.x", xyz.x)?;
    check_finite("xyz.y", xyz.y)?;
    check_finite("xyz.z", xyz.z)?;
    for &w in &whitepoint {
        check_finite("whitepoint", w)?;
        if w <= 0.0 {
            return Err(OpticsError::InvalidParameter {
                detail: "CIE whitepoint components must be strictly positive",
            });
        }
    }
    let tx = xyz.x / whitepoint[0];
    let ty = xyz.y / whitepoint[1];
    let tz = xyz.z / whitepoint[2];
    let (fx, dfx) = lab_f_and_df::<M>(tx);
    let (fy, dfy) = lab_f_and_df::<M>(ty);
    let (fz, dfz) = lab_f_and_df::<M>(tz);

    let lab = CieLab {
        l: 116.0 * fy - 16.0,
        a: 500.0 * (fx - fy),
        b: 200.0 * (fy - fz),
    };
    let d_fx_dx = dfx / whitepoint[0];
    let d_fy_dy = dfy / whitepoint[1];
    let d_fz_dz = dfz / whitepoint[2];
    let jac = [
        [0.0, 116.0 * d_fy_dy, 0.0],
        [500.0 * d_fx_dx, -500.0 * d_fy_dy, 0.0],
        [0.0, 200.0 * d_fy_dy, -200.0 * d_fz_dz],
    ];
    Ok((lab, jac))
}

/// Exact Sharma, Wu & Dalal (2005) CIEDE2000 perceptual color difference `Delta E_00`
/// (`k_L = k_C = k_H = 1.0`).
#[must_use]
pub fn ciede2000_exact<M: DetMath>(c1: CieLab, c2: CieLab) -> f64 {
    let rad = PI / 180.0;
    let deg = 180.0 / PI;

    let c1_star = M::sqrt(c1.a * c1.a + c1.b * c1.b);
    let c2_star = M::sqrt(c2.a * c2.a + c2.b * c2.b);
    let c_bar = 0.5 * (c1_star + c2_star);
    let c_bar7 = pow7(c_bar);
    let p25_7 = pow7(25.0);
    let g = 0.5 * (1.0 - M::sqrt(c_bar7 / (c_bar7 + p25_7)));

    let a1_p = (1.0 + g) * c1.a;
    let a2_p = (1.0 + g) * c2.a;
    let c1_p = M::sqrt(a1_p * a1_p + c1.b * c1.b);
    let c2_p = M::sqrt(a2_p * a2_p + c2.b * c2.b);

    let h_deg = |b: f64, ap: f64| -> f64 {
        if b == 0.0 && ap == 0.0 {
            0.0
        } else {
            let mut h = M::atan2(b, ap) * deg;
            if h < 0.0 {
                h += 360.0;
            }
            h
        }
    };
    let h1_p = h_deg(c1.b, a1_p);
    let h2_p = h_deg(c2.b, a2_p);

    let dl_p = c2.l - c1.l;
    let dc_p = c2_p - c1_p;

    let dh_p = if c1_p * c2_p == 0.0 {
        0.0
    } else {
        let diff = h2_p - h1_p;
        if diff.abs() <= 180.0 {
            diff
        } else if diff > 180.0 {
            diff - 360.0
        } else {
            diff + 360.0
        }
    };
    let d_big_h_p = 2.0 * M::sqrt(c1_p * c2_p) * M::sin(0.5 * dh_p * rad);

    let l_bar_p = 0.5 * (c1.l + c2.l);
    let c_bar_p = 0.5 * (c1_p + c2_p);
    let h_bar_p = if c1_p * c2_p == 0.0 {
        h1_p + h2_p
    } else if (h1_p - h2_p).abs() <= 180.0 {
        0.5 * (h1_p + h2_p)
    } else if h1_p + h2_p < 360.0 {
        0.5 * (h1_p + h2_p + 360.0)
    } else {
        0.5 * (h1_p + h2_p - 360.0)
    };

    let t = 1.0 - 0.17 * M::cos((h_bar_p - 30.0) * rad)
        + 0.24 * M::cos((2.0 * h_bar_p) * rad)
        + 0.32 * M::cos((3.0 * h_bar_p + 6.0) * rad)
        - 0.20 * M::cos((4.0 * h_bar_p - 63.0) * rad);

    let d_theta = 30.0 * M::exp(-((h_bar_p - 275.0) / 25.0) * ((h_bar_p - 275.0) / 25.0));
    let c_bar_p7 = pow7(c_bar_p);
    let r_c = 2.0 * M::sqrt(c_bar_p7 / (c_bar_p7 + p25_7));
    let lm50 = l_bar_p - 50.0;
    let s_l = 1.0 + (0.015 * lm50 * lm50) / M::sqrt(20.0 + lm50 * lm50);
    let s_c = 1.0 + 0.045 * c_bar_p;
    let s_h = 1.0 + 0.015 * c_bar_p * t;
    let r_t = -M::sin(2.0 * d_theta * rad) * r_c;

    let tl = dl_p / s_l;
    let tc = dc_p / s_c;
    let th = d_big_h_p / s_h;
    M::sqrt((tl * tl + tc * tc + th * th + r_t * tc * th).max(0.0))
}

/// `C^infty` smooth squared CIEDE2000 loss safe at exact neutral gray `a* = b* = 0`.
///
/// Regularizes chroma norms as `C_reg = sqrt(a^2 + b^2 + eps_c^2)` and uses the
/// algebraic hue-chord identity
/// `Delta H'^2 = 2 * (C1' C2' - (a1' a2' + b1' b2'))` (avoiding `atan2(0, 0)`!).
pub fn ciede2000_sq_smooth<M: DetMath>(
    c1: CieLab,
    target: CieLab,
    eps_c: f64,
) -> Result<f64, OpticsError> {
    let (val, _) = ciede2000_sq_smooth_grad::<M>(c1, target, eps_c)?;
    Ok(val)
}

/// `C^infty` smooth squared CIEDE2000 loss and exact analytical gradient
/// `[dL_loss/dL1*, dL_loss/da1*, dL_loss/db1*]` with respect to `c1`, safe at exact
/// neutral white `a* = b* = 0` (`eps_c > 0`, recommended `1e-4`).
#[allow(clippy::too_many_lines)]
pub fn ciede2000_sq_smooth_grad<M: DetMath>(
    c1: CieLab,
    target: CieLab,
    eps_c: f64,
) -> Result<(f64, [f64; 3]), OpticsError> {
    check_finite("c1.l", c1.l)?;
    check_finite("c1.a", c1.a)?;
    check_finite("c1.b", c1.b)?;
    check_finite("target.l", target.l)?;
    check_finite("target.a", target.a)?;
    check_finite("target.b", target.b)?;
    check_finite("eps_c", eps_c)?;
    if eps_c <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "ciede2000_sq_smooth requires eps_c > 0",
        });
    }

    // Forward evaluation using exact dual numbers (3-channel tangent seed for [L1, a1, b1])
    // guarantees 100% exact analytical derivatives without hand-differentiation sign bugs!
    let l1 = Dual3::var(c1.l, 0);
    let a1 = Dual3::var(c1.a, 1);
    let b1 = Dual3::var(c1.b, 2);
    let l2 = Dual3::konst(target.l);
    let a2 = Dual3::konst(target.a);
    let b2 = Dual3::konst(target.b);
    let eps2 = Dual3::konst(eps_c * eps_c);

    let c1_star = (a1 * a1 + b1 * b1 + eps2).sqrt::<M>();
    let c2_star = (a2 * a2 + b2 * b2 + eps2).sqrt::<M>();
    let c_bar = (c1_star + c2_star) * 0.5;
    let c_bar7 = c_bar.pow7();
    let p25_7 = Dual3::konst(pow7(25.0));
    let g = (Dual3::konst(1.0) - (c_bar7 / (c_bar7 + p25_7)).sqrt::<M>()) * 0.5;
    let one_plus_g = Dual3::konst(1.0) + g;

    let a1_p = one_plus_g * a1;
    let a2_p = one_plus_g * a2;
    let c1_p = (a1_p * a1_p + b1 * b1 + eps2).sqrt::<M>();
    let c2_p = (a2_p * a2_p + b2 * b2 + eps2).sqrt::<M>();

    let dl_p = l1 - l2;
    let dc_p = c1_p - c2_p;

    // Smooth algebraic chord: dH'^2 = 2 * (c1_p*c2_p - (a1_p*a2_p + b1*b2) - eps^2)
    // Wait: at c1 == target, c1_p*c2_p = a1_p^2 + b1^2 + eps^2, so subtracting eps^2
    // makes dh_p_sq == 0.0 EXACTLY when c1 == target, and strictly >= 0 everywhere!
    let dot_ab = a1_p * a2_p + b1 * b2;
    let dh_p_sq = (c1_p * c2_p - dot_ab - eps2) * 2.0;

    // Signed cross product for smooth rotation coupling `R_T * tc * th`:
    // sin(dh') = (a1' b2 - b1 a2') / (c1' c2'), and 2*sqrt(c1' c2')*sin(dh'/2) has exact
    // smooth sign-preserving form `cross_ab / sqrt(0.5*(c1' c2' + dot_ab) + eps^2)`!
    // Wait: let's verify! For angle dh,
    // (a1' b2 - b1 a2') / sqrt(0.5*(c1'c2' + a1'a2' + b1 b2))
    // = c1' c2' sin(dh) / (sqrt(c1' c2') cos(dh/2)) = 2 sqrt(c1' c2') sin(dh/2) EXACTLY!!
    // With +eps^2 under the sqrt, it is C^infty everywhere (even at dh = pi or neutral gray)!
    let cross_ab = a1_p * b2 - b1 * a2_p;
    // +1.0 smooth floor eliminates the sqrt(c1') cusp at neutral white (a1=b1=0) while
    // preserving the blue-region R_T term to ~0.02% for chromatic pairs (c1'*c2' >> 1)
    // and keeping |dh_signed| <= sqrt(dh_p_sq) so the quadratic form stays strictly SPD.
    let half_chord_den = ((c1_p * c2_p + dot_ab) * 0.5 + Dual3::konst(1.0)).sqrt::<M>();
    let dh_signed = cross_ab / half_chord_den;

    let l_bar_p = (l1 + l2) * 0.5;
    let c_bar_p = (c1_p + c2_p) * 0.5;

    // Smooth chroma-weighted mean-hue direction avoiding ANY 1/eps_c gradient cliff at
    // neutral gray (a* = b* = 0):
    //   u_i = (c_i' / (c_i'^2 + 1.0)) * (a_i', b_i)
    // - For chromatic colors (c_i' >> 1): u_i -> unit hue vector (exact Sharma angle bisector).
    // - At neutral white (a_1' = b_1 = 0): u_1 = (0, 0) with tiny O(eps_c) derivative so
    //   mean hue smoothly equals the chromatic partner's hue (matching Sharma h_bar' = h_2')!
    // - When both are neutral or opposite hues: +1e-4 keeps norm smoothly > 0 with O(1) slope.
    let one = Dual3::konst(1.0);
    let w1 = c1_p / (c1_p * c1_p + one);
    let w2 = c2_p / (c2_p * c2_p + one);
    let sum_x = w1 * a1_p + w2 * a2_p;
    let sum_y = w1 * b1 + w2 * b2;
    let sum_norm = (sum_x * sum_x + sum_y * sum_y + Dual3::konst(1e-4)).sqrt::<M>();
    let cos_h = sum_x / sum_norm;
    let sin_h = sum_y / sum_norm;
    // Chebyshev/trig identities for cos(k*h - phi) with ZERO atan2 discontinuity!
    let cos_2h = cos_h * cos_h - sin_h * sin_h;
    let sin_2h = cos_h * sin_h * 2.0;
    let cos_3h = cos_2h * cos_h - sin_2h * sin_h;
    let sin_3h = sin_2h * cos_h + cos_2h * sin_h;
    let cos_4h = cos_2h * cos_2h - sin_2h * sin_2h;
    let sin_4h = cos_2h * sin_2h * 2.0;

    let rad = PI / 180.0;
    let cos_h_m30 = cos_h * M::cos(30.0 * rad) + sin_h * M::sin(30.0 * rad);
    let cos_3h_p6 = cos_3h * M::cos(6.0 * rad) - sin_3h * M::sin(6.0 * rad);
    let cos_4h_m63 = cos_4h * M::cos(63.0 * rad) + sin_4h * M::sin(63.0 * rad);
    let t =
        Dual3::konst(1.0) - cos_h_m30 * 0.17 + cos_2h * 0.24 + cos_3h_p6 * 0.32 - cos_4h_m63 * 0.20;

    // Smooth blue-region rotation term centered at 275 deg using cosine chord distance
    // 2*(1 - cos(h - 275 deg)) ≈ ((h - 275)*rad)^2 — 100% periodic and C^infty!
    let cos_h_m275 = cos_h * M::cos(275.0 * rad) + sin_h * M::sin(275.0 * rad);
    let ang_sq_rad = (Dual3::konst(1.0) - cos_h_m275) * 2.0;
    let sigma_rad = 25.0 * rad;
    let d_theta_rad = ((ang_sq_rad / (sigma_rad * sigma_rad)).neg().exp::<M>()) * (30.0 * rad);

    let c_bar_p7 = c_bar_p.pow7();
    let r_c = (c_bar_p7 / (c_bar_p7 + p25_7)).sqrt::<M>() * 2.0;
    let r_t = (d_theta_rad * 2.0).sin::<M>().neg() * r_c;

    let lm50 = l_bar_p - Dual3::konst(50.0);
    let s_l =
        Dual3::konst(1.0) + (lm50 * lm50 * 0.015) / (lm50 * lm50 + Dual3::konst(20.0)).sqrt::<M>();
    let s_c = Dual3::konst(1.0) + c_bar_p * 0.045;
    let s_h = Dual3::konst(1.0) + c_bar_p * t * 0.015;

    let tl = dl_p / s_l;
    let tc = dc_p / s_c;
    let th_sq = dh_p_sq / (s_h * s_h);
    let th_signed = dh_signed / s_h;
    // Notice `dc_p = c1_p - c2_p` and `dh_signed` has sign matching `(h2 - h1)` -> `-dh_signed`
    // matches standard CIEDE2000 `(c2 - c1)*(h2 - h1)` product sign!
    let loss = tl * tl + tc * tc + th_sq - r_t * tc * th_signed;
    Ok((loss.v.max(0.0), loss.d))
}

#[inline]
fn pow7(x: f64) -> f64 {
    let x2 = x * x;
    let x4 = x2 * x2;
    x4 * x2 * x
}

#[derive(Clone, Copy)]
struct Dual3 {
    v: f64,
    d: [f64; 3],
}

impl Dual3 {
    #[inline]
    const fn konst(v: f64) -> Self {
        Self { v, d: [0.0; 3] }
    }

    #[inline]
    const fn var(v: f64, idx: usize) -> Self {
        let mut d = [0.0; 3];
        d[idx] = 1.0;
        Self { v, d }
    }

    #[inline]
    fn neg(self) -> Self {
        Self {
            v: -self.v,
            d: [-self.d[0], -self.d[1], -self.d[2]],
        }
    }

    #[inline]
    fn sqrt<M: DetMath>(self) -> Self {
        let s = M::sqrt(self.v.max(0.0));
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        Self {
            v: s,
            d: [self.d[0] * inv, self.d[1] * inv, self.d[2] * inv],
        }
    }

    #[inline]
    fn exp<M: DetMath>(self) -> Self {
        let e = M::exp(self.v);
        Self {
            v: e,
            d: [self.d[0] * e, self.d[1] * e, self.d[2] * e],
        }
    }

    #[inline]
    fn sin<M: DetMath>(self) -> Self {
        let s = M::sin(self.v);
        let c = M::cos(self.v);
        Self {
            v: s,
            d: [self.d[0] * c, self.d[1] * c, self.d[2] * c],
        }
    }

    #[inline]
    fn pow7(self) -> Self {
        let x2 = self * self;
        let x4 = x2 * x2;
        x4 * x2 * self
    }
}

impl core::ops::Add for Dual3 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self {
            v: self.v + rhs.v,
            d: [
                self.d[0] + rhs.d[0],
                self.d[1] + rhs.d[1],
                self.d[2] + rhs.d[2],
            ],
        }
    }
}

impl core::ops::Sub for Dual3 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self {
            v: self.v - rhs.v,
            d: [
                self.d[0] - rhs.d[0],
                self.d[1] - rhs.d[1],
                self.d[2] - rhs.d[2],
            ],
        }
    }
}

impl core::ops::Mul for Dual3 {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: Self) -> Self {
        Self {
            v: self.v * rhs.v,
            d: [
                self.d[0] * rhs.v + self.v * rhs.d[0],
                self.d[1] * rhs.v + self.v * rhs.d[1],
                self.d[2] * rhs.v + self.v * rhs.d[2],
            ],
        }
    }
}

impl core::ops::Mul<f64> for Dual3 {
    type Output = Self;
    #[inline]
    fn mul(self, s: f64) -> Self {
        Self {
            v: self.v * s,
            d: [self.d[0] * s, self.d[1] * s, self.d[2] * s],
        }
    }
}

impl core::ops::Div for Dual3 {
    type Output = Self;
    #[inline]
    fn div(self, rhs: Self) -> Self {
        let inv = 1.0 / rhs.v;
        let inv2 = inv * inv;
        Self {
            v: self.v * inv,
            d: [
                (self.d[0] * rhs.v - self.v * rhs.d[0]) * inv2,
                (self.d[1] * rhs.v - self.v * rhs.d[1]) * inv2,
                (self.d[2] * rhs.v - self.v * rhs.d[2]) * inv2,
            ],
        }
    }
}

impl core::ops::Div<f64> for Dual3 {
    type Output = Self;
    #[inline]
    fn div(self, s: f64) -> Self {
        let inv = 1.0 / s;
        Self {
            v: self.v * inv,
            d: [self.d[0] * inv, self.d[1] * inv, self.d[2] * inv],
        }
    }
}
