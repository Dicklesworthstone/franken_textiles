//! Stage 2 radiometric Kubelka–Munk + Saunderson fiber optics, CIE D65 XYZ <-> L*a*b*,
//! Sharma et al. (2005) exact CIEDE2000, and `C^infty` neutral-gray-safe `ciede2000_sq_smooth`
//! with exact analytical gradient (`FTX-K14`).
//!
//! Zero platform libm: every transcendental uses `ftx_core::det` (`cbrt`, `pow`, `exp`, `ln`,
//! `sin`, `cos`, `atan2`, `sqrt`). Zero hot-loop `mul_add`.

use ftx_core::{Refusal, RefusalCode, det};
use ftx_pattern::dye::DyeMachineProfile;
use serde::{Deserialize, Serialize};

/// Linear radiometric CIE 1931 XYZ tristimulus under CIE D65 illuminant (`Y_white = 1.0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CieXyz {
    /// CIE X tristimulus.
    pub x: f64,
    /// CIE Y luminance tristimulus.
    pub y: f64,
    /// CIE Z tristimulus.
    pub z: f64,
}

/// Perceptual CIE 1976 `L*a*b*` color coordinates under D65 (`L* in [0, 100]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CieLab {
    /// Lightness `L*`.
    pub l: f64,
    /// Green-red axis `a*`.
    pub a: f64,
    /// Blue-yellow axis `b*`.
    pub b: f64,
}

/// D65 reference white point (CIE 1931 2° standard observer, normalized `Y_n = 1.0`).
pub const D65_XN: f64 = 0.950_47;
/// D65 reference white Y.
pub const D65_YN: f64 = 1.000_00;
/// D65 reference white Z.
pub const D65_ZN: f64 = 1.088_83;

/// Number of spectral wavelength nodes (400..=700 nm, 10 nm step).
pub const SPECTRAL_NODES: usize = 31;

/// Rationalized, cancellation-free infinite-slab Kubelka–Munk reflectance
/// `R_inf(x) = 1 / (1 + x + sqrt(x * (x + 2)))` where `x = K / S >= 0`.
/// Delegates directly to lifted `fs-optics::kernel::kubelka_munk` (`FTX-K14`).
#[must_use]
pub fn kubelka_munk_r_inf(k_over_s: f64) -> f64 {
    if !k_over_s.is_finite() {
        return f64::NAN;
    }
    let x = k_over_s.max(0.0);
    super::lifted_optics::kubelka_munk_r_inf::<super::lifted_optics::FtxDetMath>(x)
        .unwrap_or(f64::NAN)
}

/// Derivative `d R_inf / d x` of [`kubelka_munk_r_inf`] (`x = K / S > 0`).
/// Delegates directly to lifted `fs-optics::kernel::kubelka_munk` (`FTX-K14`).
#[must_use]
pub fn kubelka_munk_r_inf_dx(k_over_s: f64) -> f64 {
    if !k_over_s.is_finite() {
        return f64::NAN;
    }
    let x = k_over_s.max(1e-12);
    super::lifted_optics::kubelka_munk_r_inf_dx::<super::lifted_optics::FtxDetMath>(x)
        .unwrap_or(f64::NAN)
}

/// Two-branch overflow- and 0/0-free finite-thickness Kubelka–Munk reflectance `R(h)` over a black
/// backing (`R_g = 0`), delegating directly to lifted `fs-optics::kernel::kubelka_munk` (`FTX-K14`).
#[must_use]
pub fn kubelka_munk_finite_slab(k: f64, s: f64, thickness: f64) -> f64 {
    if !k.is_finite() || !s.is_finite() || !thickness.is_finite() {
        return f64::NAN;
    }
    let k = k.max(0.0);
    let s = s.max(1e-12);
    let h = thickness.max(0.0);
    if h == 0.0 {
        return 0.0;
    }
    super::lifted_optics::kubelka_munk_finite_slab::<super::lifted_optics::FtxDetMath>(k, s, h, 0.0)
        .unwrap_or(f64::NAN)
}

/// Saunderson external (`r1`) and internal (`r2`) surface reflection correction.
/// Delegates directly to lifted `fs-optics::kernel::kubelka_munk` (`FTX-K14`).
#[must_use]
pub fn saunderson_correct(r_km: f64, r1: f64, r2: f64) -> f64 {
    super::lifted_optics::saunderson_correct(r_km, r1, r2).unwrap_or(f64::NAN)
}

/// Derivative `d R_meas / d R_km` of [`saunderson_correct`].
/// Delegates directly to lifted `fs-optics::kernel::kubelka_munk` (`FTX-K14`).
#[must_use]
pub fn saunderson_correct_dr(r_km: f64, r1: f64, r2: f64) -> f64 {
    super::lifted_optics::saunderson_correct_dr(r_km, r1, r2).unwrap_or(f64::NAN)
}

/// Spectral `K(lambda)` & `S(lambda)` unit-concentration card for one dye primary (31 nodes, 400..700 nm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrimarySpectralCard {
    /// Primary identifier.
    pub id: String,
    /// Unit-dose absorption coefficient `k_unit[i] >= 0` at 400..=700 nm (10 nm step).
    pub k_unit: [f64; SPECTRAL_NODES],
    /// Unit-dose scattering contribution `s_unit[i] >= 0`.
    pub s_unit: [f64; SPECTRAL_NODES],
}

/// Complete yarn-substrate + multi-primary Kubelka–Munk / Saunderson optical forward model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DyeOpticsModel {
    /// Undyed yarn substrate absorption `K_sub(lambda) > 0` (prevents `K = 0` singularity).
    pub k_substrate: [f64; SPECTRAL_NODES],
    /// Undyed yarn substrate scattering `S_sub(lambda) > 0`.
    pub s_substrate: [f64; SPECTRAL_NODES],
    /// Dye primary spectral cards.
    pub primaries: Vec<PrimarySpectralCard>,
    /// Saunderson external specular reflectance (`~0.03` matte wool/cotton).
    pub saunderson_r1: f64,
    /// Saunderson internal diffuse reflectance (`~0.55`).
    pub saunderson_r2: f64,
    /// Pre-normalized D65 * CIE 1931 observer quadrature weights `[wx, wy, wz]` per node (`sum wy == 1.0`).
    pub xyz_weights: [[f64; 3]; SPECTRAL_NODES],
}

/// Resolved optical forward model for a [`DyeMachineProfile`], recording whether primary `K/S`
/// curves came from explicit 31-node machine cards or the synthetic 1..=4 primary baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedDyeOptics {
    /// Validated Kubelka–Munk + Saunderson optical model aligned to `machine.primaries`.
    pub model: DyeOpticsModel,
    /// `true` iff every primary card was built from explicit 31-node `k_spectrum`/`s_spectrum`
    /// fields on `DyeMachineProfile`; `false` for the synthetic cotton CMYK baseline.
    ///
    /// Note: substrate `K/S` and Saunderson reflectances remain the synthetic cotton baseline,
    /// so `uses_machine_spectra == true` never by itself claims calibrated color fidelity.
    pub uses_machine_spectra: bool,
}

impl DyeOpticsModel {
    /// Resolves a [`DyeOpticsModel`] matching every primary of `machine`.
    ///
    /// - If every primary supplies 31-node `k_spectrum` and `s_spectrum` cards (400..=700 nm,
    ///   10 nm step), uses those exact primary cards (supporting arbitrary primary counts,
    ///   including 5+ spot/hexachrome rigs) over the synthetic cotton substrate baseline.
    /// - If all primaries omit `k_spectrum` and `s_spectrum`, falls back to the 1..=4 primary
    ///   [`Self::synthetic_cmyk_cotton`] baseline and refuses machines with `> 4` primaries
    ///   ([`RefusalCode::UnqualifiedProcess`]).
    /// - Refuses partial spectral coverage or non-31-node spectra fail-closed
    ///   ([`RefusalCode::InvalidDocument`]) rather than silently substituting synthetic curves.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`], [`RefusalCode::OutOfRange`], [`RefusalCode::NonFinite`],
    /// [`RefusalCode::MaterialProcessHazard`], or [`RefusalCode::UnqualifiedProcess`].
    pub fn from_machine_profile(machine: &DyeMachineProfile) -> Result<ResolvedDyeOptics, Refusal> {
        machine.validate()?;
        let mut baseline = Self::synthetic_cmyk_cotton();
        let with_spectra = machine
            .primaries
            .iter()
            .filter(|p| !p.k_spectrum.is_empty() || !p.s_spectrum.is_empty())
            .count();
        if with_spectra == 0 {
            if machine.primaries.len() > baseline.primaries.len() {
                return Err(Refusal::new(
                    RefusalCode::UnqualifiedProcess,
                    format!(
                        "synthetic dye optics supports 1..={} primaries; custom machine '{}' declares {} primaries without 31-node K/S spectra",
                        baseline.primaries.len(),
                        machine.id,
                        machine.primaries.len()
                    ),
                )
                .repair("supply 31-node k_spectrum and s_spectrum cards (400..=700 nm, 10 nm step) on every primary or use a 1..=4 primary machine profile"));
            }
            baseline.primaries.truncate(machine.primaries.len());
            return Ok(ResolvedDyeOptics {
                model: baseline,
                uses_machine_spectra: false,
            });
        }
        if with_spectra != machine.primaries.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "custom dye machine '{}' mixes primaries with and without K/S spectra ({with_spectra}/{} supplied)",
                    machine.id,
                    machine.primaries.len()
                ),
            )
            .repair("supply 31-node k_spectrum and s_spectrum cards (400..=700 nm, 10 nm step) on every primary, or omit all to use the 1..=4 primary synthetic baseline"));
        }
        let mut primaries = Vec::with_capacity(machine.primaries.len());
        for p in &machine.primaries {
            if p.k_spectrum.len() != SPECTRAL_NODES || p.s_spectrum.len() != SPECTRAL_NODES {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!(
                        "primary '{}' K/S spectrum has ({}, {}) nodes; expected {SPECTRAL_NODES} nodes (400..=700 nm, 10 nm step)",
                        p.id,
                        p.k_spectrum.len(),
                        p.s_spectrum.len()
                    ),
                )
                .repair("resample k_spectrum and s_spectrum onto the 31-node 400..=700 nm (10 nm) grid"));
            }
            let mut k_unit = [0.0; SPECTRAL_NODES];
            let mut s_unit = [0.0; SPECTRAL_NODES];
            k_unit.copy_from_slice(&p.k_spectrum);
            s_unit.copy_from_slice(&p.s_spectrum);
            primaries.push(PrimarySpectralCard {
                id: p.id.clone(),
                k_unit,
                s_unit,
            });
        }
        baseline.primaries = primaries;
        baseline.validate()?;
        Ok(ResolvedDyeOptics {
            model: baseline,
            uses_machine_spectra: true,
        })
    }

    /// Builds a physically plausible synthetic 4-primary CMYK reactive-dye spectral model on natural
    /// ecru cotton/wool yarn (tagged `Evidence::Estimate` until spectrophotometer Exp-4 calibration!).
    #[must_use]
    pub fn synthetic_cmyk_cotton() -> Self {
        let mut xyz_weights = [[0.0; 3]; SPECTRAL_NODES];
        let mut sum_y = 0.0;
        for (i, w) in xyz_weights.iter_mut().enumerate() {
            let lam = 400.0 + 10.0 * (i as f64);
            // Smooth analytic Wyman et al. (2013) CIE 1931 color matching approximation * D65 daylight
            let d65 = 0.95 + 0.15 * det::sin((lam - 420.0) * 0.014);
            let x_bar = 1.056 * gauss(lam, 599.8, 37.9, 31.0)
                + 0.362 * gauss(lam, 442.0, 16.0, 26.7)
                - 0.065 * gauss(lam, 501.1, 20.4, 26.2);
            let y_bar =
                0.821 * gauss(lam, 568.8, 46.9, 40.5) + 0.286 * gauss(lam, 530.9, 16.3, 31.1);
            let z_bar =
                1.217 * gauss(lam, 437.0, 11.8, 36.0) + 0.681 * gauss(lam, 459.0, 26.0, 13.8);
            w[0] = (d65 * x_bar).max(0.0);
            w[1] = (d65 * y_bar).max(0.0);
            w[2] = (d65 * z_bar).max(0.0);
            sum_y += w[1];
        }
        // Normalize exactly to CIE D65 white point (D65_XN, D65_YN, D65_ZN) on a 100% white reflector
        let mut sum_x = 0.0;
        let mut sum_z = 0.0;
        for w in &xyz_weights {
            sum_x += w[0];
            sum_z += w[2];
        }
        for w in &mut xyz_weights {
            w[0] *= D65_XN / sum_x.max(1e-12);
            w[1] *= D65_YN / sum_y.max(1e-12);
            w[2] *= D65_ZN / sum_z.max(1e-12);
        }

        let mut k_sub = [0.025; SPECTRAL_NODES];
        let s_sub = [1.0; SPECTRAL_NODES];
        // Slight warm ecru tint in blue wavelengths (400-460 nm)
        for (i, k) in k_sub.iter_mut().enumerate() {
            let lam = 400.0 + 10.0 * (i as f64);
            *k = 0.015 + 0.045 * det::exp(-((lam - 400.0) / 55.0) * ((lam - 400.0) / 55.0));
        }

        let make_card = |id: &str, peak_nm: f64, width_nm: f64, strength: f64| {
            let mut k_unit = [0.0; SPECTRAL_NODES];
            for (i, k) in k_unit.iter_mut().enumerate() {
                let lam = 400.0 + 10.0 * (i as f64);
                let z = (lam - peak_nm) / width_nm;
                *k = strength * det::exp(-0.5 * z * z) + 0.05 * strength;
            }
            PrimarySpectralCard {
                id: id.to_string(),
                k_unit,
                s_unit: [0.0; SPECTRAL_NODES],
            }
        };

        let cyan = make_card("cyan", 635.0, 52.0, 12.0); // absorbs red
        let magenta = make_card("magenta", 545.0, 44.0, 12.0); // absorbs green
        let yellow = make_card("yellow", 435.0, 42.0, 13.0); // absorbs blue
        let black = PrimarySpectralCard {
            id: "black".to_string(),
            k_unit: [14.0; SPECTRAL_NODES],
            s_unit: [0.0; SPECTRAL_NODES],
        };

        Self {
            k_substrate: k_sub,
            s_substrate: s_sub,
            primaries: vec![cyan, magenta, yellow, black],
            saunderson_r1: 0.025,
            saunderson_r2: 0.50,
            xyz_weights,
        }
    }

    /// Validates substrate optics, primary spectral cards, Saunderson coefficients, and CIE D65
    /// quadrature weights fail-closed (never silently clamping singular or non-finite parameters).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], or [`RefusalCode::OutOfRange`].
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.primaries.is_empty() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "DyeOpticsModel requires at least one primary spectral card",
            ));
        }
        Refusal::finite("saunderson_r1", self.saunderson_r1)?;
        Refusal::finite("saunderson_r2", self.saunderson_r2)?;
        if !(0.0..1.0).contains(&self.saunderson_r1) || !(0.0..1.0).contains(&self.saunderson_r2) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "Saunderson reflectances must lie in [0, 1) (got r1={}, r2={})",
                    self.saunderson_r1, self.saunderson_r2
                ),
            ));
        }
        for i in 0..SPECTRAL_NODES {
            Refusal::finite("k_substrate", self.k_substrate[i])?;
            Refusal::finite("s_substrate", self.s_substrate[i])?;
            if self.k_substrate[i] <= 0.0 || self.s_substrate[i] <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "substrate K/S at spectral node {i} must be strictly positive (got K={}, S={})",
                        self.k_substrate[i], self.s_substrate[i]
                    ),
                ));
            }
            for &w in &self.xyz_weights[i] {
                Refusal::finite("xyz_weights", w)?;
                if w < 0.0 {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!("xyz_weights at spectral node {i} cannot be negative (got {w})"),
                    ));
                }
            }
        }
        for (p_idx, primary) in self.primaries.iter().enumerate() {
            if primary.id.trim().is_empty() {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("primary spectral card[{p_idx}] requires a non-empty id"),
                ));
            }
            for i in 0..SPECTRAL_NODES {
                Refusal::finite("k_unit", primary.k_unit[i])?;
                Refusal::finite("s_unit", primary.s_unit[i])?;
                if primary.k_unit[i] < 0.0 || primary.s_unit[i] < 0.0 {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "primary '{}' K/S at node {i} cannot be negative",
                            primary.id
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Evaluates linear radiometric CIE D65 XYZ tristimulus AND exact Jacobian `d(X,Y,Z)/d(c_p)`
    /// for primary concentrations `c` (length == `self.primaries.len()`).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`], [`RefusalCode::NonFinite`], or [`RefusalCode::OutOfRange`]
    /// if the model or concentration vector is invalid.
    pub fn concentrations_to_xyz_and_jac(
        &self,
        conc: &[f64],
    ) -> Result<(CieXyz, Vec<[f64; 3]>), Refusal> {
        self.validate()?;
        let n_p = self.primaries.len();
        if conc.len() != n_p {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "expected {n_p} dye primary concentrations, got {}",
                    conc.len()
                ),
            ));
        }
        for (p, &cp) in conc.iter().enumerate() {
            Refusal::finite("primary_concentration", cp)?;
            if cp < -1e-12 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("dye primary concentration[{p}] = {cp} cannot be negative"),
                ));
            }
        }
        let mut xyz = CieXyz::default();
        let mut jac = vec![[0.0; 3]; n_p];

        for i in 0..SPECTRAL_NODES {
            let mut k = self.k_substrate[i];
            let mut s = self.s_substrate[i];
            for p in 0..n_p {
                let cp = conc[p].max(0.0);
                k += cp * self.primaries[p].k_unit[i];
                s += cp * self.primaries[p].s_unit[i];
            }
            Refusal::finite("spectral_k", k)?;
            Refusal::finite("spectral_s", s)?;
            let x_ks = k / s;
            Refusal::finite("spectral_k_over_s", x_ks)?;
            let r_km =
                super::lifted_optics::kubelka_munk_r_inf::<super::lifted_optics::FtxDetMath>(x_ks)
                    .map_err(super::lifted_optics::optics_error_to_refusal)?;
            let r_meas = super::lifted_optics::saunderson_correct(
                r_km,
                self.saunderson_r1,
                self.saunderson_r2,
            )
            .map_err(super::lifted_optics::optics_error_to_refusal)?;
            let w = self.xyz_weights[i];
            xyz.x += w[0] * r_meas;
            xyz.y += w[1] * r_meas;
            xyz.z += w[2] * r_meas;

            let dr_dx = super::lifted_optics::saunderson_correct_dr(
                r_km,
                self.saunderson_r1,
                self.saunderson_r2,
            )
            .map_err(super::lifted_optics::optics_error_to_refusal)?
                * super::lifted_optics::kubelka_munk_r_inf_dx::<super::lifted_optics::FtxDetMath>(
                    x_ks.max(1e-12),
                )
                .map_err(super::lifted_optics::optics_error_to_refusal)?;
            let inv_s = 1.0 / s;
            for p in 0..n_p {
                let dx_dc =
                    (self.primaries[p].k_unit[i] - x_ks * self.primaries[p].s_unit[i]) * inv_s;
                let dr_dc = dr_dx * dx_dc;
                Refusal::finite("spectral_dr_dc", dr_dc)?;
                jac[p][0] += w[0] * dr_dc;
                jac[p][1] += w[1] * dr_dc;
                jac[p][2] += w[2] * dr_dc;
            }
        }
        Refusal::finite("spectral_xyz.x", xyz.x)?;
        Refusal::finite("spectral_xyz.y", xyz.y)?;
        Refusal::finite("spectral_xyz.z", xyz.z)?;
        for row in &jac {
            for &v in row {
                Refusal::finite("spectral_jac", v)?;
            }
        }
        Ok((xyz, jac))
    }
}

fn gauss(x: f64, mu: f64, sigma1: f64, sigma2: f64) -> f64 {
    let s = if x < mu { sigma1 } else { sigma2 };
    let t = (x - mu) / s;
    det::exp(-0.5 * t * t)
}

/// Converts 8-bit sRGB `[r, g, b]` to linear CIE D65 XYZ.
#[must_use]
pub fn srgb_u8_to_xyz_d65(rgb: [u8; 3]) -> CieXyz {
    let lin = |u: u8| -> f64 {
        let s = f64::from(u) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            det::pow((s + 0.055) / 1.055, 2.4)
        }
    };
    let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
    CieXyz {
        x: 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b,
        y: 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b,
        z: 0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b,
    }
}

/// Converts linear CIE D65 XYZ to clamped 8-bit sRGB `[r, g, b]` for display preview.
#[must_use]
pub fn xyz_d65_to_srgb_u8(xyz: CieXyz) -> [u8; 3] {
    let rl = 3.240_454_2 * xyz.x - 1.537_138_5 * xyz.y - 0.498_531_4 * xyz.z;
    let gl = -0.969_266_0 * xyz.x + 1.876_010_8 * xyz.y + 0.041_556_0 * xyz.z;
    let bl = 0.055_643_4 * xyz.x - 0.204_025_9 * xyz.y + 1.057_225_2 * xyz.z;
    let enc = |c: f64| -> u8 {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * det::pow(c, 1.0 / 2.4) - 0.055
        };
        (s * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [enc(rl), enc(gl), enc(bl)]
}

/// Exact CIE D65 XYZ -> CIE `L*a*b*` with `(6/29)^3` linear branch and `ftx_core::det::cbrt`,
/// returning `(lab, dLab/dXYZ)` 3x3 Jacobian for exact adjoint backpropagation.
/// Delegates directly to lifted `fs-optics::kernel::colorimetry::xyz_to_lab` (`FTX-K14`).
#[must_use]
pub fn linear_xyz_to_lab(xyz: CieXyz) -> (CieLab, [[f64; 3]; 3]) {
    match super::lifted_optics::xyz_to_lab::<super::lifted_optics::FtxDetMath>(
        super::lifted_optics::CieXyz {
            x: xyz.x,
            y: xyz.y,
            z: xyz.z,
        },
        [D65_XN, D65_YN, D65_ZN],
    ) {
        Ok((lab, jac)) => (
            CieLab {
                l: lab.l,
                a: lab.a,
                b: lab.b,
            },
            jac,
        ),
        Err(_) => (
            CieLab {
                l: f64::NAN,
                a: f64::NAN,
                b: f64::NAN,
            },
            [[f64::NAN; 3]; 3],
        ),
    }
}

/// Exact Sharma, Wu, Dalal (2005) CIEDE2000 perceptual color difference `Delta E_00` (`k_L=k_C=k_H=1`).
/// Delegates directly to lifted `fs-optics::kernel::colorimetry` (`FTX-K14`).
#[must_use]
pub fn ciede2000_exact(c1: CieLab, c2: CieLab) -> f64 {
    super::lifted_optics::ciede2000_exact::<super::lifted_optics::FtxDetMath>(
        super::lifted_optics::CieLab {
            l: c1.l,
            a: c1.a,
            b: c1.b,
        },
        super::lifted_optics::CieLab {
            l: c2.l,
            a: c2.a,
            b: c2.b,
        },
    )
}

/// `C^infty` neutral-gray-safe squared CIEDE2000 surrogate (`ciede2000_sq_smooth`) regularized by
/// `eps_c` (recommended `1e-4`), eliminating the `a* = b* = 0` white-yarn gradient singularity so
/// adjoint optimization can start cleanly from undyed yarn (`u = 0`).
/// Delegates directly to lifted `fs-optics::kernel::colorimetry::ciede2000_sq_smooth` (`FTX-K14`).
#[must_use]
pub fn ciede2000_sq_smooth(c1: CieLab, c2: CieLab, eps_c: f64) -> f64 {
    super::lifted_optics::ciede2000_sq_smooth::<super::lifted_optics::FtxDetMath>(
        super::lifted_optics::CieLab {
            l: c1.l,
            a: c1.a,
            b: c1.b,
        },
        super::lifted_optics::CieLab {
            l: c2.l,
            a: c2.a,
            b: c2.b,
        },
        eps_c,
    )
    .unwrap_or(f64::NAN)
}

/// Evaluates `ciede2000_sq_smooth(c1, target, eps_c)` and its exact analytical gradient
/// `dLoss / d(c1)` in a single pass, completely finite and smooth at neutral gray
/// `a1 = b1 = 0` for any `eps_c > 0`.
/// Delegates directly to lifted `fs-optics::kernel::colorimetry::ciede2000_sq_smooth_grad` (`FTX-K14`).
#[must_use]
pub fn ciede2000_sq_smooth_grad(c1: CieLab, target: CieLab, eps_c: f64) -> (f64, [f64; 3]) {
    super::lifted_optics::ciede2000_sq_smooth_grad::<super::lifted_optics::FtxDetMath>(
        super::lifted_optics::CieLab {
            l: c1.l,
            a: c1.a,
            b: c1.b,
        },
        super::lifted_optics::CieLab {
            l: target.l,
            a: target.a,
            b: target.b,
        },
        eps_c,
    )
    .unwrap_or((f64::NAN, [f64::NAN; 3]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharma_2005_ciede2000_reference_pairs_and_neutral_gray_smooth_grad() {
        // Sharma et al. (2005) Table 1 pair #1: (50.0, 2.6772, -79.7751) vs (50.0, 0.0, -82.7485) -> 2.0425
        let p1 = ciede2000_exact(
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
        assert!((p1 - 2.0425).abs() < 5e-4, "Sharma pair #1 got {p1}");

        // Pair #2: (50.0, 3.1571, -77.2803) vs (50.0, 0.0, -82.7485) -> 2.8615
        let p2 = ciede2000_exact(
            CieLab {
                l: 50.0,
                a: 3.1571,
                b: -77.2803,
            },
            CieLab {
                l: 50.0,
                a: 0.0,
                b: -82.7485,
            },
        );
        assert!((p2 - 2.8615).abs() < 5e-4, "Sharma pair #2 got {p2}");

        // White neutral point a*=b*=0 must yield finite, smooth gradient!
        let white = CieLab {
            l: 95.0,
            a: 0.0,
            b: 0.0,
        };
        let target = CieLab {
            l: 55.0,
            a: 30.0,
            b: -20.0,
        };
        let (v, g) = ciede2000_sq_smooth_grad(white, target, 1e-4);
        assert!(v.is_finite() && v > 0.0);
        assert!(g.iter().all(|x| x.is_finite()));
        assert!(g[0] > 0.0 && g[1] < 0.0 && g[2] > 0.0);

        // Verify analytical gradient matches central FD across neutral gray, chromatic, and tiny eps_c pairs.
        for &(c1, c2, eps_c) in &[
            (white, target, 1e-4),
            (
                CieLab {
                    l: 62.5,
                    a: 24.0,
                    b: -18.5,
                },
                CieLab {
                    l: 41.2,
                    a: -15.3,
                    b: 29.7,
                },
                1e-4,
            ),
            (
                CieLab {
                    l: 35.0,
                    a: 12.0,
                    b: 8.0,
                },
                CieLab {
                    l: 35.0,
                    a: 12.0,
                    b: 8.0,
                },
                1e-4,
            ),
            (
                CieLab {
                    l: 80.0,
                    a: 0.002,
                    b: -0.001,
                },
                CieLab {
                    l: 48.0,
                    a: 18.0,
                    b: 14.0,
                },
                1e-7,
            ),
        ] {
            let (val, ana) = ciede2000_sq_smooth_grad(c1, c2, eps_c);
            assert!(
                (val - ciede2000_sq_smooth(c1, c2, eps_c)).abs() < 1e-12,
                "value mismatch"
            );
            let h = 1e-6;
            let fd = [
                (ciede2000_sq_smooth(CieLab { l: c1.l + h, ..c1 }, c2, eps_c)
                    - ciede2000_sq_smooth(CieLab { l: c1.l - h, ..c1 }, c2, eps_c))
                    / (2.0 * h),
                (ciede2000_sq_smooth(CieLab { a: c1.a + h, ..c1 }, c2, eps_c)
                    - ciede2000_sq_smooth(CieLab { a: c1.a - h, ..c1 }, c2, eps_c))
                    / (2.0 * h),
                (ciede2000_sq_smooth(CieLab { b: c1.b + h, ..c1 }, c2, eps_c)
                    - ciede2000_sq_smooth(CieLab { b: c1.b - h, ..c1 }, c2, eps_c))
                    / (2.0 * h),
            ];
            for k in 0..3 {
                let scale = 1.0_f64.max(ana[k].abs()).max(fd[k].abs());
                assert!(
                    (ana[k] - fd[k]).abs() <= 1e-7 * scale,
                    "analytical grad[{k}] mismatch: ana={} fd={} (eps_c={eps_c})",
                    ana[k],
                    fd[k]
                );
            }
        }
    }

    #[test]
    fn km_optics_jacobian_and_finite_slab_limits_hold() {
        let model = DyeOpticsModel::synthetic_cmyk_cotton();
        let c = [0.25, 0.10, 0.40, 0.05];
        let (xyz, jac) = model.concentrations_to_xyz_and_jac(&c).unwrap();
        assert!(xyz.y > 0.0 && xyz.y < 1.0);
        let h = 1e-6;
        for p in 0..4 {
            let mut cp = c;
            let mut cm = c;
            cp[p] += h;
            cm[p] -= h;
            let (xp, _) = model.concentrations_to_xyz_and_jac(&cp).unwrap();
            let (xm, _) = model.concentrations_to_xyz_and_jac(&cm).unwrap();
            let fd = [
                (xp.x - xm.x) / (2.0 * h),
                (xp.y - xm.y) / (2.0 * h),
                (xp.z - xm.z) / (2.0 * h),
            ];
            for k in 0..3 {
                assert!((jac[p][k] - fd[k]).abs() < 1e-7);
            }
        }
        // Finite slab limit matches R_inf as thickness -> large
        let r_inf = kubelka_munk_r_inf(0.5);
        let r_thick = kubelka_munk_finite_slab(0.5, 1.0, 500.0);
        assert!((r_inf - r_thick).abs() < 1e-10);

        // Continuity across the u = b * S * h == 1.0 branch boundary to machine precision.
        let k_b = 0.5_f64;
        let s_b = 1.0_f64;
        let a_b = 1.0 + k_b / s_b;
        let b_b = ((a_b - 1.0) * (a_b + 1.0)).sqrt();
        let h_branch = 1.0 / (b_b * s_b);
        let r_lo = kubelka_munk_finite_slab(k_b, s_b, h_branch * (1.0 - 1e-12));
        let r_hi = kubelka_munk_finite_slab(k_b, s_b, h_branch * (1.0 + 1e-12));
        assert!(
            (r_hi - r_lo).abs() < 1e-11,
            "KM finite-slab branch jump at u=1: r_lo={r_lo} r_hi={r_hi}"
        );

        // Non-finite and negative dye concentrations refuse fail-closed.
        assert_eq!(
            model
                .concentrations_to_xyz_and_jac(&[f64::NAN, 0.0, 0.0, 0.0])
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
        assert_eq!(
            model
                .concentrations_to_xyz_and_jac(&[-0.5, 0.0, 0.0, 0.0])
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        // Singular Saunderson r2=1.0, zero substrate K/S, and non-finite optical cards refuse fail-closed.
        let mut singular_r2 = model.clone();
        singular_r2.saunderson_r2 = 1.0;
        assert_eq!(
            singular_r2
                .concentrations_to_xyz_and_jac(&c)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let mut zero_k_sub = model.clone();
        zero_k_sub.k_substrate[0] = 0.0;
        assert_eq!(
            zero_k_sub
                .concentrations_to_xyz_and_jac(&c)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let mut nan_weight = model;
        nan_weight.xyz_weights[5][1] = f64::NAN;
        assert_eq!(
            nan_weight
                .concentrations_to_xyz_and_jac(&c)
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
    }

    #[test]
    fn from_machine_profile_resolves_custom_ks_spectra_and_refuses_partial_or_wrong_length() {
        // 1. Built-in 4-primary piezo and 3-primary dip rigs match truncated synthetic baseline.
        let piezo = DyeMachineProfile::benchtop_piezo_cmyk();
        let resolved_piezo = DyeOpticsModel::from_machine_profile(&piezo).unwrap();
        assert!(!resolved_piezo.uses_machine_spectra);
        assert_eq!(
            resolved_piezo.model,
            DyeOpticsModel::synthetic_cmyk_cotton()
        );

        let dip = DyeMachineProfile::multi_bath_dip_rig();
        let resolved_dip = DyeOpticsModel::from_machine_profile(&dip).unwrap();
        assert!(!resolved_dip.uses_machine_spectra);
        assert_eq!(resolved_dip.model.primaries.len(), 3);

        // 2. Custom 5-primary machine WITHOUT spectra still refuses UnqualifiedProcess.
        let mut five_no_spec = piezo.clone();
        five_no_spec.id = "five-no-spectra".to_string();
        let mut orange = piezo.primaries[0].clone();
        orange.id = "orange".to_string();
        five_no_spec.primaries.push(orange);
        assert_eq!(
            DyeOpticsModel::from_machine_profile(&five_no_spec)
                .unwrap_err()
                .code,
            RefusalCode::UnqualifiedProcess
        );

        // 3. Supplying 31-node K/S spectra on all 5 primaries enables exact custom optics.
        let synth = DyeOpticsModel::synthetic_cmyk_cotton();
        let mut five_with_spec = five_no_spec.clone();
        five_with_spec.id = "five-with-spectra".to_string();
        for (idx, p) in five_with_spec.primaries.iter_mut().enumerate() {
            if idx < synth.primaries.len() {
                p.k_spectrum = synth.primaries[idx].k_unit.to_vec();
                p.s_spectrum = synth.primaries[idx].s_unit.to_vec();
            } else {
                // Orange spot dye absorbing 400..520 nm blue/cyan light
                p.k_spectrum = (0..SPECTRAL_NODES)
                    .map(|i| if i < 12 { 10.0 } else { 0.4 })
                    .collect();
                p.s_spectrum = vec![0.0; SPECTRAL_NODES];
            }
        }
        let resolved_five = DyeOpticsModel::from_machine_profile(&five_with_spec).unwrap();
        assert!(resolved_five.uses_machine_spectra);
        assert_eq!(resolved_five.model.primaries.len(), 5);
        assert_eq!(resolved_five.model.primaries[4].id, "orange");
        let (xyz_orange, jac_orange) = resolved_five
            .model
            .concentrations_to_xyz_and_jac(&[0.0, 0.0, 0.0, 0.0, 0.6])
            .unwrap();
        assert!(xyz_orange.x > xyz_orange.z, "orange dye must absorb blue");
        assert_eq!(jac_orange.len(), 5);

        // 4. Custom 3-primary rig with distinct 31-node spectra differs from synthetic baseline.
        let mut custom_dip = dip.clone();
        for (idx, p) in custom_dip.primaries.iter_mut().enumerate() {
            p.k_spectrum = (0..SPECTRAL_NODES)
                .map(|i| if i / 10 == idx { 9.0 } else { 0.2 })
                .collect();
            p.s_spectrum = vec![0.05; SPECTRAL_NODES];
        }
        let resolved_custom_dip = DyeOpticsModel::from_machine_profile(&custom_dip).unwrap();
        assert!(resolved_custom_dip.uses_machine_spectra);
        let (xyz_synth, _) = resolved_dip
            .model
            .concentrations_to_xyz_and_jac(&[0.5, 0.0, 0.0])
            .unwrap();
        let (xyz_custom, _) = resolved_custom_dip
            .model
            .concentrations_to_xyz_and_jac(&[0.5, 0.0, 0.0])
            .unwrap();
        assert!(
            (xyz_synth.x - xyz_custom.x).abs() > 0.05 || (xyz_synth.z - xyz_custom.z).abs() > 0.05
        );

        // 5. Partial spectral coverage and wrong node counts refuse InvalidDocument fail-closed.
        let mut partial = custom_dip.clone();
        partial.primaries[2].k_spectrum.clear();
        partial.primaries[2].s_spectrum.clear();
        assert_eq!(
            DyeOpticsModel::from_machine_profile(&partial)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );

        let mut wrong_len = custom_dip;
        wrong_len.primaries[0].k_spectrum.truncate(15);
        wrong_len.primaries[0].s_spectrum.truncate(15);
        assert_eq!(
            DyeOpticsModel::from_machine_profile(&wrong_len)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn concentrations_to_xyz_and_jac_refuses_overflowing_custom_ks_without_nan() {
        let mut machine = ftx_pattern::dye::DyeMachineProfile::multi_bath_dip_rig();
        machine.primaries.truncate(2);
        machine.primaries[0].k_spectrum = vec![1e200; SPECTRAL_NODES];
        machine.primaries[0].s_spectrum = vec![0.0; SPECTRAL_NODES];
        machine.primaries[1].k_spectrum = vec![0.0; SPECTRAL_NODES];
        machine.primaries[1].s_spectrum = vec![1e200; SPECTRAL_NODES];
        let resolved = DyeOpticsModel::from_machine_profile(&machine).unwrap();
        // At [1.0, 0.0], x_ks = 1e200 yields dr_dx = -0.0 while x_ks * s_unit[1] overflows to +inf,
        // so (-0.0) * (-inf) would silently produce NaN in jac[1] unless checked fail-closed.
        let err = resolved
            .model
            .concentrations_to_xyz_and_jac(&[1.0, 0.0])
            .unwrap_err();
        assert_eq!(err.code, RefusalCode::NonFinite);

        // Overflowing K sum itself also refuses NonFinite.
        let mut overflow_k = ftx_pattern::dye::DyeMachineProfile::multi_bath_dip_rig();
        overflow_k.primaries.truncate(1);
        overflow_k.primaries[0].k_spectrum = vec![1e308; SPECTRAL_NODES];
        overflow_k.primaries[0].s_spectrum = vec![0.0; SPECTRAL_NODES];
        let resolved_k = DyeOpticsModel::from_machine_profile(&overflow_k).unwrap();
        assert_eq!(
            resolved_k
                .model
                .concentrations_to_xyz_and_jac(&[10.0])
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
    }
}
