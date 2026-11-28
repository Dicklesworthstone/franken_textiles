//! Offline periodic RVE homogenized knit card importer (`FTX-K10`).
//!
//! Imports serialized `fs-homog` (`ftx-knit-rve-card/1`) coupled knit membrane, asymmetric
//! bending, optional hysteresis, and pore-visibility cards into [`crate::materials::Material`]
//! strictly tagged [`Evidence::Estimate`] (`MODEL_FIT`).
//!
//! Honesty boundary:
//! - An offline RVE simulation card can NEVER claim [`Evidence::Measured`] or
//!   [`Evidence::Published`] on import without separate physical coupon provenance.
//! - Promoting a card to [`Evidence::Measured`] requires an explicit [`CouponProvenance`]
//!   witness (specimen ID, operator/lab, test method, ISO date, and 64-hex coupon digest); even
//!   then, unobserved pore/bending properties remain explicitly tagged [`Evidence::Estimate`].

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use crate::material_knit::{
    KnitBendingParameters, KnitHysteresisParameters, KnitLaw, KnitMembraneParameters, KnitResponse,
    MODEL as KNIT_RESPONSE_MODEL,
};
use crate::materials::{Evidence, Form, Material, Quantity, Source};

/// Canonical schema version for offline `fs-homog` homogenized knit RVE cards.
pub const RVE_CARD_SCHEMA: &str = "ftx-knit-rve-card/1";

/// Maximum admissible generalized Hill–Mandel consistency residual for an imported RVE card.
pub const MAX_HILL_MANDEL_RESIDUAL: f64 = 1e-5;

/// Optional physical coupon provenance witness required to promote an equilibrium law beyond
/// [`Evidence::Estimate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CouponProvenance {
    /// Physical coupon specimen identifier.
    pub specimen_id: String,
    /// Testing laboratory or operator record.
    pub lab_or_operator: String,
    /// Standardized mechanical test method (e.g. biaxial cruciform + Kawabata bending).
    pub test_method: String,
    /// Measurement calendar date (ISO-8601 `YYYY-MM-DD`).
    pub measured_on: String,
    /// Canonical lowercase 64-hex SHA-256 digest of the raw physical coupon dataset.
    pub coupon_sha256: String,
}

impl CouponProvenance {
    /// Validates that all physical coupon provenance fields are complete and well-formed.
    ///
    /// # Errors
    /// [`RefusalCode::VerificationMismatch`] if any required provenance field is empty or
    /// `coupon_sha256` is not a 64-character lowercase hexadecimal digest.
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.specimen_id.trim().is_empty()
            || self.lab_or_operator.trim().is_empty()
            || self.test_method.trim().is_empty()
            || self.measured_on.trim().is_empty()
            || !is_hex_sha256(&self.coupon_sha256)
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "physical coupon provenance requires non-empty specimen_id, lab_or_operator, test_method, measured_on, and 64-hex coupon_sha256",
            )
            .repair("keep evidence as Evidence::Estimate for unverified offline RVE cards, or supply a complete physical coupon provenance record"));
        }
        Ok(())
    }
}

/// Offline periodic RVE homogenized knit surrogate card emitted by `fs-homog`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RveKnitCard {
    /// Must equal [`RVE_CARD_SCHEMA`] (`"ftx-knit-rve-card/1"`).
    pub schema: String,
    /// Stable stitch-pattern & yarn catalog identifier.
    pub id: String,
    /// Optional human-readable catalog display name (defaults to `id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Provenance digest of the upstream `fs-homog` RVE solve.
    pub frankensim_rve_sha256: String,
    /// Optional ISO-8601 date of the offline RVE run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessed_on: Option<String>,
    /// Optional explicit specimen label (defaults to `rve:<id>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specimen: Option<String>,
    /// Optional conditioning label (defaults to `"periodic_rve_simulation"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditioning: Option<String>,
    /// Claimed evidence basis; must be [`Evidence::Estimate`] unless valid [`Self::coupon_provenance`]
    /// accompanies physical measurements.
    pub evidence: Evidence,
    /// Generalized dissipative Hill–Mandel consistency residual (`0 <= r <= 1e-5`).
    pub hill_mandel_residual: f64,
    /// Coupled orthotropic knit membrane parameters fitted to biaxial/shear RVE sweeps.
    pub membrane: KnitMembraneParameters,
    /// Optional asymmetric `C^3` bending parameters fitted to curved cylindrical RVE sweeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bending: Option<KnitBendingParameters>,
    /// Optional Prandtl–Ishlinskii frictional hysteresis parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hysteresis: Option<KnitHysteresisParameters>,
    /// Undeformed open-pore optical area fraction `alpha_0 in [0, 1)`.
    pub rest_pore_fraction: f64,
    /// Linear pore-opening sensitivity `d(alpha)/d(tr(E)) >= 0` for grin-through optics.
    pub pore_strain_slope: f64,
    /// Optional estimated areal density in kg/m² (strictly tagged `Evidence::Estimate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub areal_density_kg_m2: Option<f64>,
    /// Optional estimated sheet thickness in metres (strictly tagged `Evidence::Estimate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_m: Option<f64>,
    /// Optional physical coupon provenance; absent for pure offline `fs-homog` RVE cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coupon_provenance: Option<CouponProvenance>,
}

fn is_hex_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl RveKnitCard {
    /// Parses and validates an `fs-homog` RVE card from JSON, failing closed on unknown fields,
    /// unverified `Measured` claims, Hill–Mandel failure, or unstable constitutive parameters.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`], [`RefusalCode::VerificationMismatch`],
    /// [`RefusalCode::OutOfRange`], or [`RefusalCode::NonFinite`].
    pub fn from_json_str(json: &str) -> Result<Self, Refusal> {
        let card: Self = serde_json::from_str(json).map_err(|e| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("invalid RVE knit card JSON: {e}"),
            )
        })?;
        card.validate()?;
        Ok(card)
    }

    /// Validates schema, provenance, honest evidence discipline, Hill–Mandel residual, pore model,
    /// and constitutive stability.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`], [`RefusalCode::VerificationMismatch`],
    /// [`RefusalCode::OutOfRange`], or [`RefusalCode::NonFinite`].
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.schema != RVE_CARD_SCHEMA {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "unexpected RVE knit card schema '{}' (expected '{RVE_CARD_SCHEMA}')",
                    self.schema
                ),
            ));
        }
        if self.id.trim().is_empty() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "RVE knit card requires a non-empty id",
            ));
        }
        if !is_hex_sha256(&self.frankensim_rve_sha256) {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "RVE knit card requires a 64-character lowercase hexadecimal frankensim_rve_sha256 provenance digest",
            ));
        }
        match self.evidence {
            Evidence::Estimate => {
                if let Some(coupon) = &self.coupon_provenance {
                    coupon.validate()?;
                }
            }
            Evidence::Measured => {
                let Some(coupon) = &self.coupon_provenance else {
                    return Err(Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "offline fs-homog RVE card cannot claim Evidence::Measured without physical coupon provenance",
                    )
                    .repair("set evidence to \"estimate\" (MODEL_FIT) until verified on a physical knitted coupon")
                    .repair("attach a complete coupon_provenance record from physical biaxial/bending tests"));
                };
                coupon.validate()?;
            }
            Evidence::Published => {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    "offline fs-homog RVE card must be tagged Evidence::Estimate (not Published)",
                )
                .repair("set evidence to \"estimate\" for RVE-homogenized cards"));
            }
        }
        Refusal::finite("hill_mandel_residual", self.hill_mandel_residual)?;
        if self.hill_mandel_residual < 0.0 || self.hill_mandel_residual > MAX_HILL_MANDEL_RESIDUAL {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "RVE card Hill-Mandel residual {:.3e} exceeds {:.1e} ceiling",
                    self.hill_mandel_residual, MAX_HILL_MANDEL_RESIDUAL
                ),
            ));
        }
        Refusal::finite("rest_pore_fraction", self.rest_pore_fraction)?;
        Refusal::finite("pore_strain_slope", self.pore_strain_slope)?;
        if !(0.0..1.0).contains(&self.rest_pore_fraction) || self.pore_strain_slope < 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "RVE card requires rest_pore_fraction in [0, 1) and pore_strain_slope >= 0",
            ));
        }
        if let Some(rho) = self.areal_density_kg_m2 {
            Refusal::finite("areal_density_kg_m2", rho)?;
            if rho <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    "RVE card areal_density_kg_m2 must be strictly positive",
                ));
            }
        }
        if let Some(t) = self.thickness_m {
            Refusal::finite("thickness_m", t)?;
            if t <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    "RVE card thickness_m must be strictly positive",
                ));
            }
        }
        self.membrane.validate()?;
        if let Some(b) = &self.bending {
            b.validate()?;
        }
        if let Some(h) = &self.hysteresis {
            h.validate()?;
        }
        Ok(())
    }

    /// Evaluates the strain-dependent open-pore optical grin-through fraction in `[0, 0.95]`.
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`] if `e11` or `e22` is non-finite.
    pub fn pore_open_fraction(&self, e11: f64, e22: f64) -> Result<f64, Refusal> {
        Refusal::finite("e11", e11)?;
        Refusal::finite("e22", e22)?;
        Ok(
            (self.rest_pore_fraction + self.pore_strain_slope * (e11 + e22).max(0.0))
                .clamp(0.0, 0.95),
        )
    }

    /// Converts this validated RVE card into a source-bearing [`Material`] record admitted by
    /// `ftx-pattern`.
    ///
    /// All RVE-derived constitutive blocks are stamped strictly [`Evidence::Estimate`] unless a
    /// verified [`CouponProvenance`] backs the card; optical pore estimates ALWAYS remain
    /// [`Evidence::Estimate`].
    ///
    /// # Errors
    /// Propagates validation or material-compilation refusals.
    pub fn to_material(&self) -> Result<Material, Refusal> {
        self.validate()?;
        let source_key = "fs_homog_rve".to_string();
        let specimen = self
            .specimen
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| format!("rve:{}", self.id), str::to_string);
        let conditioning = self
            .conditioning
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("periodic_rve_simulation")
            .to_string();
        let accessed_on = self
            .accessed_on
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("2026-11-28")
            .to_string();

        let mut sources = BTreeMap::new();
        sources.insert(
            source_key.clone(),
            Source {
                reference: format!("frankensim://fs-homog/{}", self.frankensim_rve_sha256),
                accessed_on: accessed_on.clone(),
                note: format!(
                    "Offline periodic RVE homogenization card ({RVE_CARD_SCHEMA}); Hill-Mandel residual={:.3e}; MODEL_FIT estimate until verified on physical coupon",
                    self.hill_mandel_residual
                ),
            },
        );
        let law_source_key = if let Some(coupon) = &self.coupon_provenance {
            let key = "physical_coupon".to_string();
            sources.insert(
                key.clone(),
                Source {
                    reference: format!("coupon://{}", coupon.coupon_sha256),
                    accessed_on: coupon.measured_on.clone(),
                    note: format!(
                        "Physical coupon specimen={} lab={} method={}",
                        coupon.specimen_id, coupon.lab_or_operator, coupon.test_method
                    ),
                },
            );
            if self.evidence == Evidence::Measured {
                key
            } else {
                source_key.clone()
            }
        } else {
            source_key.clone()
        };

        let mut conditions = BTreeMap::new();
        conditions.insert("specimen".to_string(), specimen);
        conditions.insert("conditioning".to_string(), conditioning);
        conditions.insert(
            "hill_mandel_residual".to_string(),
            format!("{:.6e}", self.hill_mandel_residual),
        );
        conditions.insert(
            "frankensim_rve_sha256".to_string(),
            self.frankensim_rve_sha256.clone(),
        );

        let law_evidence = self.evidence;
        let membrane_law = KnitLaw {
            parameters: self.membrane,
            source: law_source_key.clone(),
            evidence: law_evidence,
            method: "fs-homog periodic RVE biaxial/shear sweep".to_string(),
            conditions: conditions.clone(),
        };
        let bending_law = self.bending.map(|b| KnitLaw {
            parameters: b,
            source: law_source_key.clone(),
            evidence: law_evidence,
            method: "fs-homog SE(3) cylindrical RVE bending sweep".to_string(),
            conditions: conditions.clone(),
        });
        let hysteresis_law = self.hysteresis.as_ref().map(|h| KnitLaw {
            parameters: h.clone(),
            source: law_source_key.clone(),
            evidence: law_evidence,
            method: "fs-homog cyclic frictional RVE Prandtl-Ishlinskii fit".to_string(),
            conditions: conditions.clone(),
        });

        let mut structure = BTreeMap::new();
        structure.insert("rve_schema".to_string(), self.schema.clone());
        structure.insert(
            "frankensim_rve_sha256".to_string(),
            self.frankensim_rve_sha256.clone(),
        );
        structure.insert(
            "hill_mandel_residual".to_string(),
            format!("{:.6e}", self.hill_mandel_residual),
        );
        structure.insert(
            "rve_claim_basis".to_string(),
            if self.evidence == Evidence::Measured {
                "COUPON_VERIFIED_RVE".to_string()
            } else {
                "MODEL_FIT_ESTIMATE_ONLY".to_string()
            },
        );
        structure.insert(
            "rest_pore_fraction".to_string(),
            format!("{:.6}", self.rest_pore_fraction),
        );
        structure.insert(
            "pore_strain_slope".to_string(),
            format!("{:.6}", self.pore_strain_slope),
        );

        let mut properties = BTreeMap::new();
        // Optical pore estimate ALWAYS stays Evidence::Estimate (never silently promoted).
        properties.insert(
            "porosity".to_string(),
            Quantity {
                value: self.rest_pore_fraction,
                unit: "1".to_string(),
                evidence: Evidence::Estimate,
                source: source_key.clone(),
                method: "fs-homog projected RVE open-pore area fraction".to_string(),
                conditions: conditions.clone(),
                bounds: None,
            },
        );
        if let Some(rho) = self.areal_density_kg_m2 {
            properties.insert(
                "areal_density".to_string(),
                Quantity {
                    value: rho,
                    unit: "kg/m2".to_string(),
                    evidence: Evidence::Estimate,
                    source: source_key.clone(),
                    method: "fs-homog yarn mass per unit RVE area".to_string(),
                    conditions: conditions.clone(),
                    bounds: None,
                },
            );
        }
        if let Some(t) = self.thickness_m {
            properties.insert(
                "thickness".to_string(),
                Quantity {
                    value: t,
                    unit: "m".to_string(),
                    evidence: Evidence::Estimate,
                    source: source_key,
                    method: "fs-homog unloaded RVE filament envelope".to_string(),
                    conditions,
                    bounds: None,
                },
            );
        }

        let material = Material {
            id: self.id.clone(),
            name: self
                .name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&self.id)
                .to_string(),
            form: Form::Knit,
            composition: Vec::new(),
            composition_complete: false,
            structure,
            properties,
            membrane_response: None,
            knit_response: Some(KnitResponse {
                model: KNIT_RESPONSE_MODEL.to_string(),
                membrane: membrane_law,
                bending: bending_law,
                hysteresis: hysteresis_law,
            }),
            membrane_relaxation: None,
            thermal_response: None,
            optical_faces: None,
            sources,
        };
        material.validate()?;
        let _ = material.compiled_knit(true)?;
        Ok(material)
    }
}

/// Parses, validates, and converts an offline `fs-homog` JSON card into both [`RveKnitCard`] and
/// a validated [`Material`] ready for catalog insertion or `Selection` resolution (`FTX-K10`).
///
/// # Errors
/// Fails closed if the JSON is malformed, `evidence` claims `Measured` without physical coupon
/// provenance, Hill–Mandel consistency exceeds `1e-5`, or constitutive parameters are unstable.
pub fn import_rve_card_json(json: &str) -> Result<(RveKnitCard, Material), Refusal> {
    let card = RveKnitCard::from_json_str(json)?;
    let material = card.to_material()?;
    Ok((card, material))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_estimate_card() -> RveKnitCard {
        RveKnitCard {
            schema: RVE_CARD_SCHEMA.to_string(),
            id: "rve-stockinette-merino-7e".to_string(),
            name: Some("Stockinette Merino 7E (fs-homog RVE Estimate)".to_string()),
            frankensim_rve_sha256:
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            accessed_on: Some("2026-11-28".to_string()),
            specimen: None,
            conditioning: None,
            evidence: Evidence::Estimate,
            hill_mandel_residual: 3.2e-7,
            membrane: KnitMembraneParameters {
                q11: 180.0,
                q22: 95.0,
                q12: 32.0,
                q66: 48.0,
                c1111: 900.0,
                c2222: 420.0,
                c1122: 180.0,
                e1_jam: 0.45,
                e2_jam: 0.75,
                gamma_jam: 0.65,
                kappa_jam: 1.5,
            },
            bending: Some(KnitBendingParameters {
                d_plus: [1.4e-5, 1.1e-5],
                d_minus: [0.9e-5, 0.8e-5],
                d12: 2.0e-6,
                d66: 5.0e-6,
                kappa0: [12.0, -8.0, 0.0],
                delta_kappa: 5.0,
            }),
            hysteresis: None,
            rest_pore_fraction: 0.14,
            pore_strain_slope: 0.30,
            areal_density_kg_m2: Some(0.24),
            thickness_m: Some(0.0018),
            coupon_provenance: None,
        }
    }

    #[test]
    fn imports_estimate_rve_card_and_requires_explicit_allow_estimates() {
        let card = sample_estimate_card();
        let json = serde_json::to_string(&card).expect("serialize RVE card");
        let (parsed, mat) = import_rve_card_json(&json).expect("import estimate RVE card");
        assert_eq!(parsed, card);
        assert_eq!(mat.form, Form::Knit);
        assert_eq!(
            mat.structure.get("rve_claim_basis").map(String::as_str),
            Some("MODEL_FIT_ESTIMATE_ONLY")
        );
        // Without allow_estimates consent, compiled_knit must refuse fail-closed.
        assert_eq!(
            mat.compiled_knit(false).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        // With allow_estimates = true, compiles cleanly and stays tagged Estimate.
        let compiled = mat
            .compiled_knit(true)
            .expect("compile with allow_estimates")
            .expect("knit response present");
        assert_eq!(compiled.evidence(), Evidence::Estimate);
        assert!((parsed.pore_open_fraction(0.10, 0.10).unwrap() - 0.20).abs() < 1e-12);
    }

    #[test]
    fn refuses_measured_or_published_claim_without_coupon_provenance() {
        let mut measured = sample_estimate_card();
        measured.evidence = Evidence::Measured;
        let json = serde_json::to_string(&measured).expect("serialize measured claim");
        let err = import_rve_card_json(&json).unwrap_err();
        assert_eq!(err.code, RefusalCode::VerificationMismatch);
        assert!(
            !err.repairs.is_empty(),
            "refusal must include ranked repairs"
        );

        let mut published = sample_estimate_card();
        published.evidence = Evidence::Published;
        assert_eq!(
            published.to_material().unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        // Excess Hill-Mandel residual must also refuse fail-closed.
        let mut bad_hm = sample_estimate_card();
        bad_hm.hill_mandel_residual = 2e-4;
        assert_eq!(
            bad_hm.to_material().unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        // Malformed non-64-hex frankensim_rve_sha256 must refuse fail-closed.
        let mut bad_sha = sample_estimate_card();
        bad_sha.frankensim_rve_sha256 = "not-a-sha256".to_string();
        assert_eq!(
            bad_sha.to_material().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn admits_measured_only_with_complete_coupon_provenance_while_keeping_pore_estimate() {
        let mut card = sample_estimate_card();
        card.evidence = Evidence::Measured;
        card.coupon_provenance = Some(CouponProvenance {
            specimen_id: "merino-7e-coupon-04".to_string(),
            lab_or_operator: "local-bench-tensile".to_string(),
            test_method: "biaxial-cruciform-and-kawabata-bending".to_string(),
            measured_on: "2026-11-28".to_string(),
            coupon_sha256: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
                .to_string(),
        });
        let mat = card.to_material().expect("coupon-backed card admitted");
        let compiled = mat
            .compiled_knit(false)
            .expect("coupon-backed constitutive law compiles without allow_estimates")
            .expect("knit response present");
        assert_eq!(compiled.evidence(), Evidence::Measured);
        // Optical porosity estimate is never silently upgraded to Measured.
        assert_eq!(mat.properties["porosity"].evidence, Evidence::Estimate);
    }
}
