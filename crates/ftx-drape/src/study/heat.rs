//! Thermal evolution on accepted mechanical samples, using the existing source-locked solvers.
//! The default is one-way. Explicit evaporation coupling updates mechanical liquid mass only
//! after a complete heat/water interval succeeds; temperature does not invent material laws.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{budget, hash, invalid, motion::Keyframe};
use crate::{
    run::DrapeRun,
    thermal::{
        Boundary,
        microclimate::MicroclimateExterior,
        steady::{exterior::Exterior, request::Film},
        surface::{PatchHeat, Surface, SurfaceExteriorExchange, SurfaceState},
    },
};

pub mod compression;
pub mod coverage;
mod plastic;
pub mod surface_water;

type ResolvedExteriors = (Option<Vec<Exterior>>, Option<Vec<Value>>);

/// Explicit closure for converting qualified material dissipation into sheet heat.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum DissipationHeatDistribution {
    /// Uniform energy per reference-thickness cell, released uniformly over each accepted interval.
    #[serde(rename = "uniform_reference_thickness")]
    UniformReferenceThickness,
}

/// Compatibility name for the original permanent-membrane heat option.
pub type PlasticHeatDistribution = DissipationHeatDistribution;

/// Independently sourced thermal and mechanical permissions for one complete material assignment.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoupledWaterAlternative {
    /// Complete source-qualified free-liquid thermal policy.
    pub surface_water: surface_water::Request,
    /// Complete source-qualified mechanical and interface domain for the same material instances.
    pub mechanical_coupling: crate::liquid_mass::Qualification,
}

/// Explicit transient policy for independent cloth sheets during prescribed motion.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceRequest {
    /// Must be `ftx-motion-surface-heat/1`.
    pub schema: String,
    /// Uniform material temperature at the end of the initial mechanical drape (degrees Celsius).
    /// This is an authored initial condition, not a measured or equilibrated garment temperature.
    pub initial_temperature_c: f64,
    /// Optional initial temperatures for exact retained physical instance IDs. Unlisted
    /// instances use the explicit scalar above; each patch starts uniform through thickness.
    /// A present map must be nonempty. Each enabled dissipation law qualifies the actual initial
    /// temperature of its source triangle. Free liquid starts at its source patch's inner-cell
    /// temperature; any mechanical coupling separately qualifies the complete water domain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_instance_temperatures_c: Option<BTreeMap<String, f64>>,
    /// Complete inside-to-outside cell profiles for every retained physical instance. Each vector
    /// has exactly `cells_per_layer` entries. Mutually exclusive with scalar instance overrides;
    /// the legacy scalar is unused in this mode. Unretained names and missing owners refuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_instance_temperature_profiles_c: Option<BTreeMap<String, Vec<f64>>>,
    /// Through-thickness cells per retained material sheet, in 1..=64.
    pub cells_per_layer: usize,
    /// One spatially uniform reservoir/film pair per mechanical keyframe interval. Values apply
    /// after the preceding keyframe up to this keyframe; there is no implicit steady-film fallback.
    pub boundaries: Vec<Film>,
    /// Optional qualified replacement of each interval's outside film. Exactly one uniform
    /// environment per keyframe interval; each sheet supplies its own exposed-face emissivity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exterior_exchange: Option<Vec<Exterior>>,
    /// Optional validity-gated moist-air Nusselt correlation replacement of each interval's
    /// outside film (`Evidence::Estimate`; mutually exclusive with `exterior_exchange`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microclimate_exterior: Option<Vec<MicroclimateExterior>>,
    /// Optional source-qualified pressure or clearance, one control per keyframe interval and
    /// exact retained instance. Changes dry thermal transport while preserving reference mass and
    /// temperature cells; normal work is separate from heat and never inferred from contact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prescribed_compression: Option<compression::Request>,
    /// Opt-in irreversible membrane heating. Each active plastic material must independently
    /// qualify its conversion fraction and temperature domain; initial drape work is excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plastic_dissipation_heat: Option<PlasticHeatDistribution>,
    /// Opt-in Maxwell dashpot heating. Requires independently qualified conversion and temperature
    /// evidence on each relaxing material. Excludes initial drape work and numerical spring loss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relaxation_dissipation_heat: Option<DissipationHeatDistribution>,
    /// Opt-in irreversible source-panel bending heat, with independently qualified conversion
    /// and temperature evidence. Initial drape work and recoverable curvature storage are excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bending_plastic_dissipation_heat: Option<DissipationHeatDistribution>,
    /// Optional source-qualified initial textile-owned free liquid, with conservative evaporation
    /// and latent temperature feedback. Independent of the prescribed body's wet-film consumer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_water: Option<surface_water::Request>,
    /// Alternative complete water qualifications for the same operating case. Exactly one must
    /// match every retained instance's actual material hash. Physical boundary inputs and initial
    /// loadings stay common; each source independently qualifies its material/loading domain.
    /// Mutually exclusive with `surface_water` and with mechanical liquid coupling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_water_alternatives: Option<Vec<surface_water::Request>>,
    /// Alternative independently qualified water/mechanics pairs for the same operating case.
    /// Exactly one complete material assignment must match; its full mechanical material report
    /// is verified before initializing liquid mass. Physical phase and velocity schedules remain
    /// common. Mutually exclusive with direct water/coupling and uncoupled water alternatives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coupled_water_alternatives: Option<Vec<CoupledWaterAlternative>>,
    /// Optional source-qualified mass feedback into the next mechanical step. The original
    /// evaporation qualification requires water /1; independently qualified bidirectional exchange
    /// also admits supplied/condensed water. Initial liquid is added after the dry drape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mechanical_coupling: Option<crate::liquid_mass::Qualification>,
    /// Maximum thermal substep in seconds, in 1e-9..=1. Geometry stays at the accepted mechanical
    /// sample's right endpoint during these thermal substeps; no unseen cloth motion is invented.
    pub max_step_s: f64,
    /// Maximum temperature-cell advances for this whole history, in 1..=10000000. Also caps initial
    /// state size. Heated steps conservatively charge 129 cell-operation bound for bounded enthalpy
    /// inversion and transport. Each attempted history reserves against a 20000000 session budget.
    pub max_cell_steps: usize,
}

// Conservative reservations keep multi-alternative studies bounded, including failed histories.
// Separate units from the mechanical session's vertex/frame allocation budget.
#[derive(Default)]
pub(super) struct Budget {
    reserved_cell_steps: usize,
    reserved_geometry_operations: usize,
    reserved_vapor_geometry_operations: usize,
}

impl Budget {
    pub(in crate::study) fn reserve_vapor_geometry(&mut self, count: usize) -> Result<(), Refusal> {
        self.reserved_vapor_geometry_operations = self
            .reserved_vapor_geometry_operations
            .saturating_add(count);
        if self.reserved_vapor_geometry_operations > 40_000_000 {
            return Err(budget(
                "motion vapor exceeds 40000000 reserved session geometry operations",
            ));
        }
        Ok(())
    }

    fn reserve(&mut self, count: usize) -> Result<(), Refusal> {
        self.reserved_cell_steps = self.reserved_cell_steps.saturating_add(count);
        if self.reserved_cell_steps > 20_000_000 {
            return Err(budget(
                "motion heat exceeds 20000000 reserved session cell steps",
            ));
        }
        Ok(())
    }

    fn reserve_geometry(&mut self, count: usize) -> Result<(), Refusal> {
        self.reserved_geometry_operations = self.reserved_geometry_operations.saturating_add(count);
        if self.reserved_geometry_operations > 40_000_000 {
            return Err(budget(
                "motion heat exceeds 40000000 reserved session geometry operations",
            ));
        }
        Ok(())
    }
}

fn boundary(film: Film) -> Result<Boundary, Refusal> {
    if [film.inside_c, film.outside_c]
        .iter()
        .any(|t| !t.is_finite() || *t < -273.15)
        || [
            film.inside_resistance_m2_k_w,
            film.outside_resistance_m2_k_w,
        ]
        .iter()
        .any(|r| !r.is_finite() || *r < 0.)
    {
        return Err(invalid(
            "motion heat needs finite physical temperatures and nonnegative films",
        ));
    }
    Ok(Boundary {
        inside_c: film.inside_c,
        outside_c: film.outside_c,
        inside_resistance: film.inside_resistance_m2_k_w,
        outside_resistance: film.outside_resistance_m2_k_w,
    })
}

impl SurfaceRequest {
    pub(super) fn has_mechanical_coupling(&self) -> bool {
        self.mechanical_coupling.is_some() || self.coupled_water_alternatives.is_some()
    }

    pub(super) fn start(
        &self,
        run: &DrapeRun,
        keyframes: &[Keyframe],
        work: &mut Budget,
    ) -> Result<SurfaceHistory, Refusal> {
        self.validate(keyframes.len())?;
        work.reserve(self.max_cell_steps)?;
        let (model, compression) = if let Some(request) = &self.prescribed_compression {
            let (model, compression) =
                compression::Compression::start(request, run, self.cells_per_layer)?;
            (model, Some(compression))
        } else {
            (run.thermal_surface(self.cells_per_layer)?, None)
        };
        let mut history = SurfaceHistory::with_instances(
            self.clone(),
            model,
            &run.scene.mesh.instances,
            &run.scene.triangle_owner,
        )?;
        history.compression = compression;
        let initial_patch_temperatures = if self.plastic_dissipation_heat.is_some()
            || self.relaxation_dissipation_heat.is_some()
            || self.bending_plastic_dissipation_heat.is_some()
            || self.surface_water.is_some()
            || self.surface_water_alternatives.is_some()
            || self.coupled_water_alternatives.is_some()
        {
            history
                .state
                .temperature_c()
                .iter()
                .map(|cells| cells[0])
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if self.plastic_dissipation_heat.is_some() {
            history.plastic = Some(plastic::Heating::new_kind(
                run,
                &initial_patch_temperatures,
                plastic::Kind::Plastic,
            )?);
        }
        if self.relaxation_dissipation_heat.is_some() {
            history.relaxation = Some(plastic::Heating::new_kind(
                run,
                &initial_patch_temperatures,
                plastic::Kind::Relaxation,
            )?);
        }
        if self.bending_plastic_dissipation_heat.is_some() {
            history.bending = Some(plastic::Heating::new_kind(
                run,
                &initial_patch_temperatures,
                plastic::Kind::Bending,
            )?);
        }
        for heating in [&history.plastic, &history.relaxation, &history.bending]
            .into_iter()
            .flatten()
        {
            heating.check_temperatures(history.state.temperature_c())?;
        }
        if let Some(request) = &self.surface_water {
            history.water = Some(surface_water::Water::new(
                request.clone(),
                &history.model,
                run,
                &initial_patch_temperatures,
            )?);
        } else if let Some(alternatives) = &self.surface_water_alternatives {
            let (water, index) = surface_water::Water::from_alternatives(
                alternatives,
                &history.model,
                run,
                &initial_patch_temperatures,
            )?;
            let selected = serde_json::to_value(&alternatives[index])
                .map_err(|error| invalid(error.to_string()))?;
            history.water_selection = Some(json!({"index":index,
                "request_sha256":hash(&selected)?}));
            history.water = Some(water);
        } else if let Some(alternatives) = &self.coupled_water_alternatives {
            let (water, index) = surface_water::Water::from_alternatives(
                alternatives.iter().map(|pair| &pair.surface_water),
                &history.model,
                run,
                &initial_patch_temperatures,
            )?;
            history.coupled_water_index = Some(index);
            history.water = Some(water);
        }
        if let Some(water) = &history.water {
            water.check_initial_profiles(history.state.temperature_c())?;
        }
        Ok(history)
    }

    fn resolve_exteriors(&self) -> Result<ResolvedExteriors, Refusal> {
        if self.exterior_exchange.is_some() && self.microclimate_exterior.is_some() {
            return Err(invalid(
                "supply either exterior_exchange or microclimate_exterior, not both",
            ));
        }
        if let Some(exteriors) = &self.exterior_exchange {
            return Ok((Some(exteriors.clone()), None));
        }
        if let Some(microclimates) = &self.microclimate_exterior {
            let mut exteriors = Vec::with_capacity(microclimates.len());
            let mut receipts = Vec::with_capacity(microclimates.len());
            for mc in microclimates {
                let resolved = mc.resolve()?;
                exteriors.push(resolved.exterior);
                receipts.push(resolved.receipt);
            }
            return Ok((Some(exteriors), Some(receipts)));
        }
        Ok((None, None))
    }

    fn validate(&self, intervals: usize) -> Result<(), Refusal> {
        if self.schema != "ftx-motion-surface-heat/1"
            || !(1..=16).contains(&intervals)
            || self.boundaries.len() != intervals
            || self
                .exterior_exchange
                .as_ref()
                .is_some_and(|e| e.len() != intervals)
            || self
                .microclimate_exterior
                .as_ref()
                .is_some_and(|e| e.len() != intervals)
            || !(1..=64).contains(&self.cells_per_layer)
            || !self.initial_temperature_c.is_finite()
            || self.initial_temperature_c < -273.15
            || !self.max_step_s.is_finite()
            || !(1e-9..=1.).contains(&self.max_step_s)
            || !(1..=10_000_000).contains(&self.max_cell_steps)
        {
            return Err(invalid(
                "invalid motion surface heat schema, interval count, initial state or work policy",
            ));
        }
        if let Some(temperatures) = &self.initial_instance_temperatures_c
            && (temperatures.is_empty()
                || temperatures.len() > 65_536
                || temperatures
                    .iter()
                    .any(|(id, value)| id.is_empty() || !value.is_finite() || *value < -273.15))
        {
            return Err(invalid(
                "initial instance temperatures need 1..=65536 exact names and finite physical values",
            ));
        }
        if let Some(profiles) = &self.initial_instance_temperature_profiles_c
            && (self.initial_instance_temperatures_c.is_some()
                || profiles.is_empty()
                || profiles.len() > 65_536
                || profiles.iter().any(|(id, cells)| {
                    id.is_empty()
                        || cells.len() != self.cells_per_layer
                        || cells
                            .iter()
                            .any(|value| !value.is_finite() || *value < -273.15)
                }))
        {
            return Err(invalid(
                "initial profiles need complete inside-to-outside cells, finite physical temperatures and no scalar instance overrides",
            ));
        }
        for &film in &self.boundaries {
            boundary(film)?;
        }
        let (resolved_exteriors, _) = self.resolve_exteriors()?;
        if let Some(compression) = &self.prescribed_compression {
            compression.validate(intervals)?;
            if self.plastic_dissipation_heat.is_some()
                || self.relaxation_dissipation_heat.is_some()
                || self.bending_plastic_dissipation_heat.is_some()
                || self.surface_water.is_some()
                || self.surface_water_alternatives.is_some()
                || self.coupled_water_alternatives.is_some()
                || self.mechanical_coupling.is_some()
            {
                return Err(invalid(
                    "prescribed compression requires independent dry films or qualified exterior exchange; combined water and dissipation heating qualifications are not supplied",
                ));
            }
            for exterior in resolved_exteriors.iter().flatten() {
                compression::validate_exterior(exterior)?;
            }
        }
        if let Some(exteriors) = &resolved_exteriors {
            for (film, exterior) in self.boundaries.iter().zip(exteriors) {
                if film.outside_resistance_m2_k_w != 0. || film.outside_c != exterior.air_c {
                    return Err(invalid(
                        "motion exterior exchange requires zero outside film and outside_c equal to air_c in every interval",
                    ));
                }
            }
        }
        if let Some(alternatives) = &self.surface_water_alternatives {
            if self.surface_water.is_some() || self.has_mechanical_coupling() {
                return Err(invalid(
                    "alternative water qualifications cannot accompany a single water policy or mechanical liquid coupling",
                ));
            }
            surface_water::validate_alternatives(alternatives, intervals)?;
        }
        if let Some(alternatives) = &self.coupled_water_alternatives {
            if self.surface_water.is_some()
                || self.surface_water_alternatives.is_some()
                || self.mechanical_coupling.is_some()
            {
                return Err(invalid(
                    "coupled water alternatives cannot accompany direct or uncoupled water policies",
                ));
            }
            surface_water::validate_alternatives(
                alternatives.iter().map(|pair| &pair.surface_water),
                intervals,
            )?;
            let mut common = None;
            for pair in alternatives {
                validate_coupling(&pair.surface_water, &pair.mechanical_coupling, intervals)?;
                validate_coupled_domain(&pair.surface_water, &pair.mechanical_coupling)?;
                let physical = hash(&coupling_inputs(&pair.mechanical_coupling)?)?;
                if common
                    .as_ref()
                    .is_some_and(|expected| expected != &physical)
                {
                    return Err(invalid(
                        "coupled water alternatives must retain the same mechanical phase model and imposed velocity schedules",
                    ));
                }
                common = Some(physical);
            }
        }
        if let Some(water) = &self.surface_water {
            water.validate(intervals)?;
        }
        if let Some(coupling) = &self.mechanical_coupling {
            let water = self.surface_water.as_ref().ok_or_else(|| {
                invalid(
                    "mechanical liquid coupling requires an explicit textile-owned water policy",
                )
            })?;
            validate_coupling(water, coupling, intervals)?;
        }
        Ok(())
    }
}

fn validate_coupling(
    water: &surface_water::Request,
    coupling: &crate::liquid_mass::Qualification,
    intervals: usize,
) -> Result<(), Refusal> {
    if coupling.is_exchange() {
        coupling.validate_exchange_intervals(intervals)?;
    } else {
        coupling.validate()?;
        if water.schema != "ftx-textile-surface-water/1" {
            return Err(invalid(
                "the evaporation-only mechanical qualification requires water /1; supply and condensation need an independent incoming/outgoing momentum qualification",
            ));
        }
    }
    Ok(())
}

fn validate_coupled_domain(
    water: &surface_water::Request,
    qualification: &crate::liquid_mass::Qualification,
) -> Result<(), Refusal> {
    // Water checks this complete domain at every thermal substep, including event splits.
    // An endpoint returning inside the mechanical domain cannot excuse an intermediate escape.
    let temperatures = [
        water.wet_vapor_pressure_pa[0][0],
        water.wet_vapor_pressure_pa[water.wet_vapor_pressure_pa.len() - 1][0],
    ];
    if water.bindings.len() != qualification.bindings.len()
        || water.bindings.iter().any(|(instance, binding)| {
            qualification.bindings.get(instance).is_none_or(|bound| {
                bound.material_sha256 != binding.material_sha256
                    || bound.maximum_liquid_loading_kg_m2 < water.maximum_liquid_loading_kg_m2
                    || bound.temperature_range_c[0] > temperatures[0]
                    || bound.temperature_range_c[1] < temperatures[1]
            })
        })
    {
        return Err(invalid(
            "liquid mechanics must qualify the exact complete thermal material assignment, loading and temperature domain",
        ));
    }
    Ok(())
}

// Source identity and independently qualified domains can differ; imposed kinematics cannot.
// Qualification validation precedes this projection, so no rejected source fields are hidden.
fn coupling_inputs(qualification: &crate::liquid_mass::Qualification) -> Result<Value, Refusal> {
    let mut value =
        serde_json::to_value(qualification).map_err(|error| invalid(error.to_string()))?;
    for field in [
        "source",
        "evidence",
        "allow_estimates",
        "method",
        "qualification",
        "material_report_sha256",
    ] {
        value
            .as_object_mut()
            .expect("serialized qualification")
            .remove(field);
    }
    for binding in value["bindings"]
        .as_object_mut()
        .expect("serialized bindings")
        .values_mut()
    {
        for field in [
            "material_sha256",
            "maximum_liquid_loading_kg_m2",
            "temperature_range_c",
        ] {
            binding
                .as_object_mut()
                .expect("serialized domain")
                .remove(field);
        }
    }
    Ok(value)
}

#[derive(Clone)]
pub(super) struct SurfaceHistory {
    request: SurfaceRequest,
    model: Surface,
    state: SurfaceState,
    initial_condition: Option<Value>,
    time_s: f64,
    cell_steps: usize,
    // Nonphysical pressure-search work survives a refused direct advance. The session already
    // reserves the full whole-history allowance, including histories that never publish.
    pressure_cell_steps: usize,
    thermal_steps: usize,
    inside_j: f64,
    outside_j: f64,
    convective_j: f64,
    radiative_j: f64,
    stored_j: f64,
    net_j: f64,
    absolute_error_j: f64,
    trace: Vec<Value>,
    final_field: Option<SurfaceField>,
    plastic: Option<plastic::Heating>,
    relaxation: Option<plastic::Heating>,
    bending: Option<plastic::Heating>,
    compression: Option<compression::Compression>,
    water: Option<surface_water::Water>,
    water_selection: Option<Value>,
    coupled_water_index: Option<usize>,
    mechanical_coupling: Option<Value>,
    microclimate_resolved: Option<(Vec<Exterior>, Vec<Value>)>,
}

#[derive(Clone)]
struct SurfaceField {
    area_m2: f64,
    inside_heat_w: f64,
    outside_heat_w: f64,
    seconds: f64,
    stored_change_j: f64,
    patches: Vec<PatchHeat>,
    exterior_exchange: Option<SurfaceExteriorExchange>,
}

impl SurfaceHistory {
    #[cfg(test)]
    fn new(request: SurfaceRequest, model: Surface) -> Result<Self, Refusal> {
        Self::with_instances(request, model, &[], &[])
    }

    fn with_instances(
        request: SurfaceRequest,
        model: Surface,
        instances: &[String],
        owners: &[usize],
    ) -> Result<Self, Refusal> {
        if model.cells() > request.max_cell_steps {
            return Err(budget(
                "motion heat initial cells exceed the whole-history budget",
            ));
        }
        let (resolved_exteriors, receipts) = request.resolve_exteriors()?;
        let microclimate_resolved = receipts.map(|receipts| {
            (
                resolved_exteriors
                    .clone()
                    .expect("resolved microclimate exteriors"),
                receipts,
            )
        });
        if request.prescribed_compression.is_some() {
            for exterior in resolved_exteriors.iter().flatten() {
                model.validate_exterior_sources(exterior)?;
            }
        }
        let (state, initial_condition) = if let Some(profiles) =
            &request.initial_instance_temperature_profiles_c
        {
            let retained = owners.iter().copied().collect::<BTreeSet<_>>();
            if request.initial_instance_temperatures_c.is_some()
                || instances.is_empty()
                || instances.len() > 196_608
                || owners.len() != model.patches().len()
                || instances.iter().any(String::is_empty)
                || instances.iter().collect::<BTreeSet<_>>().len() != instances.len()
                || retained.iter().any(|&owner| owner >= instances.len())
                || profiles.len() != retained.len()
                || profiles
                    .values()
                    .any(|cells| cells.len() != request.cells_per_layer)
            {
                return Err(invalid(
                    "initial profiles need complete exact retained instance ownership and cell counts",
                ));
            }
            let retained_names = retained
                .iter()
                .map(|&owner| instances[owner].as_str())
                .collect::<BTreeSet<_>>();
            if profiles
                .keys()
                .any(|id| !retained_names.contains(id.as_str()))
            {
                return Err(invalid(
                    "initial profile names an unknown or unretained physical instance",
                ));
            }
            let patch_profiles: Vec<_> = owners
                .iter()
                .map(|&owner| profiles[&instances[owner]].clone())
                .collect();
            let state = model.initial_profiles(&patch_profiles)?;
            let range = patch_profiles
                .iter()
                .flatten()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &value| {
                    [lo.min(value), hi.max(value)]
                });
            let receipt = json!({"schema":"ftx-motion-surface-initial-condition/2",
                    "model_sha256":model.snapshot()["sha256"],"instances":instances,
                    "triangle_instance":owners,"cell_order":"inside_to_outside",
                    "instance_temperature_profiles_c":profiles,"temperature_range_c":range});
            (state, Some(receipt))
        } else if let Some(overrides) = &request.initial_instance_temperatures_c {
            let retained = owners.iter().copied().collect::<BTreeSet<_>>();
            if instances.is_empty()
                || instances.len() > 196_608
                || owners.len() != model.patches().len()
                || instances.iter().any(String::is_empty)
                || instances.iter().collect::<BTreeSet<_>>().len() != instances.len()
                || retained.iter().any(|&owner| owner >= instances.len())
            {
                return Err(invalid(
                    "initial temperatures need exact retained instance ownership",
                ));
            }
            let retained_names = retained
                .iter()
                .map(|&owner| instances[owner].as_str())
                .collect::<BTreeSet<_>>();
            if overrides
                .keys()
                .any(|id| !retained_names.contains(id.as_str()))
            {
                return Err(invalid(
                    "initial temperature names an unknown or unretained physical instance",
                ));
            }
            let temperatures: Vec<_> = instances
                .iter()
                .map(|id| {
                    overrides
                        .get(id)
                        .copied()
                        .unwrap_or(request.initial_temperature_c)
                })
                .collect();
            let patch_temperatures: Vec<_> =
                owners.iter().map(|&owner| temperatures[owner]).collect();
            let state = model.initial_patches(&patch_temperatures)?;
            let range = patch_temperatures
                .iter()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &value| {
                    [lo.min(value), hi.max(value)]
                });
            let receipt = json!({"schema":"ftx-motion-surface-initial-condition/1",
                "model_sha256":model.snapshot()["sha256"],"instances":instances,
                "triangle_instance":owners,"instance_temperature_c":temperatures,
                "temperature_range_c":range});
            (state, Some(receipt))
        } else {
            (model.initial(request.initial_temperature_c)?, None)
        };
        Ok(Self {
            request,
            model,
            state,
            initial_condition,
            time_s: 0.,
            cell_steps: 0,
            pressure_cell_steps: 0,
            thermal_steps: 0,
            inside_j: 0.,
            outside_j: 0.,
            convective_j: 0.,
            radiative_j: 0.,
            stored_j: 0.,
            net_j: 0.,
            absolute_error_j: 0.,
            trace: Vec::new(),
            final_field: None,
            plastic: None,
            relaxation: None,
            bending: None,
            compression: None,
            water: None,
            water_selection: None,
            coupled_water_index: None,
            mechanical_coupling: None,
            microclimate_resolved,
        })
    }

    fn active_exteriors(&self) -> Option<&[Exterior]> {
        self.request.exterior_exchange.as_deref().or_else(|| {
            self.microclimate_resolved
                .as_ref()
                .map(|(e, _)| e.as_slice())
        })
    }

    pub(super) fn dissipation_capture(&self) -> crate::motion::DissipationCapture {
        crate::motion::DissipationCapture {
            plastic: self.plastic.is_some(),
            relaxation: self.relaxation.is_some(),
            bending: self.bending.is_some(),
        }
    }

    pub(super) fn bind_mechanics(&mut self, run: &mut DrapeRun) -> Result<Value, Refusal> {
        let qualification = self
            .mechanical_policy()
            .ok_or_else(|| invalid("missing evaporation mechanics qualification"))?;
        let water = self
            .water
            .as_ref()
            .ok_or_else(|| invalid("evaporation mechanics requires textile-owned water"))?;
        validate_coupled_domain(water.policy(), qualification)?;
        if self.model.patches().len() != run.scene.solver.model.membranes.len()
            || self
                .model
                .patches()
                .iter()
                .zip(&run.scene.solver.model.membranes)
                .any(|(patch, element)| {
                    patch.vertices != element.v || patch.reference_area_m2 != element.area
                })
        {
            return Err(invalid(
                "evaporating mechanical and thermal histories must share the exact retained triangles",
            ));
        }
        let report = if qualification.is_exchange() {
            crate::liquid_mass::bind_exchange(
                run,
                qualification,
                water.remaining_liquid_kg(),
                self.state.temperature_c(),
                water.has_drainage(),
            )?
        } else {
            crate::liquid_mass::bind(
                run,
                qualification,
                water.remaining_liquid_kg(),
                self.state.temperature_c(),
            )?
        };
        let value = serde_json::to_value(report).map_err(|e| invalid(e.to_string()))?;
        self.mechanical_coupling = Some(value.clone());
        Ok(value)
    }

    fn mechanical_policy(&self) -> Option<&crate::liquid_mass::Qualification> {
        if let Some(index) = self.coupled_water_index {
            self.request
                .coupled_water_alternatives
                .as_ref()?
                .get(index)
                .map(|pair| &pair.mechanical_coupling)
        } else {
            self.request.mechanical_coupling.as_ref()
        }
    }

    pub(super) fn advance_coupled(
        &mut self,
        solver: &mut crate::Solver,
        sample: &crate::motion::MotionSample,
        time_s: f64,
        interval: usize,
        sample_index: usize,
    ) -> Result<(), Refusal> {
        let exchange = self
            .mechanical_policy()
            .is_some_and(crate::liquid_mass::Qualification::is_exchange);
        if exchange {
            self.water
                .as_mut()
                .ok_or_else(|| invalid("missing coupled textile water"))?
                .begin_mechanical_interval();
        }
        self.advance(
            &sample.cloth,
            time_s,
            interval,
            sample_index,
            sample.membrane_plastic_dissipation_j.as_deref(),
            sample.membrane_relaxation_dissipation_j.as_deref(),
            sample.bending_plastic_dissipation_j.as_deref(),
        )?;
        let water = self
            .water
            .as_ref()
            .ok_or_else(|| invalid("missing coupled textile-water history"))?;
        let report = if exchange {
            water.accept_mechanical_exchange(self.state.temperature_c(), solver, interval)?
        } else {
            solver.evaporate_liquid(water.remaining_liquid_kg(), self.state.temperature_c())?
        };
        self.trace
            .last_mut()
            .ok_or_else(|| invalid("missing accepted coupled heat sample"))?["mechanical_coupling"] =
            report.summary();
        self.mechanical_coupling =
            Some(serde_json::to_value(report).map_err(|e| invalid(e.to_string()))?);
        Ok(())
    }

    fn supplied_heat_j(&self) -> f64 {
        self.plastic
            .as_ref()
            .map_or(0., plastic::Heating::supplied_j)
            + self
                .relaxation
                .as_ref()
                .map_or(0., plastic::Heating::supplied_j)
            + self
                .bending
                .as_ref()
                .map_or(0., plastic::Heating::supplied_j)
    }

    fn balance_error_j(&self) -> f64 {
        self.stored_j
            + self
                .water
                .as_ref()
                .map_or(0., surface_water::Water::energy_correction_j)
            - self.net_j
            - self.supplied_heat_j()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance(
        &mut self,
        positions: &[Vec3],
        time_s: f64,
        interval: usize,
        sample_index: usize,
        plastic_dissipation_j: Option<&[f64]>,
        relaxation_dissipation_j: Option<&[f64]>,
        bending_dissipation_j: Option<&[f64]>,
    ) -> Result<(), Refusal> {
        // Temperature, liquid and every opted-in mechanical-source counter commit together only
        // after the complete accepted interval succeeds, including all event-driven substeps.
        if self.compression.is_some() {
            let mut trial = self.clone();
            trial.advance_inner(
                positions,
                time_s,
                interval,
                sample_index,
                plastic_dissipation_j,
                relaxation_dissipation_j,
                bending_dissipation_j,
            )?;
            *self = trial;
            Ok(())
        } else if self.water.is_some() {
            let mut trial = self.clone();
            let outcome = trial.advance_inner(
                positions,
                time_s,
                interval,
                sample_index,
                plastic_dissipation_j,
                relaxation_dissipation_j,
                bending_dissipation_j,
            );
            if let Err(error) = outcome {
                let spent = trial.pressure_cell_steps - self.pressure_cell_steps;
                self.pressure_cell_steps = trial.pressure_cell_steps;
                self.cell_steps += spent;
                self.water
                    .as_mut()
                    .expect("transactional water history")
                    .retain_failed_pressure_trials(spent / self.model.cells())?;
                return Err(error);
            }
            *self = trial;
            Ok(())
        } else {
            self.advance_inner(
                positions,
                time_s,
                interval,
                sample_index,
                plastic_dissipation_j,
                relaxation_dissipation_j,
                bending_dissipation_j,
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn advance_inner(
        &mut self,
        positions: &[Vec3],
        time_s: f64,
        interval: usize,
        sample_index: usize,
        plastic_dissipation_j: Option<&[f64]>,
        relaxation_dissipation_j: Option<&[f64]>,
        bending_dissipation_j: Option<&[f64]>,
    ) -> Result<(), Refusal> {
        let seconds = time_s - self.time_s;
        if !time_s.is_finite() || seconds <= 0. || self.trace.len() >= 512 {
            return Err(invalid(
                "motion heat needs increasing accepted sample times and at most 512 samples",
            ));
        }
        if self.request.exterior_exchange.is_some() && self.request.microclimate_exterior.is_some()
        {
            return Err(invalid(
                "supply either exterior_exchange or microclimate_exterior, not both",
            ));
        }
        let conditioned = if let Some(compression) = &mut self.compression {
            compression.condition(
                &self.model,
                &self.state,
                positions,
                interval,
                sample_index,
                self.time_s,
            )?
        } else {
            None
        };
        if let Some((model, state)) = conditioned {
            if let Some(exteriors) = self.active_exteriors() {
                for exterior in exteriors {
                    model.validate_exterior_sources(exterior)?;
                }
            }
            self.model = model;
            self.state = state;
        }
        let film = *self
            .request
            .boundaries
            .get(interval)
            .ok_or_else(|| invalid("motion heat has no boundary for this interval"))?;
        let boundaries = vec![boundary(film)?; self.model.column_count()];
        let exteriors = self
            .active_exteriors()
            .map(|e| {
                e.get(interval)
                    .map(|e| vec![e.clone(); self.model.column_count()])
                    .ok_or_else(|| {
                        invalid("motion heat has no exterior environment for this interval")
                    })
            })
            .transpose()?;
        let count = (seconds / self.request.max_step_s).ceil();
        let cell_cost = if self.plastic.is_some()
            || self.relaxation.is_some()
            || self.bending.is_some()
            || (self.water.is_some() && self.model.requires_enthalpy_inverse())
        {
            129
        } else {
            1
        };
        let available =
            (self.request.max_cell_steps - self.cell_steps) / (self.model.cells() * cell_cost);
        if !count.is_finite() || count < 1. || count > available as f64 {
            return Err(budget(
                "motion heat cell-step budget exhausted; no partial history published",
            ));
        }
        let count = count as usize;
        let maximum_dt = seconds / count as f64;
        let mut source = self
            .plastic
            .as_mut()
            .map(|heating| {
                heating.check_temperatures(self.state.temperature_c())?;
                heating.increment(plastic_dissipation_j, self.request.cells_per_layer)
            })
            .transpose()?;
        for (heating, work) in [
            (&mut self.relaxation, relaxation_dissipation_j),
            (&mut self.bending, bending_dissipation_j),
        ] {
            let Some(heating) = heating else {
                continue;
            };
            heating.check_temperatures(self.state.temperature_c())?;
            let values = heating.increment(work, self.request.cells_per_layer)?;
            if let Some(total) = &mut source {
                if total.len() != values.len()
                    || total.iter().zip(&values).any(|(a, b)| a.len() != b.len())
                {
                    return Err(invalid("dissipation heat source topologies differ"));
                }
                for (a, b) in total.iter_mut().flatten().zip(values.iter().flatten()) {
                    *a += b;
                    if !a.is_finite() {
                        return Err(invalid("combined dissipation heat overflows"));
                    }
                }
            } else {
                source = Some(values);
            }
        }
        if !self.supplied_heat_j().is_finite() {
            return Err(invalid("combined dissipation heat accumulation overflows"));
        }
        let mut substep = 0usize;
        let mut regular_interval = 0usize;
        let mut elapsed = 0.;
        let mut source_remaining = source.clone();
        while if self.water.is_some() {
            regular_interval < count
        } else {
            substep < count
        } {
            if substep >= available {
                return Err(budget(
                    "surface-water dryout substeps exceed the thermal cell-step budget; no partial history published",
                ));
            }
            // Anchor regular endpoints instead of accumulating dt: non-binary subdivisions must
            // not create an epsilon-sized extra step. Dryout only splits its own regular interval.
            let scheduled_end = if regular_interval + 1 == count {
                seconds
            } else {
                seconds * (regular_interval + 1) as f64 / count as f64
            };
            let proposed_dt = if self.water.is_some() {
                scheduled_end - elapsed
            } else {
                maximum_dt
            };
            let cells = self.model.cells();
            let thermal_work = (substep + 1) * cells * cell_cost;
            let maximum_work = self.request.max_cell_steps;
            if self.cell_steps + thermal_work > maximum_work {
                return Err(budget(
                    "surface-water pressure and heat work exhaust the whole-history cell-step budget",
                ));
            }
            let water_plan = self
                .water
                .as_ref()
                .map(|water| {
                    water.plan_with_pressure_work(
                        &self.model,
                        &self.state,
                        positions,
                        interval,
                        elapsed,
                        proposed_dt,
                        &mut || {
                            if self.cell_steps + thermal_work + cells > maximum_work {
                                return Err(budget(
                                    "finite vapor pressure trials exhaust the whole-history cell-step budget; no partial physical state published",
                                ));
                            }
                            self.cell_steps += cells;
                            self.pressure_cell_steps += cells;
                            Ok(())
                        },
                    )
                })
                .transpose()?;
            let dt = water_plan.as_ref().map_or(proposed_dt, |plan| plan.seconds);
            let next_elapsed = elapsed + dt;
            if next_elapsed <= elapsed {
                return Err(invalid(
                    "surface-water thermal substep loses positive physical time",
                ));
            }
            // A depletion can shorten dt by one ulp yet land at the scheduled endpoint.
            // Finish that step (including its last source share) exactly once.
            let reached_end = dt == proposed_dt || next_elapsed == scheduled_end;
            let final_substep = if self.water.is_some() {
                reached_end && regular_interval + 1 == count
            } else {
                dt == seconds - elapsed
            };
            let heat = source.as_ref().map(|patches| {
                patches
                    .iter()
                    .enumerate()
                    .map(|(patch, cells)| {
                        cells
                            .iter()
                            .enumerate()
                            .map(|(cell, q)| {
                                if self.water.is_some() {
                                    let remaining = &mut source_remaining
                                        .as_mut()
                                        .expect("source remaining")[patch][cell];
                                    let part = if final_substep {
                                        *remaining
                                    } else {
                                        q * (dt / seconds)
                                    };
                                    *remaining -= part;
                                    return part;
                                }
                                let part = q / count as f64;
                                if substep + 1 == count {
                                    q - part * (count - 1) as f64
                                } else {
                                    part
                                }
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            });
            let next = if let Some(plan) = water_plan {
                if heat.as_ref().is_some_and(|patches| {
                    patches.iter().flatten().any(|q| !q.is_finite() || *q < 0.)
                }) {
                    return Err(invalid(
                        "surface-water substep loses a nonnegative mechanical heat contribution",
                    ));
                }
                let mut signed_heat = heat.unwrap_or_else(|| {
                    self.state
                        .temperature_c()
                        .iter()
                        .map(|cells| vec![0.; cells.len()])
                        .collect()
                });
                for (cells, liquid_heat) in signed_heat.iter_mut().zip(&plan.liquid_heat_j) {
                    cells[0] += liquid_heat;
                }
                let mut next = self.model.advance_with_liquid(
                    &self.state,
                    positions,
                    dt,
                    &boundaries,
                    exteriors.as_deref(),
                    &signed_heat,
                    &plan.capacity_j_k,
                )?;
                self.water.as_mut().expect("planned water").accept(
                    &self.state,
                    &mut next,
                    plan,
                    interval,
                )?;
                next
            } else {
                match (&exteriors, &heat) {
                    (Some(e), Some(q)) => self.model.advance_exterior_with_heat(
                        &self.state,
                        positions,
                        dt,
                        &boundaries,
                        e,
                        q,
                    )?,
                    (None, Some(q)) => {
                        self.model
                            .advance_with_heat(&self.state, positions, dt, &boundaries, q)?
                    }
                    (Some(e), None) => {
                        self.model
                            .advance_exterior(&self.state, positions, dt, &boundaries, e)?
                    }
                    (None, None) => self
                        .model
                        .advance(&self.state, positions, dt, &boundaries)?,
                }
            };
            for heating in [&self.plastic, &self.relaxation, &self.bending]
                .into_iter()
                .flatten()
            {
                heating.check_temperatures(next.state.temperature_c())?;
            }
            self.inside_j += dt * next.inside_heat_w;
            self.outside_j += dt * next.outside_heat_w;
            if let Some(e) = &next.exterior_exchange {
                self.convective_j += dt * e.convective_heat_w;
                self.radiative_j += dt * e.radiative_heat_w;
            }
            self.net_j += dt * (next.inside_heat_w - next.outside_heat_w);
            self.stored_j += next.stored_change_j;
            self.absolute_error_j += next.balance_error_j.abs();
            self.final_field = Some(SurfaceField {
                area_m2: next.area_m2,
                inside_heat_w: next.inside_heat_w,
                outside_heat_w: next.outside_heat_w,
                seconds: dt,
                stored_change_j: next.stored_change_j,
                patches: next.patches,
                exterior_exchange: next.exterior_exchange,
            });
            self.state = next.state;
            substep += 1;
            if self.water.is_some() && reached_end {
                elapsed = scheduled_end;
                regular_interval += 1;
            } else {
                elapsed = if final_substep { seconds } else { next_elapsed };
            }
        }
        if [
            self.inside_j,
            self.outside_j,
            self.convective_j,
            self.radiative_j,
            self.net_j,
            self.stored_j,
            self.absolute_error_j,
        ]
        .iter()
        .any(|x| !x.is_finite())
        {
            return Err(invalid("motion heat energy accumulation overflow"));
        }
        self.cell_steps += substep * self.model.cells() * cell_cost;
        self.thermal_steps += substep;
        self.time_s = time_s;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &t in self.state.temperature_c().iter().flatten() {
            lo = lo.min(t);
            hi = hi.max(t);
        }
        let field = self
            .final_field
            .as_ref()
            .ok_or_else(|| invalid("missing heat step"))?;
        let mut sample = json!({"sample_index":sample_index,"interval_index":interval,
            "time_s":time_s,"thermal_substeps":substep,"positions_sha256":hash(&positions)?,
            "temperature_range_c":[lo,hi],"inside_heat_w":field.inside_heat_w,
            "outside_heat_w":field.outside_heat_w,
            "inside_energy_j":self.inside_j,"outside_energy_j":self.outside_j,
            "net_boundary_energy_j":self.net_j,"stored_change_j":self.stored_j,
            "balance_error_j":self.balance_error_j()});
        if let Some(water) = &self.water {
            sample["surface_water"] =
                water.snapshot(self.state.temperature_c(), false, self.balance_error_j())?;
        }
        if let Some(compression) = &self.compression {
            sample["prescribed_compression"] = compression.summary();
        }
        if let Some(heating) = &self.plastic {
            sample["plastic_dissipation_heat"] = heating.snapshot(false);
        }
        if let Some(heating) = &self.relaxation {
            sample["relaxation_dissipation_heat"] = heating.snapshot(false);
        }
        if let Some(heating) = &self.bending {
            sample["bending_plastic_dissipation_heat"] = heating.snapshot(false);
        }
        if let Some(e) = &field.exterior_exchange {
            sample["exterior_exchange"] = json!({"convective_heat_w":e.convective_heat_w,
                "radiative_heat_w":e.radiative_heat_w,"balance_residual_w":e.balance_residual_w,
                "convective_energy_j":self.convective_j,"radiative_energy_j":self.radiative_j});
            if self.request.exterior_exchange.is_none()
                && let Some((_, receipts)) = &self.microclimate_resolved
                && let Some(receipt) = receipts.get(interval)
            {
                sample["microclimate_convection"] = receipt.clone();
            }
        }
        self.trace.push(sample);
        Ok(())
    }

    pub(super) fn finish(
        self,
        path_hash: &str,
        initial_hash: &str,
        duration_s: f64,
    ) -> Result<Value, Refusal> {
        if self.time_s != duration_s || self.trace.is_empty() {
            return Err(invalid(
                "motion heat history does not cover the complete mechanical path",
            ));
        }
        let balance_error_j = self.balance_error_j();
        let water_receipt = self
            .water
            .as_ref()
            .map(|water| water.snapshot(self.state.temperature_c(), true, balance_error_j))
            .transpose()?;
        let has_drainage = self
            .water
            .as_ref()
            .is_some_and(surface_water::Water::has_drainage);
        let has_exterior = self.active_exteriors().is_some();
        let f = self
            .final_field
            .ok_or_else(|| invalid("missing final heat field"))?;
        let mut final_field = json!({"temperature_c":self.state.temperature_c(),
            "area_m2":f.area_m2,"inside_heat_w":f.inside_heat_w,"outside_heat_w":f.outside_heat_w,
            "last_step_seconds":f.seconds,"last_step_stored_change_j":f.stored_change_j,
            "patches":f.patches.iter().map(|p| json!({"area_m2":p.area_m2,
                "inside_flux_w_m2":p.inside_flux_w_m2,"outside_flux_w_m2":p.outside_flux_w_m2,
                "last_step_stored_change_j":p.stored_change_j})).collect::<Vec<_>>()});
        if let Some(e) = &f.exterior_exchange {
            final_field["exterior_exchange"] = json!(e);
        }
        let mut result = json!({"schema":"ftx-motion-surface-heat-result/1","request":self.request,
            "model":self.model.snapshot(),"path_sha256":path_hash,
            "initial_positions_sha256":initial_hash,"duration_s":duration_s,
            "initial_temperature_c":self.request.initial_temperature_c,
            "cell_steps":self.cell_steps,"thermal_steps":self.thermal_steps,
            "inside_energy_j":self.inside_j,"outside_energy_j":self.outside_j,
            "net_boundary_energy_j":self.net_j,"stored_change_j":self.stored_j,
            "balance_error_j":balance_error_j,
            "absolute_step_balance_error_j":self.absolute_error_j,
            "trace":self.trace,"final":final_field,
            "uncertainty_propagated":false,"physical_validation_claim":false,"comfort_claim":false,
            "scope":"One-way independent-sheet backward Euler on every accepted mechanical sample's current geometry. Storage follows reference mass. Boundary conditions are uniform in space and piecewise constant by keyframe interval; thermal substeps do not interpolate geometry. No inferred layer overlap, body heat loss, thermomechanical feedback, mechanical heating, moisture, comfort or empirical garment claim."});
        if let Some(initial_condition) = self.initial_condition {
            result["initial_condition"] = initial_condition;
        }
        if let Some(compression) = &self.compression {
            result["prescribed_compression"] = compression.finish();
            result["scope"] = json!(
                "Independent-sheet backward Euler on accepted moving geometry with source-qualified prescribed compression changing dry thickness and transport by keyframe interval. Temperature cells and reference mass remain unchanged across pressure transitions. Normal branch work uses current accepted area and is kept separate from heat. No inferred contact pressure or contact area, geometry feedback, layer overlap, body heat loss, wet coupling, work-to-heat conversion, comfort or empirical garment claim."
            );
        }
        if has_exterior {
            result["exterior_exchange"] = json!({"convective_energy_j":self.convective_j,
                "radiative_energy_j":self.radiative_j});
        }
        if self.request.exterior_exchange.is_none()
            && let Some((_, receipts)) = self.microclimate_resolved
        {
            result["microclimate_convection"] = json!(receipts);
            result["exterior_model"] = json!(
                "validity-gated moist-air Nusselt correlation convection (Evidence::Estimate; model-form discrepancy allowance retained); optional source-qualified opaque-gray large-isothermal-enclosure radiation; not a measured garment film"
            );
        }
        if let Some(heating) = &self.plastic {
            result["plastic_dissipation_heat"] = heating.snapshot(true);
            result["scope"] = json!(
                "One-way independent-sheet backward Euler on accepted mechanical geometry with explicitly qualified irreversible membrane dissipation converted to heat. Storage and heat deposition follow reference mass. Work is distributed uniformly through reference thickness and over each accepted interval. No inferred overlap, body heat loss, temperature feedback to mechanics, bending/Maxwell/friction heating, moisture, comfort or empirical garment claim."
            );
        }
        if let Some(heating) = &self.relaxation {
            result["relaxation_dissipation_heat"] = heating.snapshot(true);
            result["scope"] = json!(
                "One-way independent-sheet backward Euler on accepted mechanical geometry with explicitly qualified Maxwell dashpot dissipation and, only when separately requested, irreversible membrane yield dissipation converted to heat. Storage and heat deposition follow reference mass. Work is distributed uniformly through reference thickness and over each accepted interval. No initial drape work, reversible spring or hardening storage, backward-Euler numerical loss, bending or friction heating. No inferred overlap, body heat loss, temperature feedback, moisture, comfort or empirical garment claim."
            );
        }
        if let Some(heating) = &self.bending {
            result["bending_plastic_dissipation_heat"] = heating.snapshot(true);
            result["scope"] = json!(
                "One-way independent-sheet heat on accepted mechanical geometry with source-qualified irreversible source-panel bending work, plus independently requested membrane yield and Maxwell dissipation. Each source triangle supplies heat once through reference thickness and over its accepted interval. Initial drape work, recoverable elastic/hardening storage, numerical loss, seam plasticity and contact friction are excluded. No temperature feedback, inferred overlap, body heat loss, moisture, comfort or empirical garment claim."
            );
        }
        if let Some(water) = water_receipt {
            let has_supply = water["supplied_liquid_kg"].is_number();
            result["surface_water"] = water;
            result["scope"] = json!(
                "Independent-sheet heat on accepted mechanical geometry with explicitly qualified initial textile-owned free liquid and latent cooling. Vapor rates and exported sensible enthalpy sample old inner-cell temperature; implicit dry heat uses remaining liquid capacity. Event splitting handles dryout. All liquid and dry-textile energy terms are retained. Separately requested qualified mechanical heat is added once. No condensation, replenishment, sorption, wet-property inference, body-water transfer, temperature feedback to mechanics, added mechanical water mass, comfort or empirical garment claim."
            );
            if has_supply {
                result["scope"] = json!(
                    "Independent-sheet heat on accepted mechanical geometry with source-qualified textile free liquid and separately sourced delivery rates and liquid temperatures. Reference area owns liquid and supply; current area conducts vapor. Latent removal and incoming sensible enthalpy enter the same conservative thermal balance, including independently requested mechanical heat. Exact net-depletion events handle dryout; dry supply can sustain evaporation or rewet the textile. Qualified loading-domain overflow refuses without drainage. No condensation, sorption, wet-property inference, body-water transfer, temperature feedback to mechanics, added mechanical water mass, comfort or empirical garment claim."
                );
            }
        }
        if let Some(selection) = self.water_selection {
            result["surface_water_selection"] = selection;
        }
        if let Some(index) = self.coupled_water_index {
            let pair = &self
                .request
                .coupled_water_alternatives
                .as_ref()
                .expect("selected coupled water collection")[index];
            let value = serde_json::to_value(pair).map_err(|error| invalid(error.to_string()))?;
            result["coupled_water_selection"] = json!({"index":index,"pair_sha256":hash(&value)?});
        }
        if let Some(coupling) = self.mechanical_coupling {
            let exchange = !coupling["exchange"].is_null();
            let prescribed = matches!(
                coupling["schema"].as_str(),
                Some(
                    "ftx-coupled-liquid-mechanics-result/2"
                        | "ftx-coupled-liquid-mechanics-result/3"
                        | "ftx-coupled-liquid-mechanics-result/4"
                        | "ftx-coupled-liquid-mechanics-result/5"
                        | "ftx-coupled-liquid-mechanics-result/6"
                )
            );
            result["mechanical_coupling"] = coupling;
            result["scope"] = json!(
                "First-order accepted-step evaporation coupling: cloth and contact use interval-start liquid mass, then the qualified thermal/water solver uses accepted geometry and removes co-moving vapor for the next mechanical interval. Initial liquid is a post-drape co-moving condition, not a wet equilibrium. Frozen mechanical laws are source-qualified over the complete loading and temperature domain. Thermal latent/sensible enthalpy and mechanical exported momentum/bulk energy have separate ledgers. Mechanical step refinement remains necessary. No supply, condensation, drainage, inferred wet laws, body-water transfer or empirical garment/comfort claim."
            );
            result["surface_water"]["scope"] = json!(
                "The enclosing history's mechanical_coupling binds this exact remaining liquid to cloth inertia and gravity. These water fields retain only the independent conservative sensible/latent thermal ledger; exported bulk kinetic and gravitational energy appear in the mechanical ledger. No liquid slip, vapor thrust, supply, condensation or drainage is modeled."
            );
            if exchange {
                result["scope"] = json!(
                    "First-order accepted-step co-moving liquid exchange: each cloth/contact solve uses interval-start liquid mass, then the existing thermal/water solver uses accepted geometry and supplies, condenses or evaporates liquid for the next mechanical solve. Initial liquid is a post-dry-drape condition. Exact material/interface laws are qualified over the complete thermal/loading domain; all incoming and outgoing mean velocities equal local endpoint cloth velocity. Thermal sensible/latent energy stays separate from carried momentum and bulk kinetic/gravitational energy. Any failure rolls back the whole coupled motion. Mechanical and thermal refinement remain necessary. No relative recoil, drainage, unmeasured wet law, body transfer or empirical garment/comfort claim."
                );
                result["surface_water"]["scope"] = json!(
                    "The enclosing mechanical_coupling uses these exact reference-owned remaining, supplied, condensed and evaporated masses. The shared thermal authority retains their conservative sensible/latent ledger; the mechanical authority separately retains co-moving momentum and bulk energy. No water is counted twice and no relative flow velocity, drainage or wet constitutive change is inferred."
                );
            }
            if prescribed {
                result["scope"] = json!(
                    "First-order accepted-step liquid exchange with source-qualified incoming world velocity: cloth/contact advances with interval-start mass and velocity, then thermal/water transport uses accepted geometry. Incoming streams mix inelastically with the previous welded mass before evaporation leaves at the mixed velocity. The resulting mass and impulse drive the next mechanical interval. Frozen laws require the full loading and temperature qualification. Bulk kinetic/gravitational energy and nonnegative mixing dissipation remain separate from thermal sensible/latent heat. Mixing work is not deposited as heat. Whole-motion failure rolls back every history. Mechanical and thermal refinement remain necessary. No drainage, pinned-coordinate impulse, unmeasured wet law or empirical garment/comfort claim."
                );
                result["surface_water"]["scope"] = json!(
                    "The mechanical_coupling uses these exact reference-owned remaining and incoming/outgoing masses. Its independent prescribed-velocity model retains momentum, bulk energy and inelastic mixing dissipation. This thermal ledger contains sensible and latent enthalpy only; it receives no inferred mixing heat or wet-property change."
                );
            }
            if result["mechanical_coupling"]["schema"] == "ftx-coupled-liquid-mechanics-result/6" {
                result["scope"] = json!(
                    "First-order accepted-step liquid exchange with scheduled phase-specific incoming velocities and qualified outgoing recoil. Incoming supply and condensation mix once with the previous welded mass. Evaporation and drainage then leave at their independently scheduled velocities relative to the post-mixing cloth, and retained cloth/liquid recoils to conserve momentum. Bulk outgoing kinetic energy, incoming mixing dissipation and nonnegative outgoing separation work remain explicit mechanical boundary terms, separate from thermal sensible/latent heat. Whole-motion failure rolls back every history. No inferred jet-pressure law, runoff direction, wet constitutive law or empirical garment claim."
                );
                result["surface_water"]["scope"] = json!(
                    "The mechanical_coupling uses these exact supplied, condensed, evaporated and drained masses. Its /6 recoil authority owns relative-flow momentum, bulk kinetic energy, incoming mixing dissipation and outgoing separation work. This thermal ledger remains limited to liquid/vapor sensible enthalpy and phase-change latent heat; no mechanical separation work is converted to heat."
                );
            }
        }
        if has_drainage
            && result["mechanical_coupling"]["schema"] != "ftx-coupled-liquid-mechanics-result/6"
        {
            result["scope"] = json!(
                "Accepted-step sheet heat with qualified free liquid, supplied sensible enthalpy and prescribed stock-limited drainage. Optional condensation retains independent reverse-transfer qualification. Evaporation and drainage have separate mass counters; only phase transfer carries latent heat, while both outgoing phases export old-temperature sensible enthalpy. Any mechanical coupling uses these exact accepted phases for the next solve's inertia, momentum and bulk energy, retaining qualified incoming stream velocities before co-moving outflow. Coupled failure restores the whole motion. No inferred runoff, inter-patch transport, wet-property change, body transfer or empirical garment claim; refinement remains necessary."
            );
            if !result["mechanical_coupling"].is_null() {
                result["surface_water"]["scope"] = json!(
                    "Mechanical coupling uses this exact remaining, supplied, condensed, evaporated and drained liquid. Evaporated and drained mass remain separate; their combined carried momentum and bulk energy belong to mechanics. This thermal ledger owns liquid/vapor sensible enthalpy and phase-change latent heat; drainage has no latent term or inferred recoil."
                );
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thermal::{DryThermalModel, surface::Patch};
    use ftx_pattern::{material_catalog::Selection, materials::Catalog};

    fn policy() -> SurfaceRequest {
        serde_json::from_value(json!({"schema":"ftx-motion-surface-heat/1",
            "initial_temperature_c":10.,"cells_per_layer":1,"max_step_s":0.5,
            "max_cell_steps":100,"boundaries":[{"inside_c":30.,"outside_c":0.,
                "inside_resistance_m2_k_w":0.1,"outside_resistance_m2_k_w":0.2}]}))
        .unwrap()
    }
    fn model() -> Surface {
        model_with_emissivity(None)
    }

    fn model_with_emissivity(emissivity: Option<f64>) -> Surface {
        model_with_cells(emissivity, 1)
    }

    fn model_with_cells(emissivity: Option<f64>, cells: usize) -> Surface {
        let mut selection = json!({"id":"test-heat","allow_estimates":true,
        "record":{"id":"test-heat","name":"Synthetic heat test","form":"woven",
            "sources":{"test":{"reference":"test:heat-history","accessed_on":"2026-10-17",
                "note":"Synthetic known-answer data, not textile characterization"}},
            "properties":{
                "areal_density":{"value":0.2,"unit":"kg/m2","evidence":"estimate","source":"test","method":"synthetic"},
                "specific_heat":{"value":1000.,"unit":"J/(kg*K)","evidence":"estimate","source":"test","method":"synthetic"},
                "thermal_resistance":{"value":0.4,"unit":"m2*K/W","evidence":"estimate","source":"test","method":"synthetic"}
            }}});
        if let Some(value) = emissivity {
            selection["record"]["properties"]["emissivity"] = json!({"value":value,
                "unit":"1","evidence":"estimate","source":"test","method":"Synthetic optical test",
                "conditions":{"face":"public","spectral_basis":"total_hemispherical",
                    "specimen":"synthetic-sheet","conditioning":"synthetic-dry",
                    "temperature_min_c":"-80","temperature_max_c":"80"}});
        }
        let selection: Selection = serde_json::from_value(selection).unwrap();
        let m = Catalog::builtin().unwrap().resolve(&selection).unwrap();
        Surface::new(
            vec![DryThermalModel::new(vec![m], vec![], cells).unwrap()],
            3,
            vec![Patch {
                vertices: [0, 1, 2],
                reference_area_m2: 0.5,
                column: 0,
            }],
        )
        .unwrap()
    }

    fn exterior_policy() -> SurfaceRequest {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/materials/synthetic-exterior-exchange.json"
        ))
        .unwrap();
        let mut request = policy();
        request.boundaries[0].outside_c = 5.;
        request.boundaries[0].outside_resistance_m2_k_w = 0.;
        request.exterior_exchange = Some(vec![
            serde_json::from_value(fixture["exterior_exchange"].clone()).unwrap(),
        ]);
        request
    }

    fn two_patch_model() -> Surface {
        two_patch_model_with_cells(1)
    }

    fn two_patch_model_with_cells(cells: usize) -> Surface {
        let mut snapshot = model_with_cells(None, cells).snapshot();
        snapshot["vertex_count"] = json!(4);
        snapshot["patches"].as_array_mut().unwrap().push(json!({
            "vertices":[1,3,2],"reference_area_m2":0.5,"column":0}));
        snapshot.as_object_mut().unwrap().remove("sha256");
        snapshot["sha256"] = json!(hash(&snapshot).unwrap());
        Surface::from_snapshot(&snapshot).unwrap()
    }

    #[test]
    fn instance_initial_conditions_follow_owners_and_reference_mass_through_motion() {
        let mut request = policy();
        request.initial_temperature_c = 999.; // Explicit fallback is unused, not a range extremum.
        request.initial_instance_temperatures_c = Some(BTreeMap::from([
            ("cold:0".into(), 5.),
            ("hot:0".into(), 35.),
        ]));
        request.validate(1).unwrap();
        let mut history = SurfaceHistory::with_instances(
            request.clone(),
            two_patch_model(),
            &["hot:0".into(), "cold:0".into()],
            &[1, 0],
        )
        .unwrap();
        assert_eq!(history.state.temperature_c(), &[vec![5.], vec![35.]]);
        let mut temperatures = [5., 35.];
        for (i, stretch) in [1., 2.].into_iter().enumerate() {
            let area = 0.5 * stretch;
            for value in &mut temperatures {
                for _ in 0..2 {
                    *value =
                        (200. * *value + area * 30. / 0.3) / (200. + area * (1. / 0.3 + 1. / 0.4));
                }
            }
            let positions = [
                Vec3::ZERO,
                Vec3::new(stretch, 0., 0.),
                Vec3::new(0., 1., 0.),
                Vec3::new(stretch, 1., 0.),
            ];
            history
                .advance(&positions, (i + 1) as f64, 0, i, None, None, None)
                .unwrap();
            for (field, expected) in history.state.temperature_c().iter().zip(temperatures) {
                assert!((field[0] - expected).abs() < 1e-12);
            }
        }
        let result = history.finish("path", "initial", 2.).unwrap();
        let initial = &result["initial_condition"];
        assert_eq!(initial["schema"], "ftx-motion-surface-initial-condition/1");
        assert_eq!(initial["model_sha256"], result["model"]["sha256"]);
        assert_eq!(initial["instances"], json!(["hot:0", "cold:0"]));
        assert_eq!(initial["triangle_instance"], json!([1, 0]));
        assert_eq!(initial["instance_temperature_c"], json!([35., 5.]));
        assert_eq!(initial["temperature_range_c"], json!([5., 35.]));
        assert_eq!(result["request"], json!(request));
        let stored = 100. * (temperatures[0] - 5. + temperatures[1] - 35.);
        assert!((result["stored_change_j"].as_f64().unwrap() - stored).abs() < 1e-9);
        assert!(result["balance_error_j"].as_f64().unwrap().abs() < 1e-9);
    }

    #[test]
    fn instance_initial_conditions_require_exact_retained_names_and_supported_heat() {
        let mut request = policy();
        request.initial_instance_temperatures_c = Some(BTreeMap::from([("hot:0".into(), 35.)]));
        let instances = ["hot:0".into(), "cold:0".into(), "unused:0".into()];
        let history =
            SurfaceHistory::with_instances(request.clone(), two_patch_model(), &instances, &[1, 0])
                .unwrap();
        assert_eq!(history.state.temperature_c(), &[vec![10.], vec![35.]]);
        for name in ["missing:0", "unused:0"] {
            let mut bad = request.clone();
            bad.initial_instance_temperatures_c = Some(BTreeMap::from([(name.into(), 20.)]));
            assert!(
                SurfaceHistory::with_instances(bad, two_patch_model(), &instances, &[1, 0])
                    .is_err()
            );
        }
        for values in [
            BTreeMap::new(),
            BTreeMap::from([("".into(), 20.)]),
            BTreeMap::from([("hot:0".into(), -274.)]),
            BTreeMap::from([("hot:0".into(), f64::NAN)]),
        ] {
            let mut bad = request.clone();
            bad.initial_instance_temperatures_c = Some(values);
            assert!(bad.validate(1).is_err());
        }
        for channel in [
            "plastic_dissipation_heat",
            "relaxation_dissipation_heat",
            "bending_plastic_dissipation_heat",
        ] {
            let mut heated = json!(request);
            heated[channel] = json!("uniform_reference_thickness");
            assert!(
                serde_json::from_value::<SurfaceRequest>(heated)
                    .unwrap()
                    .validate(1)
                    .is_ok()
            );
        }
    }

    #[test]
    fn instance_depth_profiles_preserve_owner_order_enthalpy_and_exact_admission() {
        let mut request = policy();
        request.cells_per_layer = 2;
        request.initial_temperature_c = 999.;
        request.initial_instance_temperature_profiles_c = Some(BTreeMap::from([
            ("cold:0".into(), vec![5., 15.]),
            ("hot:0".into(), vec![30., 40.]),
        ]));
        request.validate(1).unwrap();
        let instances = ["hot:0".into(), "cold:0".into(), "unused:0".into()];
        let mut history = SurfaceHistory::with_instances(
            request.clone(),
            two_patch_model_with_cells(2),
            &instances,
            &[1, 0],
        )
        .unwrap();
        assert_eq!(
            history.state.temperature_c(),
            &[vec![5., 15.], vec![30., 40.]]
        );
        let positions = [
            Vec3::ZERO,
            Vec3::new(2., 0., 0.),
            Vec3::new(0., 1., 0.),
            Vec3::new(2., 1., 0.),
        ];
        history
            .advance(&positions, 1., 0, 0, None, None, None)
            .unwrap();
        let stored: f64 = history
            .state
            .temperature_c()
            .iter()
            .flatten()
            .zip([5., 15., 30., 40.])
            .map(|(&t, initial)| 50. * (t - initial))
            .sum();
        let result = history.finish("path", "initial", 1.).unwrap();
        let initial = &result["initial_condition"];
        assert_eq!(initial["schema"], "ftx-motion-surface-initial-condition/2");
        assert_eq!(initial["cell_order"], "inside_to_outside");
        assert_eq!(initial["model_sha256"], result["model"]["sha256"]);
        assert_eq!(initial["triangle_instance"], json!([1, 0]));
        assert_eq!(
            initial["instance_temperature_profiles_c"],
            json!(request.initial_instance_temperature_profiles_c)
        );
        assert_eq!(initial["temperature_range_c"], json!([5., 40.]));
        assert!((result["stored_change_j"].as_f64().unwrap() - stored).abs() < 1e-9);
        assert!(result["balance_error_j"].as_f64().unwrap().abs() < 1e-9);
        for profiles in [
            BTreeMap::from([("hot:0".into(), vec![20., 20.])]),
            BTreeMap::from([
                ("hot:0".into(), vec![20., 20.]),
                ("unknown:0".into(), vec![20., 20.]),
            ]),
            BTreeMap::from([
                ("hot:0".into(), vec![20., 20.]),
                ("unused:0".into(), vec![20., 20.]),
            ]),
            BTreeMap::from([
                ("hot:0".into(), vec![20.]),
                ("cold:0".into(), vec![20., 20.]),
            ]),
            BTreeMap::from([
                ("hot:0".into(), vec![20., f64::NAN]),
                ("cold:0".into(), vec![20., 20.]),
            ]),
        ] {
            let mut bad = request.clone();
            bad.initial_instance_temperature_profiles_c = Some(profiles);
            assert!(
                SurfaceHistory::with_instances(
                    bad,
                    two_patch_model_with_cells(2),
                    &instances,
                    &[1, 0]
                )
                .is_err()
            );
        }
        request.initial_instance_temperatures_c = Some(BTreeMap::from([("hot:0".into(), 20.)]));
        assert!(request.validate(1).is_err());
        assert!(
            SurfaceHistory::with_instances(
                request,
                two_patch_model_with_cells(2),
                &instances,
                &[1, 0]
            )
            .is_err()
        );
    }

    #[test]
    fn fully_overridden_fallback_is_not_checked_against_unused_material_domain() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/materials/synthetic-variable-thermal.json"
        ))
        .unwrap();
        let selection: Selection = serde_json::from_value(fixture["layers"][0].clone()).unwrap();
        let model = Surface::new(
            vec![
                DryThermalModel::new(
                    vec![Catalog::builtin().unwrap().resolve(&selection).unwrap()],
                    vec![],
                    1,
                )
                .unwrap(),
            ],
            3,
            vec![Patch {
                vertices: [0, 1, 2],
                reference_area_m2: 0.5,
                column: 0,
            }],
        )
        .unwrap();
        let mut request = policy();
        request.initial_temperature_c = -20.; // Physical, but outside this source's [0, 60] domain.
        request.initial_instance_temperatures_c = Some(BTreeMap::from([("panel:0".into(), 20.)]));
        request.validate(1).unwrap();
        let history = SurfaceHistory::with_instances(
            request.clone(),
            model.clone(),
            &["panel:0".into()],
            &[0],
        )
        .unwrap();
        assert_eq!(history.state.temperature_c(), &[vec![20.]]);
        assert_eq!(
            history.initial_condition.unwrap()["temperature_range_c"],
            json!([20., 20.])
        );
        request.initial_instance_temperatures_c = None;
        assert!(SurfaceHistory::new(request, model).is_err());
    }

    #[test]
    fn moving_area_history_matches_independent_backward_euler_recurrence() {
        let mut history = SurfaceHistory::new(policy(), model()).unwrap();
        let mut temperature = 10.;
        for (i, area) in [0.5, 1., 0.125, 0.5].into_iter().enumerate() {
            let x = [
                Vec3::ZERO,
                Vec3::new(2. * area, 0., 0.),
                Vec3::new(0., 1., 0.),
            ];
            // Two half-second heat steps per accepted pose; capacity is ALWAYS 100 J/K,
            // irrespective of the current exchange area. R/2 plus the declared boundary films.
            for _ in 0..2 {
                temperature = (100. / 0.5 * temperature + area * 30. / 0.3)
                    / (100. / 0.5 + area * (1. / 0.3 + 1. / 0.4));
            }
            history
                .advance(&x, (i + 1) as f64, 0, i, None, None, None)
                .unwrap();
            assert!((history.state.temperature_c()[0][0] - temperature).abs() < 1e-12);
        }
        let h = history.finish("path", "initial", 4.).unwrap();
        assert!(
            (h["stored_change_j"].as_f64().unwrap() - 100. * (temperature - 10.)).abs() < 1e-10
        );
        assert!(h["balance_error_j"].as_f64().unwrap().abs() < 1e-10);
        assert_eq!(h["cell_steps"], 8);
        assert!(h["request"].get("exterior_exchange").is_none());
        assert!(
            h["request"]
                .get("initial_instance_temperatures_c")
                .is_none()
        );
        assert!(h.get("initial_condition").is_none());
        assert!(h.get("exterior_exchange").is_none());
        assert!(h["trace"][0].get("exterior_exchange").is_none());
    }

    #[test]
    fn thermal_policy_and_aggregate_reservation_never_silently_clamp() {
        let good = policy();
        good.validate(1).unwrap();
        assert!(good.validate(2).is_err());
        for bad in [0., f64::NAN, f64::INFINITY, -1.] {
            let mut p = good.clone();
            p.max_step_s = bad;
            assert!(p.validate(1).is_err());
        }
        let mut p = good.clone();
        p.boundaries[0].outside_c = -300.;
        assert!(p.validate(1).is_err());
        p = good;
        p.max_cell_steps = 10_000_001;
        assert!(p.validate(1).is_err());
        let mut b = Budget::default();
        b.reserve(10_000_000).unwrap();
        b.reserve(10_000_000).unwrap();
        assert!(b.reserve(1).is_err());
        assert!(b.reserve(1).is_err());
    }

    #[test]
    fn exterior_motion_tracks_each_interval_and_material_change_without_heat_reset() {
        let mut request = exterior_policy();
        request.boundaries.push(Film {
            outside_c: 20.,
            ..request.boundaries[0]
        });
        let mut second = request.exterior_exchange.as_ref().unwrap()[0].clone();
        second.air_c = 20.;
        second.radiation.as_mut().unwrap().ambient_c = 25.;
        request.exterior_exchange.as_mut().unwrap().push(second);
        request.validate(2).unwrap();
        let model = model_with_emissivity(Some(0.8));
        let mut history = SurfaceHistory::new(request.clone(), model.clone()).unwrap();
        let mut old = model.initial(request.initial_temperature_c).unwrap();
        let (mut convective, mut radiative) = (0., 0.);
        let mut final_exchange = None;
        for (interval, area) in [0.5, 1.].into_iter().enumerate() {
            let x = [
                Vec3::ZERO,
                Vec3::new(2. * area, 0., 0.),
                Vec3::new(0., 1., 0.),
            ];
            let boundaries = [boundary(request.boundaries[interval]).unwrap()];
            let exteriors = [request.exterior_exchange.as_ref().unwrap()[interval].clone()];
            for _ in 0..2 {
                let next = model
                    .advance_exterior(&old, &x, 0.5, &boundaries, &exteriors)
                    .unwrap();
                let e = next.exterior_exchange.as_ref().unwrap();
                convective += 0.5 * e.convective_heat_w;
                radiative += 0.5 * e.radiative_heat_w;
                final_exchange = next.exterior_exchange;
                old = next.state;
            }
            history
                .advance(
                    &x,
                    (interval + 1) as f64,
                    interval,
                    interval,
                    None,
                    None,
                    None,
                )
                .unwrap();
            assert_eq!(history.state.temperature_c(), old.temperature_c());
            let trace = &history.trace[interval]["exterior_exchange"];
            assert_eq!(trace["convective_energy_j"], json!(convective));
            assert_eq!(trace["radiative_energy_j"], json!(radiative));
            assert_eq!(
                trace["radiative_heat_w"],
                json!(final_exchange.as_ref().unwrap().radiative_heat_w)
            );
        }
        let result = history.finish("path", "initial", 2.).unwrap();
        assert_eq!(result["request"], json!(request));
        assert_eq!(
            result["final"]["exterior_exchange"],
            json!(final_exchange.unwrap())
        );
        assert!(
            (result["outside_energy_j"].as_f64().unwrap() - convective - radiative).abs() < 1e-6
        );
        assert!(
            (result["stored_change_j"].as_f64().unwrap()
                - 100. * (old.temperature_c()[0][0] - 10.))
                .abs()
                < 1e-7
        );
        assert!(result["balance_error_j"].as_f64().unwrap().abs() < 1e-6);
        let mut changed = SurfaceHistory::new(request, model_with_emissivity(Some(0.05))).unwrap();
        for (interval, area) in [0.5, 1.].into_iter().enumerate() {
            let x = [
                Vec3::ZERO,
                Vec3::new(2. * area, 0., 0.),
                Vec3::new(0., 1., 0.),
            ];
            changed
                .advance(
                    &x,
                    (interval + 1) as f64,
                    interval,
                    interval,
                    None,
                    None,
                    None,
                )
                .unwrap();
        }
        let changed = changed.finish("path", "initial", 2.).unwrap();
        assert_eq!(result["request"], changed["request"]);
        assert_eq!(
            result["trace"][1]["positions_sha256"],
            changed["trace"][1]["positions_sha256"]
        );
        assert_ne!(result["model"]["sha256"], changed["model"]["sha256"]);
        assert_ne!(
            result["final"]["temperature_c"],
            changed["final"]["temperature_c"]
        );
    }

    #[test]
    fn exterior_motion_requires_every_interval_and_never_silently_uses_films() {
        let request = exterior_policy();
        request.validate(1).unwrap();
        let mut missing = request.clone();
        missing.exterior_exchange = Some(vec![]);
        assert!(missing.validate(1).is_err());
        missing = request.clone();
        missing.boundaries.push(missing.boundaries[0]);
        assert!(missing.validate(2).is_err());
        let mut bad = request.clone();
        bad.boundaries[0].outside_resistance_m2_k_w = 0.1;
        assert!(bad.validate(1).is_err());
        bad = request.clone();
        bad.boundaries[0].outside_c = 6.;
        assert!(bad.validate(1).is_err());
        let x = [Vec3::ZERO, Vec3::new(1., 0., 0.), Vec3::new(0., 1., 0.)];
        let mut unqualified = SurfaceHistory::new(request, model()).unwrap();
        assert!(unqualified.advance(&x, 1., 0, 0, None, None, None).is_err());
        assert!(unqualified.finish("path", "initial", 1.).is_err());
    }

    #[test]
    fn microclimate_exterior_motion_matches_prescribed_exterior_and_enforces_guards() {
        let mc0: MicroclimateExterior = serde_json::from_value(json!({
            "air": {"temperature_c": 5.0, "pressure_pa": 101_325.0, "relative_humidity": 0.5},
            "correlation": "churchill_bernstein_cylinder",
            "characteristic_length_m": 0.25,
            "wind_speed_m_s": 2.0,
            "surface_temperature_range_c": [-50.0, 100.0],
            "allow_estimates": true
        }))
        .unwrap();
        let mc1: MicroclimateExterior = serde_json::from_value(json!({
            "air": {"temperature_c": 20.0, "pressure_pa": 101_325.0, "relative_humidity": 0.5},
            "correlation": "churchill_chu_vertical_plate",
            "characteristic_length_m": 0.30,
            "delta_t_k": 10.0,
            "surface_temperature_range_c": [-50.0, 100.0],
            "allow_estimates": true
        }))
        .unwrap();
        let resolved0 = mc0.resolve().unwrap();
        let resolved1 = mc1.resolve().unwrap();

        let mut mc_req = policy();
        mc_req.boundaries[0].outside_c = 5.0;
        mc_req.boundaries[0].outside_resistance_m2_k_w = 0.0;
        mc_req.boundaries.push(Film {
            outside_c: 20.0,
            ..mc_req.boundaries[0]
        });
        mc_req.microclimate_exterior = Some(vec![mc0.clone(), mc1]);
        mc_req.validate(2).unwrap();

        let mut ext_req = mc_req.clone();
        ext_req.microclimate_exterior = None;
        ext_req.exterior_exchange = Some(vec![resolved0.exterior.clone(), resolved1.exterior]);
        ext_req.validate(2).unwrap();

        let mut mc_history = SurfaceHistory::new(mc_req.clone(), model()).unwrap();
        let mut ext_history = SurfaceHistory::new(ext_req, model()).unwrap();
        for (interval, area) in [0.5, 1.0].into_iter().enumerate() {
            let x = [
                Vec3::ZERO,
                Vec3::new(2.0 * area, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ];
            mc_history
                .advance(
                    &x,
                    (interval + 1) as f64,
                    interval,
                    interval,
                    None,
                    None,
                    None,
                )
                .unwrap();
            ext_history
                .advance(
                    &x,
                    (interval + 1) as f64,
                    interval,
                    interval,
                    None,
                    None,
                    None,
                )
                .unwrap();
        }
        let mc_out = mc_history.finish("path", "initial", 2.0).unwrap();
        let ext_out = ext_history.finish("path", "initial", 2.0).unwrap();

        // Exact numerical parity against pre-resolved Exterior environments.
        assert_eq!(mc_out["inside_energy_j"], ext_out["inside_energy_j"]);
        assert_eq!(mc_out["outside_energy_j"], ext_out["outside_energy_j"]);
        assert_eq!(mc_out["stored_change_j"], ext_out["stored_change_j"]);
        assert_eq!(mc_out["exterior_exchange"], ext_out["exterior_exchange"]);
        assert_eq!(mc_out["final"], ext_out["final"]);
        assert!(mc_out["balance_error_j"].as_f64().unwrap().abs() < 1e-10);

        // Microclimate receipts and honest exterior_model appear only when microclimate is active.
        assert_eq!(
            mc_out["microclimate_convection"][0]["correlation"],
            "churchill_bernstein_cylinder"
        );
        assert_eq!(
            mc_out["microclimate_convection"][1]["correlation"],
            "churchill_chu_vertical_plate"
        );
        assert_eq!(
            mc_out["trace"][0]["microclimate_convection"]["correlation"],
            "churchill_bernstein_cylinder"
        );
        assert_eq!(
            mc_out["trace"][1]["microclimate_convection"]["correlation"],
            "churchill_chu_vertical_plate"
        );
        assert!(
            mc_out["exterior_model"]
                .as_str()
                .unwrap()
                .contains("Nusselt")
        );
        assert!(ext_out.get("microclimate_convection").is_none());
        assert!(ext_out.get("exterior_model").is_none());
        assert!(ext_out["trace"][0].get("microclimate_convection").is_none());

        // Fail-closed guards:
        let mut both = mc_req.clone();
        both.exterior_exchange = Some(vec![resolved0.exterior.clone(), resolved0.exterior]);
        assert!(both.validate(2).unwrap_err().message.contains("not both"));

        let mut wrong_len = mc_req.clone();
        wrong_len.microclimate_exterior = Some(vec![mc0]);
        assert!(wrong_len.validate(2).is_err());

        let mut denied = mc_req.clone();
        denied.microclimate_exterior.as_mut().unwrap()[0].allow_estimates = false;
        assert!(denied.validate(2).is_err());

        let mut bad_air = mc_req.clone();
        bad_air.boundaries[0].outside_c = 6.0;
        assert!(bad_air.validate(2).is_err());

        let mut bad_film = mc_req;
        bad_film.boundaries[0].outside_resistance_m2_k_w = 0.1;
        assert!(bad_film.validate(2).is_err());
    }
}
