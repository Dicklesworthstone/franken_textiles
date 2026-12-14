//! Local material discovery and substitution over the canonical catalog and production consumers.

use ftx_core::{Refusal, RefusalCode};
use ftx_drape::{material, run::DrapeOptions};
use ftx_pattern::{
    Pattern,
    material_binding::{Changes, InterfacePool},
    material_catalog::{ResolvedMaterial, Selection},
    textile_import,
};
use serde_json::{Value, json};

pub mod outfit;
pub mod scenario;

const MAX_BYTES: usize = 64 * 1024 * 1024;

fn invalid(e: impl std::fmt::Display) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, e.to_string())
}

fn budget(inputs: &[&str]) -> Result<(), Refusal> {
    let n = inputs
        .iter()
        .try_fold(0usize, |n, s| n.checked_add(s.len()));
    if n.is_none_or(|n| n > MAX_BYTES) {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "combined material input exceeds 64 MiB",
        ));
    }
    Ok(())
}

fn readiness<T: serde::Serialize>(result: Result<T, Refusal>) -> Value {
    match result {
        Ok(value) => json!({"ready":true,"value":value}),
        Err(refusal) => json!({"ready":false,"refusal":refusal}),
    }
}

fn detail(m: &ResolvedMaterial) -> Result<Value, Refusal> {
    m.inspection()
}

/// Discover the existing built-in catalog; original observations remain accessible through inspect.
///
/// # Errors
/// Oversized query or invalid built-in records. No network request or implicit property fill occurs.
pub fn catalog(query: &str) -> Result<String, Refusal> {
    budget(&[query])?;
    let needle = query.to_lowercase();
    let db = textile_import::catalog()?;
    let rows: Vec<_> = db
        .materials
        .iter()
        .filter(|m| {
            [&m.id, &m.name]
                .into_iter()
                .chain(m.structure.values())
                .any(|s| s.to_lowercase().contains(&needle))
                || m.composition
                    .iter()
                    .any(|c| c.fiber.to_lowercase().contains(&needle))
        })
        .map(|m| {
            json!({"id":m.id,"name":m.name,"form":m.form,
        "property_count":m.properties.len()})
        })
        .collect();
    serde_json::to_string(&json!({"schema":"ftx-material-discovery/1","materials":rows}))
        .map_err(invalid)
}

/// Inspect an exact ID or embedded source-bearing selection without elevating evidence consent.
///
/// # Errors
/// Oversized/invalid JSON, unknown identity, source/unit conflicts or a failed material lock.
pub fn inspect(selection: &str) -> Result<String, Refusal> {
    budget(&[selection])?;
    let s: Selection = serde_json::from_str(selection).map_err(invalid)?;
    let m = textile_import::catalog()?.resolve(&s)?;
    serde_json::to_string(&detail(&m)?).map_err(invalid)
}

/// Prepare an explicitly estimated bounded membrane from source-model origin observations.
/// The request supplies estimate consent, every strain bound and its dated approximation rationale.
///
/// # Errors
/// Oversized/invalid input, incompatible sources, unstable origin or unsupported approximation.
pub fn linearize_origin(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let input: ftx_pattern::material_linearization::Input =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&ftx_pattern::material_linearization::linearize(&input)?).map_err(invalid)
}

/// Browser entry point for the same bounded source-origin approximation as both native commands.
///
/// # Errors
/// Same refusals as [`linearize_origin`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_linearize_origin(request: &str) -> Result<String, wasm_bindgen::JsError> {
    linearize_origin(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Prepare the existing frozen material selection at an explicitly characterized normal pressure.
/// The input owns its specimen, pressure observations, invariance evidence and estimate consent.
///
/// # Errors
/// Input over 64 MiB, unsupported observations, missing qualification or pressure extrapolation.
pub fn pressure_condition(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let input: ftx_pattern::material_compression::Input =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&ftx_pattern::material_compression::condition(&input)?).map_err(invalid)
}

/// Browser pressure conditioning through the same material preparation operation as both CLIs.
///
/// # Errors
/// Same refusals as [`pressure_condition`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_pressure_condition(request: &str) -> Result<String, wasm_bindgen::JsError> {
    pressure_condition(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Infer common normal pressure from qualified layer thicknesses and rigid-face stack clearance.
/// Each layer returns its ordinary frozen selection, without guessing missing mass or transport.
///
/// # Errors
/// Input over 64 MiB or any refusal from the shared inverse compression/conditioning operation.
pub fn compression_stack(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let input: ftx_pattern::material_compression::stack::Input =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&ftx_pattern::material_compression::stack::close(&input)?)
        .map_err(invalid)
}

/// Browser stack closure through the identical operation used by both native material commands.
///
/// # Errors
/// Same refusals as [`compression_stack`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_compression_stack(request: &str) -> Result<String, wasm_bindgen::JsError> {
    compression_stack(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Resolve source-qualified treatment observations without inheriting unsupported pre-treatment properties.
///
/// # Errors
/// Oversized input, invalid frozen selections, unsupported dimensional or post-state qualification.
pub fn treatment(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let input: ftx_pattern::material_treatment::Input =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&ftx_pattern::material_treatment::evaluate(&input)?).map_err(invalid)
}

/// Apply directional treatment or compensation to ordinary pattern rest geometry and materials.
///
/// # Errors
/// Combined input over 64 MiB or any refusal from the shared treatment/pattern authority.
pub fn treatment_pattern(pattern: &str, request: &str) -> Result<String, Refusal> {
    budget(&[pattern, request])?;
    let pattern = Pattern::from_json(pattern).map_err(invalid)?;
    let input: ftx_pattern::material_treatment::geometry::Input =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&input.apply(&pattern)?).map_err(invalid)
}

/// Browser material-state treatment through the same evaluator used by both native commands.
///
/// # Errors
/// Same refusals as [`treatment`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_treatment(request: &str) -> Result<String, wasm_bindgen::JsError> {
    treatment(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Browser garment treatment with exact frozen request and ordinary-pattern download bytes.
///
/// # Errors
/// Same refusals as [`treatment_pattern`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_treatment_pattern(
    pattern: &str,
    request: &str,
) -> Result<String, wasm_bindgen::JsError> {
    treatment_pattern(pattern, request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Inspect complete retained strip acquisitions without converting grip extension to local strain.
/// Original source text reaches the shared parser without a numerical JSON round trip.
///
/// # Errors
/// Input over the adapter's 64 MiB budget or parser's 2 MiB source budget, invalid identities,
/// unsupported acquisition schema or altered source data.
pub fn strip_acquisition(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    serde_json::to_string(&ftx_pattern::material_catalog::knit_strips::parse_acquisition(request)?)
        .map_err(invalid)
}

/// Browser inspection of original source curves through the same parser as both native commands.
///
/// # Errors
/// Same refusals as [`strip_acquisition`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_strip_acquisition(request: &str) -> Result<String, wasm_bindgen::JsError> {
    strip_acquisition(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

fn calibration_material(calibration: Value, snapshot: &ResolvedMaterial) -> Result<Value, Refusal> {
    let material = detail(snapshot)?;
    let mechanics = &material["capabilities"]["mechanical_coefficients"];
    Ok(
        json!({"calibration":calibration,"selection":material["selection"],
        "selection_json":material["selection_json"],
        "simulation_ready":mechanics["ready"],"mechanics_refusal":mechanics["refusal"],
        "material":material,"fit_claim":false,"empirical_validation_claim":false}),
    )
}

/// Identify linear orthotropic membrane response from source-bearing nominal swatch forces.
/// Input-observation consent and admission of the fitted output remain independent.
///
/// # Errors
/// Oversized/invalid input or the canonical fit's source, excitation, stability or residual refusal.
pub fn calibrate_linear(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    let report = ftx_pattern::material_calibration::calibrate(&input)?;
    let snapshot = textile_import::catalog()?.resolve(&Selection {
        id: report.material.id.clone(),
        record: Some(report.material.clone()),
        allow_estimates,
        ..Selection::default()
    })?;
    serde_json::to_string(&calibration_material(
        serde_json::to_value(report).map_err(invalid)?,
        &snapshot,
    )?)
    .map_err(invalid)
}

/// Browser linear swatch calibration through the existing source-qualified membrane authority.
///
/// # Errors
/// Same refusals as [`calibrate_linear`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_linear(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_linear(input, allow_estimates).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify directional panel bending and optional preferred curvature from actual coupon inputs.
/// No thickness-to-bending or missing-contact inference is made.
///
/// # Errors
/// Oversized/invalid input or the canonical coupon fit's evidence, stability or residual refusal.
pub fn calibrate_bending(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    let report = ftx_pattern::material_bending_calibration::calibrate(&input)?;
    let snapshot = textile_import::catalog()?.resolve(&Selection {
        id: report.material.id.clone(),
        record: Some(report.material.clone()),
        allow_estimates,
        ..Selection::default()
    })?;
    serde_json::to_string(&calibration_material(
        serde_json::to_value(report).map_err(invalid)?,
        &snapshot,
    )?)
    .map_err(invalid)
}

/// Browser directional bending identification using the production panel-bending tensor.
///
/// # Errors
/// Same refusals as [`calibrate_bending`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_bending(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_bending(input, allow_estimates)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify exact pair, self or body-counterface kinetic friction from corrected sliding forces.
/// A pair produces a separate interface, never a replacement for either material selection.
///
/// # Errors
/// Oversized/invalid input, source-lock or observation refusal, unsupported force response, or
/// unapproved replacement of a sheet property. Missing unrelated mechanics remain unavailable.
pub fn calibrate_friction(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    use ftx_pattern::material_friction::{self, Binding};
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    let catalog = textile_import::catalog()?;
    let report = material_friction::calibrate(&input, &catalog)?;
    let binding = report.binding(&catalog, allow_estimates)?;
    let calibration = serde_json::to_value(&report).map_err(invalid)?;
    let mut output = match &binding {
        Binding::Material { selection } => {
            let snapshot = catalog.resolve(selection)?;
            let mut value = calibration_material(calibration, &snapshot)?;
            value["interface_json"] = Value::Null;
            value["readiness"] = json!({"scope":"material_mechanics",
                "ready":value["simulation_ready"],"refusal":value["mechanics_refusal"],
                "whole_garment_checked":false});
            value
        }
        Binding::Interface {
            materials,
            interface,
        } => {
            let admitted = interface.validate();
            let mut sheets = Vec::new();
            for selection in materials {
                let snapshot = catalog.resolve(selection)?;
                let material = detail(&snapshot)?;
                sheets.push(json!({"material_sha256":snapshot.sha256(),
                    "ready":material["capabilities"]["mechanical_coefficients"]["ready"],
                    "refusal":material["capabilities"]["mechanical_coefficients"]["refusal"]}));
            }
            json!({"calibration":calibration,"selection":null,"selection_json":null,"material":null,
                "interface_json":serde_json::to_string(interface).map_err(invalid)?,
                "readiness":{"scope":"interface_only","ready":admitted.is_ok(),
                    "refusal":admitted.err(),"sheets":sheets,"whole_garment_checked":false},
                "simulation_ready":false,"fit_claim":false,"empirical_validation_claim":false})
        }
    };
    output["binding"] = serde_json::to_value(&binding).map_err(invalid)?;
    output["binding_json"] = json!(serde_json::to_string(&binding).map_err(invalid)?);
    output["scope"] = json!(
        "Effective constant isotropic kinetic coefficient. No static-friction, condition-dependent law, runtime load/speed qualification or garment validation is inferred."
    );
    serde_json::to_string(&output).map_err(invalid)
}

/// Browser contact identification through the canonical acquisition and exact material-pair types.
///
/// # Errors
/// Same refusals as [`calibrate_friction`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_friction(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_friction(input, allow_estimates)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify the production nonlinear material law from source-bearing nominal swatch forces.
/// Observation consent in the input and admission of the fitted estimates are independent.
///
/// # Errors
/// Oversized/invalid input, unidentifiable or unstable response, inadmissible evidence, or failed
/// fit/held-out residual budgets. Missing unrelated mechanics remain reported, never invented.
pub fn calibrate_nonlinear(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    let report = ftx_pattern::material_calibration::nonlinear::calibrate(&input)?;
    let snapshot = textile_import::catalog()?.resolve(&Selection {
        id: report.material.id.clone(),
        record: Some(report.material.clone()),
        allow_estimates,
        ..Selection::default()
    })?;
    let selection = snapshot.frozen_selection();
    let selection_json = serde_json::to_string(&selection).map_err(invalid)?;
    serde_json::to_string(
        &json!({"calibration":report,"selection":selection,"selection_json":selection_json,
        "material":detail(&snapshot)?,"fit_claim":false}),
    )
    .map_err(invalid)
}

/// Browser nonlinear swatch calibration using the native identification and material authority.
///
/// # Errors
/// Same refusals as [`calibrate_nonlinear`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_nonlinear(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_nonlinear(input, allow_estimates)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify the existing orthotropic membrane using the actual finite clamped-strip solver.
/// Unknown, ambiguous or rejected fits retain their report without publishing a material selection.
///
/// # Errors
/// Oversized or invalid input, unsupported evidence, or a shared acquisition-admission refusal.
pub fn calibrate_strip(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    budget(&[input])?;
    let mut input: ftx_drape::strip::fit::Input = serde_json::from_str(input).map_err(invalid)?;
    input.allow_estimates = allow_estimates;
    let report = ftx_drape::strip::fit::calibrate(&input)?;
    if !report.accepted {
        return serde_json::to_string(&json!({"calibration":report,"selection":null,
            "selection_json":null,"material":null,"simulation_ready":false,
            "fit_claim":false,"empirical_validation_claim":false}))
        .map_err(invalid);
    }
    let selection = report
        .selection
        .as_ref()
        .ok_or_else(|| invalid("accepted strip fit lacks its frozen selection"))?;
    let snapshot = textile_import::catalog()?.resolve(selection)?;
    let readiness = (|| {
        snapshot.mechanics()?;
        snapshot.membrane_relaxation()?;
        snapshot.membrane_plasticity()?;
        snapshot.bending_response()?;
        snapshot.bending_plasticity()?;
        Ok::<(), Refusal>(())
    })();
    serde_json::to_string(&json!({"calibration":report,"selection":selection,
        "selection_json":report.selection_json,"material":detail(&snapshot)?,
        "simulation_ready":readiness.is_ok(),"mechanics_refusal":readiness.err(),
        "fit_claim":false,"empirical_validation_claim":false}))
    .map_err(invalid)
}

/// Browser clamped-strip identification through the same physical inverse solver as native code.
///
/// # Errors
/// Same refusals as [`calibrate_strip`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_strip(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_strip(input, allow_estimates).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify caller-declared canonical membrane/bending parameters using the 3D cylindrical-holder solver.
/// Rejected fits retain their report without publishing a material selection; `reported_thickness`
/// is never promoted to unloaded contact `thickness`.
///
/// # Errors
/// Oversized or invalid input, unsupported evidence, or a shared cylinder/budget refusal.
pub fn calibrate_cylinder(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    budget(&[input])?;
    let mut input: ftx_drape::cylinder::fit::Input =
        serde_json::from_str(input).map_err(invalid)?;
    input.allow_estimates = allow_estimates;
    let report = ftx_drape::cylinder::fit::calibrate(&input)?;
    if !report.accepted {
        return serde_json::to_string(&json!({"calibration":report,"selection":null,
            "selection_json":null,"material":null,"simulation_ready":false,
            "fit_claim":false,"empirical_validation_claim":false}))
        .map_err(invalid);
    }
    let selection = report
        .selection
        .as_ref()
        .ok_or_else(|| invalid("accepted cylinder fit lacks its frozen selection"))?;
    let snapshot = textile_import::catalog()?.resolve(selection)?;
    let readiness = (|| {
        snapshot.mechanics()?;
        snapshot.membrane_relaxation()?;
        snapshot.membrane_plasticity()?;
        snapshot.bending_response()?;
        snapshot.bending_plasticity()?;
        Ok::<(), Refusal>(())
    })();
    serde_json::to_string(&json!({"calibration":report,"selection":selection,
        "selection_json":report.selection_json,"material":detail(&snapshot)?,
        "simulation_ready":readiness.is_ok(),"mechanics_refusal":readiness.err(),
        "fit_claim":false,"empirical_validation_claim":false}))
    .map_err(invalid)
}

/// Browser cylindrical-holder identification through the same physical 3D inverse solver as native code.
///
/// # Errors
/// Same refusals as [`calibrate_cylinder`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_cylinder(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_cylinder(input, allow_estimates)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Evaluate independent finite-strip equilibria with a source-locked existing membrane law.
/// Unrelated bending, contact, density and transport observations are not needed or inferred.
///
/// # Errors
/// Input budget, source-policy, constitutive-domain, geometry or equilibrium refusals.
pub fn strip_experiment(input: &str) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    serde_json::to_string(&ftx_drape::strip::evaluate(&input)?).map_err(invalid)
}

/// Browser forward strip experiment using the shared physical material evaluator.
///
/// # Errors
/// Same refusals as [`strip_experiment`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_strip_experiment(input: &str) -> Result<String, wasm_bindgen::JsError> {
    strip_experiment(input).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Run the production membrane through a prescribed grip history with material memory and inertia.
/// The frozen input and complete accepted history are returned only after every step succeeds.
///
/// # Errors
/// Input budget, source/domain, loading-program, time/iteration budget or solver refusals.
pub fn strip_history(input: &str) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    serde_json::to_string(&ftx_drape::strip::history::evaluate(&input)?).map_err(invalid)
}

/// Browser timed-strip experiment using the same production material history as native code.
///
/// # Errors
/// Same refusals as [`strip_history`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_strip_history(input: &str) -> Result<String, wasm_bindgen::JsError> {
    strip_history(input).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Run the production 3D shell on coaxial cylindrical holders with explicit pretension, tare,
/// twist, compression, and clamp-slip offset/limit auditing.
///
/// # Errors
/// Input budget, source/domain, loading-program, time/iteration budget or solver refusals.
pub fn cylinder_experiment(input: &str) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    serde_json::to_string(&ftx_drape::cylinder::evaluate(&input)?).map_err(invalid)
}

/// Browser cylindrical-holder forward experiment through the shared production 3D shell solver.
///
/// # Errors
/// Same refusals as [`cylinder_experiment`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_cylinder_experiment(input: &str) -> Result<String, wasm_bindgen::JsError> {
    cylinder_experiment(input).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify a source-qualified recovery spectrum using the same timed histories as native code.
/// Observation consent and admission of fitted estimates remain independent policies.
///
/// # Errors
/// Oversized/invalid input, unidentifiable histories, inadmissible evidence, or failed residual
/// budgets. An identified spectrum does not supply missing mass, bending, friction or transport.
pub fn calibrate_relaxation(input: &str, allow_estimates: bool) -> Result<String, Refusal> {
    budget(&[input])?;
    use ftx_pattern::material_relaxation::calibration::{self, comparison};
    let document: Value = serde_json::from_str(input).map_err(invalid)?;
    let comparison = if document["schema"] == comparison::SCHEMA {
        let input = serde_json::from_str(input).map_err(invalid)?;
        Some(comparison::compare(&input)?)
    } else {
        None
    };
    let report = if let Some(comparison) = &comparison {
        let Some(report) = comparison.selected_calibration() else {
            return serde_json::to_string(&json!({"comparison":comparison,"calibration":null,
                "selection":null,"selection_json":null,"material":null,
                "fit_claim":false,"empirical_validation_claim":false}))
            .map_err(invalid);
        };
        report.clone()
    } else {
        let input = serde_json::from_str(input).map_err(invalid)?;
        calibration::calibrate(&input)?
    };
    let snapshot = textile_import::catalog()?.resolve(&Selection {
        id: report.material.id.clone(),
        record: Some(report.material.clone()),
        allow_estimates,
        ..Selection::default()
    })?;
    let selection = snapshot.frozen_selection();
    let selection_json = serde_json::to_string(&selection).map_err(invalid)?;
    let time_integration = report.time_integration_note();
    let mut output = json!({"calibration":report,"selection":selection,"selection_json":selection_json,
        "material":detail(&snapshot)?,"fit_claim":false,"empirical_validation_claim":false,
        "time_integration":time_integration});
    if let Some(comparison) = comparison {
        output["comparison"] = json!(comparison);
    }
    serde_json::to_string(&output).map_err(invalid)
}

/// Browser recovery identification through the same material authority and timed-history fitter.
///
/// # Errors
/// Same refusals as [`calibrate_relaxation`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_relaxation(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_relaxation(input, allow_estimates)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Identify permanent stretch and hardening from complete source-qualified cyclic histories.
/// Nonaccepted fits retain their diagnostics but cannot supply an assignable material selection.
///
/// # Errors
/// Oversized or invalid input, unsupported initial state, incompatible specimen conditions or
/// inadmissible source evidence. Missing unrelated properties remain explicit capability gaps.
pub fn calibrate_membrane_plasticity(
    input: &str,
    allow_estimates: bool,
) -> Result<String, Refusal> {
    budget(&[input])?;
    let input = serde_json::from_str(input).map_err(invalid)?;
    let report = ftx_pattern::material_membrane_plasticity::calibration::calibrate(&input)?;
    let Some(material) = &report.material else {
        return serde_json::to_string(&json!({"calibration":report,"selection":null,
            "selection_json":null,"material":null,"simulation_ready":false,
            "fit_claim":false,"empirical_validation_claim":false}))
        .map_err(invalid);
    };
    let snapshot = textile_import::catalog()?.resolve(&Selection {
        id: material.id.clone(),
        record: Some(material.clone()),
        allow_estimates,
        ..Selection::default()
    })?;
    let selection = snapshot.frozen_selection();
    let selection_json = serde_json::to_string(&selection).map_err(invalid)?;
    serde_json::to_string(&json!({"calibration":report,"selection":selection,
        "selection_json":selection_json,"material":detail(&snapshot)?,
        "fit_claim":false,"empirical_validation_claim":false}))
    .map_err(invalid)
}

/// Browser permanent-stretch identification through the shared production material law.
///
/// # Errors
/// Same refusals as [`calibrate_membrane_plasticity`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_calibrate_membrane_plasticity(
    input: &str,
    allow_estimates: bool,
) -> Result<String, wasm_bindgen::JsError> {
    calibrate_membrane_plasticity(input, allow_estimates)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Screen source-locked alternatives under explicit constraints, evidence policy and objectives.
///
/// # Errors
/// Input over 64 MiB or an invalid request. Per-candidate missing data remains visible in the report.
pub fn screen(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let request: ftx_pattern::material_screen::Request =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&request.evaluate(&textile_import::catalog()?)?).map_err(invalid)
}

/// Browser constraint screening over the same canonical material authority as native code.
///
/// # Errors
/// Same refusals as [`screen`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_screen(request: &str) -> Result<String, wasm_bindgen::JsError> {
    screen(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Compare unchanged-pattern material substitutions using the actual manufacturing consumers.
///
/// # Errors
/// Combined input over 64 MiB, invalid source/request or aggregate work budget exceeded.
pub fn study(pattern: &str, request: &str) -> Result<String, Refusal> {
    budget(&[pattern, request])?;
    let pattern = Pattern::from_json(pattern).map_err(invalid)?;
    let request: ftx_export::material_study::Request =
        serde_json::from_str(request).map_err(invalid)?;
    serde_json::to_string(&request.evaluate(&pattern)?).map_err(invalid)
}

/// Browser material study; no network, file write or hardware execution.
///
/// # Errors
/// Same refusals as [`study`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_study(pattern: &str, request: &str) -> Result<String, wasm_bindgen::JsError> {
    study(pattern, request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Freeze exact default/per-piece edits and report the existing drape resolver's capability refusals.
/// No body geometry, measured fit or successful solver run is implied by a resolved material set.
///
/// # Errors
/// Combined input over 64 MiB, invalid pattern/edits or any source-selection refusal.
pub fn bind(pattern: &str, changes: &str) -> Result<String, Refusal> {
    budget(&[pattern, changes])?;
    let p = Pattern::from_json(pattern).map_err(invalid)?;
    let c: Changes = serde_json::from_str(changes).map_err(invalid)?;
    binding_readiness(c.apply(&p)?)
}

/// Bind a substitution using only the exact pairs applicable to its final pieces.
/// Replay the returned `changes_json` with [`bind`] without the source pool.
///
/// # Errors
/// Same refusals as [`bind`], invalid pool, competing interface table or oversized input.
pub fn bind_with_interface_pool(
    pattern: &str,
    changes: &str,
    pool: &str,
) -> Result<String, Refusal> {
    budget(&[pattern, changes, pool])?;
    let pattern = Pattern::from_json(pattern).map_err(invalid)?;
    let mut changes: Changes = serde_json::from_str(changes).map_err(invalid)?;
    let pairs: Vec<Value> = serde_json::from_str(pool).map_err(invalid)?;
    let mut result = changes.apply_with_interface_pool(&pattern, &InterfacePool::new(&pairs)?)?;
    result["changes_json"] = Value::String(serde_json::to_string(&changes).map_err(invalid)?);
    binding_readiness(result)
}

fn binding_readiness(mut result: Value) -> Result<String, Refusal> {
    let bound = Pattern::new(result["pattern"].clone());
    let mut opts = DrapeOptions {
        self_contact: None,
        ..DrapeOptions::default()
    };
    result["drape_materials_without_self_contact"] =
        readiness(material::resolve(&bound, &opts).map(|m| m.report));
    opts.self_contact = Some(opts.contact);
    result["drape_materials_with_self_contact"] =
        readiness(material::resolve(&bound, &opts).map(|m| m.report));
    serde_json::to_string(&result).map_err(invalid)
}

/// List the source pattern's exact casing instances before choosing a finished band.
///
/// # Errors
/// Oversized or invalid pattern, ambiguous declarations or inactive casing targets.
pub fn elastic_targets(pattern: &str) -> Result<String, Refusal> {
    budget(&[pattern])?;
    let pattern = Pattern::from_json(pattern).map_err(invalid)?;
    let targets = ftx_pattern::material_binding::elastic_casing_targets(&pattern)?;
    let source = serde_json::to_vec(pattern.raw()).map_err(invalid)?;
    serde_json::to_string(&json!({
        "schema":"ftx-material-elastic-targets/1",
        "source_pattern_sha256":ftx_core::receipt::sha256_hex(&source),
        "targets":targets.iter().map(|id| json!({"instance":id})).collect::<Vec<_>>(),
    }))
    .map_err(invalid)
}

/// Stage and freeze a finished band on declared physical casings through the shared binder.
/// The original pattern and other pending material, friction and band selections remain the inputs.
///
/// # Errors
/// Oversized inputs, invalid target list, unsupported band evidence or ordinary binding refusal.
pub fn stage_elastic(
    pattern: &str,
    changes: &str,
    selection: &str,
    targets: &str,
) -> Result<String, Refusal> {
    budget(&[pattern, changes, selection, targets])?;
    let pattern = Pattern::from_json(pattern).map_err(invalid)?;
    let changes: Changes = serde_json::from_str(changes).map_err(invalid)?;
    let selection: Selection = serde_json::from_str(selection).map_err(invalid)?;
    let targets: Vec<String> = serde_json::from_str(targets).map_err(invalid)?;
    let staged = changes.with_elastic_casings(&pattern, &selection, &targets)?;
    let binding: Value =
        serde_json::from_str(&binding_readiness(staged.apply(&pattern)?)?).map_err(invalid)?;
    serde_json::to_string(&json!({
        "schema":"ftx-staged-material-elastic/1",
        "changes_json":serde_json::to_string(&staged).map_err(invalid)?,
        "elastic_casings_json":serde_json::to_string(&staged.elastic_casings).map_err(invalid)?,
        "binding":binding,
        "geometry_changed":false,
    }))
    .map_err(invalid)
}

/// Browser discovery of authored casing targets through [`elastic_targets`].
///
/// # Errors
/// Same refusals as [`elastic_targets`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_elastic_targets(pattern: &str) -> Result<String, wasm_bindgen::JsError> {
    elastic_targets(pattern).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Browser staging through [`stage_elastic`], preserving frozen numeric source representation.
///
/// # Errors
/// Same refusals as [`stage_elastic`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_stage_elastic(
    pattern: &str,
    changes: &str,
    selection: &str,
    targets: &str,
) -> Result<String, wasm_bindgen::JsError> {
    stage_elastic(pattern, changes, selection, targets)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Stage one measured contact pair without reconstructing source-bound numbers in JavaScript.
/// The canonical binding authority preserves other effective pairs and checks final assignments.
///
/// # Errors
/// Oversized/invalid inputs, stale or unassigned materials, invalid existing pairs, or an existing
/// pair without explicit replacement consent. This does not grant consent to consume estimates.
pub fn stage_interface(
    pattern: &str,
    changes: &str,
    interface: &str,
    replace_existing: bool,
) -> Result<String, Refusal> {
    budget(&[pattern, changes, interface])?;
    let pattern = Pattern::from_json(pattern).map_err(invalid)?;
    let changes: Changes = serde_json::from_str(changes).map_err(invalid)?;
    let interface: Value = serde_json::from_str(interface).map_err(invalid)?;
    let staged = changes.with_interface(&pattern, &interface, replace_existing)?;
    serde_json::to_string(&json!({"schema":"ftx-staged-material-interface/1",
        "interfaces":staged.interfaces,
        "interfaces_json":serde_json::to_string(&staged.interfaces).map_err(invalid)?,
        "changes_json":serde_json::to_string(&staged).map_err(invalid)?,
        "geometry_changed":false,"physical_validation_claim":false}))
    .map_err(invalid)
}

/// Browser staging of one source-bound contact pair over the current pending material edits.
///
/// # Errors
/// Same refusals as [`stage_interface`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_stage_interface(
    pattern: &str,
    changes: &str,
    interface: &str,
    replace_existing: bool,
) -> Result<String, wasm_bindgen::JsError> {
    stage_interface(pattern, changes, interface, replace_existing)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Browser catalog discovery; all observations stay local.
///
/// # Errors
/// Same refusals as [`catalog`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_catalog(query: &str) -> Result<String, wasm_bindgen::JsError> {
    catalog(query).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Browser inspection of a frozen or catalog selection.
///
/// # Errors
/// Same refusals as [`inspect`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_inspect(selection: &str) -> Result<String, wasm_bindgen::JsError> {
    inspect(selection).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Browser source-piece material binding, sharing canonical selection and drape resolution.
///
/// # Errors
/// Same refusals as [`bind`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_bind(pattern: &str, changes: &str) -> Result<String, wasm_bindgen::JsError> {
    bind(pattern, changes).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Browser binding for [`bind_with_interface_pool`].
///
/// # Errors
/// Same refusals as [`bind_with_interface_pool`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_bind_with_interface_pool(
    pattern: &str,
    changes: &str,
    pool: &str,
) -> Result<String, wasm_bindgen::JsError> {
    bind_with_interface_pool(pattern, changes, pool)
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Evaluate `ftx-fractional-zener-lowering/1` JSON: certify a nonnegative Prony series over the
/// declared frequency band via Lawson–Hanson NNLS and optionally replay strain steps with exact
/// exponential recursion. Identical to `ftx materials lower-visco`.
///
/// # Errors
/// Oversized input/steps, invalid JSON/schema, invalid parameters, or unmet NNLS error gate.
pub fn lower_visco(input: &str) -> Result<String, Refusal> {
    ftx_pattern::material_relaxation::exact_exp::evaluate_lowering_json(input)
}

/// Browser binding for [`lower_visco`].
///
/// # Errors
/// Same refusals as [`lower_visco`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_lower_visco(input: &str) -> Result<String, wasm_bindgen::JsError> {
    lower_visco(input).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

fn bench_trio() -> Result<String, Refusal> {
    use ftx_core::receipt::sha256_hex;
    use ftx_pattern::material_bench_kit::{
        BENCH_TRIO_BINDER_SCHEMA, PLAN_25_TRIO_PRESET, generate_bench_kit, plan_25_trio_specs,
    };

    fn pretty(value: &impl serde::Serialize) -> Result<Vec<u8>, Refusal> {
        let mut bytes = serde_json::to_vec_pretty(value).map_err(invalid)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    let reports = ftx_drape::strip::doe::check_plan_25_trio_designs()?;
    let mut files = Vec::new();
    let mut archetypes = Vec::new();
    for (spec, (key, certificate)) in plan_25_trio_specs().into_iter().zip(reports) {
        debug_assert_eq!(spec.archetype, key);
        let worksheet = generate_bench_kit(&spec.request)?;
        let worksheet_bytes = pretty(&worksheet)?;
        let observations_bytes = pretty(&worksheet.observation_template)?;
        let certificate_bytes = pretty(&certificate)?;
        let svg_bytes = worksheet.gauge_checklist_svg.into_bytes();
        let prefix = &spec.archetype;
        archetypes.push(json!({
            "archetype": spec.archetype,
            "label": spec.label,
            "material_id": spec.request.material_id,
            "form": spec.request.form,
            "recommended_strain_stations": spec.recommended_strain_stations,
            "fisher_rank": certificate.rank,
            "fisher_parameter_count": certificate.parameter_count,
            "fisher_identifiable": certificate.identifiable,
            "fisher_relative_log_det_f": certificate.relative_log_det_f,
            "fisher_relative_condition_number": certificate.relative_condition_number,
            "files": {
                "worksheet_json": format!("{prefix}/worksheet.json"),
                "worksheet_sha256": sha256_hex(&worksheet_bytes),
                "gauge_checklist_svg": format!("{prefix}/gauge_checklist.svg"),
                "gauge_checklist_svg_sha256": sha256_hex(&svg_bytes),
                "observations_template_json": format!("{prefix}/observations_template.json"),
                "observations_template_sha256": sha256_hex(&observations_bytes),
                "fisher_design_certificate_json": format!("{prefix}/fisher_design_certificate.json"),
                "fisher_design_certificate_sha256": sha256_hex(&certificate_bytes)
            }
        }));
        files.extend([
            (format!("{prefix}/worksheet.json"), worksheet_bytes),
            (format!("{prefix}/gauge_checklist.svg"), svg_bytes),
            (
                format!("{prefix}/observations_template.json"),
                observations_bytes,
            ),
            (
                format!("{prefix}/fisher_design_certificate.json"),
                certificate_bytes,
            ),
        ]);
    }
    let mut manifest = json!({
        "schema": BENCH_TRIO_BINDER_SCHEMA,
        "preset": PLAN_25_TRIO_PRESET,
        "all_full_rank_7_of_7": true,
        "archetype_count": archetypes.len(),
        "archetypes": archetypes,
        "intake_checklist": [
            "Condition all swatches at recorded temperature (°C) and relative humidity (%) for > 0 h (recommended >= 24 h) before testing.",
            "Print each archetype's gauge_checklist.svg at 100% scale and verify the 100 mm bar with a physical ruler before cutting strips.",
            "Tare the gram scale before each areal-mass repeat (record in g/m2 or kg/m2; mg/cm2 is refused fail-closed).",
            "Measure unloaded stack-caliper thickness with zero applied pressure (presser-foot thicknesses are refused fail-closed).",
            "Record >= 3 FIT repeats plus >= 1 independent held-out CHECK coupon per scalar channel and 0°/90°/45° tensile strips.",
            "Never enter real-person names, emails, or PII in supplier_id, lot_id, or notes.",
            "Complete each observations_template.json with your own coupon readings. Ingest the resulting observations in the workbench to obtain a frozen measured selection."
        ],
        "planning_prior_only": true,
        "real_specimen_qualified": false,
        "fit_claim": false,
        "empirical_validation_claim": false,
        "hardware_execution_authorized": false
    });
    files.push(("binder_manifest.json".into(), pretty(&manifest)?));
    // Use the same archive writer as ordinary browser rounds. A fixed stamp makes repeated
    // downloads byte-identical; the certificates describe planning excitation, not specimens.
    let archive = crate::zip::zip(&files, "1980-01-01T00:00");
    let downloads: Vec<_> = files
        .into_iter()
        .map(|(name, bytes)| {
            let digest = sha256_hex(&bytes);
            let text = String::from_utf8(bytes).map_err(invalid)?;
            Ok(json!({"name": name, "text": text, "sha256": digest}))
        })
        .collect::<Result<_, Refusal>>()?;
    manifest["download"] = json!({
        "files": downloads,
        "archive_base64": crate::knit::encode_base64(&archive),
        "archive_sha256": sha256_hex(&archive)
    });
    serde_json::to_string(&manifest).map_err(invalid)
}

/// Generate a deterministic acquisition worksheet and printable SVG ruler/Peirce checklist.
/// `{"preset":"plan-25-trio"}` includes all three worksheets, pre-checked Fisher certificates,
/// blank observation templates and a complete ZIP. Everything runs locally.
///
/// # Errors
/// Oversized/invalid JSON, non-sheet form, insufficient repeats, invalid date, or PII.
pub fn bench_kit(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let val: serde_json::Value = serde_json::from_str(request).map_err(invalid)?;
    if val.get("preset").and_then(serde_json::Value::as_str)
        == Some(ftx_pattern::material_bench_kit::PLAN_25_TRIO_PRESET)
    {
        return bench_trio();
    }
    let req: ftx_pattern::material_bench_kit::BenchKitRequest = if let Some(preset) =
        val.get("preset").and_then(serde_json::Value::as_str)
    {
        ftx_pattern::material_bench_kit::plan_25_trio_spec_by_key(preset)
                .ok_or_else(|| {
                    invalid(format!(
                        "unknown bench-kit preset '{preset}'; expected 'plan-25-trio', 'woven_linen', 'bovine_leather', or 'performance_knit'"
                    ))
                })?
                .request
    } else {
        serde_json::from_value(val).map_err(invalid)?
    };
    let worksheet = ftx_pattern::material_bench_kit::generate_bench_kit(&req)?;
    serde_json::to_string(&worksheet).map_err(invalid)
}

/// Browser entry point for `ftx-bench-kit/1` worksheet and SVG checklist generation.
///
/// # Errors
/// Same refusals as [`bench_kit`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_bench_kit(request: &str) -> Result<String, wasm_bindgen::JsError> {
    bench_kit(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Evaluate Fisher information (`F = J^T Sigma^{-1} J`), Cramér–Rao lower bounds, unidentifiable
/// combinations, and D-optimal next-cut recommendations over gripped-strip FE locally.
///
/// # Errors
/// Oversized/invalid JSON, unsupported schema, unstable nominal prior, or invalid fixture.
pub fn bench_check_design(request: &str) -> Result<String, Refusal> {
    budget(&[request])?;
    let report = ftx_drape::strip::doe::analyze_design_json(request)?;
    serde_json::to_string(&report).map_err(invalid)
}

/// Browser entry point for the Fisher-information D-optimal excitation advisor.
///
/// # Errors
/// Same refusals as [`bench_check_design`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_bench_check_design(request: &str) -> Result<String, wasm_bindgen::JsError> {
    bench_check_design(request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Validate and ingest `ftx-bench-observations/1` into a source-bearing frozen selection and
/// structured uncertainty/CHECK report, enforcing all unit, conditioning, evidence and PII rules.
///
/// # Errors
/// Oversized/invalid JSON or any fail-closed bench-ingest refusal.
pub fn bench_ingest(observations: &str) -> Result<String, Refusal> {
    budget(&[observations])?;
    let obs: ftx_pattern::material_bench_kit::BenchObservations =
        serde_json::from_str(observations).map_err(invalid)?;
    let report = ftx_pattern::material_bench_kit::ingest_bench_observations(&obs)?;
    let snapshot = textile_import::catalog()?.resolve(&report.selection)?;
    let material_detail = detail(&snapshot)?;
    let selection_json = serde_json::to_string_pretty(&report.selection).map_err(invalid)?;
    serde_json::to_string(&json!({
        "report": report,
        "selection": report.selection,
        "selection_json": selection_json,
        "material": material_detail,
        "fit_claim": false,
        "empirical_validation_claim": false
    }))
    .map_err(invalid)
}

/// Browser entry point for fail-closed `ftx-bench-observations/1` ingestion.
///
/// # Errors
/// Same refusals as [`bench_ingest`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn material_bench_ingest(observations: &str) -> Result<String, wasm_bindgen::JsError> {
    bench_ingest(observations).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}
