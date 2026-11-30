//! Conditional identification of the production coupled-knit polynomial and jamming barrier.
//! The authored prior supplies every unselected coefficient and the fixed jamming geometry.

use std::collections::BTreeSet;

use ftx_core::Refusal;
use ftx_pattern::{
    material_calibration::Partition,
    material_knit::KnitMembraneParameters,
    material_response::StrainDomain,
    materials::{Evidence, Material},
};
use serde::{Deserialize, Serialize};

use super::{Input, family::ParameterDescriptor, invalid};
use crate::knit::CoupledKnitMembrane;

/// Fixed jamming geometry with bounded identification of selected N/m coefficients.
pub const MODEL: &str = "fixed_hull_coupled_knit/1";

/// A coefficient of the production energy; jamming limits are deliberately not fit coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coefficient {
    /// Wale origin tangent.
    Q11,
    /// Course origin tangent.
    Q22,
    /// Signed normal coupling.
    Q12,
    /// Engineering shear origin tangent.
    Q66,
    /// Wale quartic coefficient.
    C1111,
    /// Course quartic coefficient.
    C2222,
    /// Normal cross-quartic coefficient.
    C1122,
    /// Barrier amplitude for the independently declared jamming ellipsoid.
    KappaJam,
}

impl Coefficient {
    fn id(self) -> &'static str {
        match self {
            Self::Q11 => "q11",
            Self::Q22 => "q22",
            Self::Q12 => "q12",
            Self::Q66 => "q66",
            Self::C1111 => "c1111",
            Self::C2222 => "c2222",
            Self::C1122 => "c1122",
            Self::KappaJam => "kappa_jam",
        }
    }

    fn set(self, m: &mut KnitMembraneParameters, value: f64) {
        match self {
            Self::Q11 => m.q11 = value,
            Self::Q22 => m.q22 = value,
            Self::Q12 => m.q12 = value,
            Self::Q66 => m.q66 = value,
            Self::C1111 => m.c1111 = value,
            Self::C2222 => m.c2222 = value,
            Self::C1122 => m.c1122 = value,
            Self::KappaJam => m.kappa_jam = value,
        }
    }
}

/// One explicit physical search coordinate, in authored order.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    /// Coefficient being identified.
    pub coefficient: Coefficient,
    /// Finite nonempty bounds in N/m, not experimental uncertainty.
    pub bounds: [f64; 2],
}

/// Opt-in identification policy. The source material must already contain an explicit knit law.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coupled {
    /// Must equal [`MODEL`].
    pub model: String,
    /// One to eight distinct coefficients; every omitted coefficient remains exactly the prior.
    pub parameters: Vec<Parameter>,
    /// Explicit signed trial support for the independently qualified prior.
    pub green_strain_range: [[f64; 2]; 3],
    /// Independent consent to use estimated prior coefficients and fixed jamming geometry.
    #[serde(default)]
    pub allow_estimated_prior: bool,
}

pub(super) struct Prepared {
    policy: Coupled,
    prior: KnitMembraneParameters,
}

impl Coupled {
    pub(super) fn bounds(&self) -> Vec<[f64; 2]> {
        self.parameters.iter().map(|p| p.bounds).collect()
    }

    pub(super) fn descriptors(&self) -> Vec<ParameterDescriptor> {
        self.parameters
            .iter()
            .map(|p| ParameterDescriptor {
                id: p.coefficient.id().into(),
                label: format!("Coupled knit {}", p.coefficient.id()),
                unit: "N/m".into(),
            })
            .collect()
    }

    pub(super) fn domain(&self) -> Result<StrainDomain, Refusal> {
        let domain = StrainDomain::new(self.green_strain_range)?;
        if self
            .green_strain_range
            .iter()
            .any(|r| r[0] >= 0.0 || r[1] <= 0.0)
        {
            return Err(invalid(
                "coupled knit trial support must include signed strains around the undeformed reference",
            ));
        }
        Ok(domain)
    }

    pub(super) fn parameters(
        &self,
        mut prior: KnitMembraneParameters,
        values: &[f64],
    ) -> Result<KnitMembraneParameters, Refusal> {
        if self.parameters.len() != values.len() {
            return Err(invalid(
                "coupled knit coefficient count does not match its declared coordinates",
            ));
        }
        for (coordinate, &value) in self.parameters.iter().zip(values) {
            coordinate.coefficient.set(&mut prior, value);
        }
        prior.validate()?;
        Ok(prior)
    }
}

impl Prepared {
    pub(super) fn new(input: &Input, policy: &Coupled) -> Result<Self, Refusal> {
        if policy.model != MODEL || policy.parameters.is_empty() || policy.parameters.len() > 8 {
            return Err(invalid(
                "coupled knit identification needs its model and 1..8 explicit coefficient coordinates",
            ));
        }
        policy.domain()?;
        if input.conditions.len() > 58 {
            return Err(invalid(
                "coupled knit conditions must leave room for fitted support and prior provenance",
            ));
        }
        let compiled = input
            .material
            .compiled_knit(policy.allow_estimated_prior)?
            .ok_or_else(|| {
                invalid(
                    "coupled knit identification needs an explicitly source-bearing prior knit law",
                )
            })?;
        if compiled.hysteresis.is_some() {
            return Err(invalid(
                "static coupled knit identification cannot erase selected yarn-slip history",
            ));
        }
        let law = &input.material.knit_response.as_ref().unwrap().membrane;
        let prior_source = &input.material.sources[&law.source].reference;
        if [
            "fitted_green_strain_range",
            "fitted_area_ratio_range",
            "held_out_checks",
            "fixture_model",
            "coupled_knit_prior_source",
            "coupled_knit_fitted_coefficients",
        ]
        .iter()
        .any(|key| law.conditions.contains_key(*key))
            || [
                "local:ftx-strip-coupled-knit-calibration/",
                "local:ftx-strip-calibration/",
                "local:ftx-strip-area-calibration/",
                "local:ftx-cylinder-calibration/",
                "local:ftx-cylinder-history-calibration/",
                "local:ftx-cylinder-plastic-calibration/",
                "local:ftx-cylinder-joint-calibration/",
                "local:ftx-swatch-calibration/",
                "local:ftx-nonlinear-swatch-calibration/",
                "local:ftx-nonlinear-swatch-area-calibration/",
            ]
            .iter()
            .any(|prefix| prior_source.starts_with(prefix))
        {
            return Err(invalid(
                "coupled knit fixed coefficients and jamming limits need independently qualified evidence; a previous fitted law cannot be reused as an independent prior",
            ));
        }
        for (key, value) in &law.conditions {
            if input.conditions.get(key) != Some(value) {
                return Err(invalid(format!(
                    "coupled knit prior and strip acquisitions must share exact {key}"
                )));
            }
        }
        if input.experiments.iter().any(|e| {
            e.partition == Partition::Check
                && input
                    .material
                    .sources
                    .get(&e.source)
                    .is_some_and(|s| &s.reference == prior_source)
        }) {
            return Err(invalid(
                "coupled knit fixed prior cannot come from the held-out CHECK acquisition",
            ));
        }
        let mut ids = BTreeSet::new();
        let mut least = compiled.membrane;
        let mut greatest = compiled.membrane;
        for parameter in &policy.parameters {
            let [lo, hi] = parameter.bounds;
            let positive = matches!(
                parameter.coefficient,
                Coefficient::Q11 | Coefficient::Q22 | Coefficient::Q66
            );
            if !ids.insert(parameter.coefficient)
                || !lo.is_finite()
                || !hi.is_finite()
                || lo >= hi
                || !(hi - lo).is_finite()
                || (positive && lo <= 0.0)
                || (!positive && parameter.coefficient != Coefficient::Q12 && lo < 0.0)
            {
                return Err(invalid(
                    "coupled knit coordinates must be distinct with finite, ordered, physical bounds",
                ));
            }
            parameter.coefficient.set(&mut least, lo);
            parameter.coefficient.set(&mut greatest, hi);
            if parameter.coefficient == Coefficient::Q12 {
                least.q12 = lo.abs().max(hi.abs());
                greatest.q12 = least.q12;
            }
        }
        // Smallest diagonals and largest |Q12| certify the entire origin-tangent box.
        least.validate()?;
        greatest.validate()?;
        kernel(least)?.evaluate([0.0; 3])?;
        kernel(greatest)?.evaluate([0.0; 3])?;
        Ok(Self {
            policy: policy.clone(),
            prior: compiled.membrane,
        })
    }

    pub(super) fn kernel(&self, values: &[f64]) -> Result<CoupledKnitMembrane, Refusal> {
        kernel(self.policy.parameters(self.prior, values)?)
    }

    pub(super) fn accumulate_pullback(
        &self,
        e: [f64; 3],
        w: [f64; 3],
        area: f64,
        pull: &mut [f64],
    ) -> Result<(), Refusal> {
        if pull.len() != self.policy.parameters.len() {
            return Err(invalid(
                "coupled knit pullback has the wrong coordinate count",
            ));
        }
        let [x, y, g] = e;
        let inv =
            [self.prior.e1_jam, self.prior.e2_jam, self.prior.gamma_jam].map(|v| 1.0 / (v * v));
        let r2 = x * x * inv[0] + y * y * inv[1] + g * g * inv[2];
        let margin = 1.0 - r2;
        if margin <= 1e-12 || !margin.is_finite() {
            return Err(invalid(
                "coupled knit adjoint lies outside the production jamming hull",
            ));
        }
        for (coordinate, value) in self.policy.parameters.iter().zip(pull) {
            let ds = match coordinate.coefficient {
                Coefficient::Q11 => [x, 0.0, 0.0],
                Coefficient::Q22 => [0.0, y, 0.0],
                Coefficient::Q12 => [y, x, 0.0],
                Coefficient::Q66 => [0.0, 0.0, g],
                Coefficient::C1111 => [x * x * x, 0.0, 0.0],
                Coefficient::C2222 => [0.0, y * y * y, 0.0],
                Coefficient::C1122 => [x * y * y, x * x * y, 0.0],
                Coefficient::KappaJam => {
                    std::array::from_fn(|i| (r2 / margin) * (2.0 * e[i] * inv[i]))
                }
            };
            *value += area * (ds[0] * w[0] + ds[1] * w[1] + ds[2] * w[2]);
        }
        Ok(())
    }
}

pub(super) fn kernel(m: KnitMembraneParameters) -> Result<CoupledKnitMembrane, Refusal> {
    let law = CoupledKnitMembrane {
        q11: m.q11,
        q22: m.q22,
        q12: m.q12,
        q66: m.q66,
        c1111: m.c1111,
        c2222: m.c2222,
        c1122: m.c1122,
        e1_jam: m.e1_jam,
        e2_jam: m.e2_jam,
        gamma_jam: m.gamma_jam,
        kappa_jam: m.kappa_jam,
    };
    law.validate()?;
    Ok(law)
}

pub(super) fn publish(
    input: &Input,
    material: &mut Material,
    values: &[f64],
    source: &str,
    conditions: &std::collections::BTreeMap<String, String>,
) -> Result<(), Refusal> {
    let policy = input
        .coupled_knit
        .as_ref()
        .ok_or_else(|| invalid("missing coupled knit policy"))?;
    let response = material
        .knit_response
        .as_mut()
        .ok_or_else(|| invalid("missing coupled knit prior"))?;
    let prior = &input.material.knit_response.as_ref().unwrap().membrane;
    response.membrane.parameters = policy.parameters(prior.parameters, values)?;
    response.membrane.source = source.into();
    response.membrane.evidence = Evidence::Estimate;
    response.membrane.method = "Bounded finite-grip conditional identification of selected production coupled-knit coefficients; all unselected coefficients and jamming limits remain the explicit prior, and no bending, friction or history is identified.".into();
    response.membrane.conditions = conditions.clone();
    response
        .membrane
        .conditions
        .insert("coupled_knit_prior_source".into(), prior.source.clone());
    response.membrane.conditions.insert(
        "coupled_knit_fitted_coefficients".into(),
        serde_json::to_string(
            &policy
                .parameters
                .iter()
                .map(|p| p.coefficient)
                .collect::<Vec<_>>(),
        )
        .map_err(invalid)?,
    );
    Ok(())
}
