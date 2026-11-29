//! Two-flux Kubelka–Munk turbid-slab radiative transfer and Saunderson
//! surface-reflection correction with exact analytical derivatives (`FS-K08`).
//!
//! - Rationalized cancellation-free `R_inf(x) = 1 / (1 + x + sqrt(x*(x+2)))`
//!   and `dR_inf/dx = -R_inf / sqrt(x*(x+2))` (`x = K / S > 0`).
//! - Two-branch overflow- and `0/0`-free finite-thickness slab `R(K, S, h, R_g)`:
//!   - `u <= 1.0`: `sinhc(u)` + `cosh(u)` branch (exact transparent limit `Sh/(1+Sh)`),
//!   - `u > 1.0`: `tanh(u)` branch (never overflows even for `u = 1e6`, exact `R_inf` limit).

use super::fresnel_spectral::{SpectralGrid, cie_x, cie_y, cie_z};
use super::{DetMath, OpticsError, check_finite};

/// Rationalized infinite-thickness Kubelka–Munk reflectance `R_inf(x)` for `x = K / S >= 0`.
///
/// Uses `1 / (1 + x + sqrt(x * (x + 2)))` to eliminate catastrophic cancellation at large `x`.
pub fn kubelka_munk_r_inf<M: DetMath>(k_over_s: f64) -> Result<f64, OpticsError> {
    check_finite("k_over_s", k_over_s)?;
    if k_over_s < 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "Kubelka-Munk K/S ratio must be non-negative",
        });
    }
    let r = M::sqrt(k_over_s * (k_over_s + 2.0));
    Ok(1.0 / (1.0 + k_over_s + r))
}

/// Exact cancellation-free derivative `dR_inf / dx = -R_inf(x) / sqrt(x * (x + 2))` for `x > 0`.
pub fn kubelka_munk_r_inf_dx<M: DetMath>(k_over_s: f64) -> Result<f64, OpticsError> {
    check_finite("k_over_s", k_over_s)?;
    if k_over_s <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "Kubelka-Munk dR_inf/dx requires strictly positive K/S",
        });
    }
    let r = M::sqrt(k_over_s * (k_over_s + 2.0));
    let r_inf = 1.0 / (1.0 + k_over_s + r);
    Ok(-r_inf / r)
}

#[inline]
fn sinhc<M: DetMath>(u: f64) -> f64 {
    let u2 = u * u;
    if u.abs() < 1e-4 {
        1.0 + u2 * (1.0 / 6.0 + u2 * (1.0 / 120.0 + u2 / 5040.0))
    } else {
        (M::expm1(u) - M::expm1(-u)) / (2.0 * u)
    }
}

#[inline]
fn cosh_small<M: DetMath>(u: f64) -> f64 {
    let u2 = u * u;
    if u.abs() < 1e-4 {
        1.0 + u2 * (0.5 + u2 * (1.0 / 24.0 + u2 / 720.0))
    } else {
        0.5 * (M::exp(u) + M::exp(-u))
    }
}

/// Two-branch overflow- and `0/0`-free finite-thickness Kubelka–Munk reflectance `R(K, S, h; R_g)`.
///
/// Enforces `K >= 0`, `S > 0`, `thickness >= 0`, `backing_r in [0, 1]`.
pub fn kubelka_munk_finite_slab<M: DetMath>(
    k: f64,
    s: f64,
    thickness: f64,
    backing_r: f64,
) -> Result<f64, OpticsError> {
    check_finite("k", k)?;
    check_finite("s", s)?;
    check_finite("thickness", thickness)?;
    check_finite("backing_r", backing_r)?;
    if k < 0.0 || s <= 0.0 || thickness < 0.0 || !(0.0..=1.0).contains(&backing_r) {
        return Err(OpticsError::InvalidParameter {
            detail: "finite KM slab requires K >= 0, S > 0, thickness >= 0, backing_r in [0, 1]",
        });
    }
    let x = k / s;
    let a = 1.0 + x;
    let b = M::sqrt(x * (x + 2.0));
    let sh = s * thickness;
    let u = b * sh;

    let r = if u <= 1.0 {
        let sc = sinhc::<M>(u);
        let ch = cosh_small::<M>(u);
        let num = sh * (1.0 - a * backing_r) * sc + backing_r * ch;
        let den = sh * (a - backing_r) * sc + ch;
        num / den
    } else {
        let t = M::tanh(u);
        let num = (1.0 - a * backing_r) * t + b * backing_r;
        let den = (a - backing_r) * t + b;
        num / den
    };
    Ok(r.clamp(0.0, 1.0))
}

/// Exact analytical value and `(dR/dK, dR/dS)` of [`kubelka_munk_finite_slab`] for `K > 0, S > 0`.
pub fn kubelka_munk_finite_slab_and_grad<M: DetMath>(
    k: f64,
    s: f64,
    thickness: f64,
    backing_r: f64,
) -> Result<(f64, f64, f64), OpticsError> {
    let val = kubelka_munk_finite_slab::<M>(k, s, thickness, backing_r)?;
    if k <= 0.0 {
        return Err(OpticsError::InvalidParameter {
            detail: "finite KM slab gradient requires strictly positive K and S",
        });
    }
    let x = k / s;
    let a = 1.0 + x;
    let b = M::sqrt(x * (x + 2.0));
    let sh = s * thickness;
    let u = b * sh;

    // Exact derivatives with respect to (a, sh) using chain rule (da/dK = 1/S, da/dS = -K/S^2,
    // db/da = a/b, d(sh)/dS = thickness, du/da = (a/b)*sh, du/d(sh) = b).
    let (dr_da, dr_dsh) = if u <= 1.0 {
        let sc = sinhc::<M>(u);
        let ch = cosh_small::<M>(u);
        let dsc_du = if u.abs() < 1e-4 {
            let u2 = u * u;
            u * (1.0 / 3.0 + u2 * (1.0 / 30.0 + u2 / 840.0))
        } else {
            (ch - sc) / u
        };
        // d(sc)/du / u is smooth everywhere; compute d(ch)/du = u * sc
        let dch_du = u * sc;
        let num = sh * (1.0 - a * backing_r) * sc + backing_r * ch;
        let den = sh * (a - backing_r) * sc + ch;
        let inv_den2 = 1.0 / (den * den);

        // Partial wrt u holding a, sh fixed
        let dnum_du = sh * (1.0 - a * backing_r) * dsc_du + backing_r * dch_du;
        let dden_du = sh * (a - backing_r) * dsc_du + dch_du;
        let dr_du = (dnum_du * den - num * dden_du) * inv_den2;

        // Explicit partial wrt a holding u fixed: dnum/da = -sh*R_g*sc, dden/da = sh*sc
        let dr_da_exp = ((-sh * backing_r * sc) * den - num * (sh * sc)) * inv_den2;
        // Notice du/da = (a / b) * sh, and dsc_du / b = (dsc_du / u) * sh -> finite even as u -> 0!
        // Compute (dr_du / u) * (a * sh * sh) directly to avoid 0/0 when b -> 0!
        let dsc_over_u = if u.abs() < 1e-4 {
            let u2 = u * u;
            1.0 / 3.0 + u2 * (1.0 / 30.0 + u2 / 840.0)
        } else {
            (ch - sc) / (u * u)
        };
        let dnum_du_over_u = sh * (1.0 - a * backing_r) * dsc_over_u + backing_r * sc;
        let dden_du_over_u = sh * (a - backing_r) * dsc_over_u + sc;
        let dr_du_over_u = (dnum_du_over_u * den - num * dden_du_over_u) * inv_den2;
        let total_dr_da = dr_da_exp + dr_du_over_u * (a * sh * sh);

        // Partial wrt sh: explicit + dr_du * b
        let dnum_dsh_exp = (1.0 - a * backing_r) * sc;
        let dden_dsh_exp = (a - backing_r) * sc;
        let dr_dsh_exp = (dnum_dsh_exp * den - num * dden_dsh_exp) * inv_den2;
        let total_dr_dsh = dr_dsh_exp + dr_du * b;
        (total_dr_da, total_dr_dsh)
    } else {
        let t = M::tanh(u);
        let dt_du = (1.0 - t * t).max(0.0);
        let num = (1.0 - a * backing_r) * t + b * backing_r;
        let den = (a - backing_r) * t + b;
        let inv_den2 = 1.0 / (den * den);

        let dnum_dt = 1.0 - a * backing_r;
        let dden_dt = a - backing_r;
        let dr_dt = (dnum_dt * den - num * dden_dt) * inv_den2;

        let db_da = a / b;
        let dnum_da_exp = -backing_r * t + db_da * backing_r;
        let dden_da_exp = t + db_da;
        let dr_da_exp = (dnum_da_exp * den - num * dden_da_exp) * inv_den2;
        let total_dr_da = dr_da_exp + dr_dt * dt_du * (db_da * sh);
        let total_dr_dsh = dr_dt * dt_du * b;
        (total_dr_da, total_dr_dsh)
    };

    let dr_dk = dr_da / s;
    let dr_ds = dr_da * (-k / (s * s)) + dr_dsh * thickness;
    Ok((val, dr_dk, dr_ds))
}

/// Saunderson external/internal surface reflectance correction:
/// `R_meas = r1 + (1 - r1)(1 - r2) R_km / (1 - r2 R_km)`.
pub fn saunderson_correct(r_km: f64, r1: f64, r2: f64) -> Result<f64, OpticsError> {
    check_finite("r_km", r_km)?;
    check_finite("r1", r1)?;
    check_finite("r2", r2)?;
    if !(0.0..=1.0).contains(&r_km) || !(0.0..1.0).contains(&r1) || !(0.0..1.0).contains(&r2) {
        return Err(OpticsError::InvalidParameter {
            detail: "Saunderson requires r_km in [0, 1] and r1, r2 in [0, 1)",
        });
    }
    let den = 1.0 - r2 * r_km;
    Ok(r1 + (1.0 - r1) * (1.0 - r2) * r_km / den)
}

/// Exact derivative `d(R_meas) / d(R_km)` of [`saunderson_correct`].
pub fn saunderson_correct_dr(r_km: f64, r1: f64, r2: f64) -> Result<f64, OpticsError> {
    check_finite("r_km", r_km)?;
    check_finite("r1", r1)?;
    check_finite("r2", r2)?;
    if !(0.0..=1.0).contains(&r_km) || !(0.0..1.0).contains(&r1) || !(0.0..1.0).contains(&r2) {
        return Err(OpticsError::InvalidParameter {
            detail: "Saunderson requires r_km in [0, 1] and r1, r2 in [0, 1)",
        });
    }
    let den = 1.0 - r2 * r_km;
    Ok((1.0 - r1) * (1.0 - r2) / (den * den))
}

/// Specification of a multi-colorant Kubelka–Munk turbid medium on a [`SpectralGrid`].
#[derive(Clone, Debug, PartialEq)]
pub struct MultiColorantKmSpec {
    /// Wavelength integration grid and illuminant.
    pub grid: SpectralGrid,
    /// Strictly positive substrate absorption spectrum `K_sub(λ)` (`m^-1`, length == `grid.len()`).
    pub k_sub: Vec<f64>,
    /// Strictly positive substrate scattering spectrum `S_sub(λ)` (`m^-1`, length == `grid.len()`).
    pub s_sub: Vec<f64>,
    /// Unit absorption spectra `k_p(λ)` per colorant (`m^-1 / (mol/m^3)`, each length == `grid.len()`).
    pub k_primaries: Vec<Vec<f64>>,
    /// Unit scattering spectra `s_p(λ)` per colorant (`m^-1 / (mol/m^3)`, each length == `grid.len()`).
    pub s_primaries: Vec<Vec<f64>>,
    /// External specular reflection coefficient `r1 in [0, 1)`.
    pub saunderson_r1: f64,
    /// Internal diffuse reflection coefficient `r2 in [0, 1)`.
    pub saunderson_r2: f64,
    /// Optional finite slab `(thickness_m, backing_r)` (`None` => infinite slab `R_inf`).
    pub finite_slab: Option<(f64, f64)>,
}

impl MultiColorantKmSpec {
    /// Validates strict positivity of `K_sub`, `S_sub`, non-negativity of colorant spectra,
    /// and matching wavelength grid lengths.
    pub fn validate(&self) -> Result<(), OpticsError> {
        let n_lam = self.grid.len();
        if self.k_sub.len() != n_lam {
            return Err(OpticsError::DimensionMismatch {
                expected: n_lam,
                got: self.k_sub.len(),
            });
        }
        if self.s_sub.len() != n_lam {
            return Err(OpticsError::DimensionMismatch {
                expected: n_lam,
                got: self.s_sub.len(),
            });
        }
        if self.k_primaries.len() != self.s_primaries.len() {
            return Err(OpticsError::DimensionMismatch {
                expected: self.k_primaries.len(),
                got: self.s_primaries.len(),
            });
        }
        for &v in &self.k_sub {
            check_finite("k_sub", v)?;
            if v <= 0.0 {
                return Err(OpticsError::InvalidParameter {
                    detail: "substrate K_sub(lambda) must be strictly positive",
                });
            }
        }
        for &v in &self.s_sub {
            check_finite("s_sub", v)?;
            if v <= 0.0 {
                return Err(OpticsError::InvalidParameter {
                    detail: "substrate S_sub(lambda) must be strictly positive",
                });
            }
        }
        for kp in &self.k_primaries {
            if kp.len() != n_lam {
                return Err(OpticsError::DimensionMismatch {
                    expected: n_lam,
                    got: kp.len(),
                });
            }
            for &v in kp {
                check_finite("k_primary", v)?;
                if v < 0.0 {
                    return Err(OpticsError::InvalidParameter {
                        detail: "primary k_p(lambda) must be non-negative",
                    });
                }
            }
        }
        for sp in &self.s_primaries {
            if sp.len() != n_lam {
                return Err(OpticsError::DimensionMismatch {
                    expected: n_lam,
                    got: sp.len(),
                });
            }
            for &v in sp {
                check_finite("s_primary", v)?;
                if v < 0.0 {
                    return Err(OpticsError::InvalidParameter {
                        detail: "primary s_p(lambda) must be non-negative",
                    });
                }
            }
        }
        check_finite("saunderson_r1", self.saunderson_r1)?;
        check_finite("saunderson_r2", self.saunderson_r2)?;
        if !(0.0..1.0).contains(&self.saunderson_r1) || !(0.0..1.0).contains(&self.saunderson_r2) {
            return Err(OpticsError::InvalidParameter {
                detail: "Saunderson r1 and r2 must lie in [0, 1)",
            });
        }
        if let Some((h, rg)) = self.finite_slab {
            check_finite("thickness_m", h)?;
            check_finite("backing_r", rg)?;
            if h < 0.0 || !(0.0..=1.0).contains(&rg) {
                return Err(OpticsError::InvalidParameter {
                    detail: "finite slab thickness must be >= 0 and backing_r in [0, 1]",
                });
            }
        }
        Ok(())
    }

    /// Evaluates linear CIE XYZ (`Y = 1` for `R = 1`) and exact analytical Jacobian
    /// `dXYZ / dc_p` (`Vec<[f64; 3]>` of length `n_primaries`) for non-negative
    /// concentrations `concentrations`.
    pub fn concentrations_to_xyz_and_jac<M: DetMath>(
        &self,
        concentrations: &[f64],
    ) -> Result<([f64; 3], Vec<[f64; 3]>), OpticsError> {
        self.validate()?;
        let n_p = self.k_primaries.len();
        if concentrations.len() != n_p {
            return Err(OpticsError::DimensionMismatch {
                expected: n_p,
                got: concentrations.len(),
            });
        }
        for &c in concentrations {
            check_finite("concentration", c)?;
            if c < 0.0 {
                return Err(OpticsError::InvalidParameter {
                    detail: "colorant concentration must be non-negative",
                });
            }
        }

        let n_lam = self.grid.len();
        let mut xyz = [0.0_f64; 3];
        let mut jac = vec![[0.0_f64; 3]; n_p];
        let mut y_norm = 0.0_f64;

        for l in 0..n_lam {
            let lam = self.grid.wavelength_nm(l);
            let spd = self.grid.illuminant_spd(l);
            let w = [
                spd * cie_x::<M>(lam),
                spd * cie_y::<M>(lam),
                spd * cie_z::<M>(lam),
            ];
            y_norm += w[1];

            let mut k_tot = self.k_sub[l];
            let mut s_tot = self.s_sub[l];
            for p in 0..n_p {
                k_tot += concentrations[p] * self.k_primaries[p][l];
                s_tot += concentrations[p] * self.s_primaries[p][l];
            }

            let (r_km, dr_dk, dr_ds) = if let Some((h, rg)) = self.finite_slab {
                kubelka_munk_finite_slab_and_grad::<M>(k_tot, s_tot, h, rg)?
            } else {
                let x = k_tot / s_tot;
                let r_inf = kubelka_munk_r_inf::<M>(x)?;
                let dr_dx = kubelka_munk_r_inf_dx::<M>(x)?;
                (r_inf, dr_dx / s_tot, dr_dx * (-k_tot / (s_tot * s_tot)))
            };

            let r_meas = saunderson_correct(r_km, self.saunderson_r1, self.saunderson_r2)?;
            let dr_meas_dr_km =
                saunderson_correct_dr(r_km, self.saunderson_r1, self.saunderson_r2)?;

            for a in 0..3 {
                xyz[a] += r_meas * w[a];
            }
            for p in 0..n_p {
                let dr_dc = dr_meas_dr_km
                    * (dr_dk * self.k_primaries[p][l] + dr_ds * self.s_primaries[p][l]);
                for a in 0..3 {
                    jac[p][a] += dr_dc * w[a];
                }
            }
        }

        let inv_y = 1.0 / y_norm;
        for v in &mut xyz {
            *v *= inv_y;
        }
        for row in &mut jac {
            for v in row {
                *v *= inv_y;
            }
        }
        Ok((xyz, jac))
    }
}
