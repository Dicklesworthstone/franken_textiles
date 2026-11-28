//! Bundled catalog, dimensional normalization and immutable selections of [`crate::materials`].
//!
//! This is a data adapter, not another material model: all physics consumers use the existing
//! `Material`, `Mechanics` and `ThermalStack` types. The authored observations survive normalization.

use crate::materials::{Catalog, Material, Mechanics, Quantity, Source};
use ftx_core::{Refusal, RefusalCode, receipt::sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod airlaid_insulation;
mod fabric101;
mod flax_hemp;
pub mod knit_strips;
pub mod laundered_denim;
mod leather;
mod leather_tensile;
mod loaded_insulation;
mod mit;
mod neoprene;
mod nist;
pub mod poincloux;
pub mod rve_import;
mod sportswear;
mod thermal_apparel;
mod wang2011;
mod wet_denim;

/// A selection for `fabric.material`. A frozen record makes custom/edited patterns self-contained.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    /// Exact catalog ID, also required to match an embedded record.
    pub id: String,
    /// Optional authored material snapshot; otherwise resolve the ID against the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<Material>,
    /// Explicit, source-bearing property replacements. No mixture or thickness law is inferred.
    #[serde(default)]
    pub overrides: BTreeMap<String, Quantity>,
    /// Additional replacement sources. Existing source IDs cannot be rebound to different evidence.
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
    /// Permit estimated load-bearing properties; false unless explicitly selected.
    #[serde(default)]
    pub allow_estimates: bool,
    /// Optional digest lock, checked after normalization and override resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha256: Option<String>,
}

/// An immutable, source-complete snapshot. A hash is an identity, not physical validation.
#[derive(Clone, Debug, Serialize)]
pub struct ResolvedMaterial {
    schema: &'static str,
    authored: Material,
    normalized: Material,
    allow_estimates: bool,
    sha256: String,
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

/// Canonical units of consumable properties. Breaking force and stiffness are intentionally distinct.
/// Unknown extension properties remain data but are never automatically consumed.
#[must_use]
pub fn property_unit(key: &str) -> Option<&'static str> {
    Some(match key {
        "areal_density" | "retained_liquid_areal_density" => "kg/m2",
        "thickness"
        | "unloaded_thickness"
        | "reported_thickness"
        | "width"
        | "fiber_diameter"
        | "staple_length"
        | "tensile_displacement_at_break" => "m",
        "bulk_density" => "kg/m3",
        "warp_stiffness"
        | "weft_stiffness"
        | "shear_stiffness"
        | "membrane_yield_warp"
        | "membrane_yield_weft"
        | "membrane_yield_shear"
        | "membrane_hardening_warp"
        | "membrane_hardening_weft"
        | "membrane_hardening_shear" => "N/m",
        "bending_rigidity"
        | "bending_warp"
        | "bending_weft"
        | "bending_coupling"
        | "bending_twist"
        | "bending_hardening_warp"
        | "bending_hardening_weft"
        | "bending_hardening_twist" => "N*m",
        "specimen_flexural_rigidity" => "N*m2",
        "preferred_curvature_warp" | "preferred_curvature_weft" | "preferred_curvature_twist" => {
            "1/m"
        }
        "bending_curvature_limit_warp"
        | "bending_curvature_limit_weft"
        | "bending_curvature_limit_twist"
        | "bending_accumulation_limit_warp"
        | "bending_accumulation_limit_weft"
        | "bending_accumulation_limit_twist" => "1/m",
        "poisson_warp_weft"
        | "friction_skin"
        | "friction_self"
        | "elongation_break_warp"
        | "elongation_break_weft"
        | "moisture_regain"
        | "shrinkage_warp"
        | "shrinkage_weft"
        | "porosity"
        | "emissivity"
        | "membrane_strain_limit_warp"
        | "membrane_strain_limit_weft"
        | "membrane_strain_limit_shear"
        | "membrane_accumulation_limit_warp"
        | "membrane_accumulation_limit_weft"
        | "membrane_accumulation_limit_shear"
        | "membrane_damage_threshold"
        | "membrane_damage_rate"
        | "membrane_damage_limit"
        | "membrane_plastic_heat_fraction"
        | "membrane_relaxation_heat_fraction"
        | "bending_plastic_heat_fraction"
        | "yarn_elongation_break"
        | "yarn_mass_cv"
        | "limiting_oxygen_index" => "1",
        "thermal_conductivity" => "W/(m*K)",
        "thermal_resistance" => "m2*K/W",
        "specific_heat" => "J/(kg*K)",
        "vapor_resistance" => "m2*Pa/W",
        "air_permeability" => "m/s",
        "air_volume_flow" => "m3/s",
        "axial_stiffness"
        | "tensile_maximum_force"
        | "tensile_force_at_break"
        | "breaking_force_warp"
        | "breaking_force_weft"
        | "tear_force"
        | "cut_force"
        | "needle_penetration_force"
        | "bending_yield_warp"
        | "bending_yield_weft"
        | "bending_yield_twist" => "N",
        "abrasion_cycles" => "cycles",
        "yarn_linear_density" => "kg/m",
        "yarn_tenacity" => "N*m/kg",
        "thread_density_warp"
        | "thread_density_weft"
        | "knit_wale_density"
        | "knit_course_density"
        | "twist" => "1/m",
        _ => return None,
    })
}

fn factor(unit: &str, expected: &str) -> Option<f64> {
    if unit == expected {
        return Some(1.0);
    }
    Some(match (unit, expected) {
        ("g/m2", "kg/m2") => 0.001,
        ("oz/yd2", "kg/m2") => 0.028_349_523_125 / (0.9144 * 0.9144),
        ("mm", "m") => 0.001,
        ("cm", "m") => 0.01,
        ("um", "m") => 1e-6,
        ("in", "m") => 0.0254,
        ("g/cm3", "kg/m3") => 1000.0,
        ("lb/in3", "kg/m3") => 0.453_592_37 / (0.0254 * 0.0254 * 0.0254),
        ("kN/m", "N/m") | ("kN", "N") => 1000.0,
        ("kgf", "N") => 9.80665,
        ("mN*m", "N*m") => 0.001,
        ("lbf*in2", "N*m2") => 4.448_221_615_260_5 * 0.0254 * 0.0254,
        ("%", "1") => 0.01,
        ("mW/(m*K)", "W/(m*K)") => 0.001,
        ("clo", "m2*K/W") => 0.155,
        ("tog", "m2*K/W") => 0.1,
        ("tex", "kg/m") => 1e-6,
        ("denier", "kg/m") => 1e-3 / 9000.0,
        ("cN/tex", "N*m/kg") => 10_000.0,
        ("L/min", "m3/s") => 1e-3 / 60.0,
        ("1/in", "1/m") => 1.0 / 0.0254,
        ("1/cm", "1/m") => 100.0,
        ("1/mm", "1/m") => 1000.0,
        _ => return None,
    })
}

/// Copy a material into canonical units without mutating its source observations.
///
/// # Errors
/// Invalid provenance/values, dimensional mismatch or non-finite converted values/bounds.
pub fn normalize(material: &Material) -> Result<Material, Refusal> {
    material.validate()?;
    let mut normalized = material.clone();
    for (key, datum) in &mut normalized.properties {
        let Some(unit) = property_unit(key) else {
            continue;
        };
        let scale = factor(&datum.unit, unit).ok_or_else(|| {
            invalid(format!(
                "{}: {key} unit {} is not convertible to {unit}",
                material.id, datum.unit
            ))
        })?;
        datum.value *= scale;
        datum.bounds = datum.bounds.map(|b| b.map(|v| v * scale));
        if !datum.value.is_finite()
            || datum
                .bounds
                .is_some_and(|b| !b.iter().all(|v| v.is_finite()))
        {
            return Err(invalid(format!(
                "{}: {key} unit conversion overflows",
                material.id
            )));
        }
        datum.unit = unit.into();
    }
    normalized.validate()?;
    Ok(normalized)
}

impl Catalog {
    /// The offline factual seed, preserving authored units. Missing measurements remain absent.
    ///
    /// # Errors
    /// A malformed bundled catalog is a refusal, never a panic or silent default.
    pub fn builtin() -> Result<Self, Refusal> {
        let mut catalog = Self::from_json(include_str!("material_catalog/catalog.json"))?;
        let insulation = Self::from_json(include_str!("material_catalog/insulation.json"))?;
        catalog.materials.extend(insulation.materials);
        let measured = Self::from_json(include_str!("material_catalog/thermal-measurements.json"))?;
        catalog.materials.extend(measured.materials);
        let hfm = Self::from_json(include_str!("material_catalog/hfm-runs.json"))?;
        catalog.materials.extend(hfm.materials);
        catalog.materials.extend(airlaid_insulation::records());
        catalog.materials.extend(nist::records());
        catalog.materials.extend(sportswear::records());
        catalog.materials.extend(mit::records());
        catalog.materials.extend(mit::raw_records());
        catalog.materials.extend(leather::records());
        catalog.materials.extend(leather_tensile::records());
        catalog.materials.extend(loaded_insulation::records());
        catalog.materials.extend(neoprene::records());
        catalog.materials.extend(wet_denim::records());
        catalog.materials.extend(laundered_denim::records());
        catalog.materials.extend(fabric101::records());
        catalog.materials.extend(flax_hemp::records());
        catalog.materials.extend(thermal_apparel::records());
        catalog.materials.extend(wang2011::records());
        catalog.materials.extend(knit_strips::records()?);
        let woven = Self::from_json(include_str!("material_catalog/woven-measurements.json"))?;
        catalog.materials.extend(woven.materials);
        let supplier = Self::from_json(include_str!("material_catalog/supplier-apparel.json"))?;
        catalog.materials.extend(supplier.materials);
        let mechanical = Self::from_json(include_str!(
            "material_catalog/mechanical-measurements.json"
        ))?;
        catalog.materials.extend(mechanical.materials);
        catalog.validate()?;
        Ok(catalog)
    }

    /// Resolve an exact ID or frozen record, then source-preserving overrides, without mutating data.
    ///
    /// # Errors
    /// Invalid catalog, unknown ID, mismatched record ID, rebound source, wrong units or digest lock.
    pub fn resolve(&self, selection: &Selection) -> Result<ResolvedMaterial, Refusal> {
        self.validate()?;
        let mut material = match &selection.record {
            Some(record) if record.id == selection.id => record.clone(),
            Some(_) => return Err(invalid("embedded material ID differs from the selected ID")),
            None => self.get(&selection.id)?.clone(),
        };
        for (id, source) in &selection.sources {
            if material.sources.get(id).is_some_and(|old| {
                old.reference != source.reference
                    || old.accessed_on != source.accessed_on
                    || old.note != source.note
            }) {
                return Err(invalid(format!(
                    "source {id} cannot be rebound; use a new source ID"
                )));
            }
            material.sources.insert(id.clone(), source.clone());
        }
        material.properties.extend(selection.overrides.clone());
        let normalized = normalize(&material)?;
        let schema = "ftx-resolved-material/1";
        let bytes =
            serde_json::to_vec(&(schema, &material, &normalized, selection.allow_estimates))
                .map_err(|e| invalid(format!("material snapshot: {e}")))?;
        let sha256 = sha256_hex(&bytes);
        if selection
            .expected_sha256
            .as_ref()
            .is_some_and(|expected| expected != &sha256)
        {
            return Err(invalid(
                "resolved material does not match expected_sha256; no substituted material is allowed",
            ));
        }
        Ok(ResolvedMaterial {
            schema,
            authored: material,
            normalized,
            allow_estimates: selection.allow_estimates,
            sha256,
        })
    }
}

impl ResolvedMaterial {
    /// Authored observations, retaining original units, bounds, evidence, source and conditions.
    #[must_use]
    pub fn authored(&self) -> &Material {
        &self.authored
    }

    /// The same existing material type, normalized for all downstream consumers.
    #[must_use]
    pub fn material(&self) -> &Material {
        &self.normalized
    }

    /// The selected evidence policy; consumers must not silently relax it.
    #[must_use]
    pub fn allows_estimates(&self) -> bool {
        self.allow_estimates
    }

    /// Identity of the full source-bearing snapshot and normalization result.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Source-preserving inspection shared by native and browser entry points.
    /// Capability availability is separate from drape success, empirical fit and qualification.
    ///
    /// # Errors
    /// A frozen selection cannot be serialized. Individual capability refusals stay in the report.
    pub fn inspection(&self) -> Result<serde_json::Value, Refusal> {
        use serde_json::json;

        fn readiness<T: Serialize>(result: Result<T, Refusal>) -> serde_json::Value {
            match result {
                Ok(value) => json!({"ready":true,"value":value}),
                Err(refusal) => json!({"ready":false,"refusal":refusal}),
            }
        }

        let material = self.material();
        let policy = self.allows_estimates();
        let mechanical = (|| {
            let mechanics = self.mechanics()?;
            self.membrane_relaxation()?;
            self.membrane_plasticity()?;
            self.bending_response()?;
            self.bending_plasticity()?;
            Ok(mechanics)
        })();
        let steady = crate::material_thermal::ConductionLaw::from_material(material, policy)
            .map(|law| law.domain());
        let transient = crate::material_thermal::ThermalLaw::from_material(material, policy)
            .map(|law| law.domain());
        let sewing = self.unloaded_thickness().map(|q| q.value);
        let width = material.require("width", "m", policy).and_then(|width| {
            if width > 0.0 {
                Ok(width)
            } else {
                Err(invalid("stock width must be positive")
                    .repair("supply a sourced positive stock width"))
            }
        });
        let selection = self.frozen_selection();
        let selection_json =
            serde_json::to_string(&selection).map_err(|e| invalid(e.to_string()))?;
        Ok(
            json!({"snapshot":self,"selection":selection,"selection_json":selection_json,"missing_mechanics":material.missing_mechanics(),
            "capabilities":{"mechanical_coefficients":readiness(mechanical),
                "steady_conduction":readiness(steady),"transient_thermal":readiness(transient),
                "stock_width_m":readiness(width),
                "sewing_thickness_m":readiness(sewing)},
            "note":"Coefficient availability is not successful draping, process qualification, empirical fit or a safety rating."}),
        )
    }

    /// Admitted unloaded sheet clearance in metres under this selection's evidence policy.
    /// The returned observation retains its original source, conditions and reported bounds.
    ///
    /// # Errors
    /// The shared source/form/loading/bounds and retained-liquid qualification refusals.
    pub fn unloaded_thickness(&self) -> Result<&Quantity, Refusal> {
        self.normalized.unloaded_thickness(self.allow_estimates)
    }

    /// Source-qualified nominal yarn mass per length under this selection's evidence policy.
    /// This does not infer a continuous package length, retained garment mass or a sheet property.
    ///
    /// # Errors
    /// A non-yarn form, missing/unapproved observation, wrong unit or nonpositive density/bounds.
    pub fn yarn_linear_density_kg_m(&self) -> Result<f64, Refusal> {
        if self.normalized.form != crate::materials::Form::Yarn {
            return Err(invalid("linear yarn mass requires a yarn material"));
        }
        let density =
            self.normalized
                .require("yarn_linear_density", "kg/m", self.allow_estimates)?;
        if density <= 0.0
            || self.normalized.properties["yarn_linear_density"]
                .bounds
                .is_some_and(|bounds| bounds[0] <= 0.0)
        {
            return Err(invalid(
                "yarn linear density and its reported bounds must be positive",
            ));
        }
        Ok(density)
    }

    /// Resolve the common orthotropic sheet law under the selected evidence policy.
    ///
    /// # Errors
    /// The existing material consumer's missing, unsupported, estimated or nonphysical-data refusals.
    pub fn mechanics(&self) -> Result<Mechanics, Refusal> {
        self.normalized.mechanics(self.allow_estimates)
    }

    /// Resolve sheet/body-contact mechanics with same-sheet friction required only when the
    /// consumer enables self-contact. Missing friction stays absent; source policy is unchanged.
    ///
    /// # Errors
    /// The existing mechanical admission failures for the active contact policy.
    pub fn mechanics_for_contacts(&self, self_contact: bool) -> Result<Mechanics, Refusal> {
        self.normalized
            .mechanics_for_contacts(self.allow_estimates, self_contact)
    }

    /// Compile the optional nonlinear membrane response under this frozen selection's evidence policy.
    ///
    /// # Errors
    /// Invalid response/source data or missing consent for interpolated/estimated observations.
    pub fn membrane_response(
        &self,
    ) -> Result<Option<crate::material_response::CompiledMembrane>, Refusal> {
        self.normalized.compiled_membrane(self.allow_estimates)
    }

    /// Resolve dry thermal resistance under exactly the same evidence policy.
    ///
    /// # Errors
    /// The existing thermal consumer's missing, estimated, wrong-unit or nonphysical-data refusals.
    pub fn thermal_resistance(&self) -> Result<f64, Refusal> {
        self.normalized.thermal_resistance(self.allow_estimates)
    }

    /// Produce an embedded selection for a portable pattern, with a content lock and no live lookup.
    #[must_use]
    pub fn frozen_selection(&self) -> Selection {
        Selection {
            id: self.authored.id.clone(),
            record: Some(self.authored.clone()),
            allow_estimates: self.allow_estimates,
            expected_sha256: Some(self.sha256.clone()),
            ..Selection::default()
        }
    }
}
