//! Dual-lobe cylindrical dielectric fiber scattering (`R` primary specular glint +
//! `TT`/`TRT` internal volume-tinted transmission) integrated directly in linear CIE XYZ
//! (`FS-K08`).
//!
//! Domain-agnostic radiative model covering optical fibers, glass/polymer monofilaments,
//! hair, and coated cylindrical strands.

use super::fresnel_spectral::{
    SpectralGrid, beer_lambert, cie_x, cie_y, cie_z, fresnel_dielectric,
};
use super::{DetMath, OpticsError, check_finite};

/// Physical optical parameters for a cylindrical dielectric filament.
#[derive(Clone, Debug, PartialEq)]
pub struct FiberOpticsParams {
    /// Spectral quadrature grid and illuminant.
    pub grid: SpectralGrid,
    /// Core refractive index `eta >= 1.0`.
    pub ior: f64,
    /// Longitudinal surface roughness width `beta_r > 0` (radians) for specular `R` lobe.
    pub roughness_r_rad: f64,
    /// Longitudinal internal lobe roughness `beta_trt > 0` (radians) for `TT`/`TRT` lobe.
    pub roughness_trt_rad: f64,
    /// Cuticle / surface tilt shift `alpha_shift_rad` (radians, `0.0` for smooth cylinders).
    pub surface_tilt_rad: f64,
    /// Effective fiber diameter `diameter_m > 0` (metres) for internal Beer–Lambert path.
    pub diameter_m: f64,
    /// Spectral bulk absorption coefficient `sigma_a(λ) >= 0` (`m^-1`, length == `grid.len()`).
    pub sigma_a: Vec<f64>,
}

/// Linear CIE XYZ decomposition of cylindrical fiber reflectance into primary specular
/// glint (`R`) and body-tinted internal scattering (`TT + TRT`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiberGlintEval {
    /// Primary surface specular glint lobe `R` in linear CIE XYZ.
    pub specular_xyz: [f64; 3],
    /// Internally transmitted / body-tinted `TT + TRT` lobe in linear CIE XYZ.
    pub internal_xyz: [f64; 3],
    /// Total combined reflectance `specular_xyz + internal_xyz` in linear CIE XYZ.
    pub total_xyz: [f64; 3],
}

impl FiberOpticsParams {
    /// Validates finite positive geometry/roughness parameters and grid length.
    pub fn validate(&self) -> Result<(), OpticsError> {
        check_finite("ior", self.ior)?;
        check_finite("roughness_r_rad", self.roughness_r_rad)?;
        check_finite("roughness_trt_rad", self.roughness_trt_rad)?;
        check_finite("surface_tilt_rad", self.surface_tilt_rad)?;
        check_finite("diameter_m", self.diameter_m)?;
        if self.ior < 1.0
            || self.roughness_r_rad <= 0.0
            || self.roughness_trt_rad <= 0.0
            || self.diameter_m <= 0.0
        {
            return Err(OpticsError::InvalidParameter {
                detail: "fiber optics requires ior >= 1, positive roughness, and positive diameter",
            });
        }
        if self.sigma_a.len() != self.grid.len() {
            return Err(OpticsError::DimensionMismatch {
                expected: self.grid.len(),
                got: self.sigma_a.len(),
            });
        }
        for &s in &self.sigma_a {
            check_finite("sigma_a", s)?;
            if s < 0.0 {
                return Err(OpticsError::InvalidParameter {
                    detail: "fiber absorption sigma_a must be non-negative",
                });
            }
        }
        Ok(())
    }
}

/// Evaluates dual-lobe cylindrical fiber scattering directly in linear CIE XYZ for
/// longitudinal incident angle `theta_i_rad`, outgoing angle `theta_o_rad` (both in
/// `[-pi/2, pi/2]`), and azimuthal offset `phi_rad`.
pub fn evaluate_fiber_glint_xyz<M: DetMath>(
    params: &FiberOpticsParams,
    theta_i_rad: f64,
    theta_o_rad: f64,
    phi_rad: f64,
) -> Result<FiberGlintEval, OpticsError> {
    params.validate()?;
    check_finite("theta_i_rad", theta_i_rad)?;
    check_finite("theta_o_rad", theta_o_rad)?;
    check_finite("phi_rad", phi_rad)?;
    let half_pi = core::f64::consts::FRAC_PI_2;
    if theta_i_rad.abs() > half_pi || theta_o_rad.abs() > half_pi {
        return Err(OpticsError::InvalidParameter {
            detail: "longitudinal angles must lie in [-pi/2, pi/2]",
        });
    }

    let theta_h = 0.5 * (theta_i_rad + theta_o_rad);
    let theta_d = 0.5 * (theta_o_rad - theta_i_rad);
    let cos_d = M::cos(theta_d).clamp(0.0, 1.0);
    let fresnel = fresnel_dielectric::<M>(cos_d, 1.0, params.ior)?;
    let r_f = fresnel.reflectance;
    let t_f = (1.0 - r_f).max(0.0);

    // Normalized longitudinal Gaussian weights bounded in (0, 1]
    let d_r = (theta_h - params.surface_tilt_rad) / params.roughness_r_rad;
    let g_r = M::exp(-0.5 * d_r * d_r);
    let d_trt = (theta_h + 1.5 * params.surface_tilt_rad) / params.roughness_trt_rad;
    let g_trt = M::exp(-0.5 * d_trt * d_trt);

    // Azimuthal forward/backward lobe factor in [0, 1]
    let cos_half_phi = M::cos(0.5 * phi_rad);
    let az_r = 0.25 + 0.75 * cos_half_phi * cos_half_phi;
    let az_trt = 0.5 + 0.5 * (1.0 - cos_half_phi * cos_half_phi);

    // Mean internal refracted path length through cylinder cross-section
    let cos_t = fresnel.transmitted_cosine.max(0.15);
    let path_len = params.diameter_m / cos_t;

    let mut spec_xyz = [0.0_f64; 3];
    let mut int_xyz = [0.0_f64; 3];
    let mut y_norm = 0.0_f64;

    for l in 0..params.grid.len() {
        let lam = params.grid.wavelength_nm(l);
        let spd = params.grid.illuminant_spd(l);
        let w = [
            spd * cie_x::<M>(lam),
            spd * cie_y::<M>(lam),
            spd * cie_z::<M>(lam),
        ];
        y_norm += w[1];

        let atten_1 = beer_lambert::<M>(params.sigma_a[l], path_len)?;
        let atten_2 = atten_1 * atten_1;
        // Energy-conserving bounded weights <= 1
        let w_spec = (r_f * g_r * az_r).clamp(0.0, 1.0);
        let w_int = (t_f * t_f * (0.5 * atten_1 + 0.5 * r_f * atten_2) * g_trt * az_trt)
            .clamp(0.0, 1.0 - w_spec);

        for a in 0..3 {
            spec_xyz[a] += w_spec * w[a];
            int_xyz[a] += w_int * w[a];
        }
    }

    let inv_y = 1.0 / y_norm;
    for a in 0..3 {
        spec_xyz[a] *= inv_y;
        int_xyz[a] *= inv_y;
    }
    let total_xyz = [
        spec_xyz[0] + int_xyz[0],
        spec_xyz[1] + int_xyz[1],
        spec_xyz[2] + int_xyz[2],
    ];
    Ok(FiberGlintEval {
        specular_xyz: spec_xyz,
        internal_xyz: int_xyz,
        total_xyz,
    })
}
