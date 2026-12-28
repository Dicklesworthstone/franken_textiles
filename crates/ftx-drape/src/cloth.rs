//! The cloth model and its contact-constrained Newton solver (plan §11.2–11.4).
//!
//! Each time step minimises the incremental potential
//! `E(x) = ½h⁻²(x − x̃)ᵀM(x − x̃) + Ψ_membrane(x) + Ψ_bend(x)` with `x̃ = xₙ + h vₙ + h² g` and lumped mass,
//! by projected Newton: element Hessians projected to positive semidefinite, a sparse LDLᵀ solve whose
//! symbolic analysis (ordered on the vertex graph) is reused while contact couplings stay unchanged,
//! and an Armijo backtracking line search. Near floating-point energy resolution, a full step may
//! instead pass approximate Wolfe slopes and strict gradient progress within a bounded numerical
//! energy discrepancy. The requested Newton-correction tolerance is unchanged. A static solve
//! minimises `Ψ − Σ mᵢ g·xᵢ` the same way. Units: metres, kilograms, seconds.

use std::ops::Range;
use std::sync::Arc;

use ftx_core::{Refusal, RefusalCode, Vec2, Vec3};
use ftx_pattern::material_response::{CompiledMembrane, StrainDomain};
use serde::{Deserialize, Serialize};

use crate::bending::{KNIT_WING_ONLY_MASK, KnitWingSplits, knit_pair_is_split};
use crate::contact::{Body, Contact, ContactParams, Intersection};
use crate::damping::{DampingOptions, DampingStep, VelocityMap};
use crate::eigen::{project_psd, project_psd_translation_free};
use crate::elements::{
    BendingModel, CompressionModel, ElasticSegment, Hinge, Local, Membrane, MembraneElement,
};
use crate::integrator::{GeneralizedAlphaParams, TimeIntegrator};
use crate::nedo::{
    AxisFrame, DEFAULT_DAT_GAMMA, DatSnapshot, MeshGraph, NedoPolish, NedoRuntime, NedoTruncation,
    NedoWeights, forward_step, validate_component_ranges,
};
use crate::par;
use crate::sparse::advanced::{
    Precond, SteihaugConfig, eisenstat_walker, ilu0_spd_shifted, steihaug_cg,
};
use crate::sparse::direct::amd_symmetric_graph;
use crate::sparse::precond::{PcgFailure, pcg, pcg_matvec, pcg_matvec_inexact_spd};
use crate::sparse::{
    Coo, Csr, CsrFill, CsrPattern, LdltFactor, LdltOptions, SymbolicLdlt, amd_order,
};
use crate::vbd::{
    MAX_COARSE_BLOCKS, VbdStructure, dense_cholesky_solve, sym3_inv_sqrt_spd, sym3_matvec,
    sym3_solve_spd,
};

/// Edge (lo, hi) → its uses as (edge start, edge end, opposite vertex, triangle).
type EdgeUses = std::collections::BTreeMap<(usize, usize), Vec<(usize, usize, usize, usize)>>;

mod materials;
pub use materials::SheetMaterial;
mod bending;
mod knit_hysteresis;
pub mod lifted_codim;
pub mod lifted_codim_ipc;
pub mod local_patch_audit;
mod membrane_plasticity;
mod plasticity;
mod relaxation;

/// The cloth: flat rest geometry, elements, lumped masses and material.
#[derive(Clone, Debug)]
pub struct ClothModel {
    /// Rest coordinates in the material frame (m; +u along the grain).
    pub rest: Vec<Vec2>,
    /// Membrane triangles.
    pub membranes: Vec<MembraneElement>,
    /// Bending hinges (interior edges).
    pub hinges: Vec<Hinge>,
    /// Lumped vertex masses (kg).
    pub mass: Vec<f64>,
    // Optional source-bound point masses, applied once after sheet assembly and seam welding.
    pub(crate) attached_mass: Option<crate::attached_mass::Binding>,
    /// Membrane material.
    pub membrane: Membrane,
    /// Compression factor of each membrane element, per direction (`membrane.compression` unless set by
    /// [`ClothModel::set_compression`]); [`ClothModel::material`] combines the two.
    pub compression: Vec<[f64; 2]>,
    /// Bending stiffness B (N·m, flexural rigidity per unit width).
    pub bending: f64,
    /// Hinge bending formulation (default: legacy [`BendingModel::Quadratic`]).
    pub bending_model: BendingModel,
    /// Membrane compression-softening formulation (default: legacy [`CompressionModel::AxisAligned`]).
    pub compression_model: CompressionModel,
    /// Tension-only elastic segments (a casing's elastic), between vertices that share an element so the
    /// Hessian pattern does not change.
    pub elastics: Vec<ElasticSegment>,
    // None preserves the homogeneous model's arithmetic and mutable legacy coefficients.
    element_materials: Option<Vec<Membrane>>,
    // Nonlinear laws are immutable source-bound constitutive responses; None entries use the
    // corresponding linear/reference-tangent material above.
    element_responses: Option<Vec<Option<CompiledMembrane>>>,
    // Coupled orthotropic knit membrane laws with jamming barrier (`FTX-K09`); mutually exclusive
    // with `element_responses` on any given triangle.
    coupled_knit_membranes: Option<Vec<Option<crate::knit::CoupledKnitMembrane>>>,
    // Scalar calibration bounds survive source resolution and grain-frame scene assembly.
    element_domains: Option<Vec<Option<StrainDomain>>>,
    hinge_bending: Option<Vec<f64>>,
    // Each hinge's adjacent triangles and their shares of the existing bending integration area.
    hinge_support: Vec<[(usize, f64); 2]>,
    // Optional panel curvature replaces interior scalar hinges, never the explicit seam hinges.
    panel_bending: Option<bending::PanelField>,
}

impl ClothModel {
    /// Builds the model from a triangulated flat piece.
    ///
    /// # Errors
    /// [`RefusalCode::DegenerateGeometry`] for a degenerate triangle, an out-of-range index or an edge
    /// shared by more than two triangles; [`RefusalCode::OutOfRange`] for a non-positive density.
    pub fn new(
        rest: Vec<Vec2>,
        tris: &[[usize; 3]],
        membrane: Membrane,
        bending: f64,
        areal_density: f64,
    ) -> Result<Self, Refusal> {
        if let Some((t, _)) = tris
            .iter()
            .enumerate()
            .find(|(_, tri)| tri.iter().any(|&i| i >= rest.len()))
        {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("triangle {t} indexes a missing vertex"),
            ));
        }
        let tri_rest: Vec<[Vec2; 3]> = tris.iter().map(|t| t.map(|i| rest[i])).collect();
        Self::from_triangles(
            rest.len(),
            tris,
            &tri_rest,
            membrane,
            bending,
            areal_density,
        )
    }

    /// Builds the model from triangles that each carry their own rest coordinates, so a vertex may sit
    /// at different rest positions in different triangles: a seam welded across the pattern, or a tube
    /// closed on itself. A welded hinge uses the cut geometry from each side of the seam.
    /// `rest` (per vertex) keeps the first rest position seen for each vertex.
    ///
    /// # Errors
    /// As [`ClothModel::new`].
    pub fn from_triangles(
        n: usize,
        tris: &[[usize; 3]],
        tri_rest: &[[Vec2; 3]],
        membrane: Membrane,
        bending: f64,
        areal_density: f64,
    ) -> Result<Self, Refusal> {
        if !areal_density.is_finite() || areal_density <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("areal density {areal_density} kg/m² must be positive"),
            ));
        }
        if tri_rest.len() != tris.len() {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "one rest triangle per triangle is required",
            ));
        }
        let mut rest: Vec<Option<Vec2>> = vec![None; n];
        let mut membranes = Vec::with_capacity(tris.len());
        let mut mass = vec![0.0; n];
        // edge (lo, hi) → [(edge start, edge end, opposite, triangle)] in triangle order
        let mut edges: EdgeUses = std::collections::BTreeMap::new();
        for (t, tri) in tris.iter().enumerate() {
            if tri.iter().any(|&i| i >= n) {
                return Err(Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!("triangle {t} indexes a missing vertex"),
                ));
            }
            for (k, &i) in tri.iter().enumerate() {
                rest[i].get_or_insert(tri_rest[t][k]);
            }
            let e = MembraneElement::new(*tri, tri_rest[t]).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!("triangle {t} is degenerate"),
                )
            })?;
            for &i in tri {
                mass[i] += areal_density * e.area / 3.0;
            }
            membranes.push(e);
            for k in 0..3 {
                let (a, b, o) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                edges
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push((a, b, o, t));
            }
        }
        let mut hinges = Vec::new();
        let mut hinge_tris = Vec::new();
        let mut interior = vec![0usize; tris.len()];
        for (key, uses) in &edges {
            match uses.as_slice() {
                [_] => {}
                [(a, b, o1, t1), (_, _, o2, t2)] => {
                    let v = [*a, *b, *o1, *o2];
                    let at = |t: usize, i: usize| {
                        tri_rest[t][tris[t].iter().position(|&j| j == i).unwrap_or(0)]
                    };
                    let first = [*a, *b, *o1].map(|i| at(*t1, i));
                    let second = [*a, *b, *o2].map(|i| at(*t2, i));
                    let h = Hinge::from_rest_triangles(v, first, second).ok_or_else(|| {
                        Refusal::new(
                            RefusalCode::DegenerateGeometry,
                            format!("hinge on edge {key:?} is degenerate"),
                        )
                    })?;
                    hinges.push(h);
                    hinge_tris.push([*t1, *t2]);
                    interior[*t1] += 1;
                    interior[*t2] += 1;
                }
                _ => {
                    return Err(Refusal::new(
                        RefusalCode::DegenerateGeometry,
                        format!("edge {key:?} is shared by more than two triangles"),
                    ));
                }
            }
        }
        // Each triangle's area goes to its interior hinges, so free edges are not too soft.
        let mut hinge_support = Vec::with_capacity(hinges.len());
        for (h, [t1, t2]) in hinges.iter_mut().zip(hinge_tris) {
            let (a, b) = (
                membranes[t1].area / interior[t1] as f64,
                membranes[t2].area / interior[t2] as f64,
            );
            h.set_area(a + b);
            hinge_support.push([(t1, a), (t2, b)]);
        }
        Ok(Self {
            rest: rest.into_iter().map(Option::unwrap_or_default).collect(),
            compression: vec![membrane.compression; membranes.len()],
            membranes,
            hinges,
            mass,
            attached_mass: None,
            membrane,
            bending,
            bending_model: BendingModel::Quadratic,
            compression_model: CompressionModel::AxisAligned,
            elastics: Vec::new(),
            element_materials: None,
            element_responses: None,
            coupled_knit_membranes: None,
            element_domains: None,
            hinge_bending: None,
            hinge_support,
            panel_bending: None,
        })
    }

    /// Sets each membrane element's compression factor (both directions), e.g. softer where gathers
    /// draw the cloth up.
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] unless there is one factor per element, each in (0, 1].
    pub fn set_compression(&mut self, per_element: &[f64]) -> Result<(), Refusal> {
        if per_element.len() != self.membranes.len() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "{} compression factors for {} membrane elements",
                    per_element.len(),
                    self.membranes.len()
                ),
            ));
        }
        if let Some(c) = per_element.iter().find(|c| !(**c > 0.0 && **c <= 1.0)) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("compression factor {c} must be in (0, 1]"),
            ));
        }
        self.compression = per_element.iter().map(|&c| [c, c]).collect();
        Ok(())
    }

    /// The membrane material of element `e` (its own compression factor).
    #[must_use]
    pub fn material(&self, e: usize) -> Membrane {
        Membrane {
            compression: self.compression[e],
            ..self
                .element_materials
                .as_ref()
                .map_or(self.membrane, |m| m[e])
        }
    }

    /// Effective bending coefficient of hinge `h` (N·m), including unlike adjacent sheets.
    #[must_use]
    pub fn hinge_rigidity(&self, h: usize) -> f64 {
        if self
            .panel_bending
            .as_ref()
            .is_some_and(|p| p.replaced_hinges[h])
        {
            return 0.0;
        }
        self.hinge_bending.as_ref().map_or(self.bending, |b| b[h])
    }

    /// Sets each hinge's rest dihedral angle `θ₀` (rad, strictly inside `(−π, π)`) for pressed
    /// pleats, ironed creases, or folded lapels under [`BendingModel::DiscreteShells`].
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] on length mismatch or an angle outside `(−π, π)`.
    pub fn set_hinge_rest_angles(&mut self, angles: &[f64]) -> Result<(), Refusal> {
        if angles.len() != self.hinges.len() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "{} hinge rest angles for {} hinges",
                    angles.len(),
                    self.hinges.len()
                ),
            ));
        }
        for (i, &theta) in angles.iter().enumerate() {
            if !(theta.is_finite() && theta.abs() < std::f64::consts::PI) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("hinge {i} rest angle {theta} rad must be finite and in (-pi, pi)"),
                ));
            }
        }
        for (hinge, &theta) in self.hinges.iter_mut().zip(angles) {
            hinge.rest_angle = theta;
        }
        Ok(())
    }

    pub(crate) fn check_dihedral_domains(&self, x: &[Vec3]) -> Result<(), Refusal> {
        if self.bending_model == BendingModel::DiscreteShells {
            for (i, hinge) in self.hinges.iter().enumerate() {
                if self.hinge_rigidity(i) == 0.0 {
                    continue;
                }
                hinge.check_dihedral_domain(x).map_err(|mut refusal| {
                    refusal.message = format!("hinge {i}: {}", refusal.message);
                    refusal
                })?;
            }
        }
        Ok(())
    }

    /// Membrane energy of element `e` under [`Self::compression_model`].
    #[must_use]
    pub fn membrane_energy(&self, e: usize, x: &[Vec3]) -> f64 {
        self.membranes[e].energy_with_model(x, &self.material(e), self.compression_model)
    }

    /// Membrane energy, gradient and Hessian of element `e` under [`Self::compression_model`].
    #[must_use]
    pub fn membrane_local(&self, e: usize, x: &[Vec3]) -> Local<9, 81> {
        self.membranes[e].local_with_model(x, &self.material(e), self.compression_model)
    }

    /// Hinge energy of hinge `h` under [`Self::bending_model`].
    #[must_use]
    pub fn hinge_energy(&self, h: usize, x: &[Vec3]) -> f64 {
        self.hinges[h].energy_with_model(x, self.hinge_rigidity(h), self.bending_model)
    }

    /// Hinge energy, gradient and Hessian of hinge `h` under [`Self::bending_model`].
    #[must_use]
    pub fn hinge_local(&self, h: usize, x: &[Vec3]) -> Local<12, 144> {
        self.hinges[h].local_with_model(x, self.hinge_rigidity(h), self.bending_model)
    }

    /// Whether element coefficients differ, rather than merely their source identities.
    #[must_use]
    pub fn is_heterogeneous(&self) -> bool {
        self.element_materials.is_some()
            || self.panel_bending.as_ref().is_some_and(|p| p.heterogeneous)
    }

    /// Bind one optional characterized nonlinear response to each membrane triangle.
    /// An all-`None` field preserves the legacy/reference-tangent solver path exactly.
    ///
    /// # Errors
    /// Unless there is exactly one response slot per membrane element.
    pub fn set_membrane_responses(
        &mut self,
        responses: &[Option<CompiledMembrane>],
    ) -> Result<(), Refusal> {
        if responses.len() != self.membranes.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "one nonlinear response slot per membrane triangle is required",
            ));
        }
        for (i, r) in responses.iter().enumerate() {
            if r.is_some() && self.coupled_knit_membrane(i).is_some() {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!(
                        "membrane triangle {i} cannot bind both CompiledMembrane and CoupledKnitMembrane"
                    ),
                ));
            }
        }
        self.element_responses = responses
            .iter()
            .any(Option::is_some)
            .then(|| responses.to_vec());
        Ok(())
    }

    /// Nonlinear law of membrane element `e`, when characterized.
    #[must_use]
    pub fn membrane_response(&self, e: usize) -> Option<&CompiledMembrane> {
        self.element_responses
            .as_ref()
            .and_then(|r| r.get(e))
            .and_then(Option::as_ref)
    }

    /// Bind optional coupled orthotropic knit membrane laws (with smooth yarn-jamming barrier) to
    /// membrane triangles (`FTX-K09`). An all-`None` slice preserves the legacy/tabulated path
    /// identically. Mutually exclusive with [`Self::set_membrane_responses`] on any triangle.
    ///
    /// # Errors
    /// Length mismatch, invalid constitutive parameters, or overlap with a tabulated response.
    pub fn set_coupled_knit_membranes(
        &mut self,
        laws: &[Option<crate::knit::CoupledKnitMembrane>],
    ) -> Result<(), Refusal> {
        if laws.len() != self.membranes.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "one coupled knit membrane slot per membrane triangle is required",
            ));
        }
        for (i, law) in laws.iter().enumerate() {
            if let Some(m) = law {
                m.validate()?;
                if self.membrane_response(i).is_some() {
                    return Err(Refusal::new(
                        RefusalCode::InvalidDocument,
                        format!(
                            "membrane triangle {i} cannot bind both CoupledKnitMembrane and CompiledMembrane"
                        ),
                    ));
                }
            }
        }
        self.coupled_knit_membranes = laws.iter().any(Option::is_some).then(|| laws.to_vec());
        Ok(())
    }

    /// Coupled orthotropic knit membrane law of triangle `e`, when bound (`FTX-K09`).
    #[must_use]
    pub fn coupled_knit_membrane(&self, e: usize) -> Option<&crate::knit::CoupledKnitMembrane> {
        self.coupled_knit_membranes
            .as_ref()
            .and_then(|r| r.get(e))
            .and_then(Option::as_ref)
    }

    /// Elastic membrane energy of triangle `i` dispatching linear, tabulated nonlinear, or coupled knit.
    pub(crate) fn membrane_elastic_energy(&self, i: usize, x: &[Vec3]) -> f64 {
        let e = &self.membranes[i];
        if let Some(knit) = self.coupled_knit_membrane(i) {
            let eff = crate::elements::effective_strain(
                e.strain(x),
                &self.material(i),
                self.compression_model,
            );
            return knit
                .evaluate(eff)
                .map_or(f64::NAN, |ev| e.area * ev.energy_density);
        }
        self.membrane_response(i).map_or_else(
            || self.membrane_energy(i, x),
            |law| e.response_energy_with_model(x, law, &self.material(i), self.compression_model),
        )
    }

    /// Exact unprojected local energy/gradient/Hessian of triangle `i` (linear, tabulated, or coupled knit).
    pub(crate) fn membrane_elastic_local(&self, i: usize, x: &[Vec3]) -> Local<9, 81> {
        let e = &self.membranes[i];
        if let Some(knit) = self.coupled_knit_membrane(i) {
            let mut l = e.local_with_response_model(
                x,
                &self.material(i),
                self.compression_model,
                |strain| {
                    knit.evaluate(strain)
                        .ok()
                        .map(|ev| ftx_pattern::material_response::Response {
                            energy: ev.energy_density,
                            stress: ev.stress,
                            tangent: ev.tangent,
                        })
                },
            );
            // When the quartic cross-coupling satisfies `3*c1111*c2222 >= c1122^2`, the combined
            // linear + quartic + jamming-barrier tangent is provably SPD everywhere, so the exact
            // geometric/softening PSD check in `local_with_response_model` is sound (skipping
            // redundant 6x6 Jacobi projections on tensile triangles while leaving unprojected
            // `assemble_static_exact` bit-identical).
            l.psd &= 3.0 * knit.c1111 * knit.c2222 >= knit.c1122 * knit.c1122;
            return l;
        }
        self.membrane_response(i).map_or_else(
            || self.membrane_local(i, x),
            |law| e.response_local_with_model(x, law, &self.material(i), self.compression_model),
        )
    }

    /// Panel patch bending energy dispatching either asymmetric knit pullback or standard patch energy.
    pub(crate) fn panel_patch_energy(&self, patch_index: usize, x: &[Vec3]) -> f64 {
        let patch = &self.panel_bending_patches()[patch_index];
        self.panel_knit_bending(patch_index).map_or_else(
            || patch.energy(x),
            |law| patch.knit_bending_energy(x, law).unwrap_or(f64::INFINITY),
        )
    }

    /// Panel patch local energy/gradient/Hessian dispatching asymmetric knit pullback or standard patch.
    pub(crate) fn panel_patch_local(&self, patch_index: usize, x: &[Vec3]) -> Local<18, 324> {
        let patch = &self.panel_bending_patches()[patch_index];
        self.panel_knit_bending(patch_index).map_or_else(
            || patch.local(x),
            |law| {
                patch.knit_bending_local(x, law).unwrap_or(Local {
                    energy: f64::INFINITY,
                    grad: [f64::NAN; 18],
                    hess: [f64::NAN; 324],
                    psd: false,
                })
            },
        )
    }

    /// Panel patch local energy/gradient/Hessian for Newton steps: uses guaranteed-PSD analytical
    /// Gauss-Newton (`psd: true`) on projected steps for asymmetric knit laws and exact `Jet<6>`
    /// derivatives on unprojected steps.
    pub(crate) fn panel_patch_local_for_newton(
        &self,
        patch_index: usize,
        x: &[Vec3],
        project_elements: bool,
    ) -> Local<18, 324> {
        let patch = &self.panel_bending_patches()[patch_index];
        self.panel_knit_bending(patch_index).map_or_else(
            || patch.local(x),
            |law| {
                let res = if project_elements {
                    patch.knit_bending_local_gn(x, law)
                } else {
                    patch.knit_bending_local(x, law)
                };
                res.unwrap_or(Local {
                    energy: f64::INFINITY,
                    grad: [f64::NAN; 18],
                    hess: [f64::NAN; 324],
                    psd: false,
                })
            },
        )
    }

    /// Panel patch gradient without assembling a 324-entry Hessian when asymmetric knit bending
    /// is bound (exact bit-for-bit match to [`Self::panel_patch_local`]).
    pub(crate) fn panel_patch_grad(&self, patch_index: usize, x: &[Vec3]) -> [f64; 18] {
        let patch = &self.panel_bending_patches()[patch_index];
        self.panel_knit_bending(patch_index).map_or_else(
            || patch.local(x).grad,
            |law| {
                patch
                    .knit_bending_grad(x, law)
                    .map_or([f64::NAN; 18], |(_, g)| g)
            },
        )
    }

    /// Bind the optional physical domain of each fitted scalar membrane.
    ///
    /// # Errors
    /// Unless there is exactly one domain slot per membrane triangle.
    pub fn set_membrane_domains(
        &mut self,
        domains: &[Option<StrainDomain>],
    ) -> Result<(), Refusal> {
        if domains.len() != self.membranes.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "one fitted domain slot per membrane triangle is required",
            ));
        }
        self.element_domains = domains
            .iter()
            .any(Option::is_some)
            .then(|| domains.to_vec());
        Ok(())
    }

    /// Optional source-fitted scalar domain of one membrane element.
    #[must_use]
    pub fn membrane_domain(&self, e: usize) -> Option<StrainDomain> {
        self.element_domains
            .as_ref()
            .and_then(|domains| domains.get(e))
            .copied()
            .flatten()
    }

    /// Refuse a physical state outside any fitted scalar or nonlinear strain domain.
    /// Numerical compression/gather softening never widens this domain.
    ///
    /// # Errors
    /// First element whose raw material-frame Green strain leaves its characterized box.
    pub fn check_membrane_domains(&self, x: &[Vec3]) -> Result<(), Refusal> {
        for (i, e) in self.membranes.iter().enumerate() {
            if let Some(domain) = self.membrane_domain(i) {
                let strain = e.strain(x);
                if !domain.contains(strain) {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "membrane element {i}: physical Green strain {strain:?} is outside fitted ranges {:?}",
                            domain.ranges()
                        ),
                    ));
                }
            }
            if let Some(law) = self.membrane_response(i) {
                let strain = e.strain(x);
                if law.area_ratio_range().is_some() {
                    law.check_domain(strain)?;
                }
                if !law.contains(strain) {
                    let ranges = law.strain_range();
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "membrane element {i}: physical Green strain {strain:?} is outside characterized ranges {ranges:?}"
                        ),
                    ));
                }
            }
            if let Some(knit) = self.coupled_knit_membrane(i) {
                let strain = e.strain(x);
                knit.evaluate(strain).map_err(|mut refusal| {
                    refusal.message = format!("membrane element {i}: {}", refusal.message);
                    refusal
                })?;
                let eff = crate::elements::effective_strain(
                    strain,
                    &self.material(i),
                    self.compression_model,
                );
                knit.evaluate(eff).map_err(|mut refusal| {
                    refusal.message = format!(
                        "membrane element {i} (effective strain): {}",
                        refusal.message
                    );
                    refusal
                })?;
            }
        }
        Ok(())
    }

    /// Combined domain check and elastic energy for membrane triangles (bit-identical to calling
    /// [`Self::check_membrane_domains`] followed by summing [`Self::membrane_elastic_energy`],
    /// while eliminating redundant `CoupledKnitMembrane::evaluate` and strain/softening work
    /// when `knit_hysteresis` is also bound).
    fn checked_membrane_elastic_energy_with_hysteresis(
        &self,
        x: &[Vec3],
        hyst: Option<&knit_hysteresis::Field>,
    ) -> Result<f64, Refusal> {
        let mut total = 0.0;
        let mut hyst_total = 0.0;
        for (i, e) in self.membranes.iter().enumerate() {
            if let Some(domain) = self.membrane_domain(i) {
                let strain = e.strain(x);
                if !domain.contains(strain) {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "membrane element {i}: physical Green strain {strain:?} is outside fitted ranges {:?}",
                            domain.ranges()
                        ),
                    ));
                }
            }
            if let Some(law) = self.membrane_response(i) {
                let strain = e.strain(x);
                if law.area_ratio_range().is_some() {
                    law.check_domain(strain)?;
                }
                if !law.contains(strain) {
                    let ranges = law.strain_range();
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "membrane element {i}: physical Green strain {strain:?} is outside characterized ranges {ranges:?}"
                        ),
                    ));
                }
                total +=
                    e.response_energy_with_model(x, law, &self.material(i), self.compression_model);
                if let Some(field) = hyst {
                    let eff = crate::elements::effective_strain(
                        strain,
                        &self.material(i),
                        self.compression_model,
                    );
                    hyst_total += field.element_energy_at_effective_strain(i, eff)?;
                }
                continue;
            }
            if let Some(knit) = self.coupled_knit_membrane(i) {
                let strain = e.strain(x);
                let raw_ev = knit.evaluate(strain).map_err(|mut refusal| {
                    refusal.message = format!("membrane element {i}: {}", refusal.message);
                    refusal
                })?;
                let eff = crate::elements::effective_strain(
                    strain,
                    &self.material(i),
                    self.compression_model,
                );
                let ev = if eff == strain {
                    raw_ev
                } else {
                    knit.evaluate(eff).map_err(|mut refusal| {
                        refusal.message = format!(
                            "membrane element {i} (effective strain): {}",
                            refusal.message
                        );
                        refusal
                    })?
                };
                total += e.area * ev.energy_density;
                if let Some(field) = hyst {
                    hyst_total += field.element_energy_at_effective_strain(i, eff)?;
                }
                continue;
            }
            total += self.membrane_energy(i, x);
            if let Some(field) = hyst {
                let eff = crate::elements::effective_strain(
                    e.strain(x),
                    &self.material(i),
                    self.compression_model,
                );
                hyst_total += field.element_energy_at_effective_strain(i, eff)?;
            }
        }
        if !hyst_total.is_finite() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "knit hysteresis field energy overflow",
            ));
        }
        Ok(total + hyst_total)
    }

    /// Combined domain check and elastic energy for panel bending patches (bit-identical to
    /// [`Self::check_panel_bending_domains`] followed by summing [`Self::panel_patch_energy`],
    /// avoiding triple `physical_curvature` evaluation per line-search trial).
    pub(crate) fn checked_panel_bending_energy(&self, x: &[Vec3]) -> Result<f64, Refusal> {
        let mut total = 0.0;
        for (i, patch) in self.panel_bending_patches().iter().enumerate() {
            if let Some(law) = self.panel_knit_bending(i) {
                total += patch.knit_bending_energy(x, law)?;
            } else {
                patch.check_domain(x)?;
                total += patch.energy(x);
            }
        }
        Ok(total)
    }

    /// Elastic energy Ψ (membrane + bending + elastics) at positions `x`.
    #[must_use]
    pub fn elastic_energy(&self, x: &[Vec3]) -> f64 {
        if self.check_membrane_domains(x).is_err() {
            return f64::NAN;
        }
        self.elastic_energy_with_fields(x, None, None)
    }

    // History fields supply WHOLE contributions, avoiding subtraction of large elastic energies
    // or double-counting yielded material. Memoryless summation stays bit-identical.
    fn elastic_energy_with_fields(
        &self,
        x: &[Vec3],
        panels: Option<f64>,
        membranes: Option<f64>,
    ) -> f64 {
        // Per-element energies are independent (parallel with the `parallel` feature); the sums run
        // in element order, the same bits either way.
        let m: f64 = membranes.unwrap_or_else(|| {
            par::map(self.membranes.len(), |i| self.membrane_elastic_energy(i, x))
                .into_iter()
                .sum()
        });
        let mut b: f64 = par::map(self.hinges.len(), |i| self.hinge_energy(i, x))
            .into_iter()
            .sum();
        if let Some(field) = &self.panel_bending {
            b += panels.unwrap_or_else(|| {
                (0..field.patches.len())
                    .map(|i| self.panel_patch_energy(i, x))
                    .sum::<f64>()
            });
        }
        let t: f64 = self.elastics.iter().map(|e| e.energy(x)).sum();
        m + b + t
    }

    // Liquid changes inertia only. Material histories continue under exactly the admitted laws.
    pub(crate) fn same_liquid_mechanics(&self, original: &Self) -> bool {
        self.rest == original.rest
            && self.membranes == original.membranes
            && self.hinges == original.hinges
            && self.membrane == original.membrane
            && self.compression == original.compression
            && self.bending == original.bending
            && self.bending_model == original.bending_model
            && self.compression_model == original.compression_model
            && self.elastics == original.elastics
            && self.element_materials == original.element_materials
            && self.element_responses == original.element_responses
            && self.coupled_knit_membranes == original.coupled_knit_membranes
            && self.element_domains == original.element_domains
            && self.hinge_bending == original.hinge_bending
            && self.hinge_support == original.hinge_support
            && self.panel_bending == original.panel_bending
    }
}

/// Optional non-serialized native wall-clock breakdown of the most recent solve (`GK3` / `Exp-1`
/// benchmark telemetry; always zero on `wasm32` where `std::time::Instant` is unavailable and
/// never affects solver decisions or deterministic outputs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepTiming {
    /// Assembly wall time (ms).
    pub assemble_ms: f64,
    /// Symbolic analysis + sparse LDLᵀ factorization wall time (ms).
    pub factor_ms: f64,
    /// Matrix-free 2-ring operator `Hv` wall time inside Krylov solves (ms).
    pub hv_ms: f64,
    /// Preconditioner triangular-solve wall time inside Krylov solves (ms).
    pub precond_solve_ms: f64,
    /// Armijo line search + CCD wall time (ms).
    pub line_search_ms: f64,
    /// Nonzeros in the last sparse LDLᵀ factor `L`.
    pub last_l_nnz: usize,
}

/// Non-deterministic wall-clock wrapper so `#[derive(Debug)]` on [`Solver`] stays
/// bit-for-bit deterministic across repeated solves and rollback tests while
/// [`Solver::last_step_timing`] exposes the full [`StepTiming`].
#[derive(Clone, Copy, Default)]
struct TelemetryTiming(StepTiming);

impl std::fmt::Debug for TelemetryTiming {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<telemetry>")
    }
}

impl std::ops::Deref for TelemetryTiming {
    type Target = StepTiming;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for TelemetryTiming {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn timing_now() -> std::time::Instant {
    std::time::Instant::now()
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn timing_elapsed_ms(start: std::time::Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
#[inline]
fn timing_now() {}

#[cfg(target_arch = "wasm32")]
#[inline]
fn timing_elapsed_ms(_start: ()) -> f64 {
    0.0
}

/// What one minimisation did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct SolveReport {
    /// Newton iterations taken.
    pub iterations: usize,
    /// Potential before and after.
    pub energy_start: f64,
    /// Potential after.
    pub energy_end: f64,
    /// Largest Newton step component in the last iteration (m).
    pub last_step: f64,
    /// Largest free gradient component at the end (N).
    pub residual: f64,
    /// Whether the convergence criterion was met.
    pub converged: bool,
    /// Line searches that hit their floor.
    pub line_search_failures: usize,
    /// Iterations whose exact Hessian was indefinite, so element blocks were projected to PSD.
    pub projected_iterations: usize,
    /// Sparse LDLᵀ factorizations (the dominant cost: one per iteration, two where projection begins).
    pub factorizations: usize,
    /// Iterations whose step the CCD bound cut below a full Newton step.
    pub ccd_limited: usize,
    /// Line-search halvings, summed.
    pub halvings: usize,
    /// Full steps admitted by approximate Wolfe slopes when energy differences are unresolved.
    pub roundoff_steps: usize,
    /// Preconditioned conjugate-gradient iterations, failed attempts included.
    pub pcg_iterations: usize,
    /// NeDO neural optimizer iterations taken (omitted from JSON when zero).
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub nedo_iterations: usize,
    /// True only when [`NedoPolish::FixedIterations`] accepted a penetration-free neural iterate
    /// without running second-order Newton-tolerance certification (omitted from JSON when false).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nedo_fixed_budget: bool,
    /// Projected Newton steps where 1-ring Loewner-preconditioned matrix-free 2-ring PCG fell back
    /// to the guaranteed-SPD Loewner preconditioner direction `M⁻¹(−g)` (omitted when zero).
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub knit_precond_fallbacks: usize,
}

impl SolveReport {
    /// What an unconverged solve reached, for its refusal. `trials` names what `line_search_failures` counts.
    fn unconverged(&self, method: &str, trials: &str) -> String {
        format!(
            "{method} did not converge after {} iterations (residual {:.3e} N, last correction {:.3e} m, {} failed \
             {trials}, {} steps cut short by contact)",
            self.iterations,
            self.residual,
            self.last_step,
            self.line_search_failures,
            self.ccd_limited
        )
    }

    /// What to try when contact at a fixed stiffness cut short every step of an unconverged solve. A tight band
    /// presses the cloth so close to the skin that each step stops short of it, and the solve creeps
    /// ([`Contact::escalate_barrier_if_crushed`] is the remedy, off by default). A garment drape acts on this
    /// advice itself (`scene::run_phase_audited`).
    fn crushed_contact(&self, contact: Option<&Contact>) -> Option<String> {
        (self.iterations > 0
            && self.ccd_limited >= self.iterations
            && contact?.adaptive_barrier().is_none())
        .then(|| CRUSHED_CONTACT_REPAIR.into())
    }
}

/// The first repair of a solve that a contact of fixed stiffness cut short every step.
pub(crate) const CRUSHED_CONTACT_REPAIR: &str = "contact cut short every step of this solve, as when a tight band presses cloth almost onto the skin. Drape \
     with --adaptive-barrier (the page's \"Adaptive IPC barrier stiffness\"), which stiffens the contact there. It \
     settled both adults' trousers known to be refused this way";

const fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

const fn default_true() -> bool {
    true
}

// Hager–Zhang, SIAM J. Optim. 16 (2005), §4, (4.1) and T2. This is an approximate
// line-search test, not convergence. Limit its use to a full step with an unresolved predicted
// decrease, finite strictly improving free gradient, and a roundoff-scale energy discrepancy.
// `energy_scale` includes any world-coordinate inertia cancellation scale
// `Σ c_m m ‖x − x̃‖ max(‖x‖, ‖x̃‖)` so translated dynamic frames do not stall on f64 quantization.
// https://people.clas.ufl.edu/hager/files/cg_descent.pdf
fn roundoff_step(
    energy: (f64, f64, f64),
    alpha: f64,
    slope: (f64, f64),
    residual: (f64, f64),
) -> bool {
    let (energy, trial_energy, extra_scale) = energy;
    let (slope, trial_slope) = slope;
    let (residual, trial_residual) = residual;
    let scale = energy
        .abs()
        .max(trial_energy.abs())
        .max(extra_scale.max(0.0));
    let uncertainty = 16.0 * f64::EPSILON * scale;
    [
        energy,
        trial_energy,
        extra_scale,
        uncertainty,
        slope,
        trial_slope,
        residual,
        trial_residual,
    ]
    .iter()
    .all(|v| v.is_finite())
        && alpha == 1.0
        && slope < 0.0
        && -slope <= uncertainty
        && (trial_energy - energy).abs() <= uncertainty
        && trial_slope >= 0.9 * slope
        && trial_slope <= (2.0 * 1e-4 - 1.0) * slope
        && trial_residual < residual
}

/// What [`Solver::settle`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettleReport {
    /// Time steps taken.
    pub steps: usize,
    /// Simulated time (s).
    pub time: f64,
    /// Final step size (s).
    pub h: f64,
    /// Largest vertex speed after the last step (m/s).
    pub max_speed: f64,
    /// Whether the speed stayed below the threshold for the required number of steps.
    pub settled: bool,
    /// Newton iterations over all steps.
    pub newton_iterations: usize,
}

/// Nonlinear solver strategy for [`Solver`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NewtonStrategy {
    /// Projected Newton with exact LDLᵀ (or cached-factor PCG when `pcg_iters > 0`) and Armijo
    /// backtracking. Default: preserves bit-identical legacy behavior.
    #[default]
    ProjectedNewton,
    /// Inexact Newton with Eisenstat–Walker adaptive forcing and zero-fill `ILU(0)` (with
    /// geometric diagonal-shift fallback) preconditioned CG before falling back to exact LDLᵀ.
    AdaptiveIlu {
        /// Maximum ILU-PCG iterations attempted per Newton step before factorizing.
        pcg_iters: usize,
        /// Maximum geometric diagonal shifts allowed on `ILU(0)` pivot breakdown.
        max_shifts: usize,
    },
    /// Trust-region Newton using Steihaug–Toint truncated CG directly on the unprojected exact
    /// Hessian, escaping negative curvature (buckling / wrinkling saddles) along the trust-region
    /// boundary while honoring contact CCD and material strain domains.
    TrustRegionSteihaug {
        /// Initial Euclidean trust-region radius (m).
        initial_radius: f64,
        /// Maximum trust-region radius (m).
        max_radius: f64,
        /// Minimum trust-region radius before refusing (m).
        min_radius: f64,
        /// Maximum CG matvecs per outer trust-region step (`0` chooses `2 * nfree.max(32)`).
        cg_iters: usize,
    },
    /// Neural Deformable Optimizer (Zhou et al. 2026): gradient-only graph neural optimizer with
    /// penetration-free DAT/ACCD truncation and configurable second-order polish.
    ///
    /// Requires loaded weights via [`Solver::set_nedo_weights`]; refuses fail-closed when absent.
    Nedo {
        /// Neural optimizer iterations per solve (`1..=512`; default `30`, matching upstream).
        iterations: usize,
        /// Post-neural safeguarding / exact-convergence polish (default: [`NedoPolish::ProjectedNewton`]).
        #[serde(default)]
        polish: NedoPolish,
        /// Contact truncation strategy (default: [`NedoTruncation::Dat`]).
        #[serde(default)]
        truncation: NedoTruncation,
        /// Whether to warm-start dynamic implicit-Euler solves from the truncated inertial predictor.
        #[serde(default = "default_true")]
        inertial_predictor: bool,
        /// Whether to retain the best-energy iterate across the neural burst and recover from
        /// catastrophic energy spikes.
        #[serde(default = "default_true")]
        monotone_guard: bool,
    },
    /// Multilevel coarse-subspace Vertex Block Descent (VBD): colored `3×3` vertex-block
    /// Gauss-Seidel sweeps interleaved with a `k`-block smoothed-aggregation dense Cholesky
    /// coarse correction (`O(N)` per cycle, zero training data, stiffness-invariant) and
    /// configurable second-order polish.
    SubspaceVbd {
        /// Multilevel V-cycles per solve (`1..=128`, default `4`).
        cycles: usize,
        /// Colored VBD sweeps before and after each coarse solve (`1..=32`, default `2`).
        #[serde(default = "default_vbd_sweeps")]
        vbd_sweeps: usize,
        /// Number of smoothed-aggregation coarse subspace blocks (`1..=32`, default `16`).
        #[serde(default = "default_coarse_blocks")]
        coarse_blocks: usize,
        /// Post-VBD completion / exact-convergence polish (default: [`NedoPolish::ProjectedNewton`]).
        #[serde(default)]
        polish: NedoPolish,
    },
}

const fn default_vbd_sweeps() -> usize {
    2
}

const fn default_coarse_blocks() -> usize {
    16
}

impl NewtonStrategy {
    /// Default parameters for [`NewtonStrategy::AdaptiveIlu`].
    #[must_use]
    pub const fn adaptive_ilu_default() -> Self {
        Self::AdaptiveIlu {
            pcg_iters: 64,
            max_shifts: 4,
        }
    }

    /// Default parameters for [`NewtonStrategy::TrustRegionSteihaug`].
    #[must_use]
    pub const fn trust_region_default() -> Self {
        Self::TrustRegionSteihaug {
            initial_radius: 0.05,
            max_radius: 0.5,
            min_radius: 1e-12,
            cg_iters: 0,
        }
    }

    /// Default parameters for [`NewtonStrategy::Nedo`] with exact `ProjectedNewton` polish.
    #[must_use]
    pub const fn nedo_default() -> Self {
        Self::Nedo {
            iterations: 30,
            polish: NedoPolish::ProjectedNewton,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        }
    }

    /// Opt-in fixed-iteration [`NewtonStrategy::Nedo`] rollout mode (no second-order polish).
    #[must_use]
    pub const fn nedo_fixed_default() -> Self {
        Self::Nedo {
            iterations: 30,
            polish: NedoPolish::FixedIterations,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        }
    }

    /// Default parameters for [`NewtonStrategy::SubspaceVbd`] with exact `ProjectedNewton` polish.
    #[must_use]
    pub const fn subspace_vbd_default() -> Self {
        Self::SubspaceVbd {
            cycles: 4,
            vbd_sweeps: 2,
            coarse_blocks: 16,
            polish: NedoPolish::ProjectedNewton,
        }
    }

    /// Opt-in fixed-budget [`NewtonStrategy::SubspaceVbd`] rollout mode (no second-order polish).
    #[must_use]
    pub const fn subspace_vbd_fixed_default() -> Self {
        Self::SubspaceVbd {
            cycles: 4,
            vbd_sweeps: 2,
            coarse_blocks: 16,
            polish: NedoPolish::FixedIterations,
        }
    }

    /// Whether this is the legacy default [`NewtonStrategy::ProjectedNewton`].
    #[must_use]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::ProjectedNewton)
    }

    /// Validate strategy parameters before meshing or solving.
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] on invalid trust-region radii, zero `AdaptiveIlu` CG cap,
    /// or out-of-range NeDO iteration count.
    pub fn validate(&self) -> Result<(), Refusal> {
        match *self {
            Self::ProjectedNewton => Ok(()),
            Self::AdaptiveIlu {
                pcg_iters,
                max_shifts,
            } => {
                if pcg_iters == 0 {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        "AdaptiveIlu pcg_iters must be positive",
                    ));
                }
                if max_shifts > 16 {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        "AdaptiveIlu max_shifts must be at most 16",
                    ));
                }
                Ok(())
            }
            Self::TrustRegionSteihaug {
                initial_radius,
                max_radius,
                min_radius,
                ..
            } => {
                if !(initial_radius.is_finite()
                    && max_radius.is_finite()
                    && min_radius.is_finite()
                    && min_radius > 0.0
                    && initial_radius >= min_radius
                    && max_radius >= initial_radius)
                {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        "trust-region radii must be finite with 0 < min_radius <= initial_radius <= max_radius",
                    ));
                }
                Ok(())
            }
            Self::Nedo { iterations, .. } => {
                if !(1..=512).contains(&iterations) {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!("NeDO iterations {iterations} must lie in 1..=512"),
                    ));
                }
                Ok(())
            }
            Self::SubspaceVbd {
                cycles,
                vbd_sweeps,
                coarse_blocks,
                ..
            } => {
                if !(1..=128).contains(&cycles) {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!("SubspaceVbd cycles {cycles} must lie in 1..=128"),
                    ));
                }
                if !(1..=32).contains(&vbd_sweeps) {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!("SubspaceVbd vbd_sweeps {vbd_sweeps} must lie in 1..=32"),
                    ));
                }
                if !(1..=MAX_COARSE_BLOCKS).contains(&coarse_blocks) {
                    return Err(Refusal::new(
                        RefusalCode::OutOfRange,
                        format!(
                            "SubspaceVbd coarse_blocks {coarse_blocks} must lie in 1..={MAX_COARSE_BLOCKS}"
                        ),
                    ));
                }
                Ok(())
            }
        }
    }
}

/// The cloth state and the solver.
#[derive(Clone, Debug)]
pub struct Solver {
    /// The model.
    pub model: ClothModel,
    /// Positions (m).
    pub x: Vec<Vec3>,
    /// Velocities (m/s).
    pub v: Vec<Vec3>,
    /// Gravity (m/s²).
    pub gravity: Vec3,
    /// Newton tolerance on the step: ‖p‖∞/h for a time step, ‖p‖∞ for a static solve (m).
    pub tol: f64,
    /// Newton iteration cap per solve (300 by default for linearly converging contact modes).
    pub max_newton: usize,
    /// Contact with a static body and/or other cloth surfaces, if enabled.
    pub contact: Option<Contact>,
    /// Friction lag rounds per step after the first solve (IPC; 1 is usually enough).
    pub friction_rounds: usize,
    /// Inexact Newton: the iteration cap of conjugate gradients preconditioned by the last
    /// positive-definite factorization, tried before factorizing anew (0: factorize every iteration).
    /// A singular projected factorization can additionally use the bounded, unpreconditioned fallback.
    pub pcg_iters: usize,
    /// Nonlinear globalization and linear-solve strategy (default: [`NewtonStrategy::ProjectedNewton`]).
    pub newton_strategy: NewtonStrategy,
    /// Structural time-integration scheme (default: [`TimeIntegrator::ImplicitEuler`]).
    pub integrator: TimeIntegrator,
    /// Opt-in aerodynamic drag and SE(3)-invariant Rayleigh internal damping (default: disabled).
    pub damping: DampingOptions,
    /// Nodal accelerations (m/s²) retained by [`TimeIntegrator::GeneralizedAlpha`].
    a: Vec<Vec3>,
    /// Whether `a` has been initialized consistently with `M a₀ = M g − ∇Ψ(x₀)`.
    accel_initialized: bool,
    free: Vec<Option<usize>>,
    nfree: usize,
    // Trials read these large caches and replace them wholesale on refactorization.
    // Sharing them leaves the accepted factor intact when a trial is discarded.
    symbolic: Option<Arc<SymbolicLdlt>>,
    /// The Hessian pattern used by the current symbolic analysis.
    pattern: Option<Arc<CsrPattern>>,
    /// Whether `pattern` / `symbolic` / `fill_slots` omits non-woven 2-ring knit patch blocks.
    pattern_skip_knit_wings: bool,
    /// Per-patch bitmask of off-diagonal pairs split out of `M` when `pattern_skip_knit_wings` is
    /// active (`KNIT_WING_ONLY_MASK` on interior patches, plus any non-1ring/non-hinge boundary
    /// wing pairs so `M` is strictly a subgraph of the woven 1-ring + 4-node hinge graph).
    knit_split_masks: Option<std::sync::Arc<Vec<u16>>>,
    /// Without self-contact: where each element entry lands in `pattern` (shared by the trial
    /// copies a step makes; checked against the pattern before each use).
    fill_slots: Option<std::sync::Arc<FillSlots>>,
    /// With self-contact, fixed slots apply only until the current contact couplings are inserted.
    /// Trial solvers share this read-only plan even when the contact pattern changes.
    element_slots: Option<std::sync::Arc<FillSlots>>,
    cached_panel_count: usize,
    /// The last positive-definite factorization, the preconditioner for [`Solver::pcg_iters`].
    precond: Option<Arc<LdltFactor>>,
    // Per-triangle, accepted physical memory; trial evaluations never mutate it.
    relaxation: Option<relaxation::Field>,
    // Per-source-panel permanent curvature. Accepted together with all other material memory.
    plasticity: Option<plasticity::Field>,
    // Permanent raw Green strain; replaces selected membrane energies and derivatives.
    membrane_plasticity: Option<membrane_plasticity::Field>,
    // Additive parallel Prandtl–Ishlinskii knit yarn-slip hysteresis (`FTX-K09`).
    knit_hysteresis: Option<knit_hysteresis::Field>,
    pub(crate) liquid_mass: Option<crate::liquid_mass::Binding>,
    /// Loaded NeDO weights (shared via `Arc` so transactional `Solver::clone()` is cheap).
    nedo_weights: Option<Arc<NedoWeights>>,
    /// Recurrent NeDO state (cached `Arc<MeshGraph>`, history, scratch), cloned transactionally.
    nedo_runtime: Option<NedoRuntime>,
    /// Coordinate-frame adapter for NeDO inference (default: z-up <-> y-up canonical SO(3)).
    nedo_axis_frame: AxisFrame,
    /// Optional per-garment vertex ranges for multi-layer outfit independent `log_scale`.
    nedo_component_ranges: Option<Vec<Range<usize>>>,
    /// Opt-in Jacobi `3×3` diagonal-Hessian whitening (`D^{-1/2} g -> NeDO -> D^{-1/2} dx`).
    nedo_diagonal_whitening: bool,
    /// Cached deterministic coloring + smoothed-aggregation coarse subspace for `SubspaceVbd`.
    vbd_structure: Option<(usize, Arc<VbdStructure>)>,
    /// Wall-clock breakdown of the latest `minimize_projected_newton` solve (benchmark telemetry).
    last_timing: TelemetryTiming,
}

impl Solver {
    /// Wall-clock breakdown of the most recent [`NewtonStrategy::ProjectedNewton`] solve
    /// (`assemble_ms`, `factor_ms`, `hv_ms`, `precond_solve_ms`, `line_search_ms`, `last_l_nnz`).
    /// Always zero on `wasm32`; never affects solver decisions or deterministic digests.
    #[must_use]
    pub const fn last_step_timing(&self) -> StepTiming {
        self.last_timing.0
    }
}

/// The relative residual an inexact dynamic Newton direction is solved to.
const PCG_TOL: f64 = 1e-4;

/// What to try when a time step stalls. The command line's names, since it has no Newton budget to raise.
const STALLED_STEP_REPAIR: &str =
    "let the step be split further (`--time-subdivision`) or make it shorter (`--time-step-s`)";

/// What potential and time-integration stencil `minimize` is solving.
#[derive(Clone, Copy)]
enum StepContext<'a> {
    Static,
    ImplicitEuler {
        xt: &'a [Vec3],
        h: f64,
        damping: Option<&'a DampingStep<'a>>,
    },
    GeneralizedAlpha {
        x0: &'a [Vec3],
        xt: &'a [Vec3],
        h: f64,
        params: GeneralizedAlphaParams,
        damping: Option<&'a DampingStep<'a>>,
    },
}

impl<'a> StepContext<'a> {
    fn from_inertia(inertia: Option<(&'a [Vec3], f64)>) -> Self {
        match inertia {
            None => Self::Static,
            Some((xt, h)) => Self::ImplicitEuler {
                xt,
                h,
                damping: None,
            },
        }
    }

    fn is_dynamic(self) -> bool {
        !matches!(self, Self::Static)
    }

    fn time_step(self) -> Option<f64> {
        match self {
            Self::Static => None,
            Self::ImplicitEuler { h, .. } | Self::GeneralizedAlpha { h, .. } => Some(h),
        }
    }

    fn damping(self) -> Option<&'a DampingStep<'a>> {
        match self {
            Self::Static => None,
            Self::ImplicitEuler { damping, .. } | Self::GeneralizedAlpha { damping, .. } => damping,
        }
    }

    fn scale(self) -> f64 {
        self.time_step().unwrap_or(1.0)
    }
}

/// Where an assembly's entries go: straight into the fixed pattern once it is known, else a triplet
/// buffer (the first assembly). Both give the same matrix bit for bit ([`CsrFill`]).
enum Sink {
    Fill(CsrFill),
    Coo(Coo),
}

impl Sink {
    fn push(&mut self, row: usize, col: usize, val: f64) {
        match self {
            Sink::Fill(f) => f.add(row, col, val),
            Sink::Coo(c) => c.push(row, col, val),
        }
    }

    /// [`Sink::push`] of an entry whose position in a filled pattern is already known.
    fn push_at(&mut self, slot: usize, row: usize, col: usize, val: f64) {
        match self {
            Sink::Fill(f) => f.add_at(slot, val),
            Sink::Coo(c) => c.push(row, col, val),
        }
    }
}

/// Where each element's Hessian entries land in the analysed pattern's value array, in the order
/// `assemble_ctx` scatters them (row-major over each element's free DOFs), and each free DOF's
/// diagonal slot. With it an assembly adds every element entry in place instead of
/// searching its row: the same additions into the same entries in the same order, so the matrix is
/// unchanged bit for bit. It is a function of the pattern, the free-DOF map and the element vertex
/// lists, and is used only while all three still match the ones it was built from.
#[derive(Debug)]
struct FillSlots {
    pattern: Arc<CsrPattern>,
    free: Vec<Option<usize>>,
    counts: [usize; 4],
    layout: Vec<usize>,
    skip_knit_wings: bool,
    /// Each element's first entry in `slots`, in the order membranes, hinges, panel patches,
    /// elastics, then one past the end.
    starts: Vec<usize>,
    slots: Vec<usize>,
    diagonal: Vec<usize>,
    /// With the `parallel` feature: the membrane and hinge entries regrouped by slot, see
    /// [`GatherPlan`].
    #[cfg(feature = "parallel")]
    gather: GatherPlan,
}

/// Every membrane and hinge Hessian entry listed by the slot it lands in: for slot `s`,
/// `sources[first[s]..first[s + 1]]` are `(element, local entry)` pairs (elements counted over the
/// membranes, then the hinges; `local` indexes that element's row-major Hessian) in the order
/// `assemble_ctx` scatters them. Summing a slot's sources in that order from −0.0 makes the same
/// additions as the scatter, so the slots can be filled independently (in parallel) to the same bits.
/// Membranes and hinges are scattered before anything else, so the later families continue each
/// slot's sum exactly where the scatter would.
#[cfg(feature = "parallel")]
#[derive(Debug)]
struct GatherPlan {
    first: Vec<u32>,
    sources: Vec<(u32, u16)>,
}

impl FillSlots {
    // Equal counts and matrix structure do not imply equal scatter order. The element
    // arrays are public, and split knit hinges may start or stop contributing slots.
    fn layout<'a>(
        model: &'a ClothModel,
        split: bool,
        masks: &'a [u16],
    ) -> impl Iterator<Item = usize> + 'a {
        model
            .membranes
            .iter()
            .flat_map(|e| e.v)
            .chain(model.hinges.iter().enumerate().flat_map(move |(i, h)| {
                let skip = split && model.hinge_rigidity(i) == 0.0;
                h.v.into_iter().chain([usize::from(skip)])
            }))
            .chain(model.panel_bending_patches().iter().flat_map(|p| p.v))
            .chain(model.elastics.iter().flat_map(|e| e.v))
            .chain(masks.iter().copied().map(usize::from))
    }

    /// The slots of every element of `solver` in `pattern`, or `None` when an entry is missing from it.
    fn build(
        solver: &Solver,
        pattern: &Csr,
        skip_knit_wings: bool,
        split_masks: &[u16],
    ) -> Option<FillSlots> {
        let free = &solver.free;
        let mut starts = Vec::new();
        let mut slots = Vec::new();
        // Each slot entry's place in its element's row-major local Hessian (for the gather plan).
        #[cfg(feature = "parallel")]
        let mut locals: Vec<u16> = Vec::new();
        let mut element = |vs: &[usize], split_mask: u16| -> Option<()> {
            starts.push(slots.len());
            let n = 3 * vs.len();
            for a in 0..n {
                let va = a / 3;
                let Some(fa) = free[3 * vs[va] + a % 3] else {
                    continue;
                };
                for b in 0..n {
                    let vb = b / 3;
                    if split_mask != 0 && knit_pair_is_split(split_mask, va, vb) {
                        continue;
                    }
                    if let Some(fb) = free[3 * vs[vb] + b % 3] {
                        slots.push(pattern.position(fa, fb)?);
                        #[cfg(feature = "parallel")]
                        locals.push(u16::try_from(a * n + b).ok()?);
                    }
                }
            }
            Some(())
        };
        let m = &solver.model;
        for e in &m.membranes {
            element(&e.v, 0)?;
        }
        for (i, h) in m.hinges.iter().enumerate() {
            if skip_knit_wings && m.hinge_rigidity(i) == 0.0 {
                element(&[], 0)?;
            } else {
                element(&h.v, 0)?;
            }
        }
        for (i, p) in m.panel_bending_patches().iter().enumerate() {
            let mask = if skip_knit_wings {
                split_masks.get(i).copied().unwrap_or(0)
            } else {
                0
            };
            element(&p.v, mask)?;
        }
        for e in &m.elastics {
            element(&e.v, 0)?;
        }
        starts.push(slots.len());
        let diagonal = (0..solver.nfree)
            .map(|f| pattern.position(f, f))
            .collect::<Option<Vec<_>>>()?;
        // A stable counting sort of the membrane and hinge entries by slot keeps each slot's sources
        // in scatter order.
        #[cfg(feature = "parallel")]
        let gather = {
            let elements = m.membranes.len() + m.hinges.len();
            let end = starts[elements];
            u32::try_from(end).ok()?;
            let mut first = vec![0u32; pattern.nnz() + 1];
            for &s in &slots[..end] {
                first[s + 1] += 1;
            }
            for s in 0..pattern.nnz() {
                first[s + 1] += first[s];
            }
            let mut next = first[..pattern.nnz()].to_vec();
            let mut sources = vec![(0u32, 0u16); end];
            for e in 0..elements {
                for k in starts[e]..starts[e + 1] {
                    let s = slots[k];
                    sources[next[s] as usize] = (e as u32, locals[k]);
                    next[s] += 1;
                }
            }
            GatherPlan { first, sources }
        };
        Some(FillSlots {
            pattern: Arc::clone(pattern.pattern()),
            free: free.clone(),
            counts: solver.element_counts(),
            layout: Self::layout(m, skip_knit_wings, split_masks).collect(),
            skip_knit_wings,
            starts,
            slots,
            diagonal,
            #[cfg(feature = "parallel")]
            gather,
        })
    }

    fn fits(&self, solver: &Solver, skip_knit_wings: bool, masks: &[u16]) -> bool {
        self.counts == solver.element_counts()
            && self.skip_knit_wings == skip_knit_wings
            && self.free == solver.free
            && Self::layout(&solver.model, skip_knit_wings, masks).eq(self.layout.iter().copied())
    }

    /// The slots of element `index` (counted across membranes, hinges, panel patches, elastics).
    fn element(&self, index: usize) -> &[usize] {
        &self.slots[self.starts[index]..self.starts[index + 1]]
    }
}

impl Sink {
    fn finish(self) -> Csr {
        match self {
            Sink::Fill(f) => f.finish(),
            Sink::Coo(c) => c.assemble(),
        }
    }
}

impl Solver {
    pub(crate) fn liquid_history_kinds(&self) -> [bool; 4] {
        [
            self.relaxation.is_some(),
            self.plasticity.is_some(),
            self.membrane_plasticity.is_some(),
            self.knit_hysteresis.is_some(),
        ]
    }

    pub(crate) fn invalidate_mass_preconditioner(&mut self) {
        self.precond = None;
    }

    /// A solver at positions `x` (at rest velocity) with per-DOF constraints `fixed[i][k]` (a fixed
    /// component keeps its current value).
    ///
    /// # Panics
    /// If `x` or `fixed` does not have one entry per vertex.
    #[must_use]
    pub fn new(model: ClothModel, x: Vec<Vec3>, fixed: &[[bool; 3]], gravity: Vec3) -> Self {
        let n = model.rest.len();
        assert!(
            x.len() == n && fixed.len() == n,
            "one position and one constraint per vertex"
        );
        let mut free = vec![None; 3 * n];
        let mut nfree = 0;
        for i in 0..n {
            for k in 0..3 {
                if !fixed[i][k] {
                    free[3 * i + k] = Some(nfree);
                    nfree += 1;
                }
            }
        }
        let cached_panel_count = model.panel_bending_patches().len();
        Self {
            v: vec![Vec3::ZERO; n],
            a: vec![Vec3::ZERO; n],
            accel_initialized: false,
            model,
            x,
            gravity,
            tol: 1e-6,
            max_newton: 300,
            contact: None,
            friction_rounds: 1,
            pcg_iters: 0,
            newton_strategy: NewtonStrategy::ProjectedNewton,
            integrator: TimeIntegrator::ImplicitEuler,
            damping: DampingOptions::default(),
            free,
            nfree,
            symbolic: None,
            pattern: None,
            pattern_skip_knit_wings: false,
            knit_split_masks: None,
            fill_slots: None,
            element_slots: None,
            cached_panel_count,
            precond: None,
            relaxation: None,
            plasticity: None,
            membrane_plasticity: None,
            knit_hysteresis: None,
            liquid_mass: None,
            nedo_weights: None,
            nedo_runtime: None,
            nedo_axis_frame: AxisFrame::YUpCanonical,
            nedo_component_ranges: None,
            nedo_diagonal_whitening: false,
            vbd_structure: None,
            last_timing: TelemetryTiming::default(),
        }
    }

    /// Installs validated NeDO weights on this solver (required for [`NewtonStrategy::Nedo`]).
    ///
    /// Resets any prior NeDO recurrent history if the weight payload digest changed.
    pub fn set_nedo_weights(&mut self, weights: Arc<NedoWeights>) {
        let changed = self
            .nedo_weights
            .as_ref()
            .is_none_or(|cur| cur.payload_sha256() != weights.payload_sha256());
        self.nedo_weights = Some(weights);
        if changed {
            self.nedo_runtime = None;
        }
    }

    /// Removes loaded NeDO weights and clears recurrent NeDO state.
    pub fn clear_nedo_weights(&mut self) {
        self.nedo_weights = None;
        self.nedo_runtime = None;
    }

    /// Returns currently installed NeDO weights, if any.
    #[must_use]
    pub fn nedo_weights(&self) -> Option<&Arc<NedoWeights>> {
        self.nedo_weights.as_ref()
    }

    /// Resets NeDO's recurrent gradient/update history and `log_scale` back to `initial_scale`.
    pub fn reset_nedo_history(&mut self) {
        self.nedo_runtime = None;
    }

    /// Enables or disables Jacobi `3×3` diagonal-Hessian whitening (`D^{-1/2} g -> NeDO -> D^{-1/2} dx`)
    /// during [`NewtonStrategy::Nedo`] solves. Changing the mode resets recurrent NeDO history.
    pub fn set_nedo_diagonal_whitening(&mut self, enabled: bool) {
        if self.nedo_diagonal_whitening != enabled {
            self.nedo_diagonal_whitening = enabled;
            self.nedo_runtime = None;
        }
    }

    /// Whether Jacobi `3×3` diagonal-Hessian whitening is active for [`NewtonStrategy::Nedo`].
    #[must_use]
    pub const fn nedo_diagonal_whitening(&self) -> bool {
        self.nedo_diagonal_whitening
    }

    /// Sets the coordinate-frame adapter used by [`NewtonStrategy::Nedo`] (default:
    /// [`AxisFrame::YUpCanonical`]). Changing the frame resets NeDO history.
    pub fn set_nedo_axis_frame(&mut self, frame: AxisFrame) {
        if self.nedo_axis_frame != frame {
            self.nedo_axis_frame = frame;
            self.nedo_runtime = None;
        }
    }

    /// Configures per-garment contiguous vertex ranges for multi-layer outfit NeDO solves
    /// (independent `log_scale` and gradient RMS per garment with shared weights & joint DAT).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] if `ranges` does not partition `0..self.x.len()`.
    pub fn set_nedo_component_ranges(
        &mut self,
        ranges: Option<Vec<Range<usize>>>,
    ) -> Result<(), Refusal> {
        if let Some(ref rs) = ranges {
            validate_component_ranges(self.x.len(), rs)?;
        }
        self.nedo_component_ranges = ranges;
        self.nedo_runtime = None;
        Ok(())
    }

    /// Adds contact with a static body. The cloth must start clear of it (IPC needs an
    /// intersection-free start). Replacing a collider retains source-bound sheet assignments and
    /// original self-contact crease offsets. A static replacement resets friction history,
    /// acceleration and optimizer state. Changed cloth topology requires rebinding.
    ///
    /// # Errors
    /// [`RefusalCode::IntersectingStart`] when some cloth–body gap is not positive, an edge of either
    /// mesh passes through the other, a piece lies inside a closed body, or self-clearance fails;
    /// a refusal for invalid geometry or stale contact topology.
    pub fn with_contact(mut self, body: Body, params: ContactParams) -> Result<Self, Refusal> {
        params.validate()?;
        if self.x.len() != self.model.rest.len() {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "cloth position count does not match the rest mesh",
            ));
        }
        let tris: Vec<[usize; 3]> = self.model.membranes.iter().map(|e| e.v).collect();
        ftx_core::intersection::validate_mesh(&self.x, &tris)?;
        let lengths: std::collections::BTreeMap<(usize, usize), f64> = self
            .model
            .membranes
            .iter()
            .flat_map(|e| {
                let l = e.rest_edge_lengths();
                (0..3).map(move |k| {
                    let (a, b) = (e.v[k], e.v[(k + 1) % 3]);
                    ((a.min(b), a.max(b)), l[k])
                })
            })
            .collect();
        let mut contact = Contact::new(body, params, tris, |a, b| {
            lengths.get(&(a.min(b), a.max(b))).copied().unwrap_or(1e-3)
        })
        .retain_surface_materials(self.contact.as_ref(), &self.x)?;
        if let Some((g, pair, at)) = contact.closest_pair(&self.x, params.dhat)
            && (g.is_nan() || g <= 0.0)
        {
            return Err(Refusal::new(
                RefusalCode::IntersectingStart,
                format!(
                    "the cloth starts {:.3} mm inside the body's offset surface ({pair:?} near \
                     ({:.1}, {:.1}, {:.1}) mm)",
                    -g * 1e3,
                    at.x * 1e3,
                    at.y * 1e3,
                    at.z * 1e3
                ),
            )
            .repair("place the pieces further out (a larger push-out or clearance)")
            .repair("reduce the cloth thickness offset"));
        }
        if let Some(i) = contact.first_intersection(&self.x) {
            let at = match i {
                Intersection::ClothEdge { ce, .. } => {
                    let [a, b] = contact.cloth.edges[ce];
                    (self.x[a] + self.x[b]) * 0.5
                }
                Intersection::BodyEdge { ct, .. } => {
                    let t = contact.cloth.triangles[ct];
                    (self.x[t[0]] + self.x[t[1]] + self.x[t[2]]) / 3.0
                }
                Intersection::Inside { cv } => self.x[cv],
            };
            return Err(Refusal::new(
                RefusalCode::IntersectingStart,
                format!(
                    "the cloth crosses the body at the start: {i:?} near ({:.1}, {:.1}, {:.1}) mm",
                    at.x * 1e3,
                    at.y * 1e3,
                    at.z * 1e3
                ),
            )
            .repair("place the pieces outside the body (a larger push-out or clearance)"));
        }
        if let Some(previous) = self.contact.take() {
            contact.retain_self_contact(previous, &self.x)?;
        }
        self.contact = Some(contact);
        self.reset_after_contact_change();
        Ok(self)
    }

    /// Enables cloth–cloth contact, with or without a body collider. `params.thickness` is the sum
    /// of the two cloth half-thicknesses; body and self-contact friction remain independent. All
    /// non-incident point–triangle and edge–edge pairs participate, including across separate pieces.
    /// Enabling a new contact law resets tracked acceleration and optimizer state.
    ///
    /// # Errors
    /// Invalid parameters, non-finite geometry, or [`RefusalCode::IntersectingStart`] when the
    /// initial cloth layers intersect or touch their thickness offsets.
    pub fn with_self_contact(mut self, params: ContactParams) -> Result<Self, Refusal> {
        params.validate()?;
        if self.contact.is_none() {
            self = self.with_contact(Body::empty(), params)?;
        }
        self.enable_self_contact_observed(params, &mut None)?;
        Ok(self)
    }

    // When scene admission fails, keep the rejected positions for diagnostic rendering.
    pub(crate) fn enable_self_contact_observed(
        &mut self,
        params: ContactParams,
        crossing: &mut Option<[usize; 2]>,
    ) -> Result<(), Refusal> {
        let contact = self.contact.take().ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "missing cloth contact topology",
            )
        })?;
        self.contact = Some(contact.with_self_contact_observed(&self.x, params, crossing)?);
        self.reset_after_contact_change();
        Ok(())
    }

    // A discontinuous force change invalidates the old initial acceleration, even on an
    // unchanged mesh. Continuous body motion refits the collider and keeps its history.
    fn reset_after_contact_change(&mut self) {
        self.symbolic = None;
        self.pattern = None;
        self.forget_reused_factor();
        self.reset_acceleration();
        self.fill_slots = None;
        if !self.dynamic_contact() {
            self.element_slots = None;
        } else if !self
            .element_slots
            .as_ref()
            .is_some_and(|s| s.fits(self, false, &[]))
        {
            self.element_slots =
                FillSlots::build(self, &self.element_blocks_pattern(), false, &[]).map(Arc::new);
        }
    }

    fn dynamic_contact(&self) -> bool {
        self.contact
            .as_ref()
            .is_some_and(|c| c.self_contact_params().is_some())
    }

    fn element_counts(&self) -> [usize; 4] {
        let m = &self.model;
        [
            m.membranes.len(),
            m.hinges.len(),
            m.elastics.len(),
            m.panel_bending_patches().len(),
        ]
    }

    // The ordering graph includes pinned vertices. Leave duplicates until
    // the caller has added the elastic or current contact couplings.
    fn element_neighbors(&self, split: bool, masks: &[u16]) -> Vec<Vec<usize>> {
        let mut graph = vec![Vec::new(); self.model.rest.len()];
        let mut link = |vs: &[usize]| {
            for &v in vs {
                graph[v].extend_from_slice(vs);
            }
        };
        self.model.membranes.iter().for_each(|e| link(&e.v));
        for (i, h) in self.model.hinges.iter().enumerate() {
            if !split || self.model.hinge_rigidity(i) != 0.0 {
                link(&h.v);
            }
        }
        for (i, p) in self.model.panel_bending_patches().iter().enumerate() {
            let mask = if split {
                masks.get(i).copied().unwrap_or(0)
            } else {
                0
            };
            for (ia, &va) in p.v.iter().enumerate() {
                for (ib, &vb) in p.v.iter().enumerate() {
                    if mask == 0 || !knit_pair_is_split(mask, ia, ib) {
                        graph[va].push(vb);
                    }
                }
            }
        }
        graph
    }

    /// Expand each distinct vertex pair once, in free-coordinate order.
    /// An isolated vertex has only its mass diagonal, no cross-axis entries.
    fn element_blocks_pattern(&self) -> Csr {
        let mut graph = self.element_neighbors(false, &[]);
        for e in &self.model.elastics {
            for &v in &e.v {
                graph[v].extend_from_slice(&e.v);
            }
        }
        let mut rows = Vec::with_capacity(self.nfree + 1);
        let mut cols = Vec::new();
        rows.push(0);
        for (v, neighbors) in graph.iter_mut().enumerate() {
            neighbors.sort_unstable();
            neighbors.dedup();
            for &row in self.free[3 * v..3 * v + 3].iter().flatten() {
                if neighbors.is_empty() {
                    cols.push(row);
                } else {
                    for &w in neighbors.iter() {
                        cols.extend(self.free[3 * w..3 * w + 3].iter().flatten());
                    }
                }
                rows.push(cols.len());
            }
        }
        let values = vec![0.; cols.len()];
        Csr::from_parts(self.nfree, self.nfree, rows, cols, values)
    }

    fn audit_self_contact(&self) -> Result<(), Refusal> {
        match &self.contact {
            Some(c) => c.audit_self_contact(&self.x),
            None => Ok(()),
        }
    }

    /// Free degrees of freedom.
    #[must_use]
    pub fn free_dofs(&self) -> usize {
        self.nfree
    }

    /// Current nodal accelerations (m/s²) tracked by [`TimeIntegrator::GeneralizedAlpha`].
    #[must_use]
    pub fn acceleration(&self) -> &[Vec3] {
        &self.a
    }

    /// The tracked accelerations once a step or [`Solver::set_acceleration`] has initialized them;
    /// `None` while the next Generalized-alpha step would still compute consistent ones itself.
    #[must_use]
    pub fn initialized_acceleration(&self) -> Option<&[Vec3]> {
        self.accel_initialized.then_some(self.a.as_slice())
    }

    /// Drops transient step-to-step solver caches (the reused CG preconditioner factor and any
    /// recurrent NeDO optimizer history) so that this solver and a solver rebuilt and given the
    /// same state continue bit-identically.
    pub(crate) fn forget_reused_factor(&mut self) {
        self.precond = None;
        self.nedo_runtime = None;
    }

    /// Explicitly set nodal accelerations (m/s²) and mark them initialized (bypassing automatic
    /// consistent-acceleration initialization on the next [`TimeIntegrator::GeneralizedAlpha`] step).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] on length mismatch; [`RefusalCode::NonFinite`] if any
    /// entry is non-finite.
    pub fn set_acceleration(&mut self, a: Vec<Vec3>) -> Result<(), Refusal> {
        if a.len() != self.x.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "acceleration length {} must match vertex count {}",
                    a.len(),
                    self.x.len()
                ),
            ));
        }
        if a.iter().any(|v| !v.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "nodal accelerations must be finite",
            ));
        }
        self.a = a;
        self.accel_initialized = true;
        Ok(())
    }

    /// Clear tracked accelerations so the next [`TimeIntegrator::GeneralizedAlpha`] step
    /// recomputes a consistent initial acceleration `M a₀ = M g − ∇Ψ(x₀)`. Call after changing
    /// gravity, external loads, or positions discontinuously between phases.
    pub fn reset_acceleration(&mut self) {
        self.a.fill(Vec3::ZERO);
        self.accel_initialized = false;
    }

    /// Exact static nodal residual `R_i(x) = ∂Ψ/∂x_i − m_i g` (N) on every vertex (free and
    /// fixed). At a converged static equilibrium `R_i ≈ 0` on free DOFs, and `R_i` on fixed DOFs
    /// is the exact external support reaction force required to hold those Dirichlet constraints.
    #[must_use]
    pub fn nodal_reactions(&self) -> Vec<Vec3> {
        let mut r = vec![Vec3::ZERO; self.x.len()];
        let add_local = |r: &mut [Vec3], dofs: &[usize], grad: &[f64]| {
            for (k, &v) in dofs.iter().enumerate() {
                r[v].x += grad[3 * k];
                r[v].y += grad[3 * k + 1];
                r[v].z += grad[3 * k + 2];
            }
        };
        for (i, e) in self.model.membranes.iter().enumerate() {
            let mut l = self
                .membrane_plasticity
                .as_ref()
                .and_then(|field| field.local(i, &self.x, false))
                .unwrap_or_else(|| self.model.membrane_elastic_local(i, &self.x));
            if let Some(extra) = self
                .relaxation
                .as_ref()
                .and_then(|field| field.local(i, &self.x, None))
            {
                for (a, b) in l.grad.iter_mut().zip(extra.grad) {
                    *a += b;
                }
            }
            if let Some(extra) = self
                .knit_hysteresis
                .as_ref()
                .and_then(|field| field.local(i, &self.x))
            {
                for (a, b) in l.grad.iter_mut().zip(extra.grad) {
                    *a += b;
                }
            }
            add_local(&mut r, &e.v, &l.grad);
        }
        for (i, h) in self.model.hinges.iter().enumerate() {
            let l = self.model.hinge_local(i, &self.x);
            add_local(&mut r, &h.v, &l.grad);
        }
        for (i, p) in self.model.panel_bending_patches().iter().enumerate() {
            let l = self
                .plasticity
                .as_ref()
                .and_then(|field| field.local(i, &self.x, false))
                .unwrap_or_else(|| self.model.panel_patch_local(i, &self.x));
            add_local(&mut r, &p.v, &l.grad);
        }
        for e in &self.model.elastics {
            let l = e.local(&self.x);
            add_local(&mut r, &e.v, &l.grad);
        }
        for (i, &m) in self.model.mass.iter().enumerate() {
            r[i] -= self.gravity * m;
        }
        if let Some(c) = &self.contact {
            for block in c.terms(&self.x, true, false).blocks {
                for (ia, &(va, ka)) in block.dofs.iter().enumerate() {
                    match ka {
                        0 => r[va].x += block.grad[ia],
                        1 => r[va].y += block.grad[ia],
                        _ => r[va].z += block.grad[ia],
                    }
                }
            }
        }
        r
    }

    /// Matrix-vector product `H_{FD} c_D = (∂R_D / ∂x_F)ᵀ c_D` mapping Dirichlet (fixed) DOF
    /// weights `c_fixed` into free-DOF adjoint RHS entries at `self.x`.
    pub(crate) fn fixed_to_free_hessian_mul(&self, c_fixed: &[Vec3]) -> Vec<f64> {
        let mut out = vec![0.0; self.nfree];
        let mut accum = |dofs: &[usize], hess: &[f64]| {
            let n = 3 * dofs.len();
            for a in 0..n {
                let Some(fa) = self.free[3 * dofs[a / 3] + a % 3] else {
                    continue;
                };
                for b in 0..n {
                    let vb = dofs[b / 3];
                    let kb = b % 3;
                    if self.free[3 * vb + kb].is_none() {
                        let w = c_fixed[vb][kb];
                        if w != 0.0 {
                            out[fa] += hess[a * n + b] * w;
                        }
                    }
                }
            }
        };
        for (i, e) in self.model.membranes.iter().enumerate() {
            let l = self.model.membrane_elastic_local(i, &self.x);
            accum(&e.v, &l.hess);
        }
        for (i, h) in self.model.hinges.iter().enumerate() {
            let l = self.model.hinge_local(i, &self.x);
            accum(&h.v, &l.hess);
        }
        for e in &self.model.elastics {
            let l = e.local(&self.x);
            accum(&e.v, &l.hess);
        }
        if let Some(c) = &self.contact {
            for block in c.terms(&self.x, true, false).blocks {
                let m = block.dofs.len();
                for (ia, &(va, ka)) in block.dofs.iter().enumerate() {
                    let Some(fa) = self.free[3 * va + ka] else {
                        continue;
                    };
                    for (ib, &(vb, kb)) in block.dofs.iter().enumerate() {
                        if self.free[3 * vb + kb].is_none() {
                            let w = c_fixed[vb][kb];
                            if w != 0.0 {
                                out[fa] += block.hess[ia * m + ib] * w;
                            }
                        }
                    }
                }
            }
        }
        out
    }

    pub(crate) fn is_fixed_dof(&self, vertex: usize, axis: usize) -> bool {
        self.free[3 * vertex + axis].is_none()
    }

    pub(crate) fn check_integrator_history(&self) -> Result<(), Refusal> {
        self.damping.validate()?;
        if self.integrator != TimeIntegrator::ImplicitEuler
            && (self.relaxation.is_some()
                || self.plasticity.is_some()
                || self.membrane_plasticity.is_some()
                || self.knit_hysteresis.is_some())
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "Generalized-alpha integration is not admitted for backward-Euler material-history fields; use TimeIntegrator::ImplicitEuler",
            ));
        }
        if self.model.compression_model == CompressionModel::Principal
            && self.membrane_plasticity.is_some()
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "CompressionModel::Principal is not admitted alongside membrane plasticity, whose return map operates on axis-aligned material-frame strains",
            ));
        }
        Ok(())
    }

    pub(crate) fn pack_free(&self, v: &[Vec3]) -> Vec<f64> {
        let mut out = vec![0.0; self.nfree];
        for (i, p) in v.iter().enumerate() {
            for k in 0..3 {
                if let Some(f) = self.free[3 * i + k] {
                    out[f] = p[k];
                }
            }
        }
        out
    }

    pub(crate) fn unpack_free(&self, free_vec: &[f64]) -> Vec<Vec3> {
        self.displacement(free_vec)
    }

    pub(crate) fn assemble_static_exact(&self) -> (Vec<f64>, Csr) {
        self.assemble_ctx(&self.x, StepContext::Static, false, false)
    }

    pub(crate) fn cached_factor_solve(&self, rhs: &[f64]) -> Option<Vec<f64>> {
        if self.pattern_skip_knit_wings {
            return None;
        }
        self.precond
            .as_ref()
            .filter(|f| f.stats().n == rhs.len())
            .map(|f| f.solve(rhs))
    }

    pub(crate) fn factor_and_solve_exact(
        &mut self,
        h: &Csr,
        rhs: &[f64],
    ) -> Result<Vec<f64>, Refusal> {
        let sym = self.symbolic(h)?;
        let factor = sym.factor(h, &LdltOptions::default()).map_err(|e| {
            Refusal::new(
                RefusalCode::NotConverged,
                format!("exact tangent factorization failed: {e}"),
            )
        })?;
        let sol = factor.solve(rhs);
        if factor.inertia().negative == 0 {
            self.precond = Some(Arc::new(factor));
        } else {
            self.precond = None;
        }
        Ok(sol)
    }

    /// At rest a prescribed flow still exerts a load if density and either drag coefficient are positive.
    pub(crate) fn check_static_air_load(&self) -> Result<(), Refusal> {
        if self.damping.air_drag.is_some_and(|drag| {
            drag.has_wind()
                && drag.rho_air_kg_m3 > 0.0
                && (drag.c_normal > 0.0 || drag.c_tangent > 0.0)
        }) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "a conservative static solve omits non-conservative aerodynamic wind loading; use explicit time steps",
            ));
        }
        Ok(())
    }

    pub(crate) fn is_memoryless_elastic_for_adjoint(&self) -> bool {
        !self.model.is_heterogeneous()
            && self.model.bending_model.is_default()
            && self.model.hinges.iter().all(|h| h.rest_angle == 0.0)
            && self.model.element_materials.is_none()
            && self.model.hinge_bending.is_none()
            && self.model.panel_bending.is_none()
            && self.relaxation.is_none()
            && self.plasticity.is_none()
            && self.membrane_plasticity.is_none()
            && self.knit_hysteresis.is_none()
            && !self.contact.as_ref().is_some_and(|c| c.has_friction())
    }

    pub(crate) fn is_homogeneous_elastic_for_adjoint(&self) -> bool {
        self.is_memoryless_elastic_for_adjoint()
            && self.model.element_responses.is_none()
            && self.model.coupled_knit_membranes.is_none()
    }

    /// Test-only helper matching the legacy static / implicit-Euler potential signature.
    #[cfg(test)]
    fn potential(&self, x: &[Vec3], inertia: Option<(&[Vec3], f64)>) -> Result<f64, Refusal> {
        self.potential_ctx(x, StepContext::from_inertia(inertia))
    }

    /// The potential for the active step context (static, implicit Euler, or Generalized-α).
    fn potential_ctx(&self, x: &[Vec3], ctx: StepContext<'_>) -> Result<f64, Refusal> {
        match ctx {
            StepContext::Static => self.potential_legacy(x, None, None),
            StepContext::ImplicitEuler { xt, h, damping } => {
                self.potential_legacy(x, Some((xt, h)), damping)
            }
            StepContext::GeneralizedAlpha {
                x0,
                xt,
                h,
                params,
                damping,
            } => {
                self.model.check_membrane_domains(x)?;
                self.model.check_panel_bending_domains(x)?;
                self.model.check_dihedral_domains(x)?;
                let x_eval: Vec<Vec3> = x
                    .iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect();
                self.model.check_membrane_domains(&x_eval)?;
                self.model.check_panel_bending_domains(&x_eval)?;
                self.model.check_dihedral_domains(&x_eval)?;
                let panels = self
                    .plasticity
                    .as_ref()
                    .map(|field| field.energy(&self.model, &x_eval, true))
                    .transpose()?;
                let membranes = self
                    .membrane_plasticity
                    .as_ref()
                    .map(|field| field.energy(&self.model, &x_eval, true))
                    .transpose()?;
                let mut e = self
                    .model
                    .elastic_energy_with_fields(&x_eval, panels, membranes);
                if let Some(field) = &self.relaxation {
                    e += field.energy(&x_eval, Some(h))?;
                }
                if let Some(field) = &self.knit_hysteresis {
                    e += field.energy(&x_eval)?;
                }
                e /= params.elastic_weight();
                // Contact barrier and lagged friction enforce end-of-step non-penetration at x_{n+1}
                // so the barrier blows up on the exact CCD boundary d(x_{n+1}) -> 0 while elastic
                // internal forces retain 2nd-order Chung-Hulbert midpoint evaluation at x_{n+1-α_f}.
                if let Some(c) = &self.contact {
                    e += c.terms(x, false, true).energy;
                }
                if let Some(d) = damping {
                    d.check_bending_rate_domains(&self.model, x)?;
                    e += d.energy(&self.model, x);
                }
                let cm = params.mass_coeff(h);
                for (i, m) in self.model.mass.iter().enumerate() {
                    e += 0.5 * cm * m * (x[i] - xt[i]).norm2();
                }
                if e.is_finite() {
                    Ok(e)
                } else {
                    Err(Refusal::new(
                        RefusalCode::NonFinite,
                        "cloth potential is not finite",
                    ))
                }
            }
        }
    }

    /// Energy scale for [`roundoff_step`]: the larger of the endpoint energies, the dynamic
    /// world-coordinate inertia quantization scale `Σ c_m m ‖x − x̃‖ max(‖x‖, ‖x̃‖)` of
    /// `½ c_m m ‖x − x̃‖²`, and the per-element membrane gradient-coordinate work
    /// `Σ_e Σ_a |∂W_e/∂x_a| |x_a|` summed across active branches before opposing element and
    /// branch forces cancel at shared vertices.
    fn energy_roundoff_scale(
        &self,
        x: &[Vec3],
        trial: &[Vec3],
        ctx: StepContext<'_>,
        energy: f64,
        trial_energy: f64,
    ) -> f64 {
        let mut scale = energy.abs().max(trial_energy.abs());
        if let Some((xt, cm)) = match ctx {
            StepContext::ImplicitEuler { xt, h, .. } => Some((xt, 1.0 / (h * h))),
            StepContext::GeneralizedAlpha { xt, h, params, .. } => Some((xt, params.mass_coeff(h))),
            StepContext::Static => None,
        } {
            let mut inertia_coord = 0.0_f64;
            for (i, &m) in self.model.mass.iter().enumerate() {
                if m > 0.0 {
                    let delta = (x[i] - xt[i]).norm().max((trial[i] - xt[i]).norm());
                    let coord = x[i].norm().max(trial[i].norm()).max(xt[i].norm());
                    inertia_coord += cm * m * delta * coord;
                }
            }
            if inertia_coord.is_finite() {
                scale = scale.max(inertia_coord);
            }
        }
        let dynamic = ctx.is_dynamic();
        let time_step = ctx.time_step();
        let elastic_inv_weight = match ctx {
            StepContext::GeneralizedAlpha { params, .. } => 1.0 / params.elastic_weight(),
            StepContext::Static | StepContext::ImplicitEuler { .. } => 1.0,
        };
        for pose in [x, trial] {
            let eval_buf = match ctx {
                StepContext::GeneralizedAlpha { x0, params, .. } => Some(
                    pose.iter()
                        .zip(x0)
                        .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                        .collect::<Vec<_>>(),
                ),
                StepContext::Static | StepContext::ImplicitEuler { .. } => None,
            };
            let x_el = eval_buf.as_deref().unwrap_or(pose);
            let mut membrane_coord = 0.0;
            for (i, element) in self.model.membranes.iter().enumerate() {
                let primary = self
                    .membrane_plasticity
                    .as_ref()
                    .and_then(|field| field.local(i, x_el, dynamic))
                    .unwrap_or_else(|| self.model.membrane_elastic_local(i, x_el));
                let relaxation = self
                    .relaxation
                    .as_ref()
                    .and_then(|field| field.local(i, x_el, time_step));
                let knit_hysteresis = self
                    .knit_hysteresis
                    .as_ref()
                    .and_then(|field| field.local(i, x_el));
                // Keep branch and element contributions separate before taking absolutes;
                // their physical force cancellation is not cancellation of evaluation error.
                for local in [Some(primary), relaxation, knit_hysteresis]
                    .into_iter()
                    .flatten()
                {
                    for (component, gradient) in local.grad.into_iter().enumerate() {
                        membrane_coord +=
                            gradient.abs() * x_el[element.v[component / 3]][component % 3].abs();
                    }
                }
            }
            membrane_coord *= elastic_inv_weight;
            if !membrane_coord.is_finite() {
                return f64::INFINITY;
            }
            scale = scale.max(membrane_coord);
        }
        scale
    }

    fn potential_legacy(
        &self,
        x: &[Vec3],
        inertia: Option<(&[Vec3], f64)>,
        damping: Option<&DampingStep<'_>>,
    ) -> Result<f64, Refusal> {
        let mut fused_hysteresis = false;
        let membranes_override = if self.membrane_plasticity.is_some() {
            self.model.check_membrane_domains(x)?;
            None
        } else if self.model.coupled_knit_membranes.is_some() {
            fused_hysteresis = self.knit_hysteresis.is_some();
            Some(self.model.checked_membrane_elastic_energy_with_hysteresis(
                x,
                self.knit_hysteresis.as_ref(),
            )?)
        } else {
            self.model.check_membrane_domains(x)?;
            None
        };
        let panels_override = if self.plasticity.is_some() {
            self.model.check_panel_bending_domains(x)?;
            None
        } else if self.model.has_knit_panel_bending() {
            Some(self.model.checked_panel_bending_energy(x)?)
        } else {
            self.model.check_panel_bending_domains(x)?;
            None
        };
        self.model.check_dihedral_domains(x)?;
        let panels = match panels_override {
            Some(v) => Some(v),
            None => self
                .plasticity
                .as_ref()
                .map(|field| field.energy(&self.model, x, inertia.is_some()))
                .transpose()?,
        };
        let membranes = match membranes_override {
            Some(v) => Some(v),
            None => self
                .membrane_plasticity
                .as_ref()
                .map(|field| field.energy(&self.model, x, inertia.is_some()))
                .transpose()?,
        };
        let mut e = self.model.elastic_energy_with_fields(x, panels, membranes);
        if let Some(field) = &self.relaxation {
            e += field.energy(x, inertia.map(|(_, h)| h))?;
        }
        if !fused_hysteresis && let Some(field) = &self.knit_hysteresis {
            e += field.energy(x)?;
        }
        match inertia {
            Some((xt, h)) => {
                for (i, m) in self.model.mass.iter().enumerate() {
                    e += 0.5 * m * (x[i] - xt[i]).norm2() / (h * h);
                }
            }
            None => {
                for (i, m) in self.model.mass.iter().enumerate() {
                    e -= m * self.gravity.dot(x[i]);
                }
            }
        }
        if let Some(c) = &self.contact {
            e += c.terms(x, false, inertia.is_some()).energy;
        }
        if let Some(d) = damping {
            d.check_bending_rate_domains(&self.model, x)?;
            e += d.energy(&self.model, x);
        }
        if e.is_finite() {
            Ok(e)
        } else {
            Err(Refusal::new(
                RefusalCode::NonFinite,
                "cloth potential is not finite",
            ))
        }
    }

    /// Test-only helper matching the legacy static / implicit-Euler assembly signature.
    #[cfg(test)]
    fn assemble(
        &self,
        x: &[Vec3],
        inertia: Option<(&[Vec3], f64)>,
        project: bool,
    ) -> (Vec<f64>, Csr) {
        self.assemble_ctx(x, StepContext::from_inertia(inertia), project, true)
    }

    /// Whether this step can split 2-ring knit panel wing couplings into a 1-ring + hinge Loewner
    /// majorant preconditioner `M` plus exact matrix-free wing residual `ΔH_wings` (`GK3`).
    fn use_knit_1ring_precond(&self, ctx: StepContext<'_>) -> bool {
        self.model.has_knit_panel_bending()
            && self.plasticity.is_none()
            && (ctx.damping().is_none() || self.damping.rayleigh_bending_s == 0.0)
    }

    fn assemble_ctx(
        &self,
        x: &[Vec3],
        ctx: StepContext<'_>,
        project_elements: bool,
        project_contact: bool,
    ) -> (Vec<f64>, Csr) {
        let (g, a, _) =
            self.assemble_ctx_with_wings(x, ctx, project_elements, project_contact, false);
        (g, a)
    }

    /// Computes deterministic per-patch wing-split bitmasks: splits the 3 wing-to-wing 2-ring
    /// pairs `(3,4), (3,5), (4,5)` (`KNIT_WING_ONLY_MASK`) on every knit patch so `M` retains the
    /// full triangle-to-wing bending stencil (`κ(M⁻¹ H_2ring) ≈ 1.3`) while eliminating wing-to-wing
    /// fill-in.
    fn compute_knit_split_masks(&self) -> Vec<u16> {
        let patches = self.model.panel_bending_patches();
        if patches.is_empty() || !self.model.has_knit_panel_bending() {
            return Vec::new();
        }
        (0..patches.len())
            .map(|i| {
                if self.model.panel_knit_bending(i).is_some() {
                    KNIT_WING_ONLY_MASK
                } else {
                    0u16
                }
            })
            .collect()
    }

    fn ensure_knit_split_masks(&mut self) -> std::sync::Arc<Vec<u16>> {
        if let Some(m) = &self.knit_split_masks
            && m.len() == self.model.panel_bending_patches().len()
        {
            return std::sync::Arc::clone(m);
        }
        let masks = std::sync::Arc::new(self.compute_knit_split_masks());
        self.knit_split_masks = Some(std::sync::Arc::clone(&masks));
        masks
    }

    /// Evaluates one membrane triangle's local energy/gradient/Hessian, fusing
    /// `CoupledKnitMembrane` + `KnitHysteresisBank` into a single `local_with_response_model`
    /// call when both act on the same effective Green strain (eliminating duplicate frame/strain/
    /// `B^T Q B` work and tightening the combined PSD check).
    fn eval_membrane_local(
        &self,
        i: usize,
        x_el: &[Vec3],
        dynamic: bool,
        time_step: Option<f64>,
    ) -> Local<9, 81> {
        if self.membrane_plasticity.is_none()
            && self.relaxation.is_none()
            && let Some(knit) = self.model.coupled_knit_membrane(i)
            && let Some(hyst) = &self.knit_hysteresis
        {
            let e = &self.model.membranes[i];
            let mut l = e.local_with_response_model(
                x_el,
                &self.model.material(i),
                self.model.compression_model,
                |strain| {
                    let ev = knit.evaluate(strain).ok()?;
                    let mut energy = ev.energy_density;
                    let mut stress = ev.stress;
                    let mut tangent = ev.tangent;
                    if let Some(hr) = hyst.response_at_effective_strain(i, strain) {
                        energy += hr.energy;
                        for r in 0..3 {
                            stress[r] += hr.stress[r];
                            for c in 0..3 {
                                tangent[r][c] += hr.tangent[r][c];
                            }
                        }
                    }
                    Some(ftx_pattern::material_response::Response {
                        energy,
                        stress,
                        tangent,
                    })
                },
            );
            l.psd &= 3.0 * knit.c1111 * knit.c2222 >= knit.c1122 * knit.c1122;
            return l;
        }
        let mut l = self
            .membrane_plasticity
            .as_ref()
            .and_then(|field| field.local(i, x_el, dynamic))
            .unwrap_or_else(|| self.model.membrane_elastic_local(i, x_el));
        if let Some(extra) = self
            .relaxation
            .as_ref()
            .and_then(|field| field.local(i, x_el, time_step))
        {
            l.energy += extra.energy;
            for (a, b) in l.grad.iter_mut().zip(extra.grad) {
                *a += b;
            }
            for (a, b) in l.hess.iter_mut().zip(extra.hess) {
                *a += b;
            }
            l.psd &= extra.psd;
        }
        if let Some(extra) = self
            .knit_hysteresis
            .as_ref()
            .and_then(|field| field.local(i, x_el))
        {
            l.energy += extra.energy;
            for (a, b) in l.grad.iter_mut().zip(extra.grad) {
                *a += b;
            }
            for (a, b) in l.hess.iter_mut().zip(extra.hess) {
                *a += b;
            }
            l.psd &= extra.psd;
        }
        l
    }

    fn assemble_ctx_with_wings(
        &self,
        x: &[Vec3],
        ctx: StepContext<'_>,
        project_elements: bool,
        project_contact: bool,
        split_knit_wings: bool,
    ) -> (Vec<f64>, Csr, KnitWingSplits) {
        self.assemble_ctx_with_wings_and_contact(
            x,
            ctx,
            project_elements,
            project_contact,
            split_knit_wings,
            None,
        )
    }

    fn assemble_ctx_with_wings_and_contact(
        &self,
        x: &[Vec3],
        ctx: StepContext<'_>,
        project_elements: bool,
        project_contact: bool,
        split_knit_wings: bool,
        cached_contact: Option<&mut Option<Vec<crate::contact::Block>>>,
    ) -> (Vec<f64>, Csr, KnitWingSplits) {
        let owned_masks;
        let split_masks: &[u16] = if split_knit_wings {
            if let Some(m) = &self.knit_split_masks
                && m.len() == self.model.panel_bending_patches().len()
            {
                m.as_slice()
            } else {
                owned_masks = self.compute_knit_split_masks();
                owned_masks.as_slice()
            }
        } else {
            &[]
        };
        let x_eval_buf = match ctx {
            StepContext::GeneralizedAlpha { x0, params, .. } => Some(
                x.iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        let x_el = x_eval_buf.as_deref().unwrap_or(x);
        let dynamic = ctx.is_dynamic();
        let hess_scale = match ctx {
            StepContext::GeneralizedAlpha { params, .. } => params.elastic_weight(),
            _ => 1.0,
        };
        let mut g = vec![0.0; self.nfree];
        // Contact blocks are evaluated at endpoint `x` and scattered last.
        // When `cached_contact` is provided (always with `project_contact == true` on Newton
        // exact -> projected fallback for the same `x`), reuse the projected blocks directly to
        // avoid a duplicate body-contact BVH traversal.
        let mut owned_blocks: Option<Vec<crate::contact::Block>>;
        let blocks: Option<&mut [crate::contact::Block]> = if let Some(slot) = cached_contact {
            if slot.is_none()
                && let Some(c) = &self.contact
            {
                let mut computed = c.terms(x, true, dynamic).blocks;
                if project_contact {
                    for block in &mut computed {
                        if !block.psd {
                            let m = block.dofs.len();
                            project_psd(&mut block.hess, m);
                            block.psd = true;
                        }
                    }
                }
                *slot = Some(computed);
            }
            slot.as_deref_mut()
        } else {
            owned_blocks = self
                .contact
                .as_ref()
                .map(|c| c.terms(x, true, dynamic).blocks);
            owned_blocks.as_deref_mut()
        };
        // Assemble into the exact pattern that owns the slots. When public element
        // connectivity changes, even a matrix with the same shape needs a fresh scatter.
        let self_contact = self.dynamic_contact();
        let plan = if self_contact {
            self.element_slots.as_deref()
        } else {
            self.fill_slots
                .as_deref()
                .filter(|s| self.pattern.as_ref() == Some(&s.pattern))
        }
        .filter(|s| s.fits(self, split_knit_wings, split_masks));
        let mut sink = match plan {
            Some(s) => Sink::Fill(CsrFill::from_pattern(&s.pattern)),
            None => Sink::Coo(Coo::new(self.nfree, self.nfree)),
        };
        let (n_membranes, n_hinges, n_patches) = (
            self.model.membranes.len(),
            self.model.hinges.len(),
            self.model.panel_bending_patches().len(),
        );
        // Elements whose Hessian is PSD by construction (every hinge; membranes without compression
        // or a negative stress) are not projected: it would change nothing but rounding. The others
        // depend on their vertices only through differences, so they project on the complement of
        // the translations.
        let scatter = |dofs: &[usize],
                       slots: Option<&[usize]>,
                       grad: &[f64],
                       hess: &mut [f64],
                       psd: bool,
                       scale: f64,
                       sink: &mut Sink,
                       g: &mut [f64]| {
            let n = 3 * dofs.len();
            if project_elements && !psd {
                project_psd_translation_free(hess, dofs.len());
            }
            // A full slot list means every local coordinate is free. Scatter the
            // contiguous Hessian without rechecking two free indices per entry.
            if let Some(slots) = slots
                && slots.len() == n * n
                && let Sink::Fill(fill) = sink
            {
                for a in 0..n {
                    let fa = self.free[3 * dofs[a / 3] + a % 3].expect("full free block");
                    g[fa] += grad[a];
                }
                for (&slot, &val) in slots.iter().zip(hess.iter()) {
                    fill.add_at(slot, if scale != 1.0 { val * scale } else { val });
                }
                return;
            }
            if let Some(slots) = slots {
                let mut next = 0;
                for a in 0..n {
                    let Some(fa) = self.free[3 * dofs[a / 3] + a % 3] else {
                        continue;
                    };
                    g[fa] += grad[a];
                    for b in 0..n {
                        if let Some(fb) = self.free[3 * dofs[b / 3] + b % 3] {
                            let val = hess[a * n + b];
                            sink.push_at(
                                slots[next],
                                fa,
                                fb,
                                if scale != 1.0 { val * scale } else { val },
                            );
                            next += 1;
                        }
                    }
                }
                return;
            }
            for a in 0..n {
                let Some(fa) = self.free[3 * dofs[a / 3] + a % 3] else {
                    continue;
                };
                g[fa] += grad[a];
                for b in 0..n {
                    if let Some(fb) = self.free[3 * dofs[b / 3] + b % 3] {
                        let val = hess[a * n + b];
                        sink.push(fa, fb, if scale != 1.0 { val * scale } else { val });
                    }
                }
            }
        };
        // Each membrane's and hinge's local terms, projected as `scatter` would project them, are a
        // function of `x` alone: they are evaluated independently (in parallel with the `parallel`
        // feature) and scattered below in element order, so the sums are the same bits either way.
        #[cfg(feature = "parallel")]
        {
            let membranes = par::map(n_membranes, |i| {
                let e = &self.model.membranes[i];
                let mut l = self.eval_membrane_local(i, x_el, dynamic, ctx.time_step());
                if project_elements && !l.psd {
                    project_psd_translation_free(&mut l.hess, e.v.len());
                    l.psd = true;
                }
                l
            });
            let hinges = par::map(n_hinges, |i| {
                if split_knit_wings && self.model.hinge_rigidity(i) == 0.0 {
                    return Local {
                        energy: 0.0,
                        grad: [0.0; 12],
                        hess: [0.0; 144],
                        psd: true,
                    };
                }
                let mut l = self.model.hinge_local(i, x_el);
                if project_elements && !l.psd {
                    project_psd_translation_free(&mut l.hess, self.model.hinges[i].v.len());
                    l.psd = true;
                }
                l
            });
            let gathered = match (plan, &mut sink) {
                (Some(slots), Sink::Fill(fill)) => {
                    let mut gradient = |vs: &[usize], grad: &[f64]| {
                        for (a, &value) in grad.iter().enumerate().take(3 * vs.len()) {
                            if let Some(fa) = self.free[3 * vs[a / 3] + a % 3] {
                                g[fa] += value;
                            }
                        }
                    };
                    for (e, l) in self.model.membranes.iter().zip(&membranes) {
                        gradient(&e.v, &l.grad);
                    }
                    for (i, (h, l)) in self.model.hinges.iter().zip(&hinges).enumerate() {
                        if !(split_knit_wings && self.model.hinge_rigidity(i) == 0.0) {
                            gradient(&h.v, &l.grad);
                        }
                    }
                    let locals: Vec<&[f64]> = membranes
                        .iter()
                        .map(|l| &l.hess[..])
                        .chain(hinges.iter().map(|l| &l.hess[..]))
                        .collect();
                    let gather = &slots.gather;
                    const CHUNK: usize = 2048;
                    par::for_each_chunk_mut(fill.values_mut(), CHUNK, |c, values| {
                        for (k, value) in values.iter_mut().enumerate() {
                            let s = c * CHUNK + k;
                            let span = gather.first[s] as usize..gather.first[s + 1] as usize;
                            for &(e, local) in &gather.sources[span] {
                                let val = locals[e as usize][usize::from(local)];
                                *value += if hess_scale != 1.0 {
                                    val * hess_scale
                                } else {
                                    val
                                };
                            }
                        }
                    });
                    true
                }
                _ => false,
            };
            if !gathered {
                for (i, (e, mut l)) in self.model.membranes.iter().zip(membranes).enumerate() {
                    scatter(
                        &e.v,
                        plan.map(|s| s.element(i)),
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        hess_scale,
                        &mut sink,
                        &mut g,
                    );
                }
                for (i, (h, mut l)) in self.model.hinges.iter().zip(hinges).enumerate() {
                    if split_knit_wings && self.model.hinge_rigidity(i) == 0.0 {
                        continue;
                    }
                    scatter(
                        &h.v,
                        plan.map(|s| s.element(n_membranes + i)),
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        hess_scale,
                        &mut sink,
                        &mut g,
                    );
                }
            }
        }
        #[cfg(not(feature = "parallel"))]
        {
            // Zero-allocation serial streaming (native single-threaded and wasm32): evaluates and
            // scatters each element directly on stack in exact 0..n order (bit-identical to `par::map`).
            for (i, e) in self.model.membranes.iter().enumerate() {
                let mut l = self.eval_membrane_local(i, x_el, dynamic, ctx.time_step());
                scatter(
                    &e.v,
                    plan.map(|s| s.element(i)),
                    &l.grad,
                    &mut l.hess,
                    l.psd,
                    hess_scale,
                    &mut sink,
                    &mut g,
                );
            }
            for (i, h) in self.model.hinges.iter().enumerate() {
                if split_knit_wings && self.model.hinge_rigidity(i) == 0.0 {
                    continue;
                }
                let mut l = self.model.hinge_local(i, x_el);
                scatter(
                    &h.v,
                    plan.map(|s| s.element(n_membranes + i)),
                    &l.grad,
                    &mut l.hess,
                    l.psd,
                    hess_scale,
                    &mut sink,
                    &mut g,
                );
            }
        }
        let mut wings = KnitWingSplits::default();
        let scatter_split_patch = |i: usize,
                                   p: &crate::bending::BendingPatch,
                                   mask: u16,
                                   grad: &[f64; 18],
                                   hess: &[f64; 324],
                                   sink: &mut Sink,
                                   g: &mut [f64]| {
            let slots = plan.map(|s| s.element(n_membranes + n_hinges + i));
            if let Some(slots) = slots {
                let mut next = 0;
                for va in 0..6 {
                    let av = 3 * p.v[va];
                    for ra in 0..3 {
                        let Some(fa) = self.free[av + ra] else {
                            continue;
                        };
                        let a = 3 * va + ra;
                        g[fa] += grad[a];
                        let row_off = a * 18;
                        for (vb, &pv_b) in p.v.iter().enumerate() {
                            if knit_pair_is_split(mask, va, vb) {
                                continue;
                            }
                            let bv = 3 * pv_b;
                            let bo = row_off + 3 * vb;
                            for rb in 0..3 {
                                if let Some(fb) = self.free[bv + rb] {
                                    let val = hess[bo + rb];
                                    sink.push_at(
                                        slots[next],
                                        fa,
                                        fb,
                                        if hess_scale != 1.0 {
                                            val * hess_scale
                                        } else {
                                            val
                                        },
                                    );
                                    next += 1;
                                }
                            }
                        }
                    }
                }
            } else {
                for va in 0..6 {
                    let av = 3 * p.v[va];
                    for ra in 0..3 {
                        let Some(fa) = self.free[av + ra] else {
                            continue;
                        };
                        let a = 3 * va + ra;
                        g[fa] += grad[a];
                        let row_off = a * 18;
                        for (vb, &pv_b) in p.v.iter().enumerate() {
                            if knit_pair_is_split(mask, va, vb) {
                                continue;
                            }
                            let bv = 3 * pv_b;
                            let bo = row_off + 3 * vb;
                            for rb in 0..3 {
                                if let Some(fb) = self.free[bv + rb] {
                                    let val = hess[bo + rb];
                                    sink.push(
                                        fa,
                                        fb,
                                        if hess_scale != 1.0 {
                                            val * hess_scale
                                        } else {
                                            val
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
            }
        };
        let scatter_patch = |i: usize,
                             p: &crate::bending::BendingPatch,
                             mut l: Local<18, 324>,
                             wings: &mut KnitWingSplits,
                             sink: &mut Sink,
                             g: &mut [f64]| {
            let mask = if split_knit_wings {
                split_masks.get(i).copied().unwrap_or(0)
            } else {
                0
            };
            if mask != 0 {
                wings.extract_into(p.v, mask, &mut l.hess);
                scatter_split_patch(i, p, mask, &l.grad, &l.hess, sink, g);
            } else {
                scatter(
                    &p.v,
                    plan.map(|s| s.element(n_membranes + n_hinges + i)),
                    &l.grad,
                    &mut l.hess,
                    l.psd,
                    hess_scale,
                    sink,
                    g,
                );
            }
        };
        #[cfg(feature = "parallel")]
        {
            let panel_locals: Vec<Local<18, 324>> = par::map(n_patches, |i| {
                let p = &self.model.panel_bending_patches()[i];
                let mut l = self
                    .plasticity
                    .as_ref()
                    .and_then(|field| field.local(i, x_el, dynamic))
                    .unwrap_or_else(|| {
                        self.model
                            .panel_patch_local_for_newton(i, x_el, project_elements)
                    });
                if project_elements && !l.psd {
                    project_psd_translation_free(&mut l.hess, p.v.len());
                    l.psd = true;
                }
                l
            });
            for (i, (p, l)) in self
                .model
                .panel_bending_patches()
                .iter()
                .zip(panel_locals)
                .enumerate()
            {
                scatter_patch(i, p, l, &mut wings, &mut sink, &mut g);
            }
        }
        #[cfg(not(feature = "parallel"))]
        {
            for (i, p) in self.model.panel_bending_patches().iter().enumerate() {
                let mask = if split_knit_wings {
                    split_masks.get(i).copied().unwrap_or(0)
                } else {
                    0
                };
                if mask != 0
                    && project_elements
                    && self.plasticity.is_none()
                    && let Some(law) = self.model.panel_knit_bending(i)
                {
                    match p.knit_bending_gn_split(x_el, law, mask, &mut wings) {
                        Ok((grad, hess)) => {
                            scatter_split_patch(i, p, mask, &grad, &hess, &mut sink, &mut g);
                        }
                        Err(_) => {
                            let nan_g = [f64::NAN; 18];
                            let nan_h = [f64::NAN; 324];
                            scatter_split_patch(i, p, mask, &nan_g, &nan_h, &mut sink, &mut g);
                        }
                    }
                    continue;
                }
                let mut l = self
                    .plasticity
                    .as_ref()
                    .and_then(|field| field.local(i, x_el, dynamic))
                    .unwrap_or_else(|| {
                        self.model
                            .panel_patch_local_for_newton(i, x_el, project_elements)
                    });
                if project_elements && !l.psd {
                    project_psd_translation_free(&mut l.hess, p.v.len());
                    l.psd = true;
                }
                scatter_patch(i, p, l, &mut wings, &mut sink, &mut g);
            }
        }
        for (i, e) in self.model.elastics.iter().enumerate() {
            let mut l = e.local(x_el);
            scatter(
                &e.v,
                plan.map(|s| s.element(n_membranes + n_hinges + n_patches + i)),
                &l.grad,
                &mut l.hess,
                l.psd,
                hess_scale,
                &mut sink,
                &mut g,
            );
        }
        if let Some(damping) = ctx.damping() {
            for (i, e) in self.model.membranes.iter().enumerate() {
                let slots = plan.map(|s| s.element(i));
                if let Some(mut l) = damping.air_drag_local(i, e.v, x) {
                    scatter(
                        &e.v,
                        slots,
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        1.0,
                        &mut sink,
                        &mut g,
                    );
                }
                if let Some(mut l) = damping.rayleigh_membrane_local(&self.model, i, x) {
                    scatter(
                        &e.v,
                        slots,
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        1.0,
                        &mut sink,
                        &mut g,
                    );
                }
            }
            for (i, h) in self.model.hinges.iter().enumerate() {
                if let Some(mut l) = damping.rayleigh_bending_local(&self.model, i, x) {
                    let slots = plan.map(|s| s.element(n_membranes + i));
                    scatter(
                        &h.v,
                        slots,
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        1.0,
                        &mut sink,
                        &mut g,
                    );
                }
            }
            for (i, patch) in self.model.panel_bending_patches().iter().enumerate() {
                if let Some(mut l) = damping.rayleigh_panel_local(&self.model, i, x) {
                    scatter(
                        &patch.v,
                        plan.map(|s| s.element(n_membranes + n_hinges + i)),
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        1.0,
                        &mut sink,
                        &mut g,
                    );
                }
            }
        }
        for (i, &m) in self.model.mass.iter().enumerate() {
            for k in 0..3 {
                let Some(f) = self.free[3 * i + k] else {
                    continue;
                };
                let hessian = match ctx {
                    StepContext::ImplicitEuler { xt, h, .. } => {
                        g[f] += m * (x[i][k] - xt[i][k]) / (h * h);
                        m / (h * h)
                    }
                    StepContext::GeneralizedAlpha { xt, h, params, .. } => {
                        let cm = params.mass_coeff(h);
                        g[f] += cm * m * (x[i][k] - xt[i][k]);
                        cm * m
                    }
                    StepContext::Static => {
                        g[f] -= m * self.gravity[k];
                        0.0
                    }
                };
                match plan {
                    Some(s) => sink.push_at(s.diagonal[f], f, f, hessian),
                    None => sink.push(f, f, hessian),
                }
            }
        }
        if let Some(blocks) = blocks {
            // Body contact and most local pair entries already have cloth slots.
            // Only new inter-element couplings need sorting and insertion.
            let mut pending = Vec::new();
            // Mollified edge pairs carry their full, indefinite Hessian and are projected here; the
            // Gauss–Newton barrier and friction blocks are PSD already. Self-contact blocks may
            // couple all four moving vertices across previously unrelated elements.
            for block in blocks.iter_mut() {
                let m = block.dofs.len();
                if project_contact && !block.psd {
                    project_psd(&mut block.hess, m);
                    block.psd = true;
                }
                for (ia, &(va, ka)) in block.dofs.iter().enumerate() {
                    let Some(fa) = self.free[3 * va + ka] else {
                        continue;
                    };
                    g[fa] += block.grad[ia];
                    for (ib, &(vb, kb)) in block.dofs.iter().enumerate() {
                        if let Some(fb) = self.free[3 * vb + kb] {
                            let value = block.hess[ia * m + ib];
                            if self_contact && let Sink::Fill(fill) = &mut sink {
                                if !fill.try_add(fa, fb, value) {
                                    pending.push((fa, fb, value));
                                }
                            } else {
                                sink.push(fa, fb, value);
                            }
                        }
                    }
                }
            }
            // A given position is either always present or always pending. Sort
            // only the keys so each sum still receives terms in original order.
            if !pending.is_empty()
                && let Sink::Fill(fill) = &mut sink
            {
                let mut coupled = pending.iter().map(|&(a, b, _)| (a, b)).collect();
                fill.include_entries(&mut coupled);
                for (a, b, value) in pending {
                    fill.add(a, b, value);
                }
            }
        }
        (g, sink.finish(), wings)
    }

    /// Hessian-free exact gradient `∇G(x)` over free DOFs (and per-vertex 3D vector) for NeDO
    /// iterations: skips all sparse `Coo`/`Csr`/`CsrFill` allocation, PSD projection, contact
    /// Hessian blocks, and LDLᵀ factorization while matching [`Solver::assemble_ctx`]'s gradient
    /// element-for-element in the exact same accumulation order.
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`] if contact barrier evaluation reports a penetrating or non-finite
    /// pair (`energy = +inf`/`NaN`), preventing silently truncated gradients from reaching NeDO.
    fn gradient_ctx(&self, x: &[Vec3], ctx: StepContext<'_>) -> Result<Vec<f64>, Refusal> {
        let x_eval_buf = match ctx {
            StepContext::GeneralizedAlpha { x0, params, .. } => Some(
                x.iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        let x_el = x_eval_buf.as_deref().unwrap_or(x);
        let dynamic = ctx.is_dynamic();
        let mut g = vec![0.0; self.nfree];

        let mut add_grad = |vs: &[usize], grad: &[f64]| {
            for (a, &value) in grad.iter().enumerate().take(3 * vs.len()) {
                if let Some(fa) = self.free[3 * vs[a / 3] + a % 3] {
                    g[fa] += value;
                }
            }
        };

        let n_membranes = self.model.membranes.len();
        let n_hinges = self.model.hinges.len();
        let membranes = par::map(n_membranes, |i| {
            let mut grad = self
                .membrane_plasticity
                .as_ref()
                .and_then(|field| field.local(i, x_el, dynamic))
                .unwrap_or_else(|| self.model.membrane_elastic_local(i, x_el))
                .grad;
            if let Some(extra) = self
                .relaxation
                .as_ref()
                .and_then(|field| field.local(i, x_el, ctx.time_step()))
            {
                for (a, b) in grad.iter_mut().zip(extra.grad) {
                    *a += b;
                }
            }
            if let Some(extra) = self
                .knit_hysteresis
                .as_ref()
                .and_then(|field| field.local(i, x_el))
            {
                for (a, b) in grad.iter_mut().zip(extra.grad) {
                    *a += b;
                }
            }
            grad
        });
        let hinges = par::map(n_hinges, |i| self.model.hinge_local(i, x_el).grad);

        for (e, grad) in self.model.membranes.iter().zip(&membranes) {
            add_grad(&e.v, grad);
        }
        for (h, grad) in self.model.hinges.iter().zip(&hinges) {
            add_grad(&h.v, grad);
        }
        let n_patches = self.model.panel_bending_patches().len();
        let panel_grads = par::map(n_patches, |i| {
            self.plasticity
                .as_ref()
                .and_then(|field| field.local(i, x_el, dynamic))
                .map_or_else(|| self.model.panel_patch_grad(i, x_el), |l| l.grad)
        });
        for (p, grad) in self.model.panel_bending_patches().iter().zip(&panel_grads) {
            add_grad(&p.v, grad);
        }
        for e in &self.model.elastics {
            let l = e.local(x_el);
            add_grad(&e.v, &l.grad);
        }
        if let Some(damping) = ctx.damping() {
            for (i, e) in self.model.membranes.iter().enumerate() {
                if let Some(l) = damping.air_drag_local(i, e.v, x) {
                    add_grad(&e.v, &l.grad);
                }
                if let Some(l) = damping.rayleigh_membrane_local(&self.model, i, x) {
                    add_grad(&e.v, &l.grad);
                }
            }
            for (i, h) in self.model.hinges.iter().enumerate() {
                if let Some(l) = damping.rayleigh_bending_local(&self.model, i, x) {
                    add_grad(&h.v, &l.grad);
                }
            }
            for (i, patch) in self.model.panel_bending_patches().iter().enumerate() {
                if let Some(l) = damping.rayleigh_panel_local(&self.model, i, x) {
                    add_grad(&patch.v, &l.grad);
                }
            }
        }
        for (i, &m) in self.model.mass.iter().enumerate() {
            for k in 0..3 {
                let Some(f) = self.free[3 * i + k] else {
                    continue;
                };
                match ctx {
                    StepContext::ImplicitEuler { xt, h, .. } => {
                        g[f] += m * (x[i][k] - xt[i][k]) / (h * h);
                    }
                    StepContext::GeneralizedAlpha { xt, h, params, .. } => {
                        let cm = params.mass_coeff(h);
                        g[f] += cm * m * (x[i][k] - xt[i][k]);
                    }
                    StepContext::Static => {
                        g[f] -= m * self.gravity[k];
                    }
                }
            }
        }
        if let Some(c) = &self.contact {
            let (c_energy, cgrad) = c.gradient(x, dynamic);
            if !c_energy.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "contact barrier is penetrating or non-finite during NeDO gradient evaluation",
                ));
            }
            for (v, cg) in cgrad.iter().enumerate() {
                for k in 0..3 {
                    if let Some(f) = self.free[3 * v + k] {
                        g[f] += cg[k];
                    }
                }
            }
        }
        Ok(g)
    }

    /// Evaluates the exact nodal free gradient `g` AND per-vertex `3×3` SPD diagonal Hessian
    /// blocks `diag3[v]` (`inertia + membrane + hinge + panel + elastic + damping + contact`)
    /// in `O(N + E + C)` time with zero sparse matrix allocation.
    #[allow(clippy::type_complexity)]
    fn gradient_and_diag3x3_ctx(
        &self,
        x: &[Vec3],
        ctx: StepContext<'_>,
    ) -> Result<(Vec<f64>, Vec<[[f64; 3]; 3]>), Refusal> {
        let x_eval_buf = match ctx {
            StepContext::GeneralizedAlpha { x0, params, .. } => Some(
                x.iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        let x_el = x_eval_buf.as_deref().unwrap_or(x);
        let dynamic = ctx.is_dynamic();
        let hess_scale = match ctx {
            StepContext::GeneralizedAlpha { params, .. } => params.elastic_weight(),
            _ => 1.0,
        };
        let mut g = vec![0.0; self.nfree];
        let mut diag = vec![[[0.0_f64; 3]; 3]; x.len()];

        let add_elem = |vs: &[usize],
                        grad: &[f64],
                        hess: &mut [f64],
                        psd: bool,
                        scale: f64,
                        g: &mut [f64],
                        diag: &mut [[[f64; 3]; 3]]| {
            let ld = 3 * vs.len();
            if !psd {
                project_psd_translation_free(hess, vs.len());
            }
            for (slot, &v) in vs.iter().enumerate() {
                let base = 3 * slot;
                for r in 0..3 {
                    if let Some(fa) = self.free[3 * v + r] {
                        g[fa] += grad[base + r];
                    }
                    let row = (base + r) * ld + base;
                    for c in 0..3 {
                        diag[v][r][c] += scale * hess[row + c];
                    }
                }
            }
        };

        for (i, e) in self.model.membranes.iter().enumerate() {
            let mut l = self.eval_membrane_local(i, x_el, dynamic, ctx.time_step());
            add_elem(
                &e.v,
                &l.grad,
                &mut l.hess,
                l.psd,
                hess_scale,
                &mut g,
                &mut diag,
            );
        }
        for (i, h) in self.model.hinges.iter().enumerate() {
            let mut l = self.model.hinge_local(i, x_el);
            add_elem(
                &h.v,
                &l.grad,
                &mut l.hess,
                l.psd,
                hess_scale,
                &mut g,
                &mut diag,
            );
        }
        for (i, p) in self.model.panel_bending_patches().iter().enumerate() {
            let mut l = self
                .plasticity
                .as_ref()
                .and_then(|field| field.local(i, x_el, dynamic))
                .unwrap_or_else(|| self.model.panel_patch_local(i, x_el));
            add_elem(
                &p.v,
                &l.grad,
                &mut l.hess,
                l.psd,
                hess_scale,
                &mut g,
                &mut diag,
            );
        }
        for e in &self.model.elastics {
            let mut l = e.local(x_el);
            add_elem(
                &e.v,
                &l.grad,
                &mut l.hess,
                l.psd,
                hess_scale,
                &mut g,
                &mut diag,
            );
        }
        if let Some(damping) = ctx.damping() {
            for (i, e) in self.model.membranes.iter().enumerate() {
                if let Some(mut l) = damping.air_drag_local(i, e.v, x) {
                    add_elem(&e.v, &l.grad, &mut l.hess, l.psd, 1.0, &mut g, &mut diag);
                }
                if let Some(mut l) = damping.rayleigh_membrane_local(&self.model, i, x) {
                    add_elem(&e.v, &l.grad, &mut l.hess, l.psd, 1.0, &mut g, &mut diag);
                }
            }
            for (i, h) in self.model.hinges.iter().enumerate() {
                if let Some(mut l) = damping.rayleigh_bending_local(&self.model, i, x) {
                    add_elem(&h.v, &l.grad, &mut l.hess, l.psd, 1.0, &mut g, &mut diag);
                }
            }
            for (i, patch) in self.model.panel_bending_patches().iter().enumerate() {
                if let Some(mut l) = damping.rayleigh_panel_local(&self.model, i, x) {
                    add_elem(
                        &patch.v,
                        &l.grad,
                        &mut l.hess,
                        l.psd,
                        1.0,
                        &mut g,
                        &mut diag,
                    );
                }
            }
        }
        for (i, &m) in self.model.mass.iter().enumerate() {
            match ctx {
                StepContext::ImplicitEuler { xt, h, .. } => {
                    let cm = m / (h * h);
                    for k in 0..3 {
                        diag[i][k][k] += cm;
                        if let Some(f) = self.free[3 * i + k] {
                            g[f] += cm * (x[i][k] - xt[i][k]);
                        }
                    }
                }
                StepContext::GeneralizedAlpha { xt, h, params, .. } => {
                    let cm = params.mass_coeff(h) * m;
                    for k in 0..3 {
                        diag[i][k][k] += cm;
                        if let Some(f) = self.free[3 * i + k] {
                            g[f] += cm * (x[i][k] - xt[i][k]);
                        }
                    }
                }
                StepContext::Static => {
                    for k in 0..3 {
                        if let Some(f) = self.free[3 * i + k] {
                            g[f] -= m * self.gravity[k];
                        }
                    }
                }
            }
        }
        if let Some(c) = &self.contact {
            let (c_energy, cgrad, cdiag) = c.gradient_and_diag3x3(x, dynamic);
            if !c_energy.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "contact barrier is penetrating or non-finite during diagonal Hessian evaluation",
                ));
            }
            for (v, (cg, cd)) in cgrad.iter().zip(&cdiag).enumerate() {
                for r in 0..3 {
                    if let Some(f) = self.free[3 * v + r] {
                        g[f] += cg[r];
                    }
                    for col in 0..3 {
                        diag[v][r][col] += cd[r][col];
                    }
                }
            }
        }
        Ok((g, diag))
    }

    fn symbolic(&mut self, a: &Csr) -> Result<&SymbolicLdlt, Refusal> {
        self.symbolic_with_wings(a, false)
    }

    fn symbolic_with_wings(
        &mut self,
        a: &Csr,
        skip_knit_wings: bool,
    ) -> Result<&SymbolicLdlt, Refusal> {
        if self.pattern_skip_knit_wings != skip_knit_wings
            || self.pattern.as_ref().is_some_and(|p| p != a.pattern())
        {
            self.symbolic = None;
            self.pattern = None;
            self.fill_slots = None;
            if self.pattern_skip_knit_wings != skip_knit_wings {
                self.precond = None;
            }
        }
        if self.symbolic.is_none() {
            let split_masks = if skip_knit_wings {
                self.ensure_knit_split_masks()
            } else {
                std::sync::Arc::new(Vec::new())
            };
            // Order the vertex graph, then expand each free vertex's DOFs in place.
            let mut graph = self.element_neighbors(skip_knit_wings, &split_masks);
            if self.dynamic_contact() {
                // Free coordinates of a vertex are contiguous, including after
                // partial pinning. Visit every row but stage a vertex pair once.
                let mut vertex = vec![0; self.nfree];
                for (dof, free) in self.free.iter().enumerate() {
                    if let Some(f) = free {
                        vertex[*f] = dof / 3;
                    }
                }
                let mut seen = vec![usize::MAX; graph.len()];
                for r in 0..a.nrows() {
                    let v = vertex[r];
                    for &c in a.row(r).0 {
                        let w = vertex[c];
                        if seen[w] != v {
                            graph[v].push(w);
                            seen[w] = v;
                        }
                    }
                }
            }
            let order = amd_symmetric_graph(graph);
            let free = &self.free;
            let perm: Vec<usize> = order
                .iter()
                .flat_map(|&v| (0..3).filter_map(move |k| free[3 * v + k]))
                .collect();
            let s = SymbolicLdlt::analyze_with_permutation(a, perm).map_err(|e| {
                Refusal::new(
                    RefusalCode::NotConverged,
                    format!("symbolic analysis failed: {e}"),
                )
            })?;
            self.symbolic = Some(Arc::new(s));
            // Body-only assemblies fill this in place; self-contact compares the next pattern.
            self.pattern = Some(Arc::clone(a.pattern()));
            self.pattern_skip_knit_wings = skip_knit_wings;
            self.fill_slots = if self.dynamic_contact() {
                None
            } else {
                FillSlots::build(self, a, skip_knit_wings, &split_masks).map(std::sync::Arc::new)
            };
        }
        self.symbolic
            .as_deref()
            .ok_or_else(|| Refusal::new(RefusalCode::NotConverged, "no symbolic analysis"))
    }

    /// Per-vertex displacement of a free-DOF vector (zero on fixed components).
    fn displacement(&self, p: &[f64]) -> Vec<Vec3> {
        (0..self.x.len())
            .map(|i| {
                Vec3::new(
                    self.free[3 * i].map_or(0.0, |f| p[f]),
                    self.free[3 * i + 1].map_or(0.0, |f| p[f]),
                    self.free[3 * i + 2].map_or(0.0, |f| p[f]),
                )
            })
            .collect()
    }

    fn apply(&self, x: &[Vec3], p: &[f64], alpha: f64) -> Vec<Vec3> {
        x.iter()
            .zip(self.displacement(p))
            .map(|(xi, d)| *xi + d * alpha)
            .collect()
    }

    fn ccd_step_bound(&self, p: &[f64]) -> f64 {
        self.contact
            .as_ref()
            .map_or(1.0, |c| c.step_bound(&self.x, &self.displacement(p)))
    }

    fn dihedral_step_bound(&self, p: &[f64], ctx: StepContext<'_>) -> f64 {
        let discrete = self.model.bending_model == BendingModel::DiscreteShells;
        let rate_damping = ctx.damping().filter(|d| d.options.rayleigh_bending_s > 0.0);
        if !discrete && rate_damping.is_none() {
            return 1.0;
        }
        let dx = self.displacement(p);
        self.dihedral_step_bound_dx(&dx, ctx)
    }

    fn dihedral_step_bound_dx(&self, dx: &[Vec3], ctx: StepContext<'_>) -> f64 {
        let discrete = self.model.bending_model == BendingModel::DiscreteShells;
        let rate_damping = ctx.damping().filter(|d| d.options.rayleigh_bending_s > 0.0);
        if !discrete && rate_damping.is_none() {
            return 1.0;
        }
        let mut bound = 1.0_f64;
        if discrete {
            let bound_at = |x: &[Vec3], dx: &[Vec3]| {
                self.model
                    .hinges
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| self.model.hinge_rigidity(i) != 0.0)
                    .fold(1.0_f64, |b, (_, hinge)| {
                        b.min(hinge.dihedral_step_bound(x, dx))
                    })
            };
            bound = bound.min(bound_at(&self.x, dx));
            if let StepContext::GeneralizedAlpha { x0, params, .. } = ctx {
                // Generalized-alpha evaluates elastic forces at an affine midpoint while
                // publishing the actual endpoint. Both geometric paths must stay admitted.
                let x_eval: Vec<_> = self
                    .x
                    .iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect();
                let dx_eval: Vec<_> = dx.iter().map(|&d| d * params.elastic_weight()).collect();
                bound = bound.min(bound_at(&x_eval, &dx_eval));
            }
        }
        if let Some(damp) = rate_damping {
            bound = bound.min(damp.bending_step_bound(&self.model, &self.x, dx));
        }
        bound
    }

    /// Projected Newton (or configured [`NewtonStrategy`]) on the potential from the current positions.
    fn minimize(&mut self, inertia: Option<(&[Vec3], f64)>) -> Result<SolveReport, Refusal> {
        self.minimize_ctx_with_opts(StepContext::from_inertia(inertia), false)
    }

    fn minimize_ctx(&mut self, ctx: StepContext<'_>) -> Result<SolveReport, Refusal> {
        self.minimize_ctx_with_opts(ctx, false)
    }

    fn minimize_ctx_with_opts(
        &mut self,
        ctx: StepContext<'_>,
        allow_inertial_predictor: bool,
    ) -> Result<SolveReport, Refusal> {
        let count = self.model.panel_bending_patches().len();
        if count != self.cached_panel_count {
            self.symbolic = None;
            self.pattern = None;
            self.knit_split_masks = None;
            self.precond = None;
            self.element_slots = None;
            self.vbd_structure = None;
            self.cached_panel_count = count;
        }
        match self.newton_strategy {
            NewtonStrategy::TrustRegionSteihaug {
                initial_radius,
                max_radius,
                min_radius,
                cg_iters,
            } => self.minimize_trust_region(ctx, initial_radius, max_radius, min_radius, cg_iters),
            NewtonStrategy::Nedo {
                iterations,
                polish,
                truncation,
                inertial_predictor,
                monotone_guard,
            } => self.minimize_nedo(
                ctx,
                iterations,
                polish,
                truncation,
                inertial_predictor && allow_inertial_predictor,
                monotone_guard,
                !allow_inertial_predictor,
            ),
            NewtonStrategy::SubspaceVbd {
                cycles,
                vbd_sweeps,
                coarse_blocks,
                polish,
            } => self.minimize_subspace_vbd(
                ctx,
                cycles,
                vbd_sweeps,
                coarse_blocks,
                polish,
                !allow_inertial_predictor,
            ),
            NewtonStrategy::ProjectedNewton | NewtonStrategy::AdaptiveIlu { .. } => {
                self.minimize_projected_newton(ctx)
            }
        }
    }

    /// Neural Deformable Optimizer (NeDO) with penetration-free per-vertex DAT / ACCD
    /// certification, constitutive domain safeguarding, and configurable second-order polish.
    #[allow(clippy::too_many_arguments)]
    fn minimize_nedo(
        &mut self,
        ctx: StepContext<'_>,
        iterations: usize,
        polish: NedoPolish,
        truncation: NedoTruncation,
        use_inertial_predictor: bool,
        monotone_guard: bool,
        is_followup_round: bool,
    ) -> Result<SolveReport, Refusal> {
        if !(1..=512).contains(&iterations) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("NeDO iterations {iterations} must lie in 1..=512"),
            ));
        }
        let Some(weights) = self.nedo_weights.clone() else {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "NewtonStrategy::Nedo requires loaded weights via Solver::set_nedo_weights",
            )
            .repair("Pass `--nedo-weights <path>` or set `FTX_NEDO_WEIGHTS` to a converted `.ftxnedo` file (see tools/nedo/PIN.md)."));
        };

        self.last_timing = TelemetryTiming::default();
        let mut rep = SolveReport {
            energy_start: self.potential_ctx(&self.x, ctx)?,
            ..SolveReport::default()
        };
        let mut energy = rep.energy_start;
        if self.nfree == 0 {
            rep.converged = true;
            rep.energy_end = energy;
            return Ok(rep);
        }

        // Ensure cached 1-ring MeshGraph and recurrent history match current topology & frame.
        let need_rebuild = match &self.nedo_runtime {
            None => true,
            Some(rt) => {
                rt.graph.num_verts() != self.x.len()
                    || rt.axis_frame != self.nedo_axis_frame
                    || rt.component_ranges != self.nedo_component_ranges
            }
        };
        if need_rebuild {
            let graph = Arc::new(MeshGraph::from_cloth_model(&self.model)?);
            let runtime = NedoRuntime::new(
                graph,
                weights.initial_scale(),
                self.nedo_axis_frame,
                self.nedo_component_ranges.clone(),
            )?;
            self.nedo_runtime = Some(runtime);
        } else if is_followup_round && let Some(rt) = self.nedo_runtime.as_mut() {
            // Entering a refreshed friction lag round: keep learned log_scale, drop stale displacement.
            rt.history.clear_last_update();
        }

        let dat_query_radius = self
            .contact
            .as_ref()
            .map_or(0.02, |c| (4.0 * c.activation_range()).max(0.02));
        let mut dat_snapshot = match (&self.contact, truncation) {
            (Some(c), NedoTruncation::Dat) => Some(DatSnapshot::build(
                c,
                &self.x,
                dat_query_radius,
                DEFAULT_DAT_GAMMA,
            )),
            _ => None,
        };

        let mut best_x = self.x.clone();
        let mut best_energy = energy;

        // Optional penetration-free, energy-decreasing inertial predictor warm-start (round 0 only).
        // Matches upstream `zhojyu/nedo` (`predictor_gravity = False` default: pure velocity extrapolation
        // `x + h*v`, plus full `xt = x + h*v + h^2*g` only when it strictly lowers the incremental potential,
        // avoiding tensile shocks on pinned cloth while solving free fall in one step).
        if use_inertial_predictor
            && !is_followup_round
            && let StepContext::ImplicitEuler { h, xt, .. } = ctx
        {
            let vel_target: Vec<Vec3> = self
                .x
                .iter()
                .zip(&self.v)
                .map(|(&xi, &vi)| xi + vi * h)
                .collect();
            for candidate_target in [&vel_target[..], xt] {
                let target_dx: Vec<Vec3> = candidate_target
                    .iter()
                    .zip(&self.x)
                    .enumerate()
                    .map(|(i, (&t, &cur))| {
                        Vec3::new(
                            if self.free[3 * i].is_some() {
                                t.x - cur.x
                            } else {
                                0.0
                            },
                            if self.free[3 * i + 1].is_some() {
                                t.y - cur.y
                            } else {
                                0.0
                            },
                            if self.free[3 * i + 2].is_some() {
                                t.z - cur.z
                            } else {
                                0.0
                            },
                        )
                    })
                    .collect();
                if target_dx.iter().all(|d| d.norm2() == 0.0) {
                    continue;
                }
                let (step_dx, needs_refresh, _) =
                    self.project_nedo_step(target_dx, ctx, dat_snapshot.as_ref())?;
                if step_dx.iter().all(|d| d.norm2() == 0.0) {
                    continue;
                }
                let trial: Vec<Vec3> = self
                    .x
                    .iter()
                    .zip(&step_dx)
                    .map(|(&xi, &d)| xi + d)
                    .collect();
                if let Ok(trial_e) = self.potential_ctx(&trial, ctx)
                    && trial_e < energy
                {
                    self.x = trial;
                    energy = trial_e;
                    best_energy = energy;
                    best_x.clone_from(&self.x);
                    if let Some(c) = &self.contact
                        && truncation == NedoTruncation::Dat
                        && needs_refresh
                    {
                        dat_snapshot = Some(DatSnapshot::build(
                            c,
                            &self.x,
                            dat_query_radius,
                            DEFAULT_DAT_GAMMA,
                        ));
                    }
                }
            }
        }

        let free_mask: Vec<[bool; 3]> = (0..self.x.len())
            .map(|i| {
                [
                    self.free[3 * i].is_some(),
                    self.free[3 * i + 1].is_some(),
                    self.free[3 * i + 2].is_some(),
                ]
            })
            .collect();

        let mut runtime = self.nedo_runtime.take().expect("initialized NeDO runtime");

        let scale = ctx.scale();
        let mut stagnant_iters = 0usize;
        let mut early_stationary = false;
        let mut trial_buf = vec![Vec3::ZERO; self.x.len()];

        let whitening = self.nedo_diagonal_whitening;
        let mut d_inv_sqrt: Vec<[[f64; 3]; 3]> = Vec::new();
        let mut d_sqrt: Vec<[[f64; 3]; 3]> = Vec::new();

        let loop_res: Result<(), Refusal> = (|| {
            for _ in 0..iterations {
                let g_free = if whitening {
                    let (g, diag3) = self.gradient_and_diag3x3_ctx(&self.x, ctx)?;
                    d_inv_sqrt.resize(
                        self.x.len(),
                        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    );
                    d_sqrt.resize(
                        self.x.len(),
                        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    );
                    let inv_h2 = ctx.time_step().map_or(1.0, |h| 1.0 / (h * h));
                    for (i, &h_ii) in diag3.iter().enumerate() {
                        let floor = (self.model.mass[i] * inv_h2).max(1e-9);
                        let (isq, sq) = sym3_inv_sqrt_spd(h_ii, floor);
                        d_inv_sqrt[i] = isq;
                        d_sqrt[i] = sq;
                    }
                    g
                } else {
                    self.gradient_ctx(&self.x, ctx)?
                };
                if g_free.iter().any(|v| !v.is_finite()) {
                    return Err(Refusal::new(
                        RefusalCode::NonFinite,
                        "NeDO gradient is non-finite",
                    ));
                }
                let res_inf = max_abs_or_nan(&g_free);
                rep.residual = res_inf;
                if res_inf == 0.0 {
                    rep.last_step = 0.0;
                    early_stationary = true;
                    break;
                }
                let g_world = self.displacement(&g_free);
                let g_net_in: Vec<Vec3> = if whitening {
                    g_world
                        .iter()
                        .zip(&d_inv_sqrt)
                        .map(|(&gv, &isq)| sym3_matvec(isq, gv))
                        .collect()
                } else {
                    g_world
                };
                let mut pred_dx = forward_step(
                    &weights,
                    &runtime.graph,
                    &g_net_in,
                    &free_mask,
                    runtime.axis_frame,
                    &mut runtime.history,
                    &mut runtime.scratch,
                )?;
                if whitening {
                    for (d, &isq) in pred_dx.iter_mut().zip(&d_inv_sqrt) {
                        *d = sym3_matvec(isq, *d);
                    }
                }

                // Zero fixed components in place before truncation.
                for (d, mask) in pred_dx.iter_mut().zip(&free_mask) {
                    if !mask[0] {
                        d.x = 0.0;
                    }
                    if !mask[1] {
                        d.y = 0.0;
                    }
                    if !mask[2] {
                        d.z = 0.0;
                    }
                }

                let (mut actual_dx, needs_refresh, clipped) =
                    self.project_nedo_step(pred_dx, ctx, dat_snapshot.as_ref())?;
                rep.ccd_limited += usize::from(clipped);

                // Constitutive domain & finiteness backtracking guard (never accept an out-of-domain state).
                let mut accepted_energy: Option<f64> = None;
                let mut domain_scale = 1.0_f64;
                for _ in 0..16 {
                    for ((dst, &xi), &d) in trial_buf.iter_mut().zip(&self.x).zip(&actual_dx) {
                        *dst = xi + d * domain_scale;
                    }
                    match self.potential_ctx(&trial_buf, ctx) {
                        Ok(e) => {
                            accepted_energy = Some(e);
                            break;
                        }
                        Err(err) if err.code == RefusalCode::OutOfRange => {
                            domain_scale *= 0.5;
                            rep.halvings += 1;
                        }
                        Err(err) => return Err(err),
                    }
                }
                if domain_scale < 1.0 {
                    for d in &mut actual_dx {
                        *d = *d * domain_scale;
                    }
                }

                let trial_energy = match accepted_energy {
                    Some(e) => e,
                    None => {
                        // Trial could not stay inside characterized domain: keep current x and damp scale.
                        actual_dx.fill(Vec3::ZERO);
                        runtime
                            .history
                            .record_applied_update(&actual_dx, runtime.axis_frame)?;
                        runtime.history.damp_log_scale(-1.0);
                        rep.nedo_iterations += 1;
                        stagnant_iters += 1;
                        if polish != NedoPolish::FixedIterations && stagnant_iters >= 6 {
                            break;
                        }
                        continue;
                    }
                };

                // Catastrophic spike guard: if energy jumps far above best_energy, roll back to
                // best_x and damp log_scale instead of drifting away from the basin.
                let spike_limit = best_energy + 10.0 * best_energy.abs().max(1.0);
                if monotone_guard && trial_energy > spike_limit {
                    self.x.clone_from(&best_x);
                    energy = best_energy;
                    runtime.history.clear_last_update();
                    runtime.history.damp_log_scale(-1.0);
                    if let Some(c) = &self.contact
                        && truncation == NedoTruncation::Dat
                    {
                        dat_snapshot = Some(DatSnapshot::build(
                            c,
                            &self.x,
                            dat_query_radius,
                            DEFAULT_DAT_GAMMA,
                        ));
                    }
                    rep.nedo_iterations += 1;
                    stagnant_iters += 1;
                    if polish != NedoPolish::FixedIterations && stagnant_iters >= 6 {
                        break;
                    }
                    continue;
                }

                std::mem::swap(&mut self.x, &mut trial_buf);
                energy = trial_energy;
                rep.nedo_iterations += 1;
                let step_inf = actual_dx.iter().fold(0.0_f64, |m, d| {
                    m.max(d.x.abs()).max(d.y.abs()).max(d.z.abs())
                });
                rep.last_step = step_inf;
                if whitening {
                    let applied_white: Vec<Vec3> = actual_dx
                        .iter()
                        .zip(&d_sqrt)
                        .map(|(&dx_i, &sq)| sym3_matvec(sq, dx_i))
                        .collect();
                    runtime
                        .history
                        .record_applied_update(&applied_white, runtime.axis_frame)?;
                } else {
                    runtime
                        .history
                        .record_applied_update(&actual_dx, runtime.axis_frame)?;
                }

                let mut escalated = false;
                if let Some(c) = self.contact.as_mut()
                    && c.escalate_barrier_if_crushed(&self.x)
                {
                    energy = self.potential_ctx(&self.x, ctx)?;
                    best_x.clone_from(&self.x);
                    best_energy = energy;
                    escalated = true;
                }
                if let Some(c) = &self.contact
                    && truncation == NedoTruncation::Dat
                    && (needs_refresh || escalated)
                {
                    dat_snapshot = Some(DatSnapshot::build(
                        c,
                        &self.x,
                        dat_query_radius,
                        DEFAULT_DAT_GAMMA,
                    ));
                }

                if escalated || energy < best_energy {
                    best_energy = energy;
                    best_x.clone_from(&self.x);
                    stagnant_iters = 0;
                } else {
                    stagnant_iters += 1;
                }

                // When polishing with second-order Newton, hand off early once NeDO's displacement
                // shrinks below tolerance or plateaus so we don't waste neural passes near the floor.
                if polish != NedoPolish::FixedIterations
                    && ((step_inf / scale < 0.25 * self.tol && res_inf < 1e-6)
                        || stagnant_iters >= 6)
                {
                    break;
                }
            }
            Ok(())
        })();

        self.nedo_runtime = Some(runtime);
        loop_res?;

        if monotone_guard && energy > best_energy {
            self.x = best_x;
            energy = best_energy;
            // Rolling back to `best_x` invalidates any `res_inf == 0.0` measured at the higher-energy
            // iterate so `FixedIterations` / polish re-evaluates the gradient at the actual returned `x`.
            early_stationary = false;
            if let Some(rt) = self.nedo_runtime.as_mut() {
                rt.history.clear_last_update();
            }
        }
        rep.energy_end = energy;

        if early_stationary {
            rep.converged = true;
            return Ok(rep);
        }

        match polish {
            NedoPolish::FixedIterations => {
                let g_final = self.gradient_ctx(&self.x, ctx)?;
                if g_final.iter().any(|v| !v.is_finite()) {
                    return Err(Refusal::new(
                        RefusalCode::NonFinite,
                        "NeDO final gradient is non-finite",
                    ));
                }
                rep.residual = max_abs_or_nan(&g_final);
                rep.nedo_fixed_budget = true;
                rep.converged = true;
                Ok(rep)
            }
            NedoPolish::ProjectedNewton => {
                let polish_rep = self.minimize_projected_newton(ctx)?;
                Ok(merge_nedo_and_polish(rep, polish_rep))
            }
            NedoPolish::TrustRegion => {
                let polish_rep = self.minimize_trust_region(ctx, 0.05, 0.5, 1e-12, 0)?;
                Ok(merge_nedo_and_polish(rep, polish_rep))
            }
        }
    }

    /// Multilevel coarse-subspace Vertex Block Descent (VBD): colored `3×3` vertex-block
    /// Gauss-Seidel sweeps interleaved with a smoothed-aggregation `k`-block dense Cholesky
    /// coarse correction, guaranteed penetration-free and energy-monotone, with optional exact
    /// second-order polish.
    fn minimize_subspace_vbd(
        &mut self,
        ctx: StepContext<'_>,
        cycles: usize,
        vbd_sweeps: usize,
        coarse_blocks: usize,
        polish: NedoPolish,
        is_followup_round: bool,
    ) -> Result<SolveReport, Refusal> {
        if !(1..=128).contains(&cycles) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("SubspaceVbd cycles {cycles} must lie in 1..=128"),
            ));
        }
        if !(1..=32).contains(&vbd_sweeps) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("SubspaceVbd vbd_sweeps {vbd_sweeps} must lie in 1..=32"),
            ));
        }
        if !(1..=MAX_COARSE_BLOCKS).contains(&coarse_blocks) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "SubspaceVbd coarse_blocks {coarse_blocks} must lie in 1..={MAX_COARSE_BLOCKS}"
                ),
            ));
        }

        self.last_timing = TelemetryTiming::default();
        let mut rep = SolveReport {
            energy_start: self.potential_ctx(&self.x, ctx)?,
            ..SolveReport::default()
        };
        let mut energy = rep.energy_start;
        if self.nfree == 0 {
            rep.converged = true;
            rep.energy_end = energy;
            return Ok(rep);
        }

        let need_vbd_rebuild = match &self.vbd_structure {
            None => true,
            Some((k_req, s)) => *k_req != coarse_blocks || s.num_verts != self.x.len(),
        };
        if need_vbd_rebuild {
            let built = Arc::new(VbdStructure::build(&self.model, &self.free, coarse_blocks));
            self.vbd_structure = Some((coarse_blocks, built));
        }
        let vbd = Arc::clone(&self.vbd_structure.as_ref().expect("vbd structure").1);

        // Energy-decreasing inertial predictor warm-start (round 0 of dynamic ImplicitEuler only).
        if !is_followup_round && let StepContext::ImplicitEuler { h, xt, .. } = ctx {
            let vel_target: Vec<Vec3> = self
                .x
                .iter()
                .zip(&self.v)
                .map(|(&xi, &vi)| xi + vi * h)
                .collect();
            for candidate_target in [&vel_target[..], xt] {
                let target_dx: Vec<Vec3> = candidate_target
                    .iter()
                    .zip(&self.x)
                    .enumerate()
                    .map(|(i, (&t, &cur))| {
                        Vec3::new(
                            if self.free[3 * i].is_some() {
                                t.x - cur.x
                            } else {
                                0.0
                            },
                            if self.free[3 * i + 1].is_some() {
                                t.y - cur.y
                            } else {
                                0.0
                            },
                            if self.free[3 * i + 2].is_some() {
                                t.z - cur.z
                            } else {
                                0.0
                            },
                        )
                    })
                    .collect();
                if target_dx.iter().all(|d| d.norm2() == 0.0) {
                    continue;
                }
                let (step_dx, _, _) = self.project_nedo_step(target_dx, ctx, None)?;
                let trial: Vec<Vec3> = self.x.iter().zip(&step_dx).map(|(&a, &b)| a + b).collect();
                if let Ok(trial_e) = self.potential_ctx(&trial, ctx)
                    && trial_e < energy
                {
                    self.x = trial;
                    energy = trial_e;
                }
            }
        }

        let scale = ctx.scale();
        let mut early_converged = false;
        let mut dx_buf = vec![Vec3::ZERO; self.x.len()];
        let mut trial_buf = vec![Vec3::ZERO; self.x.len()];

        for _cycle in 0..cycles {
            // 1. Pre-smoothing: colored Gauss-Seidel VBD sweeps.
            for _ in 0..vbd_sweeps {
                energy = self.vbd_colored_sweep(
                    ctx,
                    &vbd,
                    energy,
                    &mut dx_buf,
                    &mut trial_buf,
                    &mut rep,
                )?;
            }

            // 2. Multilevel coarse-subspace dense Cholesky correction (`3k × 3k`, `k <= 32`).
            energy = self.vbd_coarse_subspace_step(ctx, &vbd, energy, &mut trial_buf, &mut rep)?;

            // 3. Post-smoothing: colored Gauss-Seidel VBD sweeps.
            for _ in 0..vbd_sweeps {
                energy = self.vbd_colored_sweep(
                    ctx,
                    &vbd,
                    energy,
                    &mut dx_buf,
                    &mut trial_buf,
                    &mut rep,
                )?;
            }

            rep.nedo_iterations += 1;

            if let Some(c) = self.contact.as_mut()
                && c.escalate_barrier_if_crushed(&self.x)
            {
                energy = self.potential_ctx(&self.x, ctx)?;
            }

            if polish != NedoPolish::FixedIterations {
                let g_check = self.gradient_ctx(&self.x, ctx)?;
                let res_inf = max_abs_or_nan(&g_check);
                rep.residual = res_inf;
                if res_inf == 0.0 || (rep.last_step / scale < 0.25 * self.tol && res_inf < 1e-6) {
                    early_converged = res_inf == 0.0;
                    break;
                }
            }
        }

        rep.energy_end = energy;
        if early_converged {
            rep.converged = true;
            return Ok(rep);
        }

        match polish {
            NedoPolish::FixedIterations => {
                let g_final = self.gradient_ctx(&self.x, ctx)?;
                if g_final.iter().any(|v| !v.is_finite()) {
                    return Err(Refusal::new(
                        RefusalCode::NonFinite,
                        "SubspaceVbd final gradient is non-finite",
                    ));
                }
                rep.residual = max_abs_or_nan(&g_final);
                rep.nedo_fixed_budget = true;
                rep.converged = true;
                Ok(rep)
            }
            NedoPolish::ProjectedNewton => {
                let polish_rep = self.minimize_projected_newton(ctx)?;
                Ok(merge_nedo_and_polish(rep, polish_rep))
            }
            NedoPolish::TrustRegion => {
                let polish_rep = self.minimize_trust_region(ctx, 0.05, 0.5, 1e-12, 0)?;
                Ok(merge_nedo_and_polish(rep, polish_rep))
            }
        }
    }

    /// Executes one full colored Gauss-Seidel VBD sweep over `vbd.colors`, evaluating exact local
    /// incident element gradients and `3×3` SPD diagonal Hessians per vertex with per-color exact
    /// CCD, dihedral, strain-domain, and monotone energy safeguarding.
    fn vbd_colored_sweep(
        &mut self,
        ctx: StepContext<'_>,
        vbd: &VbdStructure,
        mut energy: f64,
        dx_buf: &mut [Vec3],
        trial_buf: &mut [Vec3],
        rep: &mut SolveReport,
    ) -> Result<f64, Refusal> {
        let dynamic = ctx.is_dynamic();
        let hess_scale = match ctx {
            StepContext::GeneralizedAlpha { params, .. } => params.elastic_weight(),
            _ => 1.0,
        };
        let inv_h2 = ctx.time_step().map_or(1.0, |h| 1.0 / (h * h));

        let contact_cache = if let Some(c) = &self.contact {
            let (ce, cg, cd) = c.gradient_and_diag3x3(&self.x, dynamic);
            if !ce.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "contact barrier is non-finite during VBD sweep",
                ));
            }
            Some((cg, cd))
        } else {
            None
        };

        for bucket in &vbd.colors {
            if bucket.is_empty() {
                continue;
            }
            let x_eval_buf = match ctx {
                StepContext::GeneralizedAlpha { x0, params, .. } => Some(
                    self.x
                        .iter()
                        .zip(x0)
                        .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            };
            let x_el = x_eval_buf.as_deref().unwrap_or(&self.x);

            dx_buf.fill(Vec3::ZERO);
            let mut max_raw = 0.0_f64;

            for &v in bucket {
                let mut gv = [0.0_f64; 3];
                let mut hv = [[0.0_f64; 3]; 3];

                // Inertia / static gravity
                let m = self.model.mass[v];
                match ctx {
                    StepContext::ImplicitEuler { xt, h, .. } => {
                        let cm = m / (h * h);
                        for k in 0..3 {
                            gv[k] += cm * (self.x[v][k] - xt[v][k]);
                            hv[k][k] += cm;
                        }
                    }
                    StepContext::GeneralizedAlpha { xt, h, params, .. } => {
                        let cm = params.mass_coeff(h) * m;
                        for k in 0..3 {
                            gv[k] += cm * (self.x[v][k] - xt[v][k]);
                            hv[k][k] += cm;
                        }
                    }
                    StepContext::Static => {
                        for k in 0..3 {
                            gv[k] -= m * self.gravity[k];
                        }
                    }
                }

                // Incident membrane triangles
                for &(ei, slot_u8) in &vbd.vert_membranes[v] {
                    let slot = slot_u8 as usize;
                    let mut l = self.eval_membrane_local(ei, x_el, dynamic, ctx.time_step());
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, 3);
                    }
                    let base = 3 * slot;
                    for r in 0..3 {
                        gv[r] += l.grad[base + r];
                        let row = (base + r) * 9 + base;
                        for c in 0..3 {
                            hv[r][c] += hess_scale * l.hess[row + c];
                        }
                    }
                }

                // Incident scalar hinges
                for &(hi, slot_u8) in &vbd.vert_hinges[v] {
                    let slot = slot_u8 as usize;
                    let mut l = self.model.hinge_local(hi, x_el);
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, 4);
                    }
                    let base = 3 * slot;
                    for r in 0..3 {
                        gv[r] += l.grad[base + r];
                        let row = (base + r) * 12 + base;
                        for c in 0..3 {
                            hv[r][c] += hess_scale * l.hess[row + c];
                        }
                    }
                }

                // Incident panel bending patches
                for &(pi, slot_u8) in &vbd.vert_panels[v] {
                    let slot = slot_u8 as usize;
                    let p_n = self.model.panel_bending_patches()[pi].v.len();
                    let ld = 3 * p_n;
                    let mut l = self
                        .plasticity
                        .as_ref()
                        .and_then(|field| field.local(pi, x_el, dynamic))
                        .unwrap_or_else(|| self.model.panel_patch_local(pi, x_el));
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, p_n);
                    }
                    let base = 3 * slot;
                    for r in 0..3 {
                        gv[r] += l.grad[base + r];
                        let row = (base + r) * ld + base;
                        for c in 0..3 {
                            hv[r][c] += hess_scale * l.hess[row + c];
                        }
                    }
                }

                // Incident elastic segments
                for &(ei, slot_u8) in &vbd.vert_elastics[v] {
                    let slot = slot_u8 as usize;
                    let mut l = self.model.elastics[ei].local(x_el);
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, 2);
                    }
                    let base = 3 * slot;
                    for r in 0..3 {
                        gv[r] += l.grad[base + r];
                        let row = (base + r) * 6 + base;
                        for c in 0..3 {
                            hv[r][c] += hess_scale * l.hess[row + c];
                        }
                    }
                }

                // Optional aerodynamic drag / Rayleigh damping
                if let Some(damping) = ctx.damping() {
                    for &(ei, slot_u8) in &vbd.vert_membranes[v] {
                        let e = &self.model.membranes[ei];
                        let base = 3 * (slot_u8 as usize);
                        if let Some(mut l) = damping.air_drag_local(ei, e.v, &self.x) {
                            if !l.psd {
                                project_psd_translation_free(&mut l.hess, 3);
                            }
                            for r in 0..3 {
                                gv[r] += l.grad[base + r];
                                let row = (base + r) * 9 + base;
                                for c in 0..3 {
                                    hv[r][c] += l.hess[row + c];
                                }
                            }
                        }
                        if let Some(mut l) =
                            damping.rayleigh_membrane_local(&self.model, ei, &self.x)
                        {
                            if !l.psd {
                                project_psd_translation_free(&mut l.hess, 3);
                            }
                            for r in 0..3 {
                                gv[r] += l.grad[base + r];
                                let row = (base + r) * 9 + base;
                                for c in 0..3 {
                                    hv[r][c] += l.hess[row + c];
                                }
                            }
                        }
                    }
                    for &(hi, slot_u8) in &vbd.vert_hinges[v] {
                        let base = 3 * (slot_u8 as usize);
                        if let Some(mut l) =
                            damping.rayleigh_bending_local(&self.model, hi, &self.x)
                        {
                            if !l.psd {
                                project_psd_translation_free(&mut l.hess, 4);
                            }
                            for r in 0..3 {
                                gv[r] += l.grad[base + r];
                                let row = (base + r) * 12 + base;
                                for c in 0..3 {
                                    hv[r][c] += l.hess[row + c];
                                }
                            }
                        }
                    }
                    for &(pi, slot_u8) in &vbd.vert_panels[v] {
                        let p_n = self.model.panel_bending_patches()[pi].v.len();
                        let ld = 3 * p_n;
                        let base = 3 * (slot_u8 as usize);
                        if let Some(mut l) = damping.rayleigh_panel_local(&self.model, pi, &self.x)
                        {
                            if !l.psd {
                                project_psd_translation_free(&mut l.hess, p_n);
                            }
                            for r in 0..3 {
                                gv[r] += l.grad[base + r];
                                let row = (base + r) * ld + base;
                                for c in 0..3 {
                                    hv[r][c] += l.hess[row + c];
                                }
                            }
                        }
                    }
                }

                // Cached active contact gradient + 3×3 block
                if let Some((cg, cd)) = &contact_cache {
                    gv[0] += cg[v].x;
                    gv[1] += cg[v].y;
                    gv[2] += cg[v].z;
                    for r in 0..3 {
                        for c in 0..3 {
                            hv[r][c] += cd[v][r][c];
                        }
                    }
                }

                // Restrict to free axes on partially pinned vertices.
                for r in 0..3 {
                    if self.free[3 * v + r].is_none() {
                        gv[r] = 0.0;
                        for c in 0..3 {
                            hv[r][c] = 0.0;
                            hv[c][r] = 0.0;
                        }
                        hv[r][r] = 1.0;
                    }
                }

                let floor = (m * inv_h2).max(1e-9);
                let step = sym3_solve_spd(hv, [-gv[0], -gv[1], -gv[2]], floor);
                let d = Vec3::new(
                    if self.free[3 * v].is_some() {
                        step[0]
                    } else {
                        0.0
                    },
                    if self.free[3 * v + 1].is_some() {
                        step[1]
                    } else {
                        0.0
                    },
                    if self.free[3 * v + 2].is_some() {
                        step[2]
                    } else {
                        0.0
                    },
                );
                max_raw = max_raw.max(d.x.abs()).max(d.y.abs()).max(d.z.abs());
                dx_buf[v] = d;
            }

            if max_raw == 0.0 {
                continue;
            }

            // Exact contact CCD + dihedral step cap for the color batch.
            let mut alpha = self
                .contact
                .as_ref()
                .map_or(1.0, |c| c.step_bound(&self.x, dx_buf));
            if !alpha.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "VBD color CCD step bound became non-finite",
                ));
            }
            let dih_alpha = self.dihedral_step_bound_dx(dx_buf, ctx);
            if dih_alpha < alpha {
                alpha = dih_alpha;
            }
            if alpha < 1.0 {
                rep.ccd_limited += 1;
            }

            // Monotone energy & characterized strain-domain backtracking on this color.
            for _ in 0..12 {
                trial_buf.copy_from_slice(&self.x);
                for &v in bucket {
                    trial_buf[v] += dx_buf[v] * alpha;
                }
                match self.potential_ctx(trial_buf, ctx) {
                    Ok(trial_e) if trial_e <= energy + 1e-12 * energy.abs().max(1.0) => {
                        self.x.copy_from_slice(trial_buf);
                        energy = trial_e;
                        rep.last_step = max_raw * alpha;
                        break;
                    }
                    Ok(_) => {
                        alpha *= 0.5;
                        rep.halvings += 1;
                    }
                    Err(err) if err.code == RefusalCode::OutOfRange => {
                        alpha *= 0.5;
                        rep.halvings += 1;
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        Ok(energy)
    }

    /// Assembles the smoothed-aggregation coarse gradient `g_c = Pᵀ g` and dense SPD coarse
    /// Hessian `H_c = Pᵀ H P` (`3k × 3k`, `k <= 32`) in `O(N + E + C)` time, solves via dense
    /// Cholesky, prolongates `dx = P q`, and accepts a penetration-free, energy-decreasing step.
    fn vbd_coarse_subspace_step(
        &mut self,
        ctx: StepContext<'_>,
        vbd: &VbdStructure,
        mut energy: f64,
        trial_buf: &mut [Vec3],
        rep: &mut SolveReport,
    ) -> Result<f64, Refusal> {
        let m = 3 * vbd.coarse_count;
        if m == 0 {
            return Ok(energy);
        }
        let x_eval_buf = match ctx {
            StepContext::GeneralizedAlpha { x0, params, .. } => Some(
                self.x
                    .iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        let x_el = x_eval_buf.as_deref().unwrap_or(&self.x);
        let dynamic = ctx.is_dynamic();
        let hess_scale = match ctx {
            StepContext::GeneralizedAlpha { params, .. } => params.elastic_weight(),
            _ => 1.0,
        };

        let mut g_c = vec![0.0_f64; m];
        let mut h_c = vec![0.0_f64; m * m];

        for (i, e) in self.model.membranes.iter().enumerate() {
            let mut l = self.eval_membrane_local(i, x_el, dynamic, ctx.time_step());
            if !l.psd {
                project_psd_translation_free(&mut l.hess, 3);
            }
            if hess_scale != 1.0 {
                for v in &mut l.hess {
                    *v *= hess_scale;
                }
            }
            vbd.accumulate_coarse_element(&e.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c);
        }
        for (i, h) in self.model.hinges.iter().enumerate() {
            let mut l = self.model.hinge_local(i, x_el);
            if !l.psd {
                project_psd_translation_free(&mut l.hess, 4);
            }
            if hess_scale != 1.0 {
                for v in &mut l.hess {
                    *v *= hess_scale;
                }
            }
            vbd.accumulate_coarse_element(&h.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c);
        }
        for (i, p) in self.model.panel_bending_patches().iter().enumerate() {
            let mut l = self
                .plasticity
                .as_ref()
                .and_then(|field| field.local(i, x_el, dynamic))
                .unwrap_or_else(|| self.model.panel_patch_local(i, x_el));
            if !l.psd {
                project_psd_translation_free(&mut l.hess, p.v.len());
            }
            if hess_scale != 1.0 {
                for v in &mut l.hess {
                    *v *= hess_scale;
                }
            }
            vbd.accumulate_coarse_element(&p.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c);
        }
        for e in &self.model.elastics {
            let mut l = e.local(x_el);
            if !l.psd {
                project_psd_translation_free(&mut l.hess, 2);
            }
            if hess_scale != 1.0 {
                for v in &mut l.hess {
                    *v *= hess_scale;
                }
            }
            vbd.accumulate_coarse_element(&e.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c);
        }
        if let Some(damping) = ctx.damping() {
            for (i, e) in self.model.membranes.iter().enumerate() {
                if let Some(mut l) = damping.air_drag_local(i, e.v, &self.x) {
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, 3);
                    }
                    vbd.accumulate_coarse_element(
                        &e.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c,
                    );
                }
                if let Some(mut l) = damping.rayleigh_membrane_local(&self.model, i, &self.x) {
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, 3);
                    }
                    vbd.accumulate_coarse_element(
                        &e.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c,
                    );
                }
            }
            for (i, h) in self.model.hinges.iter().enumerate() {
                if let Some(mut l) = damping.rayleigh_bending_local(&self.model, i, &self.x) {
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, 4);
                    }
                    vbd.accumulate_coarse_element(
                        &h.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c,
                    );
                }
            }
            for (i, patch) in self.model.panel_bending_patches().iter().enumerate() {
                if let Some(mut l) = damping.rayleigh_panel_local(&self.model, i, &self.x) {
                    if !l.psd {
                        project_psd_translation_free(&mut l.hess, patch.v.len());
                    }
                    vbd.accumulate_coarse_element(
                        &patch.v, &l.grad, &l.hess, &self.free, &mut g_c, &mut h_c,
                    );
                }
            }
        }
        for (i, &mass) in self.model.mass.iter().enumerate() {
            match ctx {
                StepContext::ImplicitEuler { xt, h, .. } => {
                    let cm = mass / (h * h);
                    let gv = [
                        cm * (self.x[i].x - xt[i].x),
                        cm * (self.x[i].y - xt[i].y),
                        cm * (self.x[i].z - xt[i].z),
                    ];
                    let hv = [[cm, 0.0, 0.0], [0.0, cm, 0.0], [0.0, 0.0, cm]];
                    vbd.accumulate_coarse_nodal(i, gv, hv, &self.free, &mut g_c, &mut h_c);
                }
                StepContext::GeneralizedAlpha { xt, h, params, .. } => {
                    let cm = params.mass_coeff(h) * mass;
                    let gv = [
                        cm * (self.x[i].x - xt[i].x),
                        cm * (self.x[i].y - xt[i].y),
                        cm * (self.x[i].z - xt[i].z),
                    ];
                    let hv = [[cm, 0.0, 0.0], [0.0, cm, 0.0], [0.0, 0.0, cm]];
                    vbd.accumulate_coarse_nodal(i, gv, hv, &self.free, &mut g_c, &mut h_c);
                }
                StepContext::Static => {
                    let gv = [
                        -mass * self.gravity.x,
                        -mass * self.gravity.y,
                        -mass * self.gravity.z,
                    ];
                    vbd.accumulate_coarse_nodal(
                        i,
                        gv,
                        [[0.0; 3]; 3],
                        &self.free,
                        &mut g_c,
                        &mut h_c,
                    );
                }
            }
        }
        if let Some(c) = &self.contact {
            let ce =
                c.accumulate_coarse_contact(&self.x, dynamic, vbd, &self.free, &mut g_c, &mut h_c);
            if !ce.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "contact barrier is non-finite during coarse subspace assembly",
                ));
            }
        }

        let rhs: Vec<f64> = g_c.iter().map(|&v| -v).collect();
        let Some(q) = dense_cholesky_solve(&h_c, &rhs, m) else {
            return Ok(energy);
        };
        let slope: f64 = g_c.iter().zip(&q).map(|(&g, &qi)| g * qi).sum();
        if !slope.is_finite() || slope >= 0.0 {
            return Ok(energy);
        }

        let dx = vbd.prolongate(&q, &self.free);
        let max_dx = dx.iter().fold(0.0_f64, |acc, d| {
            acc.max(d.x.abs()).max(d.y.abs()).max(d.z.abs())
        });
        if max_dx == 0.0 {
            return Ok(energy);
        }

        let mut alpha = self
            .contact
            .as_ref()
            .map_or(1.0, |c| c.step_bound(&self.x, &dx));
        if !alpha.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "coarse subspace CCD step bound became non-finite",
            ));
        }
        let dih_alpha = self.dihedral_step_bound_dx(&dx, ctx);
        if dih_alpha < alpha {
            alpha = dih_alpha;
        }
        if alpha < 1.0 {
            rep.ccd_limited += 1;
        }

        for _ in 0..16 {
            for ((dst, &xi), &di) in trial_buf.iter_mut().zip(&self.x).zip(&dx) {
                *dst = xi + di * alpha;
            }
            match self.potential_ctx(trial_buf, ctx) {
                Ok(trial_e) if trial_e <= energy + 1e-4 * alpha * slope => {
                    self.x.copy_from_slice(trial_buf);
                    energy = trial_e;
                    rep.last_step = max_dx * alpha;
                    break;
                }
                Ok(_) => {
                    alpha *= 0.5;
                    rep.halvings += 1;
                }
                Err(err) if err.code == RefusalCode::OutOfRange => {
                    alpha *= 0.5;
                    rep.halvings += 1;
                }
                Err(err) => return Err(err),
            }
        }
        Ok(energy)
    }

    /// Applies per-vertex DAT (when enabled), exact additive CCD (`Contact::step_bound`), and
    /// dihedral branch-cut capping to a candidate NeDO displacement `dx`.
    fn project_nedo_step(
        &self,
        dx: Vec<Vec3>,
        ctx: StepContext<'_>,
        dat_snapshot: Option<&DatSnapshot>,
    ) -> Result<(Vec<Vec3>, bool, bool), Refusal> {
        let mut clipped = false;
        let mut needs_refresh = false;
        let mut step_dx = if let (Some(c), Some(snap)) = (&self.contact, dat_snapshot) {
            let proj = snap.project(c, &self.x, &dx);
            clipped |= proj.clipped;
            needs_refresh |= proj.needs_refresh;
            let mut d = proj.applied_dx;
            // Re-enforce Dirichlet constraints: projecting onto a tilted separating plane can
            // otherwise inject a non-zero component along a fixed axis of a partially pinned vertex.
            for (i, di) in d.iter_mut().enumerate() {
                if self.free[3 * i].is_none() {
                    di.x = 0.0;
                }
                if self.free[3 * i + 1].is_none() {
                    di.y = 0.0;
                }
                if self.free[3 * i + 2].is_none() {
                    di.z = 0.0;
                }
            }
            d
        } else {
            dx
        };

        // Exact thickness-aware additive CCD certification + dihedral branch-cut guard.
        let ccd_alpha = self
            .contact
            .as_ref()
            .map_or(1.0, |c| c.step_bound(&self.x, &step_dx));
        if !ccd_alpha.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "NeDO CCD step bound became non-finite",
            ));
        }
        let dih_alpha = self.dihedral_step_bound_dx(&step_dx, ctx);
        let alpha = ccd_alpha.min(dih_alpha);
        if alpha < 1.0 {
            clipped = true;
            for d in &mut step_dx {
                *d = *d * alpha;
            }
        }
        Ok((step_dx, needs_refresh, clipped))
    }

    fn minimize_projected_newton(&mut self, ctx: StepContext<'_>) -> Result<SolveReport, Refusal> {
        self.last_timing = TelemetryTiming::default();
        let mut rep = SolveReport {
            energy_start: self.potential_ctx(&self.x, ctx)?,
            ..SolveReport::default()
        };
        let mut energy = rep.energy_start;
        if self.nfree == 0 {
            rep.converged = true;
            rep.energy_end = energy;
            return Ok(rep);
        }
        let scale = ctx.scale();
        // A static Hessian can retain free rigid modes. A loose linear residual could hide an
        // unsupported load in those modes, even when a cached dynamic factor is positive definite.
        let base_linear_tol = if ctx.is_dynamic() {
            PCG_TOL
        } else {
            LdltOptions::default().zero_pivot_rel
        };
        let adaptive_ilu = match self.newton_strategy {
            NewtonStrategy::AdaptiveIlu {
                pcg_iters,
                max_shifts,
            } => Some((pcg_iters, max_shifts)),
            _ => None,
        };
        let eta_max = if self.contact.is_some() {
            PCG_TOL
        } else {
            1e-2
        };
        let mut prev_grad_l2: Option<f64> = None;
        let mut ew_eta = eta_max;
        // Once a solve meets negative inertia it projects element Hessians to PSD, but re-probes
        // the exact Hessian with exponential backoff after consecutive full-step projected
        // iterations so buckled or wrinkled equilibria recover quadratic convergence once inside
        // a locally convex basin.
        let mut projecting = false;
        let mut projected_full_steps = 0usize;
        let mut exact_probe_interval = 4usize;
        let mut retried_exact_noop = false;
        let mut force_base_lin_tol = false;
        let mut force_exact_ldlt = false;
        let mut knit_local_precond: Option<(LdltFactor, usize)> = None;
        let mut prev_good_step = false;
        for it in 0..self.max_newton {
            let iter_adaptive_ilu = if force_exact_ldlt { None } else { adaptive_ilu };
            force_exact_ldlt = false;
            let mut iter_lin_tol: Option<f64> = None;
            let mut next_lin_tol = |g_vec: &[f64]| -> f64 {
                if let Some(t) = iter_lin_tol {
                    return t;
                }
                let t = if force_base_lin_tol || iter_adaptive_ilu.is_none() {
                    ew_eta = base_linear_tol;
                    base_linear_tol
                } else if adaptive_ilu.is_some() && ctx.is_dynamic() {
                    let gl2 = g_vec.iter().map(|v| v * v).sum::<f64>().sqrt();
                    if let Some(prev) = prev_grad_l2 {
                        ew_eta = eisenstat_walker(prev, gl2, ew_eta, 1e-8, eta_max, 0.9, 2.0);
                    }
                    prev_grad_l2 = Some(gl2);
                    ew_eta
                } else {
                    base_linear_tol
                };
                iter_lin_tol = Some(t);
                t
            };
            let split_knit = self.use_knit_1ring_precond(ctx) && iter_adaptive_ilu.is_none();
            let hess_scale = match ctx {
                StepContext::GeneralizedAlpha { params, .. } => params.elastic_weight(),
                _ => 1.0,
            };
            let mut iter_contact_blocks: Option<Vec<crate::contact::Block>> = None;
            // Exact Hessian first (quadratic convergence near a minimum); element blocks projected to
            // PSD only when the factorization reports negative inertia (plan §11.2). On `split_knit`,
            // while still far from convergence (`last_step >= 25 * tol * scale`), probe exact `Jet<6>`
            // at a wider cadence (`32` full steps) to avoid doomed exact probes during large-motion
            // contact transitions, while still re-probing immediately once entering the local basin.
            let knit_far = split_knit
                && projecting
                && rep.iterations > 0
                && rep.last_step >= 25.0 * self.tol * scale;
            let probe_needed = if knit_far {
                exact_probe_interval.max(32)
            } else {
                exact_probe_interval
            };
            let try_exact = !projecting || projected_full_steps >= probe_needed;
            let (mut g, mut a_mat, mut p, mut used_lin_tol) = if !try_exact {
                (Vec::new(), None, None, base_linear_tol)
            } else if split_knit {
                let t_asm = timing_now();
                let (g, m_mat, wings) = self.assemble_ctx_with_wings_and_contact(
                    &self.x,
                    ctx,
                    false,
                    true,
                    true,
                    Some(&mut iter_contact_blocks),
                );
                self.last_timing.assemble_ms += timing_elapsed_ms(t_asm);
                let lin_tol = next_lin_tol(&g);
                let p = self.solve_knit_2ring_preconditioned(
                    &m_mat,
                    &wings,
                    hess_scale,
                    &g,
                    false,
                    lin_tol,
                    self.tol * scale,
                    &mut knit_local_precond,
                    false,
                    64,
                    &mut rep,
                )?;
                if p.is_some() {
                    projecting = false;
                    projected_full_steps = 0;
                    exact_probe_interval = 4;
                } else if projecting {
                    exact_probe_interval = (exact_probe_interval * 2).min(16);
                    projected_full_steps = 0;
                }
                (g, Some(m_mat), p, lin_tol)
            } else {
                let t_asm = timing_now();
                let (g, a, _) = self.assemble_ctx_with_wings_and_contact(
                    &self.x,
                    ctx,
                    false,
                    true,
                    false,
                    Some(&mut iter_contact_blocks),
                );
                self.last_timing.assemble_ms += timing_elapsed_ms(t_asm);
                let lin_tol = next_lin_tol(&g);
                let t_fac = timing_now();
                let p = self.solve_newton_linear(
                    &a,
                    &g,
                    false,
                    lin_tol,
                    base_linear_tol,
                    iter_adaptive_ilu,
                    &mut rep,
                )?;
                self.last_timing.factor_ms += timing_elapsed_ms(t_fac);
                if p.is_some() {
                    projecting = false;
                    projected_full_steps = 0;
                    exact_probe_interval = 4;
                } else if projecting {
                    exact_probe_interval = (exact_probe_interval * 2).min(16);
                    projected_full_steps = 0;
                }
                (g, Some(a), p, lin_tol)
            };
            let mut newton_correction = true;
            if p.is_none() {
                if !projecting {
                    projecting = true;
                    projected_full_steps = 0;
                    exact_probe_interval = 4;
                }
                rep.projected_iterations += 1;
                if split_knit {
                    let t_asm = timing_now();
                    let (g2, m2, wings2) = self.assemble_ctx_with_wings_and_contact(
                        &self.x,
                        ctx,
                        true,
                        true,
                        true,
                        Some(&mut iter_contact_blocks),
                    );
                    self.last_timing.assemble_ms += timing_elapsed_ms(t_asm);
                    g = g2;
                    let lin_tol = next_lin_tol(&g);
                    used_lin_tol = lin_tol;
                    p = self.solve_knit_2ring_preconditioned(
                        &m2,
                        &wings2,
                        hess_scale,
                        &g,
                        true,
                        lin_tol,
                        self.tol * scale,
                        &mut knit_local_precond,
                        prev_good_step && !force_exact_ldlt,
                        32,
                        &mut rep,
                    )?;
                    if p.is_none() {
                        newton_correction = false;
                        if !ctx.is_dynamic() {
                            p = self.static_search_direction(&m2, &g, &mut rep)?;
                        }
                    }
                    a_mat = Some(m2);
                } else {
                    let t_asm = timing_now();
                    let (g2, a2, _) = self.assemble_ctx_with_wings_and_contact(
                        &self.x,
                        ctx,
                        true,
                        true,
                        false,
                        Some(&mut iter_contact_blocks),
                    );
                    self.last_timing.assemble_ms += timing_elapsed_ms(t_asm);
                    g = g2;
                    let lin_tol = next_lin_tol(&g);
                    used_lin_tol = lin_tol;
                    let t_fac = timing_now();
                    p = self.solve_newton_linear(
                        &a2,
                        &g,
                        true,
                        lin_tol,
                        base_linear_tol,
                        iter_adaptive_ilu,
                        &mut rep,
                    )?;
                    self.last_timing.factor_ms += timing_elapsed_ms(t_fac);
                    if p.is_none() {
                        newton_correction = false;
                        if !ctx.is_dynamic() {
                            p = self.static_search_direction(&a2, &g, &mut rep)?;
                        }
                    }
                    a_mat = Some(a2);
                }
            }
            // If neither bounded linear path succeeds, retain steepest descent.
            let mut p = p.unwrap_or_else(|| g.iter().map(|v| -v).collect());
            if g.iter().chain(&p).any(|v| !v.is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "Newton gradient or direction is non-finite",
                ));
            }
            let mut slope: f64 = g.iter().zip(&p).map(|(a, b)| a * b).sum();
            if slope.is_nan() || slope >= 0.0 {
                newton_correction = false;
                p = g.iter().map(|v| -v).collect();
                slope = -g.iter().map(|v| v * v).sum::<f64>();
            }
            let mut step = max_abs_or_nan(&p);
            rep.iterations = it + 1;
            rep.last_step = step;
            rep.residual = max_abs_or_nan(&g);
            // An inexact Eisenstat–Walker solve (used_lin_tol > base_linear_tol) is valid for
            // descent far from equilibrium, but cannot certify displacement convergence: stiff
            // membrane components can dominate ‖g‖₂ while leaving soft bending modes unsolved.
            // Re-solve at `base_linear_tol` before accepting convergence.
            if newton_correction
                && rep.residual > 0.0
                && step / scale < self.tol
                && used_lin_tol > base_linear_tol
                && let Some(a_cur) = a_mat.take()
            {
                ew_eta = base_linear_tol;
                used_lin_tol = base_linear_tol;
                let mut p_tight = self.solve_newton_linear(
                    &a_cur,
                    &g,
                    projecting,
                    base_linear_tol,
                    base_linear_tol,
                    adaptive_ilu,
                    &mut rep,
                )?;
                if p_tight.is_none() && !projecting {
                    projecting = true;
                    projected_full_steps = 0;
                    exact_probe_interval = 4;
                    rep.projected_iterations += 1;
                    let (g2, a2) = self.assemble_ctx(&self.x, ctx, true, true);
                    g = g2;
                    if g.iter().any(|v| !v.is_finite()) {
                        return Err(Refusal::new(
                            RefusalCode::NonFinite,
                            "Newton gradient is non-finite",
                        ));
                    }
                    rep.residual = max_abs_or_nan(&g);
                    p_tight = self.solve_newton_linear(
                        &a2,
                        &g,
                        true,
                        base_linear_tol,
                        base_linear_tol,
                        adaptive_ilu,
                        &mut rep,
                    )?;
                }
                if let Some(p_new) = p_tight {
                    if g.iter().chain(&p_new).any(|v| !v.is_finite()) {
                        return Err(Refusal::new(
                            RefusalCode::NonFinite,
                            "Newton gradient or direction is non-finite",
                        ));
                    }
                    let slope_new: f64 = g.iter().zip(&p_new).map(|(a, b)| a * b).sum();
                    if slope_new.is_finite() && slope_new < 0.0 {
                        p = p_new;
                        slope = slope_new;
                    } else {
                        newton_correction = false;
                        p = g.iter().map(|v| -v).collect();
                        slope = -g.iter().map(|v| v * v).sum::<f64>();
                    }
                } else {
                    newton_correction = false;
                    p = g.iter().map(|v| -v).collect();
                    slope = -g.iter().map(|v| v * v).sum::<f64>();
                }
                step = max_abs_or_nan(&p);
                rep.last_step = step;
            }
            drop(a_mat);
            // A gradient fallback can descend, but its norm is not a displacement error bound.
            // Exact zero gradient still certifies stationarity when the Hessian is singular.
            if (newton_correction || rep.residual == 0.0) && step / scale < self.tol {
                rep.converged = true;
                break;
            }
            // Never step through the body or another cloth layer: cap α by additive CCD.
            let t_ls = timing_now();
            let ccd_alpha = self.ccd_step_bound(&p);
            rep.ccd_limited += usize::from(ccd_alpha < 1.0);
            let mut alpha = ccd_alpha.min(self.dihedral_step_bound(&p, ctx));
            let mut accepted = false;
            let mut unchanged = false;
            let mut escalated = false;
            for _ in 0..50 {
                let trial = self.apply(&self.x, &p, alpha);
                let e = match self.potential_ctx(&trial, ctx) {
                    Ok(e) => e,
                    // A Newton trial may leave the characterized domain; treat it like an invalid
                    // line-search trial and shorten the step. The accepted state never extrapolates.
                    Err(e) if e.code == RefusalCode::OutOfRange => {
                        alpha *= 0.5;
                        rep.halvings += 1;
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                let armijo = e <= energy + 1e-4 * alpha * slope;
                let precision_step = !armijo && alpha == 1.0 && {
                    let energy_scale = self.energy_roundoff_scale(&self.x, &trial, ctx, energy, e);
                    let uncertainty = 16.0 * f64::EPSILON * energy_scale;
                    uncertainty.is_finite()
                        && -slope <= uncertainty
                        && (e - energy).abs() <= uncertainty
                        && {
                            let (trial_gradient, _) = self.assemble_ctx(&trial, ctx, false, false);
                            let trial_slope =
                                trial_gradient.iter().zip(&p).map(|(a, b)| a * b).sum();
                            let trial_residual = max_abs_or_nan(&trial_gradient);
                            trial_gradient.iter().all(|v| v.is_finite())
                                && roundoff_step(
                                    (energy, e, energy_scale),
                                    alpha,
                                    (slope, trial_slope),
                                    (rep.residual, trial_residual),
                                )
                        }
                };
                if armijo || precision_step {
                    unchanged = trial.iter().zip(&self.x).all(|(a, b)| {
                        a.x.to_bits() == b.x.to_bits()
                            && a.y.to_bits() == b.y.to_bits()
                            && a.z.to_bits() == b.z.to_bits()
                    });
                    self.x = trial;
                    energy = e;
                    rep.roundoff_steps += usize::from(precision_step);
                    if alpha < 0.25 {
                        ew_eta = (ew_eta * 0.1).max(1e-8);
                    }
                    if let Some(c) = self.contact.as_mut()
                        && c.escalate_barrier_if_crushed(&self.x)
                    {
                        energy = self.potential_ctx(&self.x, ctx)?;
                        self.precond = None;
                        knit_local_precond = None;
                        prev_grad_l2 = None;
                        ew_eta = eta_max;
                        escalated = true;
                    }
                    accepted = true;
                    break;
                }
                alpha *= 0.5;
                rep.halvings += 1;
            }
            self.last_timing.line_search_ms += timing_elapsed_ms(t_ls);
            if !accepted {
                rep.line_search_failures += 1;
                break;
            }
            prev_good_step = alpha == 1.0 && !escalated && !unchanged;
            if !prev_good_step {
                knit_local_precond = None;
            }
            if projecting {
                if alpha == 1.0 && !escalated && !unchanged {
                    projected_full_steps += 1;
                } else {
                    projected_full_steps = 0;
                }
            }
            if unchanged && !escalated {
                if used_lin_tol > base_linear_tol {
                    ew_eta = base_linear_tol;
                    prev_grad_l2 = None;
                    force_base_lin_tol = true;
                    continue;
                }
                if !retried_exact_noop
                    && (adaptive_ilu.is_some() || (self.pcg_iters > 0 && self.precond.is_some()))
                {
                    self.precond = None;
                    ew_eta = base_linear_tol;
                    prev_grad_l2 = None;
                    force_base_lin_tol = true;
                    force_exact_ldlt = true;
                    retried_exact_noop = true;
                    continue;
                }
                // The accepted step rounded bit-identically onto `self.x` at `base_linear_tol`
                // with no barrier escalation and (when enabled) after retrying with an exact LDLT
                // factorization; further iterations would replay the same factorization without
                // making progress. Stay fail-closed (NotConverged).
                break;
            } else {
                retried_exact_noop = false;
                force_base_lin_tol = false;
                force_exact_ldlt = false;
            }
        }
        rep.energy_end = energy;
        if !rep.converged {
            let (g, _) = self.assemble_ctx(&self.x, ctx, false, false);
            rep.residual = max_abs_or_nan(&g);
            let mut refusal = Refusal::new(
                RefusalCode::NotConverged,
                rep.unconverged("Newton", "line searches"),
            );
            refusal
                .repairs
                .extend(rep.crushed_contact(self.contact.as_ref()));
            refusal = refusal
                .repair(if ctx.is_dynamic() {
                    STALLED_STEP_REPAIR
                } else {
                    "check that the external loads have static support or increase the Newton iteration budget"
                })
                .repair("check the material domain and the garment start state");
            if let StepContext::GeneralizedAlpha { params, .. } = ctx
                && params.rho_inf > 0.0
                && self.contact.is_some()
            {
                refusal = refusal.repair(
                    "for Generalized-alpha with rho_inf > 0 on stiff contact transitions, reduce the time step or lower --rho-inf toward 0.0",
                );
            }
            return Err(refusal);
        }
        Ok(rep)
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_newton_linear(
        &mut self,
        a: &Csr,
        g: &[f64],
        projected: bool,
        linear_tolerance: f64,
        fallback_tolerance: f64,
        adaptive_ilu: Option<(usize, usize)>,
        rep: &mut SolveReport,
    ) -> Result<Option<Vec<f64>>, Refusal> {
        if let Some((ilu_pcg_iters, max_shifts)) = adaptive_ilu
            && ilu_pcg_iters > 0
            && let Ok((ilu, _shift)) = ilu0_spd_shifted(a, max_shifts)
        {
            let b: Vec<f64> = g.iter().map(|v| -v).collect();
            let n = b.len();
            match pcg(
                a,
                &b,
                |r: &[f64]| {
                    let mut z = vec![0.0; n];
                    ilu.apply(r, &mut z);
                    z
                },
                linear_tolerance,
                ilu_pcg_iters,
            ) {
                Ok((p, r)) => {
                    rep.pcg_iterations += r.iters;
                    return Ok(Some(p));
                }
                Err(PcgFailure::NegativeCurvature(k)) if !projected => {
                    rep.pcg_iterations += k;
                    return Ok(None);
                }
                Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                    rep.pcg_iterations += k;
                }
            }
        }
        self.newton_direction(a, g, projected, fallback_tolerance, rep)
    }

    /// Solves the true 2-ring knit Newton system `(M + hess_scale · ΔH_wings) p = −g` using the
    /// exact 1-ring + hinge Loewner-majorant supernodal LDLᵀ factor `M⁻¹` inside matrix-free PCG.
    ///
    /// On unprojected exact probes (`!projected`), negative inertia in `M` or negative curvature in
    /// the 2-ring operator immediately returns `Ok(None)` so the caller switches to projected SPD
    /// Gauss-Newton without wasting Krylov iterations. On projected steps (`projected`), `M` is
    /// guaranteed SPD by Loewner majorization (`M ≥ H_GN ≥ 0`), so any PCG budget exhaustion falls
    /// back safely to the strict descent direction `M⁻¹(−g)`.
    #[allow(clippy::too_many_arguments)]
    fn solve_knit_2ring_preconditioned(
        &mut self,
        m_mat: &Csr,
        wings: &KnitWingSplits,
        hess_scale: f64,
        g: &[f64],
        projected: bool,
        linear_tolerance: f64,
        step_tol_m: f64,
        local_precond: &mut Option<(LdltFactor, usize)>,
        allow_local_reuse: bool,
        exact_pcg_cap: usize,
        rep: &mut SolveReport,
    ) -> Result<Option<Vec<f64>>, Refusal> {
        let b: Vec<f64> = g.iter().map(|v| -v).collect();
        let n = b.len();
        if self.pcg_iters > 0
            && self.pattern_skip_knit_wings
            && let Some(f) = &self.precond
            && f.stats().n == n
        {
            let free = &self.free;
            let apply_2ring = |v: &[f64], out: &mut [f64]| {
                m_mat.spmv(v, out);
                wings.apply_add(free, v, out, hess_scale);
            };
            match pcg_matvec(
                n,
                apply_2ring,
                &b,
                |r: &[f64]| f.solve(r),
                linear_tolerance,
                self.pcg_iters,
            ) {
                Ok((p, pcg_rep)) => {
                    rep.pcg_iterations += pcg_rep.iters;
                    return Ok(Some(p));
                }
                Err(PcgFailure::NegativeCurvature(k)) if !projected => {
                    rep.pcg_iterations += k;
                    return Ok(None);
                }
                Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                    rep.pcg_iterations += k;
                }
            }
        }
        // Within one projected Newton solve, reuse the 1-ring+hinge `M_1ring` LDLᵀ factor across
        // up to 10 consecutive full-step iterates as a preconditioner for the EXACT CURRENT 2-ring
        // operator `H_2ring(x_k) = M_current + ΔH_wings_current`.
        let hv_cell = std::cell::Cell::new(0.0_f64);
        let ps_cell = std::cell::Cell::new(0.0_f64);
        if projected
            && allow_local_reuse
            && !wings.is_empty()
            && self.pattern_skip_knit_wings
            && let Some((f, age)) = local_precond.as_mut()
            && *age < 10
            && f.stats().n == n
        {
            let free = &self.free;
            let apply_2ring = |v: &[f64], out: &mut [f64]| {
                let t = timing_now();
                m_mat.spmv(v, out);
                wings.apply_add(free, v, out, hess_scale);
                hv_cell.set(hv_cell.get() + timing_elapsed_ms(t));
            };
            let inexact_tol = linear_tolerance.max(3e-2);
            let res = pcg_matvec_inexact_spd(
                n,
                apply_2ring,
                &b,
                |r: &[f64]| {
                    let t = timing_now();
                    let z = f.solve(r);
                    ps_cell.set(ps_cell.get() + timing_elapsed_ms(t));
                    z
                },
                inexact_tol,
                6,
            );
            self.last_timing.hv_ms += hv_cell.replace(0.0);
            self.last_timing.precond_solve_ms += ps_cell.replace(0.0);
            match res {
                Ok((p, pcg_rep)) => {
                    rep.pcg_iterations += pcg_rep.iters;
                    let step_inf = max_abs_or_nan(&p);
                    if pcg_rep.rel_residual <= 0.20 && step_inf >= 2.0 * step_tol_m {
                        *age += 1;
                        return Ok(Some(p));
                    }
                    if pcg_rep.rel_residual <= linear_tolerance {
                        *age += 1;
                        return Ok(Some(p));
                    }
                }
                Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                    rep.pcg_iterations += k;
                }
            }
        }
        let t_fac = timing_now();
        let sym = self.symbolic_with_wings(m_mat, true)?;
        rep.factorizations += 1;
        let fac_res = sym.factor(m_mat, &LdltOptions::default());
        self.last_timing.factor_ms += timing_elapsed_ms(t_fac);
        let factor = match fac_res {
            Ok(f) if f.inertia().negative == 0 => {
                self.last_timing.last_l_nnz = f.stats().nnz_l;
                f
            }
            Err(_) if projected => {
                *local_precond = None;
                let free = &self.free;
                let apply_2ring = |v: &[f64], out: &mut [f64]| {
                    let t = timing_now();
                    m_mat.spmv(v, out);
                    wings.apply_add(free, v, out, hess_scale);
                    hv_cell.set(hv_cell.get() + timing_elapsed_ms(t));
                };
                let res = pcg_matvec(
                    n,
                    apply_2ring,
                    &b,
                    |r: &[f64]| r.to_vec(),
                    LdltOptions::default().zero_pivot_rel,
                    n.min(32),
                );
                self.last_timing.hv_ms += hv_cell.replace(0.0);
                return Ok(match res {
                    Ok((p, pcg_rep)) => {
                        rep.pcg_iterations += pcg_rep.iters;
                        Some(p)
                    }
                    Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                        rep.pcg_iterations += k;
                        None
                    }
                });
            }
            _ => return Ok(None),
        };
        if wings.is_empty() {
            let t = timing_now();
            let p = factor.solve(&b);
            self.last_timing.precond_solve_ms += timing_elapsed_ms(t);
            if self.pcg_iters > 0 {
                self.precond = Some(Arc::new(factor));
            } else if projected {
                *local_precond = Some((factor, 0));
            }
            return Ok(Some(p));
        }
        let free = &self.free;
        let apply_2ring = |v: &[f64], out: &mut [f64]| {
            let t = timing_now();
            m_mat.spmv(v, out);
            wings.apply_add(free, v, out, hess_scale);
            hv_cell.set(hv_cell.get() + timing_elapsed_ms(t));
        };
        if projected {
            let inexact_tol = linear_tolerance.max(3e-2);
            let res = pcg_matvec_inexact_spd(
                n,
                apply_2ring,
                &b,
                |r: &[f64]| {
                    let t = timing_now();
                    let z = factor.solve(r);
                    ps_cell.set(ps_cell.get() + timing_elapsed_ms(t));
                    z
                },
                inexact_tol,
                4,
            );
            let out = match res {
                Ok((p, pcg_rep)) => {
                    rep.pcg_iterations += pcg_rep.iters;
                    let p_out = if max_abs_or_nan(&p) < step_tol_m
                        && pcg_rep.rel_residual > linear_tolerance
                    {
                        match pcg_matvec(
                            n,
                            apply_2ring,
                            &b,
                            |r: &[f64]| {
                                let t = timing_now();
                                let z = factor.solve(r);
                                ps_cell.set(ps_cell.get() + timing_elapsed_ms(t));
                                z
                            },
                            linear_tolerance,
                            48,
                        ) {
                            Ok((p_tight, r_tight)) => {
                                rep.pcg_iterations += r_tight.iters;
                                p_tight
                            }
                            Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                                rep.pcg_iterations += k;
                                p
                            }
                        }
                    } else {
                        p
                    };
                    if self.pcg_iters > 0 {
                        self.precond = Some(Arc::new(factor));
                    } else {
                        *local_precond = Some((factor, 0));
                    }
                    Ok(Some(p_out))
                }
                Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                    rep.pcg_iterations += k;
                    rep.knit_precond_fallbacks += 1;
                    let t = timing_now();
                    let p = factor.solve(&b);
                    ps_cell.set(ps_cell.get() + timing_elapsed_ms(t));
                    if self.pcg_iters > 0 {
                        self.precond = Some(Arc::new(factor));
                    } else {
                        *local_precond = Some((factor, 0));
                    }
                    Ok(Some(p))
                }
            };
            self.last_timing.hv_ms += hv_cell.replace(0.0);
            self.last_timing.precond_solve_ms += ps_cell.replace(0.0);
            return out;
        }
        let pcg_res = pcg_matvec(
            n,
            apply_2ring,
            &b,
            |r: &[f64]| {
                let t = timing_now();
                let z = factor.solve(r);
                ps_cell.set(ps_cell.get() + timing_elapsed_ms(t));
                z
            },
            linear_tolerance,
            exact_pcg_cap,
        );
        self.last_timing.hv_ms += hv_cell.replace(0.0);
        self.last_timing.precond_solve_ms += ps_cell.replace(0.0);
        match pcg_res {
            Ok((p, pcg_rep)) => {
                rep.pcg_iterations += pcg_rep.iters;
                if self.pcg_iters > 0 {
                    self.precond = Some(Arc::new(factor));
                }
                Ok(Some(p))
            }
            Err(PcgFailure::NegativeCurvature(k)) if !projected => {
                rep.pcg_iterations += k;
                Ok(None)
            }
            Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                rep.pcg_iterations += k;
                if projected {
                    rep.knit_precond_fallbacks += 1;
                    let p = factor.solve(&b);
                    if self.pcg_iters > 0 {
                        self.precond = Some(Arc::new(factor));
                    } else {
                        *local_precond = Some((factor, 0));
                    }
                    Ok(Some(p))
                } else {
                    Ok(None)
                }
            }
        }
    }

    /// Trust-region Newton with Steihaug–Toint truncated CG on the exact unprojected Hessian.
    fn minimize_trust_region(
        &mut self,
        ctx: StepContext<'_>,
        initial_radius: f64,
        max_radius: f64,
        min_radius: f64,
        cg_iters: usize,
    ) -> Result<SolveReport, Refusal> {
        if !(initial_radius.is_finite()
            && max_radius.is_finite()
            && min_radius.is_finite()
            && min_radius > 0.0
            && initial_radius >= min_radius
            && max_radius >= initial_radius)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "trust-region radii must be finite with 0 < min_radius <= initial_radius <= max_radius",
            ));
        }
        self.last_timing = TelemetryTiming::default();
        let mut rep = SolveReport {
            energy_start: self.potential_ctx(&self.x, ctx)?,
            ..SolveReport::default()
        };
        let mut energy = rep.energy_start;
        if self.nfree == 0 {
            rep.converged = true;
            rep.energy_end = energy;
            return Ok(rep);
        }
        let scale = ctx.scale();
        let lin_tol = if ctx.is_dynamic() {
            PCG_TOL
        } else {
            LdltOptions::default().zero_pivot_rel
        };
        let mut delta = initial_radius;
        let max_cg = if cg_iters == 0 {
            2 * self.nfree.max(32)
        } else {
            cg_iters
        };
        for it in 0..self.max_newton {
            let (g, h_mat) = self.assemble_ctx(&self.x, ctx, false, false);
            if g.iter().any(|v| !v.is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "trust-region gradient is non-finite",
                ));
            }
            let res_inf = max_abs_or_nan(&g);
            rep.iterations = it + 1;
            rep.residual = res_inf;
            if res_inf == 0.0 {
                rep.last_step = 0.0;
                rep.converged = true;
                break;
            }
            let out = steihaug_cg(
                &h_mat,
                &g,
                SteihaugConfig {
                    radius: delta,
                    rel_tol: lin_tol,
                    max_iters: max_cg,
                },
            );
            rep.pcg_iterations += out.matvecs;
            if out.step.iter().any(|v| !v.is_finite()) || !out.model_decrease.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "trust-region step or model decrease is non-finite",
                ));
            }
            let mut p = out.step;
            let mut model_decrease = out.model_decrease;
            let step_inf = max_abs_or_nan(&p);
            rep.last_step = step_inf;
            let newton_accurate = out.interior_converged || {
                let mut hp = vec![0.0; self.nfree];
                h_mat.spmv(&p, &mut hp);
                let r_norm = hp
                    .iter()
                    .zip(&g)
                    .map(|(a, b)| (a + b) * (a + b))
                    .sum::<f64>()
                    .sqrt();
                let g_norm = g.iter().map(|v| v * v).sum::<f64>().sqrt();
                g_norm == 0.0 || (r_norm.is_finite() && r_norm <= lin_tol * g_norm)
            };
            if newton_accurate
                && !out.hit_boundary
                && !out.negative_curvature
                && step_inf / scale < self.tol
            {
                rep.converged = true;
                break;
            }
            let ccd_alpha = self.ccd_step_bound(&p);
            rep.ccd_limited += usize::from(ccd_alpha < 1.0);
            let step_alpha = ccd_alpha.min(self.dihedral_step_bound(&p, ctx));
            if step_alpha < 1.0 {
                for v in &mut p {
                    *v *= step_alpha;
                }
                let mut hp = vec![0.0; self.nfree];
                h_mat.spmv(&p, &mut hp);
                let gp: f64 = g.iter().zip(&p).map(|(a, b)| a * b).sum();
                let php: f64 = p.iter().zip(&hp).map(|(a, b)| a * b).sum();
                model_decrease = -gp - 0.5 * php;
            }
            let p_norm = p.iter().map(|v| v * v).sum::<f64>().sqrt();
            let trial = self.apply(&self.x, &p, 1.0);
            let trial_energy = match self.potential_ctx(&trial, ctx) {
                Ok(e) => e,
                Err(e) if e.code == RefusalCode::OutOfRange => {
                    delta = if p_norm > 0.0 {
                        (0.25 * delta).min(0.25 * p_norm)
                    } else {
                        0.25 * delta
                    };
                    rep.halvings += 1;
                    if delta < min_radius {
                        rep.line_search_failures += 1;
                        break;
                    }
                    continue;
                }
                Err(e) => return Err(e),
            };
            let actual = energy - trial_energy;
            let rho = if model_decrease > 0.0 {
                actual / model_decrease
            } else {
                -1.0
            };
            let slope: f64 = g.iter().zip(&p).map(|(a, b)| a * b).sum();
            let precision_step = !(rho > 1e-4 && model_decrease > 0.0)
                && step_alpha == 1.0
                && !out.hit_boundary
                && {
                    let energy_scale =
                        self.energy_roundoff_scale(&self.x, &trial, ctx, energy, trial_energy);
                    let uncertainty = 16.0 * f64::EPSILON * energy_scale;
                    uncertainty.is_finite()
                        && -slope <= uncertainty
                        && (trial_energy - energy).abs() <= uncertainty
                        && {
                            let (tg, _) = self.assemble_ctx(&trial, ctx, false, false);
                            let tslope = tg.iter().zip(&p).map(|(a, b)| a * b).sum();
                            let tres = max_abs_or_nan(&tg);
                            tg.iter().all(|v| v.is_finite())
                                && roundoff_step(
                                    (energy, trial_energy, energy_scale),
                                    1.0,
                                    (slope, tslope),
                                    (res_inf, tres),
                                )
                        }
                };
            let accepted = (rho > 1e-4 && model_decrease > 0.0) || precision_step;
            if !accepted {
                // Shrink relative to the actual rejected step norm so an interior or CCD-clipped
                // rejection immediately constrains the next Steihaug solve instead of spinning.
                delta = if p_norm > 0.0 {
                    (0.25 * delta).min(0.25 * p_norm)
                } else {
                    0.25 * delta
                };
                rep.halvings += 1;
            } else if rho < 0.25 && !precision_step {
                delta = (0.25 * delta).max(min_radius);
                rep.halvings += 1;
            } else if rho > 0.75 && out.hit_boundary && step_alpha == 1.0 {
                delta = (2.0 * delta).min(max_radius);
            }
            if accepted {
                self.x = trial;
                energy = trial_energy;
                rep.roundoff_steps += usize::from(precision_step);
                if let Some(c) = self.contact.as_mut()
                    && c.escalate_barrier_if_crushed(&self.x)
                {
                    energy = self.potential_ctx(&self.x, ctx)?;
                    delta = delta.max(initial_radius);
                }
            } else if delta < min_radius {
                rep.line_search_failures += 1;
                break;
            }
        }
        rep.energy_end = energy;
        if !rep.converged {
            let (g, _) = self.assemble_ctx(&self.x, ctx, false, false);
            rep.residual = max_abs_or_nan(&g);
            let mut refusal = Refusal::new(
                RefusalCode::NotConverged,
                rep.unconverged("trust-region Newton", "steps"),
            );
            refusal
                .repairs
                .extend(rep.crushed_contact(self.contact.as_ref()));
            refusal = refusal
                .repair(if ctx.is_dynamic() {
                    STALLED_STEP_REPAIR
                } else {
                    "check that the external loads have static support or increase the Newton iteration budget"
                })
                .repair("check the material domain and the garment start state");
            if let StepContext::GeneralizedAlpha { params, .. } = ctx
                && params.rho_inf > 0.0
                && self.contact.is_some()
            {
                refusal = refusal.repair(
                    "for Generalized-alpha with rho_inf > 0 on stiff contact transitions, reduce the time step or lower --rho-inf toward 0.0",
                );
            }
            return Err(refusal);
        }
        Ok(rep)
    }

    // A free static garment can carry a gravity load in a rigid null mode before reaching its
    // support. Raw gradient descent couples that motion to the stiffest elastic mode's line-search
    // scale. A shifted projected system provides a descent direction without changing the energy,
    // pinning a vertex or advancing time. It is never a Newton displacement convergence certificate.
    fn static_search_direction(
        &mut self,
        a: &Csr,
        g: &[f64],
        rep: &mut SolveReport,
    ) -> Result<Option<Vec<f64>>, Refusal> {
        if (0..self.nfree).any(|i| !a.get(i, i).is_finite()) {
            return Ok(None);
        }
        let scale = (0..self.nfree)
            .map(|i| a.get(i, i).abs())
            .fold(0.0_f64, f64::max);
        let shift = f64::EPSILON.sqrt() * scale;
        if !shift.is_finite() || shift <= 0.0 {
            return Ok(None);
        }
        let mut shifted = a.clone();
        let mut offset = 0;
        for i in 0..self.nfree {
            let (cols, _) = a.row(i);
            if let Ok(diagonal) = cols.binary_search(&i) {
                shifted.values_mut()[offset + diagonal] += shift;
            }
            offset += cols.len();
        }
        let sym = self.symbolic(&shifted)?;
        rep.factorizations += 1;
        Ok(match sym.factor(&shifted, &LdltOptions::default()) {
            Ok(f) if f.inertia().negative == 0 => {
                Some(f.solve(&g.iter().map(|v| -v).collect::<Vec<_>>()))
            }
            _ => None,
        })
    }

    /// A Newton direction, or `None` when the bounded linear solves cannot produce one. With
    /// [`Solver::pcg_iters`], conjugate gradients preconditioned by the last positive-definite factor go
    /// first (Newton-CG): a direction of negative curvature in an exact Hessian is `None` without a
    /// factorization, since the caller then projects; a converged one is a descent direction even where
    /// the Hessian is indefinite elsewhere; anything else falls back to factorizing `A`. A singular
    /// projected system gets at most 32 unpreconditioned CG iterations, admitted only at the direct
    /// solver's relative rank tolerance. This can resolve a compatible gradient without pinning free
    /// rigid modes or treating force magnitude as a displacement.
    fn newton_direction(
        &mut self,
        a: &Csr,
        g: &[f64],
        projected: bool,
        linear_tolerance: f64,
        rep: &mut SolveReport,
    ) -> Result<Option<Vec<f64>>, Refusal> {
        let b: Vec<f64> = g.iter().map(|v| -v).collect();
        if self.pcg_iters > 0
            && let Some(f) = &self.precond
            && f.stats().n == b.len()
        {
            match pcg(
                a,
                &b,
                |r: &[f64]| f.solve(r),
                linear_tolerance,
                self.pcg_iters,
            ) {
                Ok((p, r)) => {
                    rep.pcg_iterations += r.iters;
                    return Ok(Some(p));
                }
                Err(PcgFailure::NegativeCurvature(k)) if !projected => {
                    rep.pcg_iterations += k;
                    return Ok(None);
                }
                Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                    rep.pcg_iterations += k;
                }
            }
        }
        let sym = self.symbolic(a)?;
        rep.factorizations += 1;
        Ok(match sym.factor(a, &LdltOptions::default()) {
            Ok(f) if f.inertia().negative == 0 => {
                self.last_timing.last_l_nnz = f.stats().nnz_l;
                let p = f.solve(&b);
                if self.pcg_iters > 0 {
                    self.precond = Some(Arc::new(f));
                }
                Some(p)
            }
            Err(_) if projected => {
                match pcg(
                    a,
                    &b,
                    |r: &[f64]| r.to_vec(),
                    LdltOptions::default().zero_pivot_rel,
                    self.nfree.min(32),
                ) {
                    Ok((p, r)) => {
                        rep.pcg_iterations += r.iters;
                        Some(p)
                    }
                    Err(PcgFailure::NegativeCurvature(k) | PcgFailure::NotConverged(k)) => {
                        rep.pcg_iterations += k;
                        None
                    }
                }
            }
            _ => None,
        })
    }

    /// One implicit-Euler step of size `h` (s).
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] for a non-positive step; [`RefusalCode::NonFinite`] when the state
    /// becomes non-finite; [`RefusalCode::NotConverged`] for a stalled solve. Refusals preserve
    /// positions, velocity, contact lag and linear-solver caches.
    pub fn step(&mut self, h: f64) -> Result<SolveReport, Refusal> {
        self.step_at_body(h, None)
    }

    /// Refuses fail-closed if any hinge carries a non-zero authored rest dihedral angle `θ₀`
    /// while [`BendingModel::Quadratic`] is selected (quadratic bending ignores `rest_angle`),
    /// or if [`BendingModel::DiscreteShells`] is requested on a mesh using orthotropic
    /// panel-bending patches (which replace scalar hinges and do not implement discrete shells).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] when the requested bending model would be silently ignored.
    pub fn check_bending_model(&self) -> Result<(), Refusal> {
        if self.model.bending_model == BendingModel::Quadratic
            && self.model.hinges.iter().any(|h| h.rest_angle != 0.0)
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "authored crease/pleat rest angles require BendingModel::DiscreteShells",
            )
            .repair("Enable --bending-model discrete-shells (or BendingModel::DiscreteShells) to simulate pressed creases and pleats."));
        }
        if self.model.bending_model == BendingModel::DiscreteShells
            && !self.model.panel_bending_patches().is_empty()
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "orthotropic panel-bending patches do not implement BendingModel::DiscreteShells",
            )
            .repair("Use BendingModel::Quadratic with orthotropic characterized bending materials, or use an isotropic scalar bending law with DiscreteShells."));
        }
        Ok(())
    }

    /// Refuses fail-closed when the requested bending or compression formulation would be
    /// silently bypassed by the bound constitutive law (orthotropic panel-bending patches
    /// or membrane plasticity).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] on an incompatible constitutive combination.
    pub fn check_constitutive_models(&self) -> Result<(), Refusal> {
        self.check_bending_model()?;
        if self.model.compression_model == CompressionModel::Principal
            && self.membrane_plasticity.is_some()
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "membrane plasticity does not implement CompressionModel::Principal",
            )
            .repair("Use CompressionModel::AxisAligned with membrane plasticity, or remove the plastic law to use Principal compression softening."));
        }
        if self.damping.rayleigh_bending_s > 0.0
            && self
                .model
                .panel_bending
                .as_ref()
                .is_some_and(|p| p.knit_laws.is_some())
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "Rayleigh bending damping does not implement asymmetric knit bending panels",
            )
            .repair("Set rayleigh_bending_s = 0.0 when using AsymmetricKnitBending panels."));
        }
        Ok(())
    }

    // Prescribed body motion is admitted transactionally by motion::advance_body. Newton sees
    // the endpoint collider, while friction measures displacement from its previous coordinates.
    pub(crate) fn step_at_body(
        &mut self,
        h: f64,
        body_start: Option<&Contact>,
    ) -> Result<SolveReport, Refusal> {
        self.check_liquid_mass()?;
        self.model.check_attached_mass()?;
        self.check_constitutive_models()?;
        if self.relaxation.is_some()
            || self.plasticity.is_some()
            || self.membrane_plasticity.is_some()
            || self.knit_hysteresis.is_some()
        {
            if self.integrator != TimeIntegrator::ImplicitEuler {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    "Generalized-alpha integration is not admitted for backward-Euler material-history fields; use TimeIntegrator::ImplicitEuler",
                ));
            }
            return self.relaxing_step(h, body_start, None);
        }
        self.run_transactional_trial(|trial| trial.step_inner(h, body_start))
    }

    /// [`Solver::step_at_body`] whose Newton solve starts from `guess` (fixed components keep their
    /// positions) instead of the accepted positions; the inertia predictor, velocities and friction
    /// lag still come from the accepted state. The caller must have admitted `guess` against the
    /// body at the step's end (a barrier-infeasible start refuses like any other). Implicit-Euler
    /// material histories advance only after convergence; Generalized-alpha still refuses those
    /// history laws, but can seed its elastic solve without changing accepted acceleration.
    ///
    /// # Errors
    /// As [`Solver::step_at_body`], and a guess whose length is not the vertex count.
    pub(crate) fn step_at_body_with_guess(
        &mut self,
        h: f64,
        body_start: Option<&Contact>,
        guess: &[Vec3],
    ) -> Result<SolveReport, Refusal> {
        if guess.len() != self.x.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "step warm-start length must match vertex count",
            ));
        }
        self.check_liquid_mass()?;
        self.model.check_attached_mass()?;
        self.check_constitutive_models()?;
        self.check_integrator_history()?;
        if self.relaxation.is_some()
            || self.plasticity.is_some()
            || self.membrane_plasticity.is_some()
            || self.knit_hysteresis.is_some()
        {
            return self.relaxing_step(h, body_start, Some(guess));
        }
        self.run_transactional_trial(|trial| {
            trial.step_inner_with_guess(h, body_start, Some(guess))
        })
    }

    /// Clones `self` transactionally for one trial step while transferring reusable ephemeral
    /// [`crate::nedo::NedoScratch`] buffers without copying or reallocating megabytes per step.
    fn run_transactional_trial(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<SolveReport, Refusal>,
    ) -> Result<SolveReport, Refusal> {
        let scratch = self
            .nedo_runtime
            .as_mut()
            .map(|rt| std::mem::take(&mut rt.scratch));
        let mut trial = self.clone();
        if let (Some(s), Some(rt)) = (scratch, trial.nedo_runtime.as_mut()) {
            rt.scratch = s;
        }
        let report = match f(&mut trial) {
            Ok(rep) => rep,
            Err(e) => {
                if let (Some(src), Some(dst)) =
                    (trial.nedo_runtime.as_mut(), self.nedo_runtime.as_mut())
                {
                    dst.scratch = std::mem::take(&mut src.scratch);
                }
                return Err(e);
            }
        };
        if trial.v.iter().any(|v| !v.is_finite()) || trial.a.iter().any(|a| !a.is_finite()) {
            if let (Some(src), Some(dst)) =
                (trial.nedo_runtime.as_mut(), self.nedo_runtime.as_mut())
            {
                dst.scratch = std::mem::take(&mut src.scratch);
            }
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "the cloth velocity or acceleration became non-finite",
            ));
        }
        *self = trial;
        Ok(report)
    }

    /// `guess` with every fixed component put back at the current position: the positions a
    /// guessed step actually starts from.
    pub(crate) fn keep_fixed(&self, guess: &[Vec3]) -> Vec<Vec3> {
        guess
            .iter()
            .zip(&self.x)
            .enumerate()
            .map(|(i, (g, x))| {
                Vec3::new(
                    if self.free[3 * i].is_some() { g.x } else { x.x },
                    if self.free[3 * i + 1].is_some() {
                        g.y
                    } else {
                        x.y
                    },
                    if self.free[3 * i + 2].is_some() {
                        g.z
                    } else {
                        x.z
                    },
                )
            })
            .collect()
    }

    /// Implicit-Euler (or configured [`TimeIntegrator`]) step from the accepted physical state
    /// `self.x` (`x_n`), optionally seeding free DOFs of the Newton minimizer at `guess` without
    /// altering `x_n` in the inertia predictor or post-step velocity. Material histories remain
    /// frozen until the endpoint converges. Falls back to `step` when contact or finite-angle
    /// bending is active.
    pub(crate) fn step_with_guess(
        &mut self,
        h: f64,
        guess: Option<&[Vec3]>,
    ) -> Result<SolveReport, Refusal> {
        if guess.is_none()
            || self.contact.is_some()
            || self.model.bending_model == BendingModel::DiscreteShells
            || self.damping.rayleigh_bending_s > 0.0
        {
            return self.step_at_body(h, None);
        }
        self.check_liquid_mass()?;
        self.model.check_attached_mass()?;
        self.check_constitutive_models()?;
        if self.relaxation.is_some()
            || self.plasticity.is_some()
            || self.membrane_plasticity.is_some()
            || self.knit_hysteresis.is_some()
        {
            if self.integrator != TimeIntegrator::ImplicitEuler {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    "Generalized-alpha integration is not admitted for backward-Euler material-history fields; use TimeIntegrator::ImplicitEuler",
                ));
            }
            return self.relaxing_step(h, None, guess);
        }
        self.run_transactional_trial(|trial| trial.step_inner_with_guess(h, None, guess))
    }

    /// Warm-start a contact-free prescribed-holder step after the caller updates fixed positions.
    /// `accepted_positions` is the complete pose captured immediately before that boundary update;
    /// every free component must still equal it. Validate that physical source pose, rather than
    /// mistaking the mixed old-free/new-fixed coordinates for an accepted material state. Inertia
    /// and velocities retain their ordinary arithmetic, and the new guess needs full admission.
    /// Qualified parallel Maxwell/permanent-set histories share this source boundary and commit
    /// together; standalone plasticity and incompatible history fields remain outside this path.
    pub(crate) fn step_with_prescribed_boundary_guess(
        &mut self,
        h: f64,
        accepted_positions: &[Vec3],
        guess: &[Vec3],
    ) -> Result<SolveReport, Refusal> {
        if accepted_positions.len() != self.x.len() || guess.len() != self.x.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "prescribed-boundary source and guess must match the vertex count",
            ));
        }
        // Atomic history binding admits co-located fields only with matching private network
        // locks. Every plastic triangle must retain its paired Maxwell branch at this boundary.
        let unpaired_plasticity = self.membrane_plasticity.as_ref().is_some_and(|plastic| {
            self.relaxation.as_ref().is_none_or(|relaxation| {
                (0..self.model.membranes.len()).any(|i| plastic.has(i) && !relaxation.has(i))
            })
        });
        if self.contact.is_some()
            || self.integrator != TimeIntegrator::ImplicitEuler
            || self.plasticity.is_some()
            || unpaired_plasticity
            || self.knit_hysteresis.is_some()
            || self.model.bending_model == BendingModel::DiscreteShells
            || self.damping.rayleigh_bending_s > 0.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "prescribed-boundary warm starts require contact-free implicit Euler with elastic, Maxwell or qualified parallel membrane histories, without standalone/bending plasticity, finite-angle bending or bending-rate damping",
            ));
        }
        for (i, (accepted, current)) in accepted_positions.iter().zip(&self.x).enumerate() {
            if !accepted.is_finite() || !current.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "prescribed-boundary source and fixed positions must be finite",
                ));
            }
            if (0..3)
                .any(|axis| self.free[3 * i + axis].is_some() && accepted[axis] != current[axis])
            {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "a prescribed boundary update may change only fixed position components",
                ));
            }
        }
        self.check_liquid_mass()?;
        self.model.check_attached_mass()?;
        self.check_constitutive_models()?;
        if self.relaxation.is_some() {
            return self.relaxing_step_from_source(h, None, Some(guess), Some(accepted_positions));
        }
        self.run_transactional_trial(|trial| {
            trial.step_inner_from_source(h, None, Some(guess), Some(accepted_positions))
        })
    }

    /// Verifies that a geometric warm-start `carried` (already respecting fixed DOFs, from an
    /// already-validated accepted state `x0`) stays within every active constitutive, history, and
    /// bending-rate domain. An out-of-domain guess returns [`RefusalCode::NotConverged`] so
    /// adaptive body-motion subdivision shortens the substep instead of aborting on the guess.
    fn check_carried_guess_domains(
        &self,
        carried: &[Vec3],
        ctx: StepContext<'_>,
    ) -> Result<(), Refusal> {
        if carried.iter().any(|p| !p.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "carried starting guess contains non-finite coordinates",
            ));
        }
        let remap = |err: Refusal| {
            if err.code == RefusalCode::OutOfRange {
                Refusal::new(
                    RefusalCode::NotConverged,
                    format!(
                        "carried starting guess exits constitutive or bending domain ({}); shorten the body-motion substep",
                        err.message
                    ),
                )
            } else {
                err
            }
        };
        let check_pose = |pose: &[Vec3]| -> Result<(), Refusal> {
            self.model.check_membrane_domains(pose).map_err(&remap)?;
            self.model
                .check_panel_bending_domains(pose)
                .map_err(&remap)?;
            self.model.check_dihedral_domains(pose).map_err(&remap)?;
            Ok(())
        };
        check_pose(carried)?;
        let eval_buf = match ctx {
            StepContext::GeneralizedAlpha { x0, params, .. } => {
                let x_eval: Vec<Vec3> = carried
                    .iter()
                    .zip(x0)
                    .map(|(&xn, &xo)| params.eval_pos(xn, xo))
                    .collect();
                check_pose(&x_eval)?;
                Some(x_eval)
            }
            StepContext::Static | StepContext::ImplicitEuler { .. } => None,
        };
        let x_el = eval_buf.as_deref().unwrap_or(carried);
        let dynamic = ctx.is_dynamic();
        if let Some(field) = &self.plasticity {
            field.energy(&self.model, x_el, dynamic).map_err(&remap)?;
        }
        if let Some(field) = &self.membrane_plasticity {
            field.energy(&self.model, x_el, dynamic).map_err(&remap)?;
        }
        if let Some(field) = &self.relaxation {
            field.energy(x_el, ctx.time_step()).map_err(&remap)?;
        }
        if let Some(field) = &self.knit_hysteresis {
            field.energy(x_el).map_err(&remap)?;
        }
        match ctx {
            StepContext::ImplicitEuler {
                damping: Some(d), ..
            }
            | StepContext::GeneralizedAlpha {
                damping: Some(d), ..
            } => {
                d.check_bending_rate_domains(&self.model, carried)
                    .map_err(&remap)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn step_inner(&mut self, h: f64, body_start: Option<&Contact>) -> Result<SolveReport, Refusal> {
        self.step_inner_with_guess(h, body_start, None)
    }

    fn step_inner_with_guess(
        &mut self,
        h: f64,
        body_start: Option<&Contact>,
        guess: Option<&[Vec3]>,
    ) -> Result<SolveReport, Refusal> {
        self.step_inner_from_source(h, body_start, guess, None)
    }

    fn step_inner_from_source(
        &mut self,
        h: f64,
        body_start: Option<&Contact>,
        guess: Option<&[Vec3]>,
        accepted_positions: Option<&[Vec3]>,
    ) -> Result<SolveReport, Refusal> {
        self.check_integrator_history()?;
        let source = accepted_positions.unwrap_or(&self.x);
        self.model.check_membrane_domains(source)?;
        self.model.check_panel_bending_domains(source)?;
        self.model.check_dihedral_domains(source)?;
        if !h.is_finite() || h <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("time step {h} s must be finite and positive"),
            ));
        }
        self.audit_self_contact()?;
        if let TimeIntegrator::GeneralizedAlpha { rho_inf } = self.integrator {
            return self.step_inner_generalized_alpha(h, rho_inf, body_start, guess);
        }
        let x0 = self.x.clone();
        let damping_step = DampingStep::build(
            &self.model,
            self.damping,
            &x0,
            h,
            VelocityMap::ImplicitEuler {
                x0: &x0,
                inv_h: 1.0 / h,
            },
        )?;
        let xt: Vec<Vec3> = x0
            .iter()
            .zip(&self.v)
            .enumerate()
            .map(|(i, (x, v))| {
                let mut p = *x + *v * h + self.gravity * (h * h);
                for k in 0..3 {
                    if self.free[3 * i + k].is_none() {
                        match k {
                            0 => p.x = x.x,
                            1 => p.y = x.y,
                            _ => p.z = x.z,
                        }
                    }
                }
                p
            })
            .collect();
        if let Some(c) = &mut self.contact {
            c.update_lag_motion(&x0, None, h, body_start);
        }
        let ctx = StepContext::ImplicitEuler {
            xt: &xt,
            h,
            damping: damping_step.as_ref(),
        };
        // A guess only seeds the minimizer (the friction lag and the inertia predictor above use
        // x₀). With contact it arrives only from `step_at_body_with_guess`, whose caller has
        // admitted it against the body (`step_with_guess` drops it whenever contact is present).
        if let Some(g) = guess {
            if g.len() != self.x.len() {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "step warm-start length must match vertex count",
                ));
            }
            let carried = self.keep_fixed(g);
            self.check_carried_guess_domains(&carried, ctx)?;
            if self.model.bending_model == BendingModel::DiscreteShells
                || self.damping.rayleigh_bending_s > 0.0
            {
                let dx: Vec<Vec3> = carried.iter().zip(&x0).map(|(g, x)| *g - *x).collect();
                if self.dihedral_step_bound(&self.pack_free(&dx), ctx) < 1.0 {
                    return Err(Refusal::new(
                        RefusalCode::NotConverged,
                        "carried starting guess crosses a bending branch; shorten the body-motion substep",
                    ));
                }
            }
            self.x = carried;
        }
        let saved_nedo = matches!(self.newton_strategy, NewtonStrategy::Nedo { .. })
            .then(|| self.nedo_runtime.clone());
        let mut rep = match self.minimize_ctx_with_opts(ctx, guess.is_none()) {
            Ok(rep) => rep,
            Err(e) => {
                self.x = x0;
                if let Some(rt) = saved_nedo {
                    self.nedo_runtime = rt;
                }
                return Err(e);
            }
        };
        // Lag rounds (IPC): refresh normal forces and contact sets at the new iterate and re-solve,
        // so a contact made during the step has friction within the same step.
        for _ in 0..self.friction_rounds {
            let Some(c) = &mut self.contact else { break };
            if !c.has_friction() {
                break;
            }
            c.update_lag_motion(&x0, Some(&self.x), h, body_start);
            let again = match self.minimize_ctx(ctx) {
                Ok(rep) => rep,
                Err(e) => {
                    self.x = x0;
                    if let Some(rt) = saved_nedo {
                        self.nedo_runtime = rt;
                    }
                    return Err(e);
                }
            };
            rep.iterations += again.iterations;
            rep.projected_iterations += again.projected_iterations;
            rep.line_search_failures += again.line_search_failures;
            rep.factorizations += again.factorizations;
            rep.ccd_limited += again.ccd_limited;
            rep.halvings += again.halvings;
            rep.roundoff_steps += again.roundoff_steps;
            rep.pcg_iterations += again.pcg_iterations;
            rep.nedo_iterations += again.nedo_iterations;
            rep.nedo_fixed_budget |= again.nedo_fixed_budget;
            rep.converged = again.converged;
            rep.energy_end = again.energy_end;
            rep.residual = again.residual;
            rep.last_step = again.last_step;
        }
        if self.x.iter().any(|p| !p.is_finite()) {
            self.x = x0;
            if let Some(rt) = saved_nedo {
                self.nedo_runtime = rt;
            }
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "the cloth state became non-finite",
            ));
        }
        if let Err(e) = self.audit_self_contact() {
            self.x = x0;
            if let Some(rt) = saved_nedo {
                self.nedo_runtime = rt;
            }
            return Err(e);
        }
        self.v = self.x.iter().zip(&x0).map(|(a, b)| (*a - *b) / h).collect();
        Ok(rep)
    }

    fn step_inner_generalized_alpha(
        &mut self,
        h: f64,
        rho_inf: f64,
        body_start: Option<&Contact>,
        guess: Option<&[Vec3]>,
    ) -> Result<SolveReport, Refusal> {
        let params = GeneralizedAlphaParams::new(rho_inf)?;
        if !params.mass_coeff(h).is_finite() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("time step {h} s underflows Generalized-alpha inertia scaling"),
            ));
        }
        let x0 = self.x.clone();
        let v0 = self.v.clone();
        if let Some(g) = guess
            && g.len() != self.x.len()
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "step warm-start length must match vertex count",
            ));
        }
        let a0 = if self.accel_initialized {
            self.a.clone()
        } else {
            // Consistent initial acceleration M a₀ = M g − ∇Ψ(x₀) − F_drag(x₀, v₀) − F_rayleigh(x₀, v₀)
            // on free DOFs so Generalized-α starts without an O(1) acceleration discontinuity from step 1
            // without mutating state before accept.
            // Motion has already installed the endpoint collider, but a cold a₀ belongs to the
            // accepted body pose. This also applies after a wind or liquid-transfer reset. Refit
            // a copy before swapping it in, then restore the exact endpoint body and query indices
            // before damping, friction lag or Newton use them. Candidate caches key on body generation.
            let endpoint_body =
                if let (Some(start), Some(contact)) = (body_start, &mut self.contact) {
                    let mut accepted_body = contact.body.clone();
                    accepted_body.refit_vertices(start.body.vertices.clone())?;
                    Some(std::mem::replace(&mut contact.body, accepted_body))
                } else {
                    None
                };
            let (mut g0, _) = self.assemble_ctx(&x0, StepContext::Static, false, false);
            if let Some(endpoint) = endpoint_body {
                self.contact
                    .as_mut()
                    .expect("retained endpoint collider")
                    .body = endpoint;
            }
            if let Some(drag) = self.damping.air_drag {
                for e in &self.model.membranes {
                    let cross = (x0[e.v[1]] - x0[e.v[0]]).cross(x0[e.v[2]] - x0[e.v[0]]);
                    let norm = cross.norm();
                    if !(norm.is_finite() && norm > 0.0) {
                        continue;
                    }
                    let forces = drag.triangle_nodal_resistance_forces(
                        0.5 * norm,
                        cross * (1.0 / norm),
                        e.v.map(|vi| v0[vi]),
                    );
                    for (&vi, f_res) in e.v.iter().zip(forces) {
                        for k in 0..3 {
                            if let Some(f) = self.free[3 * vi + k] {
                                g0[f] += f_res[k];
                            }
                        }
                    }
                }
            }
            let init = if self.damping.has_rayleigh() {
                // Backward-Euler Rayleigh damping adds C_R (x_{n+1} - x_0) / h, whose parabolic
                // stiffness h C_R / M can exceed 10^3 on stiff membranes. Solving the step-consistent
                // SPD system (M + h C_R) a_0 = M g - ∇Ψ(x_0) - F_drag(x_0, v_0) - C_R v_0 preserves
                // the exact continuum limit a_0 -> M^{-1}(f_0 - C_R v_0) as h -> 0, vanishes on
                // rigid motion, and keeps a_0 and the Newmark predictor unconditionally bounded when
                // h C_R >> M instead of injecting an explicit parabolic overshoot.
                self.solve_initial_rayleigh_acceleration(&x0, &v0, &g0, h)?
            } else {
                let mut init = vec![Vec3::ZERO; x0.len()];
                for (i, &m) in self.model.mass.iter().enumerate() {
                    if m > 0.0 {
                        let mut acc = Vec3::ZERO;
                        for k in 0..3 {
                            if let Some(f) = self.free[3 * i + k] {
                                let val = -g0[f] / m;
                                match k {
                                    0 => acc.x = val,
                                    1 => acc.y = val,
                                    _ => acc.z = val,
                                }
                            }
                        }
                        init[i] = acc;
                    }
                }
                init
            };
            if init.iter().any(|a| !a.is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "consistent initial acceleration is non-finite",
                ));
            }
            init
        };
        let xt: Vec<Vec3> = (0..x0.len())
            .map(|i| {
                let mut p = params.predictor(x0[i], v0[i], a0[i], self.gravity, h);
                for k in 0..3 {
                    if self.free[3 * i + k].is_none() {
                        match k {
                            0 => p.x = x0[i].x,
                            1 => p.y = x0[i].y,
                            _ => p.z = x0[i].z,
                        }
                    }
                }
                p
            })
            .collect();
        let damping_step = if self.damping.is_default() {
            None
        } else {
            let c_v = params.elastic_weight() * params.gamma / (params.beta * h);
            let v_coeff =
                params.elastic_weight() * (1.0 - params.gamma / params.beta) + params.alpha_f;
            let a_coeff = params.elastic_weight() * h * (1.0 - params.gamma / (2.0 * params.beta));
            let v_base: Vec<Vec3> = v0
                .iter()
                .zip(&a0)
                .map(|(&vi, &ai)| vi * v_coeff + ai * a_coeff)
                .collect();
            DampingStep::build(
                &self.model,
                self.damping,
                &x0,
                h,
                VelocityMap::GeneralizedAlpha {
                    x0: &x0,
                    v_base,
                    c_v,
                },
            )?
        };
        let ctx = StepContext::GeneralizedAlpha {
            x0: &x0,
            xt: &xt,
            h,
            params,
            damping: damping_step.as_ref(),
        };
        if let Some(c) = &mut self.contact {
            c.update_lag_motion(&x0, None, h, body_start);
        }
        // Friction, inertia and the velocity corrector retain accepted x₀/v₀/a₀; only the
        // Newton coordinates use the carried guess. Both the endpoint and elastic midpoint
        // must stay on their admitted finite-angle branch, including bending-rate damping.
        if let Some(g) = guess {
            let carried = self.keep_fixed(g);
            self.check_carried_guess_domains(&carried, ctx)?;
            if self.model.bending_model == BendingModel::DiscreteShells
                || self.damping.rayleigh_bending_s > 0.0
            {
                let dx: Vec<Vec3> = carried.iter().zip(&x0).map(|(g, x)| *g - *x).collect();
                if self.dihedral_step_bound(&self.pack_free(&dx), ctx) < 1.0 {
                    return Err(Refusal::new(
                        RefusalCode::NotConverged,
                        "carried starting guess crosses a bending branch; shorten the body-motion substep",
                    ));
                }
            }
            self.x = carried;
        }
        let saved_nedo = matches!(self.newton_strategy, NewtonStrategy::Nedo { .. })
            .then(|| self.nedo_runtime.clone());
        let mut rep = match self.minimize_ctx_with_opts(ctx, guess.is_none()) {
            Ok(rep) => rep,
            Err(e) => {
                self.x = x0;
                if let Some(rt) = saved_nedo {
                    self.nedo_runtime = rt;
                }
                return Err(e);
            }
        };
        for _ in 0..self.friction_rounds {
            let Some(c) = &mut self.contact else { break };
            if !c.has_friction() {
                break;
            }
            c.update_lag_motion(&x0, Some(&self.x), h, body_start);
            let again = match self.minimize_ctx(ctx) {
                Ok(rep) => rep,
                Err(e) => {
                    self.x = x0;
                    if let Some(rt) = saved_nedo {
                        self.nedo_runtime = rt;
                    }
                    return Err(e);
                }
            };
            rep.iterations += again.iterations;
            rep.projected_iterations += again.projected_iterations;
            rep.line_search_failures += again.line_search_failures;
            rep.factorizations += again.factorizations;
            rep.ccd_limited += again.ccd_limited;
            rep.halvings += again.halvings;
            rep.roundoff_steps += again.roundoff_steps;
            rep.pcg_iterations += again.pcg_iterations;
            rep.nedo_iterations += again.nedo_iterations;
            rep.nedo_fixed_budget |= again.nedo_fixed_budget;
            rep.converged = again.converged;
            rep.energy_end = again.energy_end;
            rep.residual = again.residual;
            rep.last_step = again.last_step;
        }
        if self.x.iter().any(|p| !p.is_finite()) {
            self.x = x0;
            if let Some(rt) = saved_nedo {
                self.nedo_runtime = rt;
            }
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "the cloth state became non-finite",
            ));
        }
        if let Err(e) = self.audit_self_contact() {
            self.x = x0;
            if let Some(rt) = saved_nedo {
                self.nedo_runtime = rt;
            }
            return Err(e);
        }
        let mut new_v = Vec::with_capacity(x0.len());
        let mut new_a = Vec::with_capacity(x0.len());
        for i in 0..x0.len() {
            let (mut vn, mut an) = params.corrector(x0[i], v0[i], a0[i], self.x[i], h);
            for k in 0..3 {
                if self.free[3 * i + k].is_none() {
                    match k {
                        0 => {
                            vn.x = 0.0;
                            an.x = 0.0;
                        }
                        1 => {
                            vn.y = 0.0;
                            an.y = 0.0;
                        }
                        _ => {
                            vn.z = 0.0;
                            an.z = 0.0;
                        }
                    }
                }
            }
            if !vn.is_finite() || !an.is_finite() {
                self.x = x0;
                if let Some(rt) = saved_nedo {
                    self.nedo_runtime = rt;
                }
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "generalized-alpha velocity or acceleration became non-finite",
                ));
            }
            new_v.push(vn);
            new_a.push(an);
        }
        self.v = new_v;
        self.a = new_a;
        self.accel_initialized = true;
        Ok(rep)
    }

    /// Solves the step-consistent SPD system `(M + h C_R) a_0 = -(g_0 + C_R v_0)` on active free
    /// DOFs (`mass > 0`) for a cold [`TimeIntegrator::GeneralizedAlpha`] start with Rayleigh damping.
    fn solve_initial_rayleigh_acceleration(
        &self,
        x0: &[Vec3],
        v0: &[Vec3],
        g0: &[f64],
        h: f64,
    ) -> Result<Vec<Vec3>, Refusal> {
        if !(h.is_finite()
            && h > 0.0
            && (h * self.damping.rayleigh_membrane_s).is_finite()
            && (h * self.damping.rayleigh_bending_s).is_finite())
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("time step {h} s overflows initial Rayleigh damping scaling"),
            ));
        }
        if v0.iter().any(|v| !v.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "initial velocity is non-finite",
            ));
        }
        if self.nfree == 0 {
            self.damping
                .visit_initial_rayleigh_blocks(&self.model, x0, |_, _| {})?;
            return Ok(vec![Vec3::ZERO; x0.len()]);
        }
        let mut active_dof = vec![false; self.nfree];
        for (i, &m) in self.model.mass.iter().enumerate() {
            if m > 0.0 {
                for k in 0..3 {
                    if let Some(f) = self.free[3 * i + k] {
                        active_dof[f] = true;
                    }
                }
            }
        }
        let has_vel = v0.iter().any(|v| *v != Vec3::ZERO);
        let mut rhs: Vec<f64> = g0
            .iter()
            .enumerate()
            .map(|(f, &g)| if active_dof[f] { -g } else { 0.0 })
            .collect();
        let assemble = |project: bool, rhs_out: Option<&mut [f64]>| -> Result<Csr, Refusal> {
            let mut coo = Coo::new(self.nfree, self.nfree);
            let mut rhs_opt = rhs_out;
            self.damping
                .visit_initial_rayleigh_blocks(&self.model, x0, |verts, hess| {
                    let n = 3 * verts.len();
                    let mut scratch = Vec::new();
                    let block = if project {
                        scratch.extend_from_slice(hess);
                        project_psd_translation_free(&mut scratch, verts.len());
                        scratch.as_slice()
                    } else {
                        hess
                    };
                    if let Some(r) = rhs_opt.as_deref_mut()
                        && has_vel
                    {
                        for (a, &va) in verts.iter().enumerate() {
                            for ka in 0..3 {
                                let Some(fa) = self.free[3 * va + ka] else {
                                    continue;
                                };
                                if !active_dof[fa] {
                                    continue;
                                }
                                let row = (3 * a + ka) * n;
                                let mut sum = 0.0;
                                for (b, &vb) in verts.iter().enumerate() {
                                    sum += hess[row + 3 * b] * v0[vb].x
                                        + hess[row + 3 * b + 1] * v0[vb].y
                                        + hess[row + 3 * b + 2] * v0[vb].z;
                                }
                                r[fa] -= sum;
                            }
                        }
                    }
                    for a in 0..n {
                        let Some(fa) = self.free[3 * verts[a / 3] + a % 3] else {
                            continue;
                        };
                        if !active_dof[fa] {
                            continue;
                        }
                        for b in 0..n {
                            let Some(fb) = self.free[3 * verts[b / 3] + b % 3] else {
                                continue;
                            };
                            if !active_dof[fb] {
                                continue;
                            }
                            let sym_val = 0.5 * (block[a * n + b] + block[b * n + a]);
                            coo.push(fa, fb, h * sym_val);
                        }
                    }
                })?;
            for (i, &m) in self.model.mass.iter().enumerate() {
                for k in 0..3 {
                    let Some(f) = self.free[3 * i + k] else {
                        continue;
                    };
                    coo.push(f, f, if m > 0.0 { m } else { 1.0 });
                }
            }
            Ok(coo.assemble())
        };
        let a_mat = assemble(false, Some(&mut rhs))?;
        if (0..a_mat.nrows()).any(|r| a_mat.row(r).1.iter().any(|v| !v.is_finite())) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("time step {h} s overflows initial Rayleigh acceleration matrix"),
            ));
        }
        if rhs.iter().any(|v| !v.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "consistent initial Rayleigh acceleration right-hand side is non-finite",
            ));
        }
        let solve_spd = |mat: &Csr| -> Result<Option<Vec<f64>>, Refusal> {
            let sym = SymbolicLdlt::analyze_with_permutation(mat, amd_order(mat)).map_err(|e| {
                Refusal::new(
                    RefusalCode::NotConverged,
                    format!("initial Rayleigh acceleration symbolic analysis failed: {e}"),
                )
            })?;
            Ok(match sym.factor(mat, &LdltOptions::default()) {
                Ok(f) if f.inertia().negative == 0 => Some(f.solve(&rhs)),
                _ => None,
            })
        };
        let sol = match solve_spd(&a_mat)? {
            Some(sol) => sol,
            None => {
                let projected = assemble(true, None)?;
                solve_spd(&projected)?.ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::NotConverged,
                        "initial Rayleigh acceleration system is not positive definite",
                    )
                })?
            }
        };
        let mut init = vec![Vec3::ZERO; x0.len()];
        for (i, &m) in self.model.mass.iter().enumerate() {
            if m > 0.0 {
                let mut acc = Vec3::ZERO;
                for k in 0..3 {
                    if let Some(f) = self.free[3 * i + k] {
                        let val = sol[f];
                        match k {
                            0 => acc.x = val,
                            1 => acc.y = val,
                            _ => acc.z = val,
                        }
                    }
                }
                init[i] = acc;
            }
        }
        Ok(init)
    }

    /// Steps until the largest speed stays below `v_tol` (m/s) for `quiet` consecutive steps, growing
    /// the step from `h0` to `h_max` while Newton converges.
    ///
    /// # Errors
    /// As [`Solver::step`].
    pub fn settle(
        &mut self,
        h0: f64,
        h_max: f64,
        v_tol: f64,
        quiet: usize,
        max_steps: usize,
    ) -> Result<SettleReport, Refusal> {
        if !h0.is_finite()
            || h0 <= 0.0
            || !h_max.is_finite()
            || h_max < h0
            || !v_tol.is_finite()
            || v_tol <= 0.0
            || quiet == 0
            || max_steps < quiet
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "settling needs finite positive time/speed limits, h_max >= h0, and a nonzero quiet window within the step budget",
            ));
        }
        self.check_settling_history()?;
        let mut rep = SettleReport {
            h: h0,
            ..SettleReport::default()
        };
        let mut calm = 0;
        for step_idx in 0..max_steps {
            let r = self.step(rep.h)?;
            rep.steps += 1;
            rep.time += rep.h;
            rep.newton_iterations += r.iterations;
            if self.v.iter().any(|v| !v.norm().is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "cloth velocity became non-finite while settling",
                ));
            }
            rep.max_speed = self.v.iter().fold(0.0f64, |m, v| m.max(v.norm()));
            calm = if rep.max_speed < v_tol { calm + 1 } else { 0 };
            if calm >= quiet {
                rep.settled = true;
                break;
            }
            // Adapt barrier stiffness only between accepted steps so the returned settled or
            // budget-final state keeps the exact kappa that equilibrated its last step.
            if step_idx + 1 < max_steps
                && let Some(c) = self.contact.as_mut()
            {
                c.adapt_barrier_stiffness(&self.x);
            }
            if r.converged && r.iterations <= 8 {
                rep.h = (rep.h * 2.0).min(h_max);
            }
        }
        Ok(rep)
    }

    /// An automatic stopping time cannot select a constitutive history duration or loading path.
    pub(crate) fn check_settling_history(&self) -> Result<(), Refusal> {
        if self.relaxation.is_some()
            || self.plasticity.is_some()
            || self.membrane_plasticity.is_some()
            || self.knit_hysteresis.is_some()
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "speed-only settling cannot certify material history; use explicit time steps and inspect stress and irreversible strain/curvature",
            ));
        }
        Ok(())
    }

    /// Minimises `Ψ − Σ mᵢ g·xᵢ` from the current positions (equilibrium under gravity) and zeroes the
    /// velocities. Prescribed ambient wind refuses because this static potential omits air loads.
    ///
    /// # Errors
    /// As [`Solver::step`].
    pub fn static_solve(&mut self) -> Result<SolveReport, Refusal> {
        self.check_liquid_mass()?;
        self.model.check_attached_mass()?;
        self.check_constitutive_models()?;
        self.check_integrator_history()?;
        if self.relaxation.is_some()
            || self.plasticity.is_some()
            || self.membrane_plasticity.is_some()
            || self.knit_hysteresis.is_some()
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "a static solve cannot choose a material-history duration or irreversible loading path; use explicit time steps",
            ));
        }
        self.check_static_air_load()?;
        if matches!(
            self.newton_strategy,
            NewtonStrategy::Nedo {
                polish: NedoPolish::FixedIterations,
                ..
            } | NewtonStrategy::SubspaceVbd {
                polish: NedoPolish::FixedIterations,
                ..
            }
        ) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "static equilibrium requires certified convergence (ProjectedNewton or TrustRegion polish), not NedoPolish::FixedIterations",
            ));
        }
        let mut trial = self.clone();
        trial.audit_self_contact()?;
        let rep = trial.minimize(None)?;
        if trial.x.iter().any(|p| !p.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "the cloth state became non-finite",
            ));
        }
        trial.audit_self_contact()?;
        trial.v.fill(Vec3::ZERO);
        trial.a.fill(Vec3::ZERO);
        trial.accel_initialized = false;
        *self = trial;
        Ok(rep)
    }

    /// Internal force from accepted material storage (−∂Ψ/∂x), including history-dependent
    /// reactions. Invalid or stale history returns non-finite forces; use the checked accessor
    /// when the refusal reason is needed.
    #[must_use]
    pub fn elastic_forces(&self) -> Vec<Vec3> {
        self.checked_elastic_forces()
            .unwrap_or_else(|_| vec![Vec3::new(f64::NAN, f64::NAN, f64::NAN); self.x.len()])
    }

    /// Internal reactions from the frozen accepted material state, without advancing history.
    ///
    /// # Errors
    /// Stale material/reference ownership, invalid geometry or a non-finite stored response.
    pub fn checked_elastic_forces(&self) -> Result<Vec<Vec3>, Refusal> {
        self.checked_forces_with(&self.x, None)
    }

    /// Internal elastic forces at `self.x` evaluated with the incremental constitutive state
    /// active during the step from `before_step` over duration `h` (s).
    ///
    /// Memoryless laws agree with [`Self::checked_elastic_forces`] after step acceptance.
    /// Knit yarn-slip banks must retain the pre-step back-strain so this query reconstructs
    /// the same return map as Newton, without advancing the accepted bank a second time.
    /// For explicit accepted-step stiffness degradation
    /// (`isotropic_accumulated_damage/1`), Newton balances `m * a` against the step-active
    /// stiffness factor `(1 - d_n)` before `d_n -> d_{n+1}` updates on acceptance; this method
    /// reconstructs that exact step-time internal force vector without mutating either solver.
    ///
    /// # Errors
    /// Non-finite or non-positive step `h`, mismatched topology/material/domain, or non-finite forces.
    pub fn checked_step_forces_from(
        &self,
        before_step: &Self,
        h: f64,
    ) -> Result<Vec<Vec3>, Refusal> {
        if !h.is_finite() || h <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "step-time material reactions require a finite positive time step",
            ));
        }
        if self.x.len() != self.model.rest.len()
            || self.model.rest.len() != before_step.model.rest.len()
            || self.model.membranes != before_step.model.membranes
            || self.model.hinges != before_step.model.hinges
            || self.model.elastics.len() != before_step.model.elastics.len()
            || self.model.panel_bending_patches().len()
                != before_step.model.panel_bending_patches().len()
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "step-time material reactions require matching cloth topology",
            ));
        }
        before_step.checked_forces_with(&self.x, Some(h))
    }

    fn checked_forces_with(&self, x: &[Vec3], step_dt: Option<f64>) -> Result<Vec<Vec3>, Refusal> {
        let incremental = step_dt.is_some();
        if x.len() != self.model.rest.len()
            || self.model.compression.len() != self.model.membranes.len()
            || x.iter().any(|p| !p.is_finite())
            || self
                .model
                .membranes
                .iter()
                .any(|e| e.v.iter().any(|i| *i >= x.len()))
            || self
                .model
                .hinges
                .iter()
                .any(|e| e.v.iter().any(|i| *i >= x.len()))
            || self
                .model
                .panel_bending_patches()
                .iter()
                .any(|e| e.v.iter().any(|i| *i >= x.len()))
            || self
                .model
                .elastics
                .iter()
                .any(|e| e.v.iter().any(|i| *i >= x.len()))
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "material reactions require matching finite cloth geometry",
            ));
        }
        self.model.check_membrane_domains(x)?;
        self.model.check_panel_bending_domains(x)?;
        self.model.check_dihedral_domains(x)?;
        if let Some(field) = &self.membrane_plasticity {
            field.check(&self.model, x)?;
        }
        if let Some(field) = &self.relaxation {
            field.check(&self.model, x)?;
        }
        if let Some(field) = &self.plasticity {
            field.check(&self.model, x)?;
        }
        if let Some(field) = &self.knit_hysteresis {
            field.check(&self.model, x)?;
        }
        let mut f = vec![Vec3::ZERO; x.len()];
        for (i, e) in self.model.membranes.iter().enumerate() {
            let mut l = self
                .membrane_plasticity
                .as_ref()
                .and_then(|field| field.local(i, x, incremental))
                .unwrap_or_else(|| self.model.membrane_elastic_local(i, x));
            if let Some(extra) = self
                .relaxation
                .as_ref()
                .and_then(|field| field.local(i, x, step_dt))
            {
                for (a, b) in l.grad.iter_mut().zip(extra.grad) {
                    *a += b;
                }
            }
            if let Some(extra) = self
                .knit_hysteresis
                .as_ref()
                .and_then(|field| field.local(i, x))
            {
                for (a, b) in l.grad.iter_mut().zip(extra.grad) {
                    *a += b;
                }
            }
            for (a, &vi) in e.v.iter().enumerate() {
                f[vi] -= Vec3::new(l.grad[3 * a], l.grad[3 * a + 1], l.grad[3 * a + 2]);
            }
        }
        for (i, h) in self.model.hinges.iter().enumerate() {
            let l = self.model.hinge_local(i, x);
            for (a, &vi) in h.v.iter().enumerate() {
                f[vi] -= Vec3::new(l.grad[3 * a], l.grad[3 * a + 1], l.grad[3 * a + 2]);
            }
        }
        for (i, p) in self.model.panel_bending_patches().iter().enumerate() {
            let l = self
                .plasticity
                .as_ref()
                .and_then(|field| field.local(i, x, incremental))
                .unwrap_or_else(|| self.model.panel_patch_local(i, x));
            for (a, &vi) in p.v.iter().enumerate() {
                f[vi] -= Vec3::new(l.grad[3 * a], l.grad[3 * a + 1], l.grad[3 * a + 2]);
            }
        }
        for e in &self.model.elastics {
            let l = e.local(x);
            for (a, &vi) in e.v.iter().enumerate() {
                f[vi] -= Vec3::new(l.grad[3 * a], l.grad[3 * a + 1], l.grad[3 * a + 2]);
            }
        }
        if f.iter().any(|force| !force.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "stored material reactions are non-finite",
            ));
        }
        Ok(f)
    }
}

/// A rectangle `w × h` (m) meshed with near-equilateral triangles: rows along x at height ≈ `spacing·√3/2`,
/// alternate rows offset by half a spacing, with half triangles closing the left and right ends so every
/// side is straight. This is the interior the piece mesher uses (plan §11.4): hinge bending on equilateral
/// triangles is isotropic, while right-triangle grids have soft zig-zag modes along clamped edges.
#[must_use]
pub fn hex_grid(w: f64, h: f64, spacing: f64, origin: Vec2) -> (Vec<Vec2>, Vec<[usize; 3]>) {
    let n = ((w / spacing).round() as usize).max(1);
    let s = w / n as f64;
    let rows = ((h / (spacing * 3f64.sqrt() / 2.0)).round() as usize).max(1);
    let dy = h / rows as f64;
    let mut rest = Vec::new();
    let mut starts = Vec::with_capacity(rows + 1);
    for r in 0..=rows {
        starts.push(rest.len());
        let y = origin.y + r as f64 * dy;
        if r % 2 == 0 {
            rest.extend((0..=n).map(|i| Vec2::new(origin.x + i as f64 * s, y)));
        } else {
            rest.push(Vec2::new(origin.x, y));
            rest.extend((0..n).map(|i| Vec2::new(origin.x + (i as f64 + 0.5) * s, y)));
            rest.push(Vec2::new(origin.x + w, y));
        }
    }
    let mut tris = Vec::new();
    for r in 0..rows {
        let (lo, hi) = (starts[r], starts[r + 1]);
        if r % 2 == 0 {
            // Lower row even (n + 1 points e), upper row odd (n + 2 points o).
            let (e, o) = (|i: usize| lo + i, |i: usize| hi + i);
            tris.push([e(0), o(1), o(0)]);
            for i in 0..n {
                tris.push([e(i), e(i + 1), o(i + 1)]);
                if i + 1 < n {
                    tris.push([e(i + 1), o(i + 2), o(i + 1)]);
                }
            }
            tris.push([e(n), o(n + 1), o(n)]);
        } else {
            // Lower row odd, upper row even.
            let (o, e) = (|i: usize| lo + i, |i: usize| hi + i);
            tris.push([o(0), o(1), e(0)]);
            for i in 0..n {
                tris.push([o(i + 1), e(i + 1), e(i)]);
                tris.push([o(i + 1), o(i + 2), e(i + 1)]);
            }
        }
    }
    (rest, tris)
}

/// A welded tube: vertex count, triangles, per-triangle rest coordinates and per-vertex rest coordinates.
pub type Tube = (usize, Vec<[usize; 3]>, Vec<[Vec2; 3]>, Vec<Vec2>);

/// A tube of rest circumference `c` and height `h` (m): a [`hex_grid`] whose right edge is welded onto
/// its left, so each triangle keeps its flat rest coordinates (u ∈ [0, c]) while the seam vertices are
/// shared. Returns the vertex count, triangles, per-triangle rest coordinates and each vertex's rest
/// coordinate (u ∈ [0, c)). Build the model with [`ClothModel::from_triangles`]. `c` should be at least
/// three spacings, or welding collapses triangles.
#[must_use]
pub fn hex_tube(c: f64, h: f64, spacing: f64) -> Tube {
    let (rest, tris) = hex_grid(c, h, spacing, Vec2::ZERO);
    let tol = 1e-9 * c;
    // Each vertex on the right edge maps to the left-edge vertex of its row.
    let left: Vec<usize> = (0..rest.len())
        .filter(|&j| rest[j].x.abs() <= tol)
        .collect();
    let mut target: Vec<usize> = (0..rest.len()).collect();
    for (i, p) in rest.iter().enumerate() {
        if (p.x - c).abs() <= tol
            && let Some(&j) = left.iter().find(|&&j| (rest[j].y - p.y).abs() <= tol)
        {
            target[i] = j;
        }
    }
    let mut index = vec![usize::MAX; rest.len()];
    let mut kept = Vec::new();
    for i in 0..rest.len() {
        if target[i] == i {
            index[i] = kept.len();
            kept.push(rest[i]);
        }
    }
    let tri_rest: Vec<[Vec2; 3]> = tris.iter().map(|t| t.map(|i| rest[i])).collect();
    let welded: Vec<[usize; 3]> = tris.iter().map(|t| t.map(|i| index[target[i]])).collect();
    (kept.len(), welded, tri_rest, kept)
}

/// A rectangular grid `w × h` (m) with `nx × ny` cells in the material frame, each cell split along
/// alternating diagonals. Returns rest coordinates and triangles (counter-clockwise). For tests and
/// simple shapes; prefer [`hex_grid`] for bending (right-triangle grids have soft modes at clamps).
#[must_use]
pub fn grid(w: f64, h: f64, nx: usize, ny: usize, origin: Vec2) -> (Vec<Vec2>, Vec<[usize; 3]>) {
    let mut rest = Vec::with_capacity((nx + 1) * (ny + 1));
    for j in 0..=ny {
        for i in 0..=nx {
            rest.push(Vec2::new(
                origin.x + w * i as f64 / nx as f64,
                origin.y + h * j as f64 / ny as f64,
            ));
        }
    }
    let id = |i: usize, j: usize| j * (nx + 1) + i;
    let mut tris = Vec::with_capacity(2 * nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let (a, b, c, d) = (id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1));
            if (i + j) % 2 == 0 {
                tris.push([a, b, c]);
                tris.push([a, c, d]);
            } else {
                tris.push([a, b, d]);
                tris.push([b, c, d]);
            }
        }
    }
    (rest, tris)
}

#[cfg(test)]
mod line_search_tests {
    use super::*;

    fn light_sheet(fixed: &[[bool; 3]], gravity: Vec3) -> Solver {
        let rest = vec![Vec2::ZERO, Vec2::new(1e-3, 0.0), Vec2::new(0.0, 1e-3)];
        let x = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(100.0, 100.0, 0.0, 10.0, 1.0),
            0.0,
            0.2,
        )
        .unwrap();
        Solver::new(model, x, fixed, gravity)
    }

    #[test]
    fn light_free_sheets_have_no_static_gravity_equilibrium() {
        let mut unloaded = light_sheet(&[[false; 3]; 3], Vec3::ZERO);
        let initial = unloaded.x.clone();
        let report = unloaded.static_solve().unwrap();
        assert!(report.converged);
        assert!(report.last_step < unloaded.tol);
        assert_eq!(unloaded.x, initial);

        // A rigid translation leaves elastic storage unchanged. Under nonzero gravity the
        // potential is unbounded below, even when the nodal force is numerically below tol.
        for pcg_iters in [0, 20] {
            for gravity in [9.81, 9.81e-6] {
                for strain in [0.0, 0.1] {
                    let mut falling = light_sheet(&[[false; 3]; 3], Vec3::new(0.0, 0.0, -gravity));
                    falling.pcg_iters = pcg_iters;
                    if pcg_iters > 0 {
                        falling.step(1e-3).unwrap();
                        assert!(falling.precond.is_some());
                    }
                    assert!(falling.model.mass[0] * falling.gravity.norm() < falling.tol);
                    falling.x[1].x *= 1.0 + strain;
                    falling.v[0].z = 0.1;
                    let before = format!("{falling:?}");
                    let refusal = falling
                        .static_solve()
                        .expect_err("an unsupported sheet cannot equilibrate");
                    assert_eq!(refusal.code, RefusalCode::NotConverged);
                    assert_eq!(format!("{falling:?}"), before);
                }
            }
        }
    }

    #[test]
    fn light_supported_sheet_reaches_static_force_balance() {
        for pcg_iters in [0, 20] {
            let mut sheet = light_sheet(
                &[[true; 3], [false, true, true], [true; 3]],
                Vec3::new(9.81, 0.0, 0.0),
            );
            sheet.pcg_iters = pcg_iters;
            sheet.tol = 1e-12;
            if pcg_iters > 0 {
                sheet.step(1e-3).unwrap();
                assert!(sheet.precond.is_some());
            }
            let initial = sheet.x.clone();
            let report = sheet.static_solve().unwrap();
            assert!(report.converged);
            assert!(report.last_step < sheet.tol);
            assert!(sheet.x[1].x > initial[1].x);
            assert_eq!(sheet.x[0], initial[0]);
            assert_eq!(sheet.x[2], initial[2]);
            let forces = sheet.checked_elastic_forces().unwrap();
            assert!((forces[1].x + sheet.model.mass[1] * sheet.gravity.x).abs() < 1e-11);
            assert!(sheet.v.iter().all(|v| *v == Vec3::ZERO));
        }
    }

    #[test]
    fn light_free_sheet_reaches_contact_support_without_pinning_rigid_modes() {
        for pcg_iters in [0, 20] {
            let body = Body::new(
                vec![
                    Vec3::new(-0.01, -0.01, -0.01),
                    Vec3::new(0.02, -0.01, -0.01),
                    Vec3::new(-0.01, 0.02, -0.01),
                ],
                vec![[0, 1, 2]],
                0.01,
            )
            .unwrap();
            let params = ContactParams {
                dhat: 1e-3,
                thickness: 1e-4,
                kappa: 10.0,
                mu: 0.0,
                eps_v: 1e-3,
            };
            let mut sheet = light_sheet(&[[false; 3]; 3], Vec3::new(0.0, 0.0, -9.81))
                .with_contact(body, params)
                .unwrap();
            sheet.pcg_iters = pcg_iters;
            sheet.tol = 1e-10;
            if pcg_iters > 0 {
                sheet.step(1e-3).unwrap();
                assert!(sheet.precond.is_some());
            }
            let initial = sheet.x.clone();
            let report = sheet.static_solve().unwrap();
            assert!(report.converged && report.last_step < sheet.tol);
            assert!(report.energy_end < report.energy_start);
            let (gradient, _) = sheet.assemble(&sheet.x, None, false);
            assert!(gradient.iter().all(|v| v.abs() < 1e-10), "{gradient:?}");
            for (before, after) in initial.iter().zip(&sheet.x) {
                assert!(after.z < before.z - 0.005);
                let gap = after.z + 0.01 - params.thickness;
                assert!(gap > 0.0 && gap < params.dhat);
                assert!((after.x - before.x).abs() < 1e-12);
                assert!((after.y - before.y).abs() < 1e-12);
            }
            assert!(sheet.v.iter().all(|v| *v == Vec3::ZERO));
        }
    }

    #[test]
    fn unresolved_energy_requires_full_step_curvature_and_actual_gradient_progress() {
        // A quadratic near its minimum: f=1+(x-1)^2, x=1+1e-8, p=-1e-8.
        // Its decrement is below one energy ULP while its derivative still resolves the root.
        // One ULP of upward evaluation noise must not prevent that full Newton correction.
        let energy = 1.0;
        let perturbed = energy + f64::EPSILON;
        let (slope, residual) = (-2e-16, 2e-8);
        assert!(roundoff_step(
            (energy, perturbed, 0.0),
            1.0,
            (slope, 0.0),
            (residual, 0.0),
        ));
        // A translated dynamic step can have small net energy (~1e-5 J) while its inertial term
        // ½ c_m m ‖x − x̃‖² loses O(ε · c_m m ‖x − x̃‖ · ‖x‖) precision (~1e-18 J). Admitting that
        // scale still requires exact curvature and strict gradient progress, and rejects larger rises.
        assert!(roundoff_step(
            (1.22e-5, 1.22e-5 + 5e-19, 3.4e-3),
            1.0,
            (-3.6e-22, 0.0),
            (3.5e-11, 3.5e-14),
        ));
        assert!(!roundoff_step(
            (1.22e-5, 1.22e-5 + 1e-15, 3.4e-3),
            1.0,
            (-3.6e-22, 0.0),
            (3.5e-11, 3.5e-14),
        ));
        assert!(!roundoff_step(
            (1.22e-5, 1.22e-5 + 5e-19, f64::INFINITY),
            1.0,
            (-3.6e-22, 0.0),
            (3.5e-11, 3.5e-14),
        ));
        // Equal energies alone cannot authorize no progress, an overshoot, a CCD-limited step,
        // a resolvable energy rise/decrement, or non-finite derivatives.
        for (e, alpha, s0, s1, r1) in [
            (energy, 1.0, slope, slope, residual),
            (energy, 1.0, slope, -2.0 * slope, 0.0),
            (energy, 0.5, slope, 0.0, 0.0),
            (energy + 1e-10, 1.0, slope, 0.0, 0.0),
            (energy, 1.0, -1e-6, 0.0, 0.0),
            (energy, 1.0, slope, 0.0, residual),
            (energy, 1.0, slope, f64::NAN, 0.0),
        ] {
            assert!(!roundoff_step(
                (energy, e, 0.0),
                alpha,
                (s0, s1),
                (residual, r1),
            ));
        }
    }

    #[test]
    fn energy_roundoff_scale_includes_active_elastic_and_standalone_maxwell_work() {
        let selection: ftx_pattern::material_catalog::Selection = serde_json::from_str(
            include_str!("../../../tests/fixtures/materials/synthetic-relaxation.json"),
        )
        .unwrap();
        let material = ftx_pattern::materials::Catalog::builtin()
            .unwrap()
            .resolve(&selection)
            .unwrap();
        let m = material.mechanics().unwrap();
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.1, 0.0),
            Vec2::new(0.0, 0.1),
            Vec2::new(0.1, 0.1),
        ];
        // Translate far from the origin and apply a tiny 1% stretch so element forces cancel at
        // shared vertices while per-element |g|*|x| is orders of magnitude above stored energy.
        let offset = Vec3::new(10.0, 10.0, 0.0);
        let stretched: Vec<Vec3> = rest
            .iter()
            .map(|p| offset + Vec3::new(p.x, p.y * 1.01, 0.0))
            .collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2], [1, 3, 2]],
            Membrane::orthotropic(m.warp_n_m, m.weft_n_m, m.poisson, m.shear_n_m, 1.0),
            0.0,
            m.areal_kg_m2,
        )
        .unwrap();
        let fixed = vec![[true; 3]; 4];
        let elastic_solver = Solver::new(model.clone(), stretched.clone(), &fixed, Vec3::ZERO);
        let maxwell_solver = Solver::new(model, stretched.clone(), &fixed, Vec3::ZERO)
            .with_relaxation(&vec![material.membrane_relaxation().unwrap(); 2])
            .unwrap();

        let h = 0.5;
        let ctx = StepContext::ImplicitEuler {
            xt: &stretched,
            h,
            damping: None,
        };
        let e_elastic = elastic_solver.potential_ctx(&stretched, ctx).unwrap();
        let e_maxwell = maxwell_solver.potential_ctx(&stretched, ctx).unwrap();
        let scale_elastic =
            elastic_solver.energy_roundoff_scale(&stretched, &stretched, ctx, e_elastic, e_elastic);
        let scale_maxwell =
            maxwell_solver.energy_roundoff_scale(&stretched, &stretched, ctx, e_maxwell, e_maxwell);
        assert!(
            scale_elastic > 100.0 * e_elastic,
            "elastic membrane coordinate work should exceed net stored energy: scale={scale_elastic}, e={e_elastic}"
        );
        assert!(
            scale_maxwell > scale_elastic,
            "standalone Maxwell branch should add to the per-element coordinate scale: maxwell={scale_maxwell}, elastic={scale_elastic}"
        );
        let mut non_finite = stretched.clone();
        non_finite[0].x = f64::NAN;
        assert!(
            !maxwell_solver
                .energy_roundoff_scale(&stretched, &non_finite, ctx, e_maxwell, e_maxwell)
                .is_finite(),
            "non-finite membrane coordinates must fail closed"
        );
    }
}

#[cfg(test)]
mod self_contact_tests {
    use super::*;

    fn layers(pinned_bottom: bool) -> Solver {
        let rest: Vec<_> = (0..2)
            .flat_map(|_| {
                [
                    Vec2::new(-0.01, -0.01),
                    Vec2::new(0.01, -0.01),
                    Vec2::new(0.0, 0.01),
                ]
            })
            .collect();
        let x: Vec<_> = rest
            .iter()
            .enumerate()
            .map(|(i, p)| Vec3::new(p.x, p.y, if i < 3 { 0.0 } else { 0.006 }))
            .collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2], [3, 4, 5]],
            Membrane::orthotropic(1000.0, 1000.0, 0.0, 100.0, 0.05),
            1e-5,
            0.2,
        )
        .unwrap();
        let fixed: Vec<_> = (0..6)
            .map(|i| [true, true, pinned_bottom && i < 3])
            .collect();
        let mut solver = Solver::new(model, x, &fixed, Vec3::ZERO)
            .with_self_contact(ContactParams {
                dhat: 0.001,
                thickness: 0.0005,
                kappa: 100.0,
                mu: 0.0,
                eps_v: 0.001,
            })
            .unwrap();
        solver.tol = 1e-7;
        solver.max_newton = 200;
        solver
    }

    #[test]
    fn element_pattern_matches_triplets_with_mixed_pins_elastic_and_isolated_mass() {
        let Solver {
            mut model, mut x, ..
        } = layers(false);
        model.elastics.push(ElasticSegment {
            v: [1, 4],
            rest: 0.005,
            ea: 10.,
        });
        model.rest.push(Vec2::ZERO);
        model.mass.push(0.001);
        x.push(Vec3::ZERO);
        let mut fixed = [[false; 3]; 7];
        fixed[0] = [true; 3];
        fixed[1][1] = true;
        fixed[4][0] = true;
        let s = Solver::new(model, x, &fixed, Vec3::ZERO);
        let (_, fresh) = s.assemble(&s.x, Some((&s.x, 0.01)), true);
        let pattern = s.element_blocks_pattern();
        assert!(pattern.same_structure(&fresh));
        for row in s.nfree - 3..s.nfree {
            assert_eq!(pattern.row(row).0, &[row]);
        }
    }

    #[test]
    fn trial_shares_immutable_factors_but_rebinding_only_keeps_the_element_plan() {
        let mut s = layers(false);
        let params = s.contact.as_ref().unwrap().self_contact_params().unwrap();
        let (_, h) = s.assemble(&s.x, Some((&s.x, 0.01)), true);
        let rhs = vec![1.; s.nfree];
        let original = s.factor_and_solve_exact(&h, &rhs).unwrap();
        let trial = s.clone();
        assert!(Arc::ptr_eq(
            s.precond.as_ref().unwrap(),
            trial.precond.as_ref().unwrap()
        ));
        assert!(Arc::ptr_eq(
            s.symbolic.as_ref().unwrap(),
            trial.symbolic.as_ref().unwrap()
        ));
        assert!(Arc::ptr_eq(
            s.pattern.as_ref().unwrap(),
            trial.pattern.as_ref().unwrap()
        ));
        let rebound = trial.with_self_contact(params).unwrap();
        assert!(rebound.precond.is_none() && rebound.symbolic.is_none());
        assert!(rebound.pattern.is_none());
        assert!(Arc::ptr_eq(
            s.element_slots.as_ref().unwrap(),
            rebound.element_slots.as_ref().unwrap()
        ));
        assert_eq!(s.cached_factor_solve(&rhs).unwrap(), original);
    }

    #[test]
    fn changing_contact_couplings_match_fresh_triplets_bit_for_bit() {
        for pinned in [false, true] {
            let s = layers(pinned);
            assert!(s.element_slots.is_some());
            let mut fresh = s.clone();
            fresh.element_slots = None;
            for gap in [0.006, 0.0008, 0.0007, 0.006] {
                let mut x = s.x.clone();
                for p in &mut x[3..] {
                    p.z = gap;
                }
                for project in [false, true] {
                    let assemble =
                        |solver: &Solver| solver.assemble(&x, Some((&s.x, 0.01)), project);
                    let (g, a) = assemble(&s);
                    let (want_g, want_a) = assemble(&fresh);
                    assert!(a.same_structure(&want_a));
                    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                    assert_eq!(bits(&g), bits(&want_g));
                    for r in 0..a.nrows() {
                        assert_eq!(bits(a.row(r).1), bits(want_a.row(r).1));
                    }
                }
            }
        }
    }

    #[test]
    fn moving_layers_add_new_hessian_couplings_without_crossing() {
        let mut s = layers(false);
        for (i, v) in s.v.iter_mut().enumerate() {
            v.z = if i < 3 { 0.3 } else { -0.3 };
        }
        let rep = s.step(0.002).unwrap();
        assert!(rep.converged, "{rep:?}");
        let across_layers = |solver: &Solver| {
            let pattern = solver.pattern.as_ref().unwrap();
            pattern.columns(0).iter().any(|&v| v >= 3)
        };
        assert!(!across_layers(&s));
        let mut coupled = false;
        for _ in 0..12 {
            let rep = s.step(0.002).unwrap();
            assert!(rep.converged, "{rep:?}");
            s.audit_self_contact().unwrap();
            assert!(s.x[..3].iter().all(|p| p.z < s.x[3].z - 0.0005));
            let centroid = s.x.iter().map(|p| p.z).sum::<f64>() / 6.0;
            assert!(
                (centroid - 0.003).abs() < 1e-9,
                "unbalanced self-contact force"
            );
            coupled |= across_layers(&s);
        }
        assert!(
            coupled,
            "contact must add off-diagonal couplings between separate pieces"
        );
    }

    #[test]
    fn upper_layer_settles_on_cloth_without_a_body_collider() {
        let mut s = layers(true);
        s.gravity.z = -9.81;
        for _ in 0..30 {
            let rep = s.step(0.01).unwrap();
            assert!(rep.converged, "{rep:?}");
            s.audit_self_contact().unwrap();
        }
        let rep = s.static_solve().unwrap();
        assert!(rep.converged, "{rep:?}");
        for p in &s.x[3..] {
            assert!(p.z > 0.0005 && p.z < 0.0015, "layer height {}", p.z);
        }
        assert!(s.x[..3].iter().all(|p| p.z == 0.0));
        assert!(s.v.iter().all(|v| *v == Vec3::ZERO));
    }

    #[test]
    fn failed_line_search_preserves_the_characterized_state() {
        let rest = vec![Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)];
        let x: Vec<_> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let mut model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(1000.0, 1000.0, 0.0, 100.0, 0.05),
            0.0,
            0.2,
        )
        .unwrap();
        // Zero shear is the upper characterized boundary. Gravity pulls the sole free x DOF
        // into positive shear: every shortened line-search trial still leaves that domain.
        model
            .set_membrane_domains(&[Some(
                StrainDomain::new([[-0.1, 0.1], [-0.1, 0.1], [-0.1, 0.0]]).unwrap(),
            )])
            .unwrap();
        let mut s = Solver::new(
            model,
            x,
            &[[true; 3], [true; 3], [false, true, true]],
            Vec3::new(1.0, 0.0, 0.0),
        );
        let before = format!("{s:?}");
        let error = s.static_solve().unwrap_err();
        assert_eq!(error.code, RefusalCode::NotConverged);
        assert!(
            error.message.contains("1 failed line searches"),
            "{error:?}"
        );
        assert!(!error.message.contains("SolveReport"), "{error:?}");
        assert_eq!(format!("{s:?}"), before);
    }

    #[test]
    fn unconverged_step_preserves_contact_and_caches_then_replays() {
        let mut s = layers(false);
        for (i, v) in s.v.iter_mut().enumerate() {
            v.z = if i < 3 { 0.3 } else { -0.3 };
        }
        s.max_newton = 1;
        let mut control = s.clone();
        let before = format!("{s:?}");
        let refusal = s.step(0.002).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::NotConverged);
        assert!(refusal.message.contains("residual"));
        assert_eq!(format!("{s:?}"), before);

        s.max_newton = 200;
        control.max_newton = 200;
        let report = s.step(0.002).unwrap();
        assert!(report.converged);
        assert_eq!(report, control.step(0.002).unwrap());
        assert_eq!(s.x, control.x);
        assert_eq!(s.v, control.v);
    }

    #[test]
    fn a_solve_cut_short_by_contact_every_step_suggests_the_adaptive_barrier() {
        let advice = |speed: f64, adaptive: bool| {
            let mut s = layers(false);
            for (i, v) in s.v.iter_mut().enumerate() {
                v.z = if i < 3 { speed } else { -speed };
            }
            if adaptive {
                let policy = crate::contact::AdaptiveBarrierPolicy::default();
                let contact = s.contact.as_mut().unwrap();
                contact
                    .set_adaptive_barrier(policy, 1e-5, 1000.0, 9.81)
                    .unwrap();
            }
            s.max_newton = 1;
            let refusal = s.step(0.002).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::NotConverged);
            refusal.repairs[0].contains("--adaptive-barrier")
        };
        // The layers are 6 mm apart. At 3 m/s each they would pass through each other in this step.
        assert!(advice(3.0, false));
        assert!(!advice(3.0, true), "it is already on");
        assert!(!advice(0.3, false), "no contact within reach");
    }

    #[test]
    fn unconverged_static_solve_preserves_velocity_and_caches() {
        let mut s = layers(true);
        s.gravity.z = -9.81;
        s.v[3].z = 0.1;
        s.max_newton = 1;
        let before = format!("{s:?}");
        assert_eq!(
            s.static_solve().unwrap_err().code,
            RefusalCode::NotConverged
        );
        assert_eq!(format!("{s:?}"), before);
    }

    #[test]
    fn settling_requires_a_real_finite_quiet_window() {
        let mut s = layers(false);
        let before = format!("{s:?}");
        for (h0, h_max, speed, quiet, budget) in [
            (0.001, 0.01, 1e-3, 0, 3),
            (0.001, 0.01, 1e-3, 3, 2),
            (0.001, 0.0001, 1e-3, 3, 3),
            (0.001, f64::INFINITY, 1e-3, 3, 3),
            (0.001, 0.01, f64::NAN, 3, 3),
            (0.001, 0.01, 0.0, 3, 3),
        ] {
            assert_eq!(
                s.settle(h0, h_max, speed, quiet, budget).unwrap_err().code,
                RefusalCode::OutOfRange
            );
            assert_eq!(format!("{s:?}"), before);
        }
        let report = s.settle(0.001, 0.01, 1e-3, 3, 3).unwrap();
        assert!(report.settled);
        assert_eq!(report.steps, 3);
        assert_eq!(report.max_speed, 0.0);

        // Adaptive barrier scaling must also adapt kappa across `Solver::settle` steps while
        // leaving legacy fixed kappa untouched.
        let body = crate::contact::Body::new(
            vec![
                Vec3::new(-0.2, -0.2, 0.0),
                Vec3::new(0.2, -0.2, 0.0),
                Vec3::new(0.0, 0.2, 0.0),
            ],
            vec![[0, 1, 2]],
            0.1,
        )
        .unwrap();
        let rest = vec![
            Vec2::new(-0.01, -0.01),
            Vec2::new(0.01, -0.01),
            Vec2::new(0.0, 0.01),
        ];
        let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0003)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(1000.0, 1000.0, 0.0, 200.0, 1.0),
            1e-5,
            0.2,
        )
        .unwrap();
        let mean_m = model.mass.iter().sum::<f64>() / model.mass.len() as f64;
        let cparams = ContactParams {
            dhat: 1e-3,
            thickness: 1e-4,
            kappa: 10.0,
            mu: 0.0,
            eps_v: 1e-3,
        };
        let overload = Vec3::new(0.0, 0.0, -9.81 * 10.0);
        let mut legacy = Solver::new(
            model.clone(),
            x0.clone(),
            &[[true, true, false]; 3],
            overload,
        )
        .with_contact(body.clone(), cparams)
        .unwrap();
        let mut adaptive = Solver::new(model, x0, &[[true, true, false]; 3], overload)
            .with_contact(body, cparams)
            .unwrap();
        let policy = crate::contact::AdaptiveBarrierPolicy {
            target_gap_fraction: 0.5,
            min_gap_fraction: 0.35,
            growth_factor: 2.0,
            membrane_floor_scale: 0.0,
            kappa_min: 1e-3,
            kappa_max: 1e5,
        };
        adaptive
            .contact
            .as_mut()
            .unwrap()
            .set_adaptive_barrier(policy, mean_m, 1000.0, 9.81)
            .unwrap();
        let legacy_k0 = legacy.contact.as_ref().unwrap().params.kappa;
        let adaptive_k0 = adaptive.contact.as_ref().unwrap().params.kappa;
        // A 1-step compressed settle must not mutate kappa after its final accepted step.
        let mut one_step = adaptive.clone();
        let one_rep = one_step.settle(0.005, 0.01, 1e6, 1, 1).unwrap();
        assert!(one_rep.settled);
        assert_eq!(one_rep.steps, 1);
        assert_eq!(
            one_step.contact.as_ref().unwrap().params.kappa,
            adaptive_k0,
            "Solver::settle must not adapt kappa after its final settled step"
        );
        legacy.settle(0.005, 0.01, 1e-6, 1, 3).unwrap();
        adaptive.settle(0.005, 0.01, 1e-6, 1, 3).unwrap();
        assert_eq!(legacy.contact.as_ref().unwrap().params.kappa, legacy_k0);
        assert!(
            adaptive.contact.as_ref().unwrap().params.kappa > adaptive_k0,
            "Solver::settle must adapt barrier kappa across compressed settling steps ({adaptive_k0} -> {})",
            adaptive.contact.as_ref().unwrap().params.kappa
        );
    }

    #[test]
    fn self_contact_rejects_invalid_mutated_state_before_advancing() {
        let mut s = layers(false);
        for p in &mut s.x[3..] {
            p.z = 0.0;
        }
        let x = s.x.clone();
        let v = s.v.clone();
        assert_eq!(
            s.step(0.01).unwrap_err().code,
            RefusalCode::IntersectingStart
        );
        assert_eq!(s.x, x);
        assert_eq!(s.v, v);
        assert_eq!(
            s.static_solve().unwrap_err().code,
            RefusalCode::IntersectingStart
        );
        assert_eq!(
            s.step(f64::INFINITY).unwrap_err().code,
            RefusalCode::OutOfRange
        );
    }
}

#[cfg(test)]
mod strategy_and_integrator_tests {
    use super::*;

    fn creased_hinge(degrees: f64, target_degrees: f64) -> Solver {
        let rest = vec![
            Vec2::ZERO,
            Vec2::new(0.02, 0.0),
            Vec2::new(0.01, 0.02),
            Vec2::new(0.01, -0.02),
        ];
        let mut model = ClothModel::new(
            rest,
            &[[0, 1, 2], [1, 0, 3]],
            Membrane::orthotropic(1.0, 1.0, 0.0, 0.5, 1.0),
            1e-8,
            0.2,
        )
        .unwrap();
        model.bending_model = BendingModel::DiscreteShells;
        model
            .set_hinge_rest_angles(&[target_degrees.to_radians()])
            .unwrap();
        let (sin, cos) = ftx_core::det::sin_cos(degrees.to_radians());
        let x = vec![
            Vec3::ZERO,
            Vec3::new(0.02, 0.0, 0.0),
            Vec3::new(0.01, 0.02, 0.0),
            Vec3::new(0.01, -0.02 * cos, 0.02 * sin),
        ];
        let mut solver = Solver::new(
            model,
            x,
            &[[true; 3], [true; 3], [true; 3], [true, true, false]],
            Vec3::ZERO,
        );
        solver.tol = 1e-11;
        solver
    }

    #[test]
    fn discrete_shells_refuses_branch_crossing_and_preserves_accepted_state() {
        for strategy in [
            NewtonStrategy::ProjectedNewton,
            NewtonStrategy::AdaptiveIlu {
                pcg_iters: 64,
                max_shifts: 4,
            },
            NewtonStrategy::trust_region_default(),
        ] {
            for integrator in [
                TimeIntegrator::ImplicitEuler,
                TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 },
            ] {
                let mut solver = creased_hinge(170.0, -170.0);
                solver.newton_strategy = strategy;
                solver.integrator = integrator;
                solver.v[3].z = -1.0;
                let original = solver.clone();
                // The prescribed x/y constraints prevent unfolding the long way around.
                // Inertia requests a negative z across the hairpin, so the step must fail
                // rather than accepting a lower-energy value on the opposite angle branch.
                let error = solver.step(0.01).unwrap_err();
                assert_eq!(
                    error.code,
                    RefusalCode::NotConverged,
                    "{strategy:?} {integrator:?}: {error:?}"
                );
                assert_eq!(solver.x, original.x);
                assert_eq!(solver.v, original.v);
                assert_eq!(solver.a, original.a);
                assert_eq!(solver.accel_initialized, original.accel_initialized);
                assert_eq!(solver.pattern.is_some(), original.pattern.is_some());
            }
        }
        let mut hairpin = creased_hinge(0.0, 0.0);
        hairpin.x[3] = Vec3::new(0.01, 0.02, 0.0);
        assert_eq!(
            hairpin.step(0.01).unwrap_err().code,
            RefusalCode::OutOfRange
        );
        assert_eq!(
            hairpin.static_solve().unwrap_err().code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn discrete_shells_guards_generalized_alpha_midpoint_and_warm_start() {
        let solver = creased_hinge(35.0, 35.0);
        let params = GeneralizedAlphaParams::new(1.0).unwrap();
        let midpoint = creased_hinge(175.0, 35.0).x;
        let x0: Vec<_> = midpoint
            .iter()
            .zip(&solver.x)
            .map(|(&m, &x)| m * 2.0 - x)
            .collect();
        let dx = vec![-0.01];
        let ctx = StepContext::GeneralizedAlpha {
            x0: &x0,
            xt: &solver.x,
            h: 0.01,
            params,
            damping: None,
        };
        let endpoint_bound = solver.dihedral_step_bound(&dx, StepContext::Static);
        let both_bound = solver.dihedral_step_bound(&dx, ctx);
        assert!(both_bound > 0.0 && both_bound < endpoint_bound);
        let trial = solver.apply(&solver.x, &dx, both_bound);
        solver.potential_ctx(&trial, ctx).unwrap();
        let eval: Vec<_> = trial
            .iter()
            .zip(&x0)
            .map(|(&x, &x0)| params.eval_pos(x, x0))
            .collect();
        assert!(solver.model.hinges[0].dihedral_angle(&eval) > 0.0);

        for integrator in [
            TimeIntegrator::ImplicitEuler,
            TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 },
        ] {
            let mut plain = creased_hinge(170.0, 170.0);
            plain.integrator = integrator;
            let mut guessed = plain.clone();
            let guess = creased_hinge(-170.0, 170.0).x;
            let report = plain.step(0.001).unwrap();
            let guessed_report = guessed.step_with_guess(0.001, Some(&guess)).unwrap();
            assert_eq!(guessed.x, plain.x);
            assert_eq!(guessed.v, plain.v);
            assert_eq!(guessed_report.iterations, report.iterations);
            assert_eq!(guessed_report.ccd_limited, 0);
        }
    }

    #[test]
    fn carried_start_refuses_a_bending_branch_jump_before_newton() {
        for integrator in [
            TimeIntegrator::ImplicitEuler,
            TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 },
        ] {
            let mut solver = creased_hinge(170.0, 170.0);
            solver.integrator = integrator;
            let before = format!("{solver:?}");
            let guess = creased_hinge(-170.0, 170.0).x;
            let error = solver
                .step_at_body_with_guess(0.001, None, &guess)
                .unwrap_err();
            assert_eq!(error.code, RefusalCode::NotConverged);
            assert!(error.message.contains("bending branch"));
            assert_eq!(format!("{solver:?}"), before);
        }
    }

    #[test]
    fn rayleigh_bending_guards_solver_line_search_and_warm_start() {
        // Under default Quadratic bending + rayleigh_bending_s > 0, Solver::dihedral_step_bound
        // must still cap steps that cross the Δθ = ±π rate branch cut (e.g. θ₀ = +120°,
        // current θ = −50°, trial jumping to θ = −75°).
        let x0 = creased_hinge(120.0, 0.0).x;
        let near_cut = creased_hinge(-50.0, 0.0).x;
        let mut solver = creased_hinge(-50.0, 0.0);
        solver.model.bending_model = BendingModel::Quadratic;
        solver.damping = DampingOptions {
            rayleigh_bending_s: 0.01,
            ..DampingOptions::default()
        };
        let h = 0.01;
        let damp = DampingStep::build(
            &solver.model,
            solver.damping,
            &x0,
            h,
            VelocityMap::ImplicitEuler {
                x0: &x0,
                inv_h: 1.0 / h,
            },
        )
        .unwrap()
        .unwrap();
        // Only vertex 3's z-coordinate is free in `creased_hinge`; dz = -0.02 moves θ from
        // -50° across the Δθ = ±180° cut (-60°) to ~-70° while staying far from θ = ±180°.
        let p = vec![-0.02];
        // Without damping and under Quadratic bending, bound is unconstrained 1.0.
        assert_eq!(solver.dihedral_step_bound(&p, StepContext::Static), 1.0);
        // With Rayleigh bending damping active, bound must strictly cap the branch-crossing step.
        let ctx = StepContext::ImplicitEuler {
            xt: &near_cut,
            h,
            damping: Some(&damp),
        };
        let rate_bound = solver.dihedral_step_bound(&p, ctx);
        assert!(
            rate_bound > 0.0 && rate_bound < 1.0,
            "Quadratic + rayleigh_bending_s must cap Δθ = ±π crossing, got {rate_bound}"
        );
        let trial = solver.apply(&solver.x, &p, rate_bound);
        solver.potential_ctx(&trial, ctx).unwrap();

        // Under DiscreteShells + rayleigh_bending_s, the bound must be at least as tight as the
        // DiscreteShells-only bound when θ is far from ±π but near θ₀ ± π.
        solver.model.bending_model = BendingModel::DiscreteShells;
        let ds_only = solver.dihedral_step_bound(
            &p,
            StepContext::ImplicitEuler {
                xt: &near_cut,
                h,
                damping: None,
            },
        );
        let ds_plus_rate = solver.dihedral_step_bound(&p, ctx);
        assert!(
            ds_plus_rate > 0.0 && ds_plus_rate < ds_only,
            "DiscreteShells + rayleigh_bending_s must respect tighter rate cut: ds_plus_rate={ds_plus_rate} vs ds_only={ds_only}"
        );

        // Warm-start guess crossing the rate branch cut must be ignored under rayleigh_bending_s > 0.
        let mut plain = creased_hinge(120.0, 0.0);
        plain.model.bending_model = BendingModel::Quadratic;
        plain.damping = solver.damping;
        let mut guessed = plain.clone();
        let bad_guess = creased_hinge(-60.0, 0.0).x;
        let r_plain = plain.step(0.005).unwrap();
        let r_guess = guessed.step_with_guess(0.005, Some(&bad_guess)).unwrap();
        assert_eq!(guessed.x, plain.x);
        assert_eq!(guessed.v, plain.v);
        assert_eq!(r_guess.iterations, r_plain.iterations);
    }

    fn hanging_sheet() -> Solver {
        let (rest, tris) = grid(0.10, 0.08, 4, 3, Vec2::ZERO);
        let x: Vec<Vec3> = rest
            .iter()
            .map(|p| Vec3::new(p.x, p.y, 0.004 * (p.x / 0.10)))
            .collect();
        let fixed: Vec<[bool; 3]> = rest
            .iter()
            .map(|p| {
                if p.x == 0.0 {
                    [true, true, true]
                } else {
                    [false, false, false]
                }
            })
            .collect();
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(120.0, 90.0, 0.2, 30.0, 0.15),
            2e-4,
            0.22,
        )
        .unwrap();
        let mut s = Solver::new(model, x, &fixed, Vec3::new(0.0, 0.0, -9.81));
        s.tol = 1e-10;
        s
    }

    #[test]
    fn reordering_membranes_cannot_scatter_forces_to_the_previous_vertices() {
        let mut s = hanging_sheet();
        let first = s.assemble(&s.x, None, true);
        s.symbolic(&first.1).unwrap();
        assert!(s.fill_slots.is_some());
        // Same sparsity, same counts, even the same number of free coordinates per element.
        s.model.membranes.swap(2, 4);
        let mut x = s.x.clone();
        x[2].z += 0.004;
        let actual = s.assemble(&x, None, true);
        s.pattern = None;
        s.fill_slots = None;
        let fresh = s.assemble(&x, None, true);
        assert_eq!(actual.0, fresh.0);
        assert!(actual.1 == fresh.1, "stale local Hessian destinations");
    }

    /// Serial scatter and parallel gather both preserve the triplet assembly's bits on
    /// a compressed, curved sheet with pinned and fully free elements.
    #[test]
    fn gathered_assembly_equals_the_triplet_assembly_bit_for_bit() {
        let (rest, tris) = grid(0.4, 0.3, 40, 30, Vec2::ZERO);
        let fixed: Vec<[bool; 3]> = rest.iter().map(|p| [p.x == 0.0; 3]).collect();
        let x: Vec<Vec3> = rest
            .iter()
            .map(|p| Vec3::new(0.93 * p.x, p.y, 0.02 * ftx_core::det::sin(17.0 * p.x) * p.y))
            .collect();
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(120.0, 90.0, 0.2, 30.0, 0.15),
            2e-4,
            0.22,
        )
        .unwrap();
        let mut s = Solver::new(model, x.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81));
        let xt: Vec<Vec3> = x.iter().map(|p| *p + Vec3::new(0.0, 0.0, -0.001)).collect();
        let bits = |(g, a): &(Vec<f64>, Csr)| {
            let entries: Vec<(usize, u64)> = (0..a.nrows())
                .flat_map(|r| {
                    let (cols, vals) = a.row(r);
                    cols.iter()
                        .zip(vals)
                        .map(|(&c, v)| (c, v.to_bits()))
                        .collect::<Vec<_>>()
                })
                .collect();
            (g.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), entries)
        };
        let first = s.assemble(&x, Some((&xt, 0.01)), true);
        s.symbolic(&first.1).unwrap();
        assert!(
            s.fill_slots.is_some(),
            "a contact-free sheet fills its pattern"
        );
        let mut triplets = s.clone();
        triplets.pattern = None;
        triplets.fill_slots = None;
        let y: Vec<Vec3> = x
            .iter()
            .enumerate()
            .map(|(i, p)| *p + Vec3::new(0.0, 0.0, 1e-3 * ftx_core::det::cos(i as f64)))
            .collect();
        let gathered = s.assemble(&y, Some((&xt, 0.01)), true);
        assert!(gathered.1.nnz() > 4 * 2048, "several gather chunks");
        assert_eq!(
            bits(&gathered),
            bits(&triplets.assemble(&y, Some((&xt, 0.01)), true))
        );
    }

    #[test]
    fn adaptive_ilu_and_trust_region_steihaug_match_projected_newton_on_cloth() {
        let mut ref_solver = hanging_sheet();
        let rep_ref = ref_solver.step(0.01).unwrap();
        assert!(rep_ref.converged);

        let mut ilu_solver = hanging_sheet();
        ilu_solver.newton_strategy = NewtonStrategy::AdaptiveIlu {
            pcg_iters: 64,
            max_shifts: 4,
        };
        let rep_ilu = ilu_solver.step(0.01).unwrap();
        assert!(rep_ilu.converged, "{rep_ilu:?}");
        assert!(
            rep_ilu.factorizations <= rep_ref.factorizations,
            "ILU-PCG should not require more LDLT factorizations than ProjectedNewton"
        );
        for (a, b) in ref_solver.x.iter().zip(&ilu_solver.x) {
            assert!(
                (*a - *b).norm() < 1e-7,
                "AdaptiveIlu mismatch: {a:?} vs {b:?}"
            );
        }

        let mut tr_solver = hanging_sheet();
        tr_solver.newton_strategy = NewtonStrategy::TrustRegionSteihaug {
            initial_radius: 0.05,
            max_radius: 0.5,
            min_radius: 1e-12,
            cg_iters: 0,
        };
        let rep_tr = tr_solver.step(0.01).unwrap();
        assert!(rep_tr.converged, "{rep_tr:?}");
        assert_eq!(
            rep_tr.factorizations, 0,
            "Steihaug TR is factorization-free"
        );
        for (a, b) in ref_solver.x.iter().zip(&tr_solver.x) {
            assert!(
                (*a - *b).norm() < 1e-7,
                "TrustRegionSteihaug mismatch: {a:?} vs {b:?}"
            );
        }
    }

    #[test]
    fn trust_region_steihaug_escapes_buckling_compression_and_honors_contact_ccd() {
        // Compress a 2-triangle strip along x with small out-of-plane perturbation so the exact
        // Hessian has negative curvature; Steihaug TR must descend cleanly to equilibrium without
        // a single factorization.
        let (rest, tris) = grid(0.06, 0.03, 2, 1, Vec2::ZERO);
        let x: Vec<Vec3> = rest
            .iter()
            .map(|p| {
                let s = if p.x > 0.0 && p.x < 0.06 { 0.002 } else { 0.0 };
                Vec3::new(p.x * 0.96, p.y, s)
            })
            .collect();
        let fixed: Vec<[bool; 3]> = rest
            .iter()
            .map(|p| {
                if p.x == 0.0 || (p.x - 0.06).abs() < 1e-12 {
                    [true, true, true]
                } else {
                    [false, false, false]
                }
            })
            .collect();
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(80.0, 80.0, 0.0, 20.0, 0.1),
            1e-4,
            0.2,
        )
        .unwrap();
        let mut s = Solver::new(model, x, &fixed, Vec3::new(0.0, 0.0, -9.81));
        s.tol = 1e-9;
        s.newton_strategy = NewtonStrategy::TrustRegionSteihaug {
            initial_radius: 0.02,
            max_radius: 0.2,
            min_radius: 1e-12,
            cg_iters: 0,
        };
        let rep = s.step(0.005).unwrap();
        assert!(rep.converged, "{rep:?}");
        assert!(rep.energy_end <= rep.energy_start);
        assert_eq!(rep.factorizations, 0);
    }

    fn generalized_alpha_contact_sheet() -> Solver {
        let body = Body::new(
            vec![
                Vec3::new(-0.05, -0.05, -0.004),
                Vec3::new(0.08, -0.05, -0.004),
                Vec3::new(-0.05, 0.08, -0.004),
            ],
            vec![[0, 1, 2]],
            0.01,
        )
        .unwrap();
        let params = ContactParams {
            dhat: 1e-3,
            thickness: 2e-4,
            kappa: 50.0,
            mu: 0.2,
            eps_v: 1e-3,
        };
        let rest = vec![Vec2::ZERO, Vec2::new(0.02, 0.0), Vec2::new(0.0, 0.02)];
        let x: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(200.0, 200.0, 0.1, 40.0, 0.1),
            1e-5,
            0.2,
        )
        .unwrap();
        let mut s = Solver::new(model, x, &[[false; 3]; 3], Vec3::new(0.0, 0.0, -9.81))
            .with_contact(body, params)
            .unwrap();
        s.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.7 };
        s.tol = 1e-9;
        s
    }

    #[test]
    fn generalized_alpha_steps_cleanly_with_contact_without_penetration() {
        let mut s = generalized_alpha_contact_sheet();
        let thickness = s.contact.as_ref().unwrap().params.thickness;
        for _ in 0..15 {
            let rep = s.step(0.004).unwrap();
            assert!(rep.converged, "{rep:?}");
            for p in &s.x {
                assert!(
                    p.z > -0.004 + thickness,
                    "cloth penetrated body under GeneralizedAlpha: z={}",
                    p.z
                );
            }
        }
    }

    #[test]
    fn static_collider_swap_starts_from_the_new_contact_force() {
        let mut sheet = generalized_alpha_contact_sheet();
        assert!(sheet.step(0.0002).unwrap().converged);
        let old = sheet.initialized_acceleration().unwrap().to_vec();
        let contact = sheet.contact.as_ref().unwrap();
        let params = contact.params;
        let mut raised = contact.body.clone();
        let vertices = raised
            .vertices
            .iter()
            .map(|p| *p + Vec3::new(0., 0., 0.0033))
            .collect();
        raised.refit_vertices(vertices).unwrap();
        let mut swapped = sheet.with_contact(raised, params).unwrap();
        let mut fresh = swapped.clone();
        fresh.reset_acceleration();
        let expected = -fresh.nodal_reactions()[0] / fresh.model.mass[0];
        assert!((expected - old[0]).norm() > 1.);
        assert!(fresh.step(0.0002).unwrap().converged);
        assert!(swapped.step(0.0002).unwrap().converged);
        assert_eq!(swapped.x, fresh.x);
        assert_eq!(swapped.v, fresh.v);
        assert_eq!(swapped.acceleration(), fresh.acceleration());

        let rebound = swapped.with_self_contact(params).unwrap();
        assert!(rebound.initialized_acceleration().is_none());
    }

    #[test]
    fn generalized_alpha_carried_start_uses_accepted_body_acceleration_and_preserves_resets() {
        let mut actual = generalized_alpha_contact_sheet();
        let near_body: Vec<_> = actual
            .contact
            .as_ref()
            .unwrap()
            .body
            .vertices
            .iter()
            .map(|p| *p + Vec3::new(0., 0., 0.0033))
            .collect();
        actual
            .contact
            .as_mut()
            .unwrap()
            .body
            .refit_vertices(near_body)
            .unwrap();
        actual.v.fill(Vec3::new(0.02, -0.01, 0.01));
        let params = GeneralizedAlphaParams::new(0.7).unwrap();
        let h = 0.0002;
        let delta = Vec3::new(0.0001, 0., 0.00005);
        for phase in 0..4 {
            if phase == 1 {
                actual.damping.air_drag = Some(crate::damping::AirDrag {
                    air_velocity_m_s: [0.5, -0.25, 0.4],
                    ..crate::damping::AirDrag::standard()
                });
                actual.reset_acceleration();
                assert!(!actual.accel_initialized);
            } else if phase == 2 {
                let old_mass = actual.model.mass.clone();
                let old_velocity = actual.v.clone();
                let incoming = old_mass.iter().sum::<f64>() * 0.25;
                crate::liquid_mass::tests::initialize_prescribed(
                    &mut actual,
                    &[0.],
                    &[Vec3::new(-0.1, 0.05, 0.02)],
                );
                actual
                    .exchange_liquid(&[incoming], &[incoming], &[0.], &[vec![20.]])
                    .unwrap();
                assert_ne!(actual.model.mass, old_mass);
                assert_ne!(actual.v, old_velocity);
                assert!(!actual.accel_initialized);
                assert!(actual.acceleration().iter().all(|a| *a == Vec3::ZERO));
            } else if phase == 3 {
                // Explicitly initialized acceleration is an accepted state, even when it differs
                // from the instantaneous force. Carry must not silently recompute it.
                actual
                    .set_acceleration(vec![Vec3::new(0.3, -0.2, 0.1); actual.x.len()])
                    .unwrap();
            }
            let x0 = actual.x.clone();
            let v0 = actual.v.clone();
            // Independent full nodal residual evaluated BEFORE moving the body, then known drag.
            // Static initialization deliberately retains the existing friction-free convention.
            let a0 = if actual.accel_initialized {
                actual.acceleration().to_vec()
            } else {
                let mut force = actual.nodal_reactions();
                if let Some(drag) = actual.damping.air_drag {
                    for e in &actual.model.membranes {
                        let normal = (x0[e.v[1]] - x0[e.v[0]]).cross(x0[e.v[2]] - x0[e.v[0]]);
                        let norm = normal.norm();
                        let resistances = drag.triangle_nodal_resistance_forces(
                            0.5 * norm,
                            normal * (1. / norm),
                            e.v.map(|vertex| v0[vertex]),
                        );
                        for (&vertex, resistance) in e.v.iter().zip(resistances) {
                            force[vertex] += resistance;
                        }
                    }
                }
                force
                    .iter()
                    .zip(&actual.model.mass)
                    .map(|(f, m)| -*f / *m)
                    .collect()
            };
            let body_start = actual.contact.clone().unwrap();
            let body_end: Vec<_> = body_start
                .body
                .vertices
                .iter()
                .map(|p| *p + delta)
                .collect();
            let guess: Vec<_> = x0.iter().map(|p| *p + delta).collect();
            let mut initialized = actual.clone();
            initialized.set_acceleration(a0.clone()).unwrap();
            actual
                .contact
                .as_mut()
                .unwrap()
                .body
                .refit_vertices(body_end.clone())
                .unwrap();
            initialized
                .contact
                .as_mut()
                .unwrap()
                .body
                .refit_vertices(body_end.clone())
                .unwrap();
            let endpoint_body = format!("{:?}", actual.contact.as_ref().unwrap().body);
            let expected_energy = if phase == 0 {
                let endpoint_acceleration = -actual.nodal_reactions()[0] / actual.model.mass[0];
                assert!((endpoint_acceleration - a0[0]).norm() > 1.);
                let xt: Vec<_> = (0..x0.len())
                    .map(|i| params.predictor(x0[i], v0[i], a0[i], actual.gravity, h))
                    .collect();
                let ctx = StepContext::GeneralizedAlpha {
                    x0: &x0,
                    xt: &xt,
                    h,
                    params,
                    damping: None,
                };
                initialized.contact.as_mut().unwrap().update_lag_motion(
                    &x0,
                    None,
                    h,
                    Some(&body_start),
                );
                let seeded = initialized.potential_ctx(&guess, ctx).unwrap();
                assert!((seeded - initialized.potential_ctx(&x0, ctx).unwrap()).abs() > 1e-10);
                Some(seeded)
            } else {
                None
            };
            let reference = initialized
                .step_at_body_with_guess(h, Some(&body_start), &guess)
                .unwrap();
            let report = actual
                .step_at_body_with_guess(h, Some(&body_start), &guess)
                .unwrap();
            assert!(report.converged);
            if let Some(energy) = expected_energy {
                assert!((report.energy_start - energy).abs() < 1e-12);
            }
            assert!((report.energy_start - reference.energy_start).abs() < 1e-12);
            assert_ne!(actual.x, x0);
            for i in 0..x0.len() {
                assert!(
                    (actual.x[i] - initialized.x[i]).norm() < 1e-12,
                    "phase {phase}"
                );
                assert!(
                    (actual.v[i] - initialized.v[i]).norm() < 1e-9,
                    "phase {phase}"
                );
                assert!(
                    (actual.a[i] - initialized.a[i]).norm() < 1e-6,
                    "phase {phase}"
                );
                let (velocity, acceleration) =
                    params.corrector(x0[i], v0[i], a0[i], actual.x[i], h);
                assert!((actual.v[i] - velocity).norm() < 1e-9);
                assert!((actual.a[i] - acceleration).norm() < 1e-6);
            }
            assert_eq!(
                format!("{:?}", actual.contact.as_ref().unwrap().body),
                endpoint_body
            );
            assert_eq!(actual.contact.as_ref().unwrap().body.vertices, body_end);
            assert!(actual.accel_initialized);
        }
    }

    #[test]
    fn generalized_alpha_carried_refusal_restores_endpoint_body_and_cold_acceleration() {
        let mut original = generalized_alpha_contact_sheet();
        let body_start = original.contact.clone().unwrap();
        let delta = Vec3::new(0.0001, 0., 0.00005);
        let target: Vec<_> = body_start
            .body
            .vertices
            .iter()
            .map(|p| *p + delta)
            .collect();
        let valid_guess: Vec<_> = original.x.iter().map(|p| *p + delta).collect();
        original
            .contact
            .as_mut()
            .unwrap()
            .body
            .refit_vertices(target)
            .unwrap();
        let mut expected = original.clone();
        expected
            .step_at_body_with_guess(0.001, Some(&body_start), &valid_guess)
            .unwrap();
        for fault in ["length", "body_start", "non_finite", "newton"] {
            let mut solver = original.clone();
            let mut guess = valid_guess.clone();
            let mut start = body_start.clone();
            match fault {
                "length" => {
                    guess.pop();
                }
                "body_start" => {
                    start.body.vertices.pop();
                }
                "non_finite" => guess[1].z = f64::NAN,
                "newton" => solver.max_newton = 0,
                _ => unreachable!(),
            }
            let before = format!("{solver:?}");
            assert!(
                solver
                    .step_at_body_with_guess(0.001, Some(&start), &guess)
                    .is_err(),
                "{fault}"
            );
            assert_eq!(format!("{solver:?}"), before, "{fault}");
            assert!(!solver.accel_initialized);
            solver.max_newton = original.max_newton;
            solver
                .step_at_body_with_guess(0.001, Some(&body_start), &valid_guess)
                .unwrap();
            assert_eq!(format!("{solver:?}"), format!("{expected:?}"), "{fault}");
        }
    }

    #[test]
    fn generalized_alpha_refusal_is_transactional_on_acceleration_state() {
        let rest = vec![Vec2::ZERO, Vec2::new(0.02, 0.0), Vec2::new(0.0, 0.02)];
        let x: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(200.0, 200.0, 0.1, 40.0, 0.1),
            1e-5,
            0.2,
        )
        .unwrap();
        let mut s = Solver::new(
            model,
            x.clone(),
            &[[true; 3], [false; 3], [false; 3]],
            Vec3::new(0.0, 0.0, -9.81),
        );
        s.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.7 };
        assert!(!s.accel_initialized);
        // Refused warm-start length must leave x, v, a, and accel_initialized completely unchanged.
        assert!(s.step_with_guess(0.01, Some(&[Vec3::ZERO])).is_err());
        assert!(!s.accel_initialized);
        assert_eq!(s.x, x);
        assert_eq!(s.v, vec![Vec3::ZERO; 3]);
        assert_eq!(s.a, vec![Vec3::ZERO; 3]);
        // Refused stalled step (max_newton = 0) must likewise leave acceleration uninitialized.
        s.max_newton = 0;
        assert!(s.step(0.01).is_err());
        assert!(!s.accel_initialized);
        assert_eq!(s.x, x);
        assert_eq!(s.a, vec![Vec3::ZERO; 3]);

        // Subnormal time step overflowing Generalized-alpha mass coefficient (1/(beta*h^2))
        // must refuse cleanly and transactionally without initializing acceleration.
        s.max_newton = 30;
        let err_h = s.step(1e-200).unwrap_err();
        assert_eq!(err_h.code, RefusalCode::OutOfRange);
        assert!(!s.accel_initialized);
        assert_eq!(s.x, x);
        assert_eq!(s.a, vec![Vec3::ZERO; 3]);

        // Trust-region static solve matches ProjectedNewton to tight static residual tolerance,
        // and trust-region refusal attaches structured repair hints.
        let mut tr_static = Solver::new(
            s.model.clone(),
            x.clone(),
            &[[true; 3], [true; 3], [false; 3]],
            Vec3::new(0.0, 0.0, -9.81),
        );
        tr_static.newton_strategy = NewtonStrategy::trust_region_default();
        tr_static.tol = 1e-12;
        let rep_tr = tr_static.static_solve().unwrap();
        assert!(rep_tr.converged);
        let mut pn_static = Solver::new(
            s.model.clone(),
            x,
            &[[true; 3], [true; 3], [false; 3]],
            Vec3::new(0.0, 0.0, -9.81),
        );
        pn_static.tol = 1e-12;
        pn_static.static_solve().unwrap();
        let diff = (tr_static.x[2] - pn_static.x[2]).norm();
        assert!(diff < 1e-10, "static TR vs PN diff={diff}");

        let mut tr_refuse = tr_static;
        tr_refuse.max_newton = 0;
        let err = tr_refuse.step(0.01).unwrap_err();
        assert_eq!(err.code, RefusalCode::NotConverged);
        assert!(!err.repairs.is_empty());
    }

    #[test]
    fn adaptive_ilu_verifies_convergence_at_tight_tolerance_and_tr_refuses_truncated_cg() {
        // Stiff-membrane / soft-gravity triangle: initial membrane stretch makes in-plane forces
        // dominate ‖g‖₂ by >1e3 over gravity, so a loose 1e-2 Eisenstat–Walker solve must re-verify
        // at PCG_TOL before certifying convergence.
        let rest = vec![Vec2::ZERO, Vec2::new(0.1, 0.0), Vec2::new(0.0, 0.1)];
        let x0 = vec![
            Vec3::ZERO,
            Vec3::new(0.1, 0.0, 0.0),
            Vec3::new(0.0, 0.100_005, 0.0),
        ];
        let fixed = [[true; 3], [true; 3], [false; 3]];
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(1.0e6, 1.0e6, 0.2, 2.0e5, 0.1),
            1e-5,
            0.2,
        )
        .unwrap();
        let mut pn = Solver::new(
            model.clone(),
            x0.clone(),
            &fixed,
            Vec3::new(0.0, 0.0, -9.81),
        );
        pn.tol = 1e-10;
        pn.step(0.01).unwrap();

        let mut ilu = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.81));
        ilu.tol = 1e-10;
        ilu.newton_strategy = NewtonStrategy::adaptive_ilu_default();
        let rep = ilu.step(0.01).unwrap();
        assert!(rep.converged, "{rep:?}");
        assert!(
            (pn.x[2] - ilu.x[2]).norm() < 1e-9,
            "AdaptiveIlu stopped prematurely on soft mode: pn={:?}, ilu={:?}",
            pn.x[2],
            ilu.x[2]
        );

        // Trust-region Steihaug with cg_iters = 1 on a coupled sheet must not falsely certify
        // convergence when CG stops short of solving the Newton system.
        let mut tr = hanging_sheet();
        tr.tol = 1e-12;
        tr.max_newton = 3;
        tr.newton_strategy = NewtonStrategy::TrustRegionSteihaug {
            initial_radius: 0.05,
            max_radius: 0.5,
            min_radius: 1e-12,
            cg_iters: 1,
        };
        let err = tr.step(0.01).unwrap_err();
        assert_eq!(err.code, RefusalCode::NotConverged);
    }

    #[test]
    fn trust_region_rejected_interior_step_shrinks_radius_relative_to_step_norm() {
        // Free triangle above a stiff contact plane with a huge initial trust radius (1_000 m):
        // the first Newton step is far smaller than `initial_radius` and lands inside the barrier
        // (or CCD-clipped inside it), causing a rejection. Shrinking `delta` only by `0.25 * delta`
        // would spin for >=10 identical rejected iterations; shrinking to `min(0.25*delta, 0.25*||p||)`
        // immediately constrains the next Steihaug step and converges within a tight budget.
        let body = Body::new(
            vec![
                Vec3::new(-0.05, -0.05, -0.002),
                Vec3::new(0.15, -0.05, -0.002),
                Vec3::new(-0.05, 0.15, -0.002),
            ],
            vec![[0, 1, 2]],
            0.01,
        )
        .unwrap();
        let params = ContactParams {
            dhat: 5e-4,
            thickness: 1e-4,
            kappa: 1e4,
            mu: 0.0,
            eps_v: 1e-3,
        };
        let rest = vec![Vec2::ZERO, Vec2::new(0.04, 0.0), Vec2::new(0.0, 0.04)];
        let x: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(200.0, 200.0, 0.1, 40.0, 0.1),
            1e-5,
            0.2,
        )
        .unwrap();
        let mut s = Solver::new(
            model,
            x,
            &[[true; 3], [true; 3], [false; 3]],
            Vec3::new(0.0, 0.0, -50.0),
        )
        .with_contact(body, params)
        .unwrap();
        s.tol = 1e-9;
        s.max_newton = 20;
        s.newton_strategy = NewtonStrategy::TrustRegionSteihaug {
            initial_radius: 1_000.0,
            max_radius: 1_000.0,
            min_radius: 1e-12,
            cg_iters: 0,
        };
        let rep = s.step(0.05).unwrap();
        assert!(rep.converged, "{rep:?}");
        assert!(
            rep.halvings >= 1 && rep.halvings < 8,
            "expected at least one rejected-step contraction without spinning on delta=1000m: {rep:?}"
        );
        assert!(
            s.x[2].z > -0.002 + params.thickness,
            "cloth penetrated contact plane: z={}",
            s.x[2].z
        );
    }

    #[test]
    fn max_abs_or_nan_propagates_nan_and_static_search_rejects_nan_diagonal() {
        assert_eq!(max_abs_or_nan(&[]), 0.0);
        assert_eq!(max_abs_or_nan(&[-3.5, 2.0, 1.0]), 3.5);
        assert!(max_abs_or_nan(&[f64::NAN, 2.0]).is_nan());
        assert!(max_abs_or_nan(&[1.0, f64::NAN, 2.0]).is_nan());
        assert!(max_abs_or_nan(&[1.0, f64::INFINITY]).is_infinite());

        let rest = vec![Vec2::ZERO, Vec2::new(0.04, 0.0), Vec2::new(0.0, 0.04)];
        let x: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(200.0, 200.0, 0.1, 40.0, 0.1),
            1e-5,
            0.2,
        )
        .unwrap();
        let mut s = Solver::new(
            model,
            x,
            &[[true; 3], [true; 3], [false; 3]],
            Vec3::new(0.0, 0.0, -9.81),
        );
        let mut coo = crate::sparse::Coo::new(3, 3);
        coo.push(0, 0, f64::NAN);
        coo.push(1, 1, 10.0);
        coo.push(2, 2, 10.0);
        let a = coo.assemble();
        let mut rep = SolveReport::default();
        assert!(
            s.static_search_direction(&a, &[1.0, 1.0, 1.0], &mut rep)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn with_contact_replacement_preserves_adaptive_kappa_and_self_stick_slip() {
        let rest = vec![
            Vec2::ZERO,
            Vec2::new(0.04, 0.0),
            Vec2::new(0.0, 0.04),
            Vec2::new(0.1, 0.0),
            Vec2::new(0.14, 0.0),
            Vec2::new(0.1, 0.04),
        ];
        let x = vec![
            Vec3::new(0.0, 0.0, 0.01),
            Vec3::new(0.04, 0.0, 0.01),
            Vec3::new(0.0, 0.04, 0.01),
            Vec3::new(0.0, 0.0, 0.02),
            Vec3::new(0.04, 0.0, 0.02),
            Vec3::new(0.0, 0.04, 0.02),
        ];
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2], [3, 4, 5]],
            Membrane::orthotropic(200.0, 200.0, 0.1, 40.0, 0.1),
            1e-5,
            0.05,
        )
        .unwrap();
        let floor = |z: f64| {
            Body::new(
                vec![
                    Vec3::new(-0.1, -0.1, z),
                    Vec3::new(0.2, -0.1, z),
                    Vec3::new(-0.1, 0.2, z),
                ],
                vec![[0, 1, 2]],
                0.05,
            )
            .unwrap()
        };
        let params = ContactParams {
            dhat: 1e-3,
            thickness: 2e-4,
            kappa: 100.0,
            mu: 0.2,
            eps_v: 1e-3,
        };
        let self_params = ContactParams {
            thickness: 4e-4,
            ..params
        };
        let policy = crate::contact::AdaptiveBarrierPolicy::default();
        let body_ss = crate::contact::StickSlipFriction::new(0.6, 0.3, 0.02).unwrap();
        let self_ss = crate::contact::StickSlipFriction::new(0.5, 0.25, 0.01).unwrap();
        let mut solver = Solver::new(model, x, &[[false; 3]; 6], Vec3::new(0.0, 0.0, -9.81))
            .with_contact(floor(0.0), params)
            .unwrap()
            .with_self_contact(self_params)
            .unwrap();
        let adapted_k = {
            let c = solver.contact.as_mut().unwrap();
            let k = c.set_adaptive_barrier(policy, 1e-5, 200.0, 9.81).unwrap();
            c.set_stick_slip(body_ss).unwrap();
            c.set_self_stick_slip(self_ss).unwrap();
            k
        };
        let prev_self_k = solver
            .contact
            .as_ref()
            .unwrap()
            .self_contact_params()
            .unwrap()
            .kappa;
        assert!((adapted_k - 100.0).abs() > 1.0);

        // Replacing the collider with default params must preserve adaptive policy, adapted body
        // and self kappas, body stick-slip, and cloth-cloth self stick-slip.
        let solver = solver.with_contact(floor(-0.001), params).unwrap();
        let c = solver.contact.as_ref().unwrap();
        assert_eq!(c.adaptive_barrier(), Some(policy));
        assert_eq!(c.params.kappa, adapted_k);
        assert_eq!(c.self_contact_params().unwrap().kappa, prev_self_k);
        assert_eq!(c.stick_slip(), Some(body_ss));
        assert_eq!(c.self_stick_slip(), Some(self_ss));
    }

    #[test]
    fn step_with_guess_refuses_authored_crease_under_quadratic_bending() {
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.02, 0.0),
            Vec2::new(0.0, 0.02),
            Vec2::new(0.02, 0.02),
        ];
        let x: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let mut model = ClothModel::new(
            rest,
            &[[0, 1, 2], [1, 3, 2]],
            Membrane::orthotropic(1000.0, 1000.0, 0.0, 100.0, 0.05),
            1e-4,
            0.2,
        )
        .unwrap();
        model.set_hinge_rest_angles(&[0.5]).unwrap();
        let mut solver = Solver::new(
            model,
            x.clone(),
            &[[true; 3], [true; 3], [false; 3], [false; 3]],
            Vec3::ZERO,
        );
        let err = solver
            .step_with_guess(0.01, Some(&x))
            .expect_err("step_with_guess must refuse authored creases under Quadratic bending");
        assert_eq!(err.code, RefusalCode::InvalidDocument);
    }

    fn vbd_rayleigh_panel_model(normal: bool) -> (ClothModel, Vec<Vec3>) {
        use ftx_pattern::material_bending::BendingTensor;

        let (rest, triangles) = grid(0.12, 0.08, 5, 4, Vec2::ZERO);
        let flat = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let mut model = ClothModel::new(
            rest.clone(),
            &triangles,
            Membrane::orthotropic(500.0, 300.0, 0.2, 60.0, 1.0),
            1e-5,
            0.15,
        )
        .unwrap();
        let mut law = BendingTensor::new(0.002, 0.005, 0.0004, 0.003).unwrap();
        if normal {
            law = law.normal_projected();
        }
        model
            .set_panel_bending(
                &rest,
                &triangles,
                &(0..rest.len()).collect::<Vec<_>>(),
                &vec![Some(law); triangles.len()],
            )
            .unwrap();
        assert!((0..model.hinges.len()).all(|i| model.hinge_rigidity(i) == 0.0));
        (model, flat)
    }

    #[test]
    fn vbd_colored_sweep_retains_source_panel_rayleigh_force() {
        for normal in [false, true] {
            let (model, flat) = vbd_rayleigh_panel_model(normal);
            let previous: Vec<_> = flat
                .iter()
                .map(|p| {
                    Vec3::new(
                        p.x,
                        p.y,
                        0.7 * p.x * p.x + 0.4 * p.y * p.y - 0.2 * p.x * p.y,
                    )
                })
                .collect();
            let mut solver = Solver::new(
                model,
                flat.clone(),
                &vec![[true, true, false]; flat.len()],
                Vec3::ZERO,
            );
            solver.damping.rayleigh_bending_s = 0.02;
            let h = 0.01;
            let damping = DampingStep::build(
                &solver.model,
                solver.damping,
                &previous,
                h,
                VelocityMap::ImplicitEuler {
                    x0: &previous,
                    inv_h: 1.0 / h,
                },
            )
            .unwrap();
            let ctx = StepContext::ImplicitEuler {
                xt: &flat,
                h,
                damping: damping.as_ref(),
            };
            // Flat rest and its coincident inertial target exert no force. Only the rate
            // relative to the previous bent state resists this trial flattening. Confirm
            // a descent direction from potential values, independently of local assembly.
            let energy = solver.potential_ctx(&flat, ctx).unwrap();
            assert!(energy > 1e-6);
            let directional_energy = |scale: f64| {
                let candidate: Vec<_> = flat
                    .iter()
                    .zip(&previous)
                    .map(|(&p, &old)| p + (old - p) * scale)
                    .collect();
                solver.potential_ctx(&candidate, ctx).unwrap()
            };
            let fd = (directional_energy(1e-5) - directional_energy(-1e-5)) / 2e-5;
            assert!(fd < -energy, "normal={normal}: rate derivative {fd}");

            let vbd = VbdStructure::build(&solver.model, &solver.free, 1);
            let mut dx = vec![Vec3::ZERO; flat.len()];
            let mut trial = flat.clone();
            let after = solver
                .vbd_colored_sweep(
                    ctx,
                    &vbd,
                    energy,
                    &mut dx,
                    &mut trial,
                    &mut SolveReport::default(),
                )
                .unwrap();
            assert!(
                after < energy * 0.99,
                "normal={normal}: panel rate force must drive the local sweep: {energy} -> {after}"
            );
            assert!(
                solver
                    .x
                    .iter()
                    .zip(&flat)
                    .any(|(p, q)| (p.z - q.z).abs() > 1e-6)
            );
            for (p, q) in solver.x.iter().zip(&flat) {
                assert_eq!((p.x, p.y), (q.x, q.y));
            }
        }
    }

    #[test]
    fn vbd_colored_sweep_uses_source_panel_rayleigh_tangent_for_both_integrators() {
        for normal in [false, true] {
            for generalized_alpha in [false, true] {
                let (model, flat) = vbd_rayleigh_panel_model(normal);
                let vertex = 2 * 6 + 2;
                let mut fixed = vec![[true; 3]; flat.len()];
                fixed[vertex][2] = false;
                // At flat rest, the bending tangent comes from the independently evaluated
                // panel energy; the membrane has no first-order out-of-plane stiffness.
                let bending_energy = |z: f64| {
                    let mut x = flat.clone();
                    x[vertex].z = z;
                    model
                        .panel_bending_patches()
                        .iter()
                        .map(|p| p.energy(&x))
                        .sum::<f64>()
                };
                let delta = 1e-7;
                let stiffness = (bending_energy(delta) + bending_energy(-delta)
                    - 2.0 * bending_energy(0.0))
                    / (delta * delta);
                assert!(stiffness > 0.0);
                let mut solver = Solver::new(model, flat.clone(), &fixed, Vec3::ZERO);
                solver.damping.rayleigh_bending_s = 0.02;
                let h = 0.01;
                let drive = 1e-6;
                let mut xt = flat.clone();
                xt[vertex].z = drive;
                let params = GeneralizedAlphaParams::new(0.4).unwrap();
                let velocity = if generalized_alpha {
                    VelocityMap::GeneralizedAlpha {
                        x0: &flat,
                        v_base: vec![Vec3::ZERO; flat.len()],
                        c_v: params.elastic_weight() * params.gamma / (params.beta * h),
                    }
                } else {
                    VelocityMap::ImplicitEuler {
                        x0: &flat,
                        inv_h: 1.0 / h,
                    }
                };
                let damping =
                    DampingStep::build(&solver.model, solver.damping, &flat, h, velocity).unwrap();
                let (ctx, mass_scale, elastic_weight) = if generalized_alpha {
                    (
                        StepContext::GeneralizedAlpha {
                            x0: &flat,
                            xt: &xt,
                            h,
                            params,
                            damping: damping.as_ref(),
                        },
                        params.mass_coeff(h),
                        params.elastic_weight(),
                    )
                } else {
                    (
                        StepContext::ImplicitEuler {
                            xt: &xt,
                            h,
                            damping: damping.as_ref(),
                        },
                        1.0 / (h * h),
                        1.0,
                    )
                };
                let inertia = solver.model.mass[vertex] * mass_scale;
                let expected = inertia * drive
                    / (inertia
                        + stiffness * (elastic_weight + solver.damping.rayleigh_bending_s / h));
                let vbd = VbdStructure::build(&solver.model, &solver.free, 1);
                let energy = solver.potential_ctx(&flat, ctx).unwrap();
                let mut dx = vec![Vec3::ZERO; flat.len()];
                let mut trial = flat.clone();
                let mut report = SolveReport::default();
                let after = solver
                    .vbd_colored_sweep(ctx, &vbd, energy, &mut dx, &mut trial, &mut report)
                    .unwrap();
                assert_eq!(report.halvings, 0);
                assert!(after < energy);
                assert!(
                    (solver.x[vertex].z - expected).abs() < expected * 1e-5,
                    "normal={normal}, generalized_alpha={generalized_alpha}: got {}, expected {expected}",
                    solver.x[vertex].z
                );
            }
        }
    }

    #[test]
    fn constitutive_models_admit_principal_nonlinear_and_refuse_unsupported_bending_or_plasticity()
    {
        use ftx_pattern::{
            material_bending::BendingTensor,
            material_catalog::Selection,
            materials::{CATALOG_SCHEMA, Catalog},
        };

        // 1. Orthotropic panel-bending patches must refuse BendingModel::DiscreteShells fail-closed,
        //    while succeeding under BendingModel::Quadratic.
        let (rest, tris) = crate::hex_grid(0.08, 0.08, 0.03, Vec2::ZERO);
        let weld: Vec<usize> = (0..rest.len()).collect();
        let tensor = BendingTensor::new(2e-3, 5e-4, 1e-4, 3e-4).unwrap();
        let mut pb_model = ClothModel::new(
            rest.clone(),
            &tris,
            Membrane::orthotropic(1000.0, 1000.0, 0.0, 200.0, 1.0),
            2e-4,
            0.2,
        )
        .unwrap();
        pb_model
            .set_panel_bending(&rest, &tris, &weld, &vec![Some(tensor); tris.len()])
            .unwrap();
        assert!(!pb_model.panel_bending_patches().is_empty());
        let x: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let mut fixed = vec![[false; 3]; rest.len()];
        fixed[0] = [true; 3];
        fixed[1] = [true; 3];
        // Static admission needs a third, noncollinear support to remove rigid rotation.
        fixed[rest.len() - 1] = [true; 3];

        pb_model.bending_model = BendingModel::DiscreteShells;
        let mut pb_solver = Solver::new(pb_model.clone(), x.clone(), &fixed, Vec3::ZERO);
        assert_eq!(
            pb_solver.check_bending_model().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            pb_solver.step(0.01).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            pb_solver.step_with_guess(0.01, Some(&x)).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            pb_solver.static_solve().unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        pb_model.bending_model = BendingModel::Quadratic;
        let mut pb_rayleigh = Solver::new(pb_model.clone(), x.clone(), &fixed, Vec3::ZERO);
        pb_rayleigh.damping.rayleigh_bending_s = 0.002;
        pb_rayleigh.check_constitutive_models().unwrap();
        pb_rayleigh.step(0.01).unwrap();
        pb_rayleigh.step_with_guess(0.01, Some(&x)).unwrap();
        pb_rayleigh.static_solve().unwrap();

        let mut pb_ok = Solver::new(pb_model, x, &fixed, Vec3::ZERO);
        pb_ok.check_constitutive_models().unwrap();
        pb_ok.step(0.01).unwrap();

        // 2. Principal compression reaches characterized nonlinear laws through every solver
        //    entry point. Plastic return maps still require AxisAligned compression.
        let selected: Selection = serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-parallel-membrane.json"
        ))
        .unwrap();
        let material = Catalog {
            schema: CATALOG_SCHEMA.into(),
            materials: Vec::new(),
        }
        .resolve(&selected)
        .unwrap();
        let tri_rest = vec![Vec2::ZERO, Vec2::new(0.04, 0.0), Vec2::new(0.0, 0.04)];
        let tri_x = vec![
            Vec3::ZERO,
            Vec3::new(0.04, 0.0, 0.0),
            Vec3::new(0.0, 0.04, 0.0),
        ];
        let tri_fixed = [[true; 3], [true; 3], [false; 3]];

        // 2a. Nonlinear CompiledMembrane (`element_responses`)
        let nl_record: ftx_pattern::materials::Material = serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-nonlinear.json"
        ))
        .unwrap();
        let mut nl_selection = selected.clone();
        nl_selection.id.clone_from(&nl_record.id);
        nl_selection.expected_sha256 = None;
        nl_selection.record = Some(nl_record);
        let nl_snapshot = Catalog {
            schema: CATALOG_SCHEMA.into(),
            materials: Vec::new(),
        }
        .resolve(&nl_selection)
        .unwrap();
        let compiled = nl_snapshot.membrane_response().unwrap().unwrap();
        let mut nl_model = ClothModel::new(
            tri_rest.clone(),
            &[[0, 1, 2]],
            Membrane::orthotropic(1000.0, 600.0, 0.0, 300.0, 0.05),
            0.0,
            0.2,
        )
        .unwrap();
        nl_model.set_membrane_responses(&[Some(compiled)]).unwrap();
        nl_model.compression_model = CompressionModel::Principal;
        let mut nl_solver = Solver::new(nl_model.clone(), tri_x.clone(), &tri_fixed, Vec3::ZERO);
        nl_solver.check_constitutive_models().unwrap();
        nl_solver.step(0.01).unwrap();
        nl_solver.step_with_guess(0.01, Some(&tri_x)).unwrap();
        nl_solver.static_solve().unwrap();

        // Mixed principal tension/compression must use the same law for energy, Newton
        // assembly and exported material reactions, including the fixed vertices.
        nl_solver.x[2] = Vec3::new(0.006, 0.039, 0.0);
        let principal_energy = nl_model.elastic_energy(&nl_solver.x);
        let forces = nl_solver.checked_elastic_forces().unwrap();
        let (gradient, _) = nl_solver.assemble_static_exact();
        for axis in 0..3 {
            assert!((gradient[axis] + forces[2][axis]).abs() < 1e-12);
        }
        let eps = 1e-7;
        for vertex in 0..3 {
            for axis in 0..3 {
                let mut plus = nl_solver.x.clone();
                let mut minus = plus.clone();
                let offset = [
                    Vec3::new(eps, 0.0, 0.0),
                    Vec3::new(0.0, eps, 0.0),
                    Vec3::new(0.0, 0.0, eps),
                ][axis];
                plus[vertex] += offset;
                minus[vertex] -= offset;
                let derivative = (nl_model.elastic_energy(&plus) - nl_model.elastic_energy(&minus))
                    / (2.0 * eps);
                assert!((forces[vertex][axis] + derivative).abs() < 1e-6);
            }
        }
        nl_solver.step(0.001).unwrap();
        assert!(nl_solver.x.iter().all(|p| p.is_finite()));

        nl_model.compression_model = CompressionModel::AxisAligned;
        let axis_energy =
            nl_model.elastic_energy(&[tri_x[0], tri_x[1], Vec3::new(0.006, 0.039, 0.0)]);
        assert!((principal_energy - axis_energy).abs() > 1e-6);
        let mut nl_ok = Solver::new(nl_model, tri_x.clone(), &tri_fixed, Vec3::ZERO);
        nl_ok.check_constitutive_models().unwrap();
        nl_ok.step(0.01).unwrap();

        // Softening cannot admit a physical strain outside the source's characterized domain.
        nl_solver.x[2] = Vec3::new(0.0, 0.12, 0.0);
        let before = (
            nl_solver.x.clone(),
            nl_solver.v.clone(),
            nl_solver.a.clone(),
        );
        assert_eq!(
            nl_solver.step(0.01).unwrap_err().code,
            RefusalCode::OutOfRange
        );
        assert_eq!((nl_solver.x, nl_solver.v, nl_solver.a), before);

        // 2b. Membrane plasticity
        let mut pl_model = ClothModel::new(
            tri_rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(1000.0, 600.0, 0.0, 300.0, 1.0),
            0.0,
            0.2,
        )
        .unwrap();
        pl_model.compression_model = CompressionModel::Principal;
        let mut pl_solver = Solver::new(pl_model.clone(), tri_x.clone(), &tri_fixed, Vec3::ZERO)
            .with_membrane_histories(
                &[material.membrane_relaxation().unwrap()],
                &[material.membrane_plasticity().unwrap()],
            )
            .unwrap();
        assert_eq!(
            pl_solver.check_constitutive_models().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            pl_solver.step(0.01).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        pl_model.compression_model = CompressionModel::AxisAligned;
        let mut pl_ok = Solver::new(pl_model, tri_x.clone(), &tri_fixed, Vec3::ZERO)
            .with_membrane_histories(
                &[material.membrane_relaxation().unwrap()],
                &[material.membrane_plasticity().unwrap()],
            )
            .unwrap();
        pl_ok.check_constitutive_models().unwrap();
        pl_ok.step(0.01).unwrap();

        // 2c. A source-bound Maxwell law supports both compression transforms.
        let relax_sel: Selection = serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-relaxation.json"
        ))
        .unwrap();
        let relax_mat = Catalog {
            schema: CATALOG_SCHEMA.into(),
            materials: Vec::new(),
        }
        .resolve(&relax_sel)
        .unwrap();
        let rm = relax_mat.mechanics().unwrap();
        let mut rx_model = ClothModel::new(
            vec![Vec2::ZERO, Vec2::new(0.04, 0.0), Vec2::new(0.0, 0.04)],
            &[[0, 1, 2]],
            Membrane::orthotropic(rm.warp_n_m, rm.weft_n_m, rm.poisson, rm.shear_n_m, 0.05),
            0.0,
            rm.areal_kg_m2,
        )
        .unwrap();
        for compression_model in [CompressionModel::AxisAligned, CompressionModel::Principal] {
            rx_model.compression_model = compression_model;
            let mut rx_solver =
                Solver::new(rx_model.clone(), tri_x.clone(), &tri_fixed, Vec3::ZERO)
                    .with_relaxation(&[relax_mat.membrane_relaxation().unwrap()])
                    .unwrap();
            rx_solver.check_constitutive_models().unwrap();
            rx_solver.step(0.01).unwrap();
        }
    }

    #[test]
    fn generalized_alpha_initial_acceleration_matches_rayleigh_damping_limit() {
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 0.02),
            Vec2::new(-0.02, 0.01),
            Vec2::new(0.02, 0.01),
        ];
        let tris = [[0, 1, 2], [1, 0, 3]];
        let mut model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(400.0, 300.0, 0.2, 80.0, 1.0),
            5e-4,
            0.2,
        )
        .unwrap();
        model.bending_model = BendingModel::DiscreteShells;
        let x0 = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.02, 0.0),
            Vec3::new(-0.02, 0.01, 0.0),
            Vec3::new(0.019, 0.011, 0.004),
        ];
        // Nonzero initial velocity with both in-plane stretch and out-of-plane hinge folding.
        let v0 = vec![
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::new(0.25, -0.1, 0.4),
        ];
        let fixed = [[true; 3], [true; 3], [true; 3], [false; 3]];
        let damping = DampingOptions {
            air_drag: None,
            rayleigh_membrane_s: 0.001,
            rayleigh_bending_s: 0.002,
        };
        let make = |tol: f64| {
            let mut s = Solver::new(
                model.clone(),
                x0.clone(),
                &fixed,
                Vec3::new(0.0, 0.0, -9.81),
            );
            s.v = v0.clone();
            s.tol = tol;
            s.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.9 };
            s.damping = damping;
            s
        };
        let probe = make(1e-9);
        let (g_static, _) = probe.assemble_static_exact();
        let f_rayleigh = damping
            .initial_rayleigh_resistance(&probe.model, &x0, &v0)
            .unwrap();
        assert!(
            f_rayleigh[3].norm() > 1e-3,
            "Rayleigh initial resistance must be non-trivial"
        );
        let a_true = Vec3::new(
            -(g_static[0] + f_rayleigh[3].x) / probe.model.mass[3],
            -(g_static[1] + f_rayleigh[3].y) / probe.model.mass[3],
            -(g_static[2] + f_rayleigh[3].z) / probe.model.mass[3],
        );
        // Keep h * tol = 1e-15 m well above IEEE-754 position ULP (~3.5e-18 m at x = 0.02 m).
        // Without Rayleigh resistance in a0, rho_inf=0.9 injects an O(1) jump into a1 as h -> 0;
        // with consistent a0, a1 approaches a_true at O(h).
        let rel_err = |h: f64, tol: f64| -> f64 {
            let mut s = make(tol);
            s.step(h).unwrap();
            (s.acceleration()[3] - a_true).norm() / a_true.norm()
        };
        let err_coarse = rel_err(1e-6, 1e-9);
        let err_fine = rel_err(1e-7, 1e-8);
        assert!(
            err_fine < 5e-3,
            "consistent Generalized-alpha a1 must match Rayleigh continuum limit: err_fine={err_fine:.3e}, err_coarse={err_coarse:.3e}"
        );
        assert!(
            err_fine < 0.2 * err_coarse,
            "consistent Generalized-alpha a1 must refine cleanly with h: err_fine={err_fine:.3e}, err_coarse={err_coarse:.3e}"
        );
    }

    #[test]
    fn generalized_alpha_stiff_rayleigh_cold_start_stays_bounded_and_preserves_rigid_fall() {
        // Stiff parabolic regime (h * beta_m * K / m >> 1): explicit a0 = -C_R v0 / m shoots
        // the Generalized-alpha predictor backwards by O(h * C_R / M), whereas the step-consistent
        // solve (M + h C_R) a0 = f0 - C_R v0 keeps the cold start bounded while still vanishing on
        // rigid free fall.
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.006, 0.0),
            Vec2::new(0.003, 0.006),
        ];
        let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(
            rest,
            &[[0, 1, 2]],
            Membrane::orthotropic(1200.0, 600.0, 0.25, 100.0, 1.0),
            0.0,
            0.18,
        )
        .unwrap();
        let damping = DampingOptions {
            air_drag: None,
            rayleigh_membrane_s: 0.001,
            rayleigh_bending_s: 0.0,
        };
        let mut stiff = Solver::new(
            model.clone(),
            x0.clone(),
            &[[true; 3], [true; 3], [false; 3]],
            Vec3::new(0.0, 0.0, -9.81),
        );
        stiff.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 };
        stiff.damping = damping;
        stiff.v[2] = Vec3::new(0.0, 80.0, 0.0);
        let rep = stiff.step(0.01).unwrap();
        assert!(rep.converged);
        assert!(
            rep.energy_start < 1.0,
            "cold-start stiff Rayleigh energy must stay bounded (not O(1e3..1e6) J): {}",
            rep.energy_start
        );
        assert!(
            (stiff.x[2] - x0[2]).norm() < 5e-3,
            "stiff overdamped start must not overshoot: dx={:?}",
            stiff.x[2] - x0[2]
        );
        assert!(
            stiff.v[2].norm() <= 80.0,
            "damped step must not amplify speed: v={:?}",
            stiff.v[2]
        );

        // Rigid ballistic fall with the same Rayleigh damping must match exact -½ g t² to 1e-12.
        let mut free_fall = Solver::new(
            model,
            x0.clone(),
            &[[false; 3]; 3],
            Vec3::new(0.0, 0.0, -9.81),
        );
        free_fall.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 };
        free_fall.damping = damping;
        free_fall.tol = 1e-12;
        free_fall.step(0.01).unwrap();
        assert!(
            (free_fall.x[0].z - (-0.5 * 9.81 * 1e-4)).abs() < 1e-12,
            "rigid fall z={}",
            free_fall.x[0].z
        );
        assert!(
            (free_fall.a[0].z - (-9.81)).abs() < 1e-11,
            "rigid fall a={:?}",
            free_fall.a[0]
        );
    }

    #[test]
    fn newton_stops_immediately_on_sub_ulp_noop_instead_of_burning_factorizations() {
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 0.02),
            Vec2::new(-0.02, 0.01),
            Vec2::new(0.02, 0.01),
        ];
        let tris = [[0, 1, 2], [1, 0, 3]];
        let mut model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(400.0, 300.0, 0.2, 80.0, 1.0),
            5e-4,
            0.2,
        )
        .unwrap();
        model.bending_model = BendingModel::DiscreteShells;
        let x0 = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.02, 0.0),
            Vec3::new(-0.02, 0.01, 0.0),
            Vec3::new(0.019, 0.011, 0.004),
        ];
        for (strategy, pcg_iters) in [
            (NewtonStrategy::ProjectedNewton, 0),
            (NewtonStrategy::ProjectedNewton, 20),
            (NewtonStrategy::adaptive_ilu_default(), 0),
            (NewtonStrategy::trust_region_default(), 0),
        ] {
            let mut solver = Solver::new(
                model.clone(),
                x0.clone(),
                &[[true; 3], [true; 3], [true; 3], [false; 3]],
                Vec3::new(0.0, 0.0, -9.81),
            );
            solver.v[3] = Vec3::new(0.25, -0.1, 0.4);
            // Demanding tol * h = 1e-19 m is below 0.5 ULP(0.019 m) (~1.73e-18 m), so the final
            // Newton update rounds bit-identically onto `self.x`. Exact direct, cached-factor PCG,
            // and Eisenstat–Walker AdaptiveIlu solves must remain fail-closed (NotConverged)
            // without replaying 300 iterations.
            solver.tol = 1e-13;
            solver.max_newton = 300;
            solver.pcg_iters = pcg_iters;
            solver.newton_strategy = strategy;
            solver.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.9 };
            solver.damping = DampingOptions {
                air_drag: None,
                rayleigh_membrane_s: 0.005,
                rayleigh_bending_s: 0.008,
            };
            let err = solver.step(1e-6).unwrap_err();
            assert_eq!(err.code, RefusalCode::NotConverged);
            assert!(
                !err.message.contains("after 300 iterations"),
                "{strategy:?} (pcg_iters={pcg_iters}): sub-ULP no-op step must terminate early instead of burning all max_newton iterations: {}",
                err.message
            );
        }
    }

    #[test]
    fn generalized_alpha_initial_acceleration_matches_prescribed_wind_limit() {
        let (rest, tris) = grid(0.10, 0.10, 2, 2, Vec2::ZERO);
        let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let fixed = vec![[false; 3]; rest.len()];
        let areal = 0.15;
        let g = Vec3::new(0.0, 0.0, -9.81);
        let drag = crate::damping::AirDrag {
            air_velocity_m_s: [1.5, -0.5, 4.0],
            ..crate::damping::AirDrag::standard()
        };
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(500.0, 300.0, 0.2, 80.0, 1.0),
            1e-5,
            areal,
        )
        .unwrap();
        // Flat unconstrained sheet at rest in uniform wind has exact initial acceleration:
        // a_true = g - F_res(0 - v_air) / (areal * area) on every vertex.
        let f_res = drag.triangle_resistance_force(1.0, Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO);
        let a_true = g - f_res * (1.0 / areal);

        // Keep step tolerance well above IEEE-754 position ULP (~1.4e-17 m at x = 0.10 m) so
        // h * tol = 1e-15 m converges cleanly while proving O(h) approach to a_true with no step-1 jump.
        let max_rel_err = |h: f64, tol: f64| -> f64 {
            let mut solver = Solver::new(model.clone(), x0.clone(), &fixed, g);
            solver.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.9 };
            solver.damping = DampingOptions {
                air_drag: Some(drag),
                rayleigh_membrane_s: 0.0,
                rayleigh_bending_s: 0.0,
            };
            solver.tol = tol;
            solver.step(h).unwrap();
            solver
                .acceleration()
                .iter()
                .map(|&a1| (a1 - a_true).norm() / a_true.norm())
                .fold(0.0_f64, f64::max)
        };

        let err_coarse = max_rel_err(1e-4, 1e-11);
        let err_fine = max_rel_err(1e-5, 1e-10);
        assert!(
            err_fine < 1e-3,
            "Generalized-alpha a1 must match wind continuum limit: err_fine={err_fine:.3e}, err_coarse={err_coarse:.3e}"
        );
        assert!(
            err_fine < 0.2 * err_coarse,
            "Generalized-alpha wind limit must refine cleanly with h: err_fine={err_fine:.3e}, err_coarse={err_coarse:.3e}"
        );
    }

    #[test]
    fn static_solve_refuses_nonzero_ambient_wind_but_allows_stationary_air() {
        let (rest, tris) = grid(0.08, 0.08, 2, 2, Vec2::ZERO);
        let x0: Vec<Vec3> = rest.iter().map(|p| Vec3::new(p.x, 0.0, p.y)).collect();
        let mut fixed = vec![[false; 3]; rest.len()];
        for (i, p) in rest.iter().enumerate() {
            if (p.y - 0.08).abs() < 1e-9 {
                fixed[i] = [true; 3];
            }
        }
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(500.0, 300.0, 0.2, 80.0, 1.0),
            1e-5,
            0.15,
        )
        .unwrap();

        let mut still = Solver::new(
            model.clone(),
            x0.clone(),
            &fixed,
            Vec3::new(0.0, 0.0, -9.81),
        );
        still.damping.air_drag = Some(crate::damping::AirDrag::standard());
        still
            .static_solve()
            .expect("stationary-air drag vanishes at v=0 and must allow static_solve");

        let mut windy = Solver::new(model, x0, &fixed, Vec3::new(0.0, 0.0, -9.81));
        windy.damping.air_drag = Some(crate::damping::AirDrag {
            air_velocity_m_s: [0.0, 3.0, 0.0],
            ..crate::damping::AirDrag::standard()
        });
        let err = windy.static_solve().expect_err(
            "nonzero prescribed wind must refuse conservative static_solve fail-closed",
        );
        assert_eq!(err.code, RefusalCode::OutOfRange);
        assert!(err.message.contains("wind"), "{err}");
    }

    #[test]
    fn discrete_shells_ignores_inactive_zero_rigidity_hinges_for_domain_and_step_bound() {
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 0.02),
            Vec2::new(-0.02, 0.01),
            Vec2::new(0.02, 0.01),
        ];
        let tris = [[0, 1, 2], [1, 0, 3]];
        let mut model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(400.0, 300.0, 0.2, 80.0, 1.0),
            0.0,
            0.2,
        )
        .unwrap();
        model.bending_model = BendingModel::DiscreteShells;
        // Exact ±pi hairpin fold where vertex 3 coincides with vertex 2.
        let hairpin = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.02, 0.0),
            Vec3::new(-0.02, 0.01, 0.0),
            Vec3::new(-0.02, 0.01, 0.0),
        ];
        assert!(model.check_dihedral_domains(&hairpin).is_ok());
        assert_eq!(model.hinge_energy(0, &hairpin), 0.0);
        let fixed = [[true; 3], [true; 3], [true; 3], [false; 3]];
        let solver = Solver::new(model, hairpin, &fixed, Vec3::ZERO);
        let p = vec![0.0, 0.0, 0.01];
        assert_eq!(solver.dihedral_step_bound(&p, StepContext::Static), 1.0);
    }

    #[test]
    fn generalized_alpha_warm_start_preserves_state_on_damping_refusal() {
        let rest = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 0.02),
            Vec2::new(-0.02, 0.01),
            Vec2::new(0.02, 0.01),
        ];
        let tris = [[0, 1, 2], [1, 0, 3]];
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(400.0, 300.0, 0.2, 80.0, 1.0),
            5e-4,
            0.2,
        )
        .unwrap();
        // Vertex 3 lies on edge (0, 1), making triangle 1 degenerate at step start while
        // default Quadratic bending passes check_dihedral_domains and v0==0 skips
        // initial_rayleigh_resistance, so DampingStep::build is what refuses.
        let x0 = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.02, 0.0),
            Vec3::new(-0.02, 0.01, 0.0),
            Vec3::new(0.0, 0.01, 0.0),
        ];
        let fixed = [[true; 3], [true; 3], [true; 3], [false; 3]];
        let mut solver = Solver::new(model, x0.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81));
        solver.integrator = TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 };
        solver.damping = DampingOptions {
            air_drag: None,
            rayleigh_membrane_s: 0.0,
            rayleigh_bending_s: 0.01,
        };
        let mut guess = x0.clone();
        guess[3] += Vec3::new(0.02, 0.0, 0.004);
        let err = solver.step_with_guess(0.01, Some(&guess)).unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);
        assert_eq!(
            solver.x, x0,
            "failed Generalized-alpha warm start must leave solver.x unchanged at x0"
        );
    }

    fn test_nedo_weights() -> Arc<NedoWeights> {
        let n = crate::nedo::expected_param_count(8, 1);
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let params: Vec<f32> = (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (((s >> 40) as f32) / (1u64 << 24) as f32 - 0.5) * 0.2
            })
            .collect();
        let prov = crate::nedo::NedoUpstreamProvenance {
            repo: "synthetic".to_owned(),
            commit: "unit-test".to_owned(),
            checkpoint: "unit-test".to_owned(),
            checkpoint_sha256: "0".repeat(64),
            license: "Apache-2.0".to_owned(),
        };
        Arc::new(NedoWeights::from_raw_params(8, 1, 1e-4, 1e-5, params, prov).unwrap())
    }

    fn flat_body_plate(z: f64, half: f64) -> Body {
        // Outward-wound closed thin slab below `z` so contact tests work cleanly.
        let z_bot = z - 0.05;
        let verts = vec![
            Vec3::new(-half, -half, z_bot),
            Vec3::new(half, -half, z_bot),
            Vec3::new(half, half, z_bot),
            Vec3::new(-half, half, z_bot),
            Vec3::new(-half, -half, z),
            Vec3::new(half, -half, z),
            Vec3::new(half, half, z),
            Vec3::new(-half, half, z),
        ];
        let tris = vec![
            [4, 5, 6],
            [4, 6, 7], // top (+z)
            [0, 2, 1],
            [0, 3, 2], // bottom (-z)
            [0, 1, 5],
            [0, 5, 4], // front (-y)
            [2, 3, 7],
            [2, 7, 6], // back (+y)
            [1, 2, 6],
            [1, 6, 5], // right (+x)
            [3, 0, 4],
            [3, 4, 7], // left (-x)
        ];
        Body::new(verts, tris, 0.01).expect("valid plate body")
    }

    fn nedo_test_grid(
        nx: usize,
        ny: usize,
        spacing: f64,
        mem: Membrane,
        bend: f64,
        density: f64,
    ) -> (ClothModel, Vec<Vec3>) {
        let (rest2d, tris) = grid(
            spacing * (nx as f64),
            spacing * (ny as f64),
            nx,
            ny,
            Vec2::ZERO,
        );
        let x: Vec<Vec3> = rest2d.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        let model = ClothModel::new(rest2d, &tris, mem, bend, density).expect("valid grid");
        (model, x)
    }

    #[test]
    fn gradient_ctx_matches_assemble_ctx_across_physics() {
        let (mut model, mut x) = nedo_test_grid(
            2,
            2,
            0.04,
            Membrane::orthotropic(120.0, 90.0, 0.2, 35.0, 1.0),
            1e-3,
            0.2,
        );
        // Deform slightly out of plane so both membrane and bending gradients are non-trivial.
        for (i, p) in x.iter_mut().enumerate() {
            p.x *= 1.02;
            p.z += 0.015 + 0.004 * ((i % 3) as f64) - 0.002 * ((i / 3) as f64);
        }
        model.bending_model = BendingModel::DiscreteShells;
        let mut fixed = vec![[false; 3]; x.len()];
        fixed[0] = [true; 3];
        fixed[2] = [true, false, true];

        let mut solver = Solver::new(model, x.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81));
        solver.damping = DampingOptions {
            air_drag: Some(crate::AirDrag::default()),
            rayleigh_membrane_s: 0.002,
            rayleigh_bending_s: 0.001,
        };
        let body = flat_body_plate(0.009, 0.5);
        let cparams = ContactParams {
            dhat: 0.005,
            thickness: 0.001,
            kappa: 100.0,
            mu: 0.4,
            eps_v: 0.01,
        };
        solver = solver.with_contact(body, cparams).expect("clear start");
        let h = 0.01;
        let x0 = x.clone();
        // Move slightly to produce non-zero friction slip while staying strictly outside contact thickness.
        let mut x1 = x.clone();
        for (i, p) in x1.iter_mut().enumerate() {
            if !fixed[i][0] {
                p.x += 0.001;
            }
            if !fixed[i][2] {
                p.z -= 0.0005;
            }
        }
        solver.contact.as_mut().unwrap().update_lag(&x0, &x1, h);

        let xt: Vec<Vec3> = x0
            .iter()
            .map(|&p| p + Vec3::new(0.0, 0.0, -9.81 * h * h))
            .collect();
        let damp_ie = DampingStep::build(
            &solver.model,
            solver.damping,
            &x0,
            h,
            VelocityMap::ImplicitEuler {
                x0: &x0,
                inv_h: 1.0 / h,
            },
        )
        .unwrap();
        let ctx_ie = StepContext::ImplicitEuler {
            xt: &xt,
            h,
            damping: damp_ie.as_ref(),
        };
        let (g_ass, _) = solver.assemble_ctx(&x1, ctx_ie, false, false);
        let g_fast = solver.gradient_ctx(&x1, ctx_ie).unwrap();
        assert_eq!(g_ass.len(), g_fast.len());
        let max_diff_ie = g_ass
            .iter()
            .zip(&g_fast)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_diff_ie <= 1e-12,
            "ImplicitEuler gradient_ctx diff {max_diff_ie}"
        );

        // Static context.
        let (g_ass_s, _) = solver.assemble_ctx(&x1, StepContext::Static, false, false);
        let g_fast_s = solver.gradient_ctx(&x1, StepContext::Static).unwrap();
        let max_diff_s = g_ass_s
            .iter()
            .zip(&g_fast_s)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(max_diff_s <= 1e-12, "Static gradient_ctx diff {max_diff_s}");

        // Generalized-alpha context.
        let ga_params = GeneralizedAlphaParams::new(0.4).unwrap();
        let ctx_ga = StepContext::GeneralizedAlpha {
            x0: &x0,
            xt: &xt,
            h,
            params: ga_params,
            damping: None,
        };
        let (g_ass_ga, _) = solver.assemble_ctx(&x1, ctx_ga, false, false);
        let g_fast_ga = solver.gradient_ctx(&x1, ctx_ga).unwrap();
        let max_diff_ga = g_ass_ga
            .iter()
            .zip(&g_fast_ga)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_diff_ga <= 1e-12,
            "GeneralizedAlpha gradient_ctx diff {max_diff_ga}"
        );

        // Penetrating contact must refuse fail-closed rather than silently discarding +inf energy.
        let mut x_pen = x1.clone();
        x_pen[4].z = 0.0095; // inside plate thickness (plate z=0.009, thickness=0.001 -> gap <= 0)
        let pen_err = solver
            .gradient_ctx(&x_pen, StepContext::Static)
            .unwrap_err();
        assert_eq!(pen_err.code, RefusalCode::NonFinite);
    }

    #[test]
    fn dat_local_clipping_preserves_distant_vertex_motion_and_thickness_gap() {
        let (model, mut x) = nedo_test_grid(
            1,
            1,
            0.1,
            Membrane::orthotropic(100.0, 100.0, 0.2, 40.0, 1.0),
            1e-3,
            0.2,
        );
        // Place vertex 0 very close to the plate (z = 0.0025), vertices 1..3 tilted high (z = 0.05).
        x[0].z = 0.0025;
        x[1].z = 0.05;
        x[2].z = 0.05;
        x[3].z = 0.05;
        let fixed = vec![[false; 3]; x.len()];
        let body = flat_body_plate(0.0, 0.5);
        let thickness = 0.001;
        let params = ContactParams {
            dhat: 0.005,
            thickness,
            kappa: 100.0,
            mu: 0.0,
            eps_v: 0.01,
        };
        let solver = Solver::new(model, x.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81))
            .with_contact(body, params)
            .expect("clear start");
        let contact = solver.contact.as_ref().unwrap();
        let snap = DatSnapshot::build(contact, &x, 0.04, DEFAULT_DAT_GAMMA);

        // Propose downward step of -0.01 m on all 4 vertices: v0 would penetrate plate, v3 is far above.
        let dx = vec![Vec3::new(0.0, 0.0, -0.01); 4];
        let proj = snap.project(contact, &x, &dx);
        assert!(proj.clipped, "vertex 0 must be clipped by DAT");
        let next: Vec<Vec3> = x
            .iter()
            .zip(&proj.applied_dx)
            .map(|(&a, &b)| a + b)
            .collect();
        // Vertex 0 stays strictly above plate + thickness!
        assert!(
            next[0].z > thickness,
            "DAT must keep clipped vertex strictly above thickness ({} <= {thickness})",
            next[0].z
        );
        // Distant vertex 3 moves the full -0.01 m (not stalled by vertex 0 as global ACCD would)!
        assert!(
            (proj.applied_dx[3].z - (-0.01)).abs() <= 1e-12,
            "distant vertex should not be stalled by local contact (got {})",
            proj.applied_dx[3].z
        );
        assert!(contact.first_intersection(&next).is_none());
        assert!(contact.min_gap(&next, 0.05).unwrap() > 0.0);
    }

    #[test]
    fn nedo_solver_missing_weights_and_static_fixed_refuse_fail_closed() {
        let (model, x) = nedo_test_grid(
            1,
            1,
            0.05,
            Membrane::orthotropic(100.0, 100.0, 0.2, 40.0, 1.0),
            1e-3,
            0.2,
        );
        let mut fixed = vec![[false; 3]; x.len()];
        fixed[0] = [true; 3];
        fixed[1] = [true; 3];
        let mut solver = Solver::new(model, x.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81));
        solver.newton_strategy = NewtonStrategy::nedo_default();
        let err = solver.step(0.01).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert_eq!(solver.x, x);

        solver.set_nedo_weights(test_nedo_weights());
        solver.newton_strategy = NewtonStrategy::nedo_fixed_default();
        let err = solver.static_solve().unwrap_err();
        assert_eq!(err.code, RefusalCode::OutOfRange);
    }

    #[test]
    fn nedo_solver_hanging_cloth_polish_matches_projected_newton() {
        let (model, x) = nedo_test_grid(
            2,
            2,
            0.04,
            Membrane::orthotropic(120.0, 100.0, 0.2, 40.0, 1.0),
            1e-3,
            0.2,
        );
        let mut fixed = vec![[false; 3]; x.len()];
        fixed[0] = [true; 3];
        fixed[1] = [true; 3];
        fixed[2] = [true; 3];
        let g = Vec3::new(0.0, 0.0, -9.81);

        let mut ref_solver = Solver::new(model.clone(), x.clone(), &fixed, g);
        let mut nedo_pn = Solver::new(model.clone(), x.clone(), &fixed, g);
        nedo_pn.newton_strategy = NewtonStrategy::Nedo {
            iterations: 8,
            polish: NedoPolish::ProjectedNewton,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        };
        nedo_pn.set_nedo_weights(test_nedo_weights());

        let mut nedo_tr = Solver::new(model, x, &fixed, g);
        nedo_tr.newton_strategy = NewtonStrategy::Nedo {
            iterations: 8,
            polish: NedoPolish::TrustRegion,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        };
        nedo_tr.set_nedo_weights(test_nedo_weights());

        for _ in 0..3 {
            let r_ref = ref_solver.step(0.01).unwrap();
            let r_pn = nedo_pn.step(0.01).unwrap();
            let r_tr = nedo_tr.step(0.01).unwrap();
            assert!(r_ref.converged && r_pn.converged && r_tr.converged);
            assert!(r_pn.nedo_iterations > 0);
            assert!(!r_pn.nedo_fixed_budget);
            assert!(r_tr.nedo_iterations > 0);
            let max_err_pn = ref_solver
                .x
                .iter()
                .zip(&nedo_pn.x)
                .map(|(a, b)| (*a - *b).norm())
                .fold(0.0_f64, f64::max);
            let max_err_tr = ref_solver
                .x
                .iter()
                .zip(&nedo_tr.x)
                .map(|(a, b)| (*a - *b).norm())
                .fold(0.0_f64, f64::max);
            assert!(
                max_err_pn <= 1e-5,
                "NeDO+PN drifted {max_err_pn} m from ProjectedNewton"
            );
            assert!(
                max_err_tr <= 1e-5,
                "NeDO+TR drifted {max_err_tr} m from ProjectedNewton"
            );
        }
    }

    #[test]
    fn nedo_solver_contact_drape_with_thickness_stays_penetration_free_and_deterministic() {
        let (model, mut x) = nedo_test_grid(
            2,
            2,
            0.04,
            Membrane::orthotropic(120.0, 100.0, 0.2, 40.0, 1.0),
            1e-3,
            0.2,
        );
        for p in &mut x {
            p.z = 0.012;
        }
        let fixed = vec![[false; 3]; x.len()];
        let body = flat_body_plate(0.0, 0.5);
        let params = ContactParams {
            dhat: 0.004,
            thickness: 0.001,
            kappa: 200.0,
            mu: 0.3,
            eps_v: 0.01,
        };

        let make = |polish| {
            let mut s = Solver::new(model.clone(), x.clone(), &fixed, Vec3::new(0.0, 0.0, -9.81))
                .with_contact(body.clone(), params)
                .unwrap();
            s.newton_strategy = NewtonStrategy::Nedo {
                iterations: 10,
                polish,
                truncation: NedoTruncation::Dat,
                inertial_predictor: true,
                monotone_guard: true,
            };
            s.set_nedo_weights(test_nedo_weights());
            s
        };

        // 1. Certified ProjectedNewton polish + determinism check.
        let mut s1 = make(NedoPolish::ProjectedNewton);
        let mut s2 = make(NedoPolish::ProjectedNewton);
        for _ in 0..5 {
            let r1 = s1.step(0.01).unwrap();
            let r2 = s2.step(0.01).unwrap();
            assert_eq!(s1.x, s2.x, "NeDO must be bit-identical across runs");
            assert_eq!(r1.nedo_iterations, r2.nedo_iterations);
            let c = s1.contact.as_ref().unwrap();
            assert!(c.first_intersection(&s1.x).is_none());
            assert!(c.min_gap(&s1.x, 0.1).unwrap() > 0.0);
        }

        // 2. FixedIterations rollout: zero crossings, strictly positive gap, honest fixed-budget flag.
        let mut sf = make(NedoPolish::FixedIterations);
        for _ in 0..5 {
            let rf = sf.step(0.01).unwrap();
            assert!(rf.nedo_fixed_budget);
            assert_eq!(
                rf.factorizations, 0,
                "FixedIterations must do zero LDLT factorizations"
            );
            assert!(rf.residual.is_finite());
            let c = sf.contact.as_ref().unwrap();
            assert!(c.first_intersection(&sf.x).is_none());
            assert!(c.min_gap(&sf.x, 0.1).unwrap() > 0.0);
        }
        assert!(sf.nedo_runtime.is_some());
        let mut rebound = sf
            .with_contact(flat_body_plate(-0.001, 0.5), params)
            .unwrap();
        assert!(rebound.nedo_runtime.is_none());
        assert!(rebound.step(0.01).unwrap().nedo_fixed_budget);
        assert!(rebound.nedo_runtime.is_some());
        let rebound = rebound.with_self_contact(params).unwrap();
        assert!(rebound.nedo_runtime.is_none());
    }

    #[test]
    fn nedo_failed_step_rolls_back_history_and_forget_factor_matches_resume() {
        let (model, x) = nedo_test_grid(
            2,
            2,
            0.04,
            Membrane::orthotropic(120.0, 100.0, 0.2, 40.0, 1.0),
            1e-3,
            0.2,
        );
        let mut fixed = vec![[false; 3]; x.len()];
        fixed[0] = [true; 3];
        fixed[1] = [true; 3];
        fixed[2] = [true; 3];
        let g = Vec3::new(0.0, 0.0, -9.81);
        let weights = test_nedo_weights();

        let mut s = Solver::new(model.clone(), x, &fixed, g);
        s.set_nedo_weights(Arc::clone(&weights));
        s.newton_strategy = NewtonStrategy::Nedo {
            iterations: 6,
            polish: NedoPolish::FixedIterations,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        };
        s.step(0.01).expect("first step");

        // Trigger a failed step via an impossible max_newton = 0 with ProjectedNewton polish:
        // must roll back BOTH x and nedo_runtime.history bit-identically.
        let x_before = s.x.clone();
        let hist_before = s.nedo_runtime.as_ref().unwrap().history.clone();
        s.newton_strategy = NewtonStrategy::Nedo {
            iterations: 4,
            polish: NedoPolish::ProjectedNewton,
            truncation: NedoTruncation::Dat,
            inertial_predictor: false,
            monotone_guard: true,
        };
        s.max_newton = 0;
        let err = s.step(0.01).unwrap_err();
        assert_eq!(err.code, RefusalCode::NotConverged);
        assert_eq!(s.x, x_before, "failed step must restore x");
        assert_eq!(
            s.nedo_runtime.as_ref().unwrap().history,
            hist_before,
            "failed step must roll back NeDO recurrent history"
        );

        // Checkpoint/resume equivalence: after forget_reused_factor(), continuing `s` and starting
        // a freshly constructed solver from `(s.x, s.v)` with the same weights match bit-for-bit.
        s.max_newton = 50;
        s.newton_strategy = NewtonStrategy::Nedo {
            iterations: 6,
            polish: NedoPolish::FixedIterations,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        };
        s.forget_reused_factor();
        let mut resumed = Solver::new(model, s.x.clone(), &fixed, g);
        resumed.v = s.v.clone();
        resumed.set_nedo_weights(weights);
        resumed.newton_strategy = s.newton_strategy;

        for _ in 0..3 {
            s.step(0.01).unwrap();
            resumed.step(0.01).unwrap();
            assert_eq!(
                s.x, resumed.x,
                "forget_reused_factor must match fresh resumed solver bit-for-bit"
            );
        }
    }

    #[test]
    fn nedo_dat_preserves_partial_fixed_dofs_on_tilted_contact() {
        // Tilted ramp whose unit normal has nonzero x and z components: DAT plane projection
        // on a vertex pinned only in z (`fixed = [false, false, true]`) must NEVER perturb z.
        let (rest, tris) = grid(0.08, 0.08, 2, 2, Vec2::ZERO);
        let x0: Vec<Vec3> = rest
            .iter()
            .map(|p| Vec3::new(p.x, p.y, 0.03 + 0.35 * p.x))
            .collect();
        let mut fixed = vec![[false, false, false]; x0.len()];
        // Pin z only on the first row so vertices can slide in x/y while holding exact z0.
        for f in fixed.iter_mut().take(3) {
            *f = [false, false, true];
        }
        let z_pinned: Vec<f64> = x0.iter().take(3).map(|p| p.z).collect();

        let body = Body::new(
            vec![
                Vec3::new(-0.05, -0.05, 0.02 + 0.35 * -0.05),
                Vec3::new(0.15, -0.05, 0.02 + 0.35 * 0.15),
                Vec3::new(0.15, 0.15, 0.02 + 0.35 * 0.15),
                Vec3::new(-0.05, 0.15, 0.02 + 0.35 * -0.05),
            ],
            vec![[0, 1, 2], [0, 2, 3]],
            0.03,
        )
        .unwrap();
        let cp = ContactParams {
            dhat: 0.012,
            kappa: 1e4,
            thickness: 0.001,
            mu: 0.2,
            eps_v: 1e-3,
        };
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(120.0, 120.0, 0.25, 45.0, 1.0),
            1e-5,
            0.18,
        )
        .unwrap();
        let mut s = Solver::new(model, x0.clone(), &fixed, Vec3::new(6.0, 0.0, -9.81));
        s.contact = Some(Contact::new(body, cp, tris, |a, b| (x0[a] - x0[b]).norm()));
        s.set_nedo_weights(test_nedo_weights());
        s.newton_strategy = NewtonStrategy::Nedo {
            iterations: 8,
            polish: NedoPolish::FixedIterations,
            truncation: NedoTruncation::Dat,
            inertial_predictor: true,
            monotone_guard: true,
        };
        for _ in 0..4 {
            let rep = s.step(1.0 / 30.0).expect("tilted DAT step");
            assert!(rep.nedo_fixed_budget);
            assert!(
                s.contact
                    .as_ref()
                    .unwrap()
                    .first_intersection(&s.x)
                    .is_none(),
                "must stay penetration-free"
            );
            for (i, &z0) in z_pinned.iter().enumerate() {
                assert_eq!(
                    s.x[i].z.to_bits(),
                    z0.to_bits(),
                    "partially pinned vertex {i} z-axis must never move under tilted DAT"
                );
            }
        }
    }

    #[test]
    fn solver_debug_excludes_non_deterministic_step_timing() {
        let (rest, tris) = grid(0.1, 0.1, 2, 2, Vec2::ZERO);
        let model = ClothModel::new(
            rest,
            &tris,
            Membrane::orthotropic(100.0, 100.0, 0.25, 40.0, 1.0),
            1e-5,
            0.2,
        )
        .unwrap();
        let x: Vec<Vec3> = model
            .rest
            .iter()
            .map(|p| Vec3::new(p.x, p.y, 0.0))
            .collect();
        let fixed = vec![[false; 3]; x.len()];
        let mut a = Solver::new(model.clone(), x.clone(), &fixed, Vec3::ZERO);
        let mut b = Solver::new(model, x, &fixed, Vec3::ZERO);
        a.last_timing.assemble_ms = 1.25;
        a.last_timing.factor_ms = 3.5;
        b.last_timing.assemble_ms = 99.75;
        b.last_timing.factor_ms = 0.01;
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
        assert_eq!(a.last_step_timing().assemble_ms, 1.25);
        assert_eq!(b.last_step_timing().assemble_ms, 99.75);
    }
}

/// Merges telemetry from a NeDO neural phase and its subsequent exact second-order polish.
fn merge_nedo_and_polish(nedo: SolveReport, mut polish: SolveReport) -> SolveReport {
    polish.energy_start = nedo.energy_start;
    polish.nedo_iterations += nedo.nedo_iterations;
    polish.ccd_limited += nedo.ccd_limited;
    polish.halvings += nedo.halvings;
    polish
}

/// Infinity norm of a slice that propagates any `NaN` rather than absorbing it into `0.0`.
fn max_abs_or_nan(xs: &[f64]) -> f64 {
    let mut best = 0.0_f64;
    for &x in xs {
        let a = x.abs();
        if a.is_nan() {
            return f64::NAN;
        }
        if a > best {
            best = a;
        }
    }
    best
}
