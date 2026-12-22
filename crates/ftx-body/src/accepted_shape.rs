//! Recover the shared Anny shape of an accepted multi-frame fit without fitting it again.
//! This checks the saved receipt's internal consistency, not its authenticity or real-world fit.

use std::collections::BTreeSet;

use ftx_core::{Refusal, RefusalCode};
use serde_json::{Map, Value, json};

use crate::{
    AnnyModel, BodyFrames, BodyParams, Phenotype, Pose, TAPE_FIELDS, Wearer,
    age_parameter_for_years, partial_tape_readings, pose_deltas, tape_targets,
};

/// Prepare an imported shape and its ordinary native/browser diagnostics, without refitting.
/// The caller hashes and array-verifies the same model bytes and validates/fuses measurements.
/// Saved residuals establish internal consistency, not authenticity or real-wearer accuracy.
///
/// # Errors
/// Excessive, rejected or inconsistent reports; wrong model, demographics or invalid dimensions.
pub fn prepare(
    model: &AnnyModel,
    model_sha256: &str,
    report_bytes: &[u8],
    measurements: Option<&Value>,
) -> Result<(AcceptedShape, Map<String, Value>), Refusal> {
    if report_bytes.len() > 16 * 1024 * 1024 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "body-fit report exceeds 16 MiB",
        ));
    }
    let report: Value =
        serde_json::from_slice(report_bytes).map_err(|e| bad(&format!("body-fit report: {e}")))?;
    if model.data().header.anny_version != "0.6.1" || model.data().header.model != "anny" {
        return Err(bad("body-fit reuse requires the pinned Anny 0.6.1 model"));
    }
    let shape = AcceptedShape::read(
        &report,
        model_sha256,
        &model.data().header.labels.local_changes,
    )?;
    if let Some(data) = measurements {
        let wearer = &data["wearer"];
        if let Some(months) = wearer.get("age_months").filter(|v| !v.is_null()) {
            let months = months
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| bad("wearer age must be finite"))?;
            if (months / 12.0 - shape.years).abs() > 1e-10 {
                return Err(bad(
                    "measurement wearer age differs from the accepted body-fit configuration",
                ));
            }
        }
        if let Some(sex) = wearer.get("sex").filter(|v| !v.is_null()) {
            let sex = sex
                .as_str()
                .ok_or_else(|| bad("wearer sex must be a string"))?;
            if Wearer::gender_of(Some(sex)) != shape.params.phenotype.gender {
                return Err(bad(
                    "measurement wearer sex differs from the accepted body-fit configuration",
                ));
            }
        }
    }
    let targets = measurements
        .map(tape_targets)
        .transpose()?
        .unwrap_or_default();
    let rest = model.rest(&shape.params)?;
    let anthropometry = model.anthropometry(&rest);
    if !anthropometry.height.is_finite()
        || anthropometry.height <= 0.0
        || !anthropometry.mass.is_finite()
    {
        return Err(bad("accepted body has invalid recomputed dimensions"));
    }
    let faces: Vec<_> = model
        .data()
        .faces
        .iter()
        .map(|f| f.map(|i| i as usize))
        .collect();
    // Independent of the requested display/drape pose. Missing anatomy is unavailable, never zero.
    let tape: Result<_, Refusal> = (|| {
        let posed = model.pose(&rest, &pose_deltas(model, &rest, &Pose::a_pose(35.0), 1.0)?)?;
        let frames = BodyFrames::new(model, &posed)?;
        Ok(partial_tape_readings(
            &faces,
            anthropometry.height,
            &posed,
            &frames,
        ))
    })();
    let mut readings = Map::new();
    readings.insert("stature".into(), json!(anthropometry.height * 1000.0));
    let tape_status = match tape {
        Ok(values) => {
            let unavailable: Vec<_> = TAPE_FIELDS
                .iter()
                .zip(values)
                .filter_map(|(name, value)| {
                    if let Some(value) = value {
                        readings.insert(name.to_string(), json!(value));
                        None
                    } else {
                        Some(*name)
                    }
                })
                .collect();
            if unavailable.is_empty() {
                json!({"status":"AVAILABLE","pose":"a_pose_35","provenance":"MODEL_FIT"})
            } else {
                json!({"status":"PARTIAL","pose":"a_pose_35","provenance":"MODEL_FIT",
                    "unavailable_fields":unavailable})
            }
        }
        Err(e) => json!({"status":"UNAVAILABLE","reason":e.message}),
    };
    let comparisons: Vec<Value> = targets
        .into_iter()
        .map(|t| {
            let predicted = readings.get(&t.name).and_then(Value::as_f64);
            json!({"name":t.name,"target_mm":t.value_mm,"body_mm":predicted,
            "residual_mm":predicted.map(|v|v-t.value_mm),"sigma_mm":t.sigma_mm,"used_to_refit":false})
        })
        .collect();
    let p = shape.params.phenotype;
    let local: Map<String, Value> = model
        .data()
        .header
        .labels
        .local_changes
        .iter()
        .zip(&shape.params.local_changes)
        .filter(|(_, v)| **v != 0.0)
        .map(|(n, v)| (n.clone(), json!(v)))
        .collect();
    let description = json!({"model":"anny 0.6.1","model_sha256":model_sha256,
        "age_years":shape.years,"gender":p.gender,"provenance":"MODEL_FIT",
        "phenotype":{"gender":p.gender,"age":p.age,"height":p.height,"weight":p.weight,"muscle":p.muscle,"proportions":p.proportions},
        "local_changes":local,"readings_mm":readings,"mass_kg":anthropometry.mass,"tape_evaluation":tape_status,
        "measurement_comparison":comparisons,"model_fit":[],
        "shape_source":{"kind":"accepted_multi_frame_fit","report_sha256":ftx_core::receipt::sha256_hex(report_bytes),
            "input_sha256":shape.input_sha256,"refitted":false,"image_poses_reused":false},
        "source_fit":report,
        "no_claim":"Saved shape reused without refitting; source residuals and assumptions remain in source_fit. Recomputed dimensions are MODEL_FIT, not new evidence. No covariance or real-wearer fit is certified."});
    Ok((shape, description.as_object().unwrap().clone()))
}

/// Fixed shared shape, in the converted model's parameter order. Image-frame poses are not reused.
#[derive(Clone, Debug)]
pub struct AcceptedShape {
    /// Full phenotype and local changes, including fixed/unselected assumptions.
    pub params: BodyParams,
    /// Fixed age from the fitting configuration, not inferred from shape.
    pub years: f64,
    /// Digest of the original image-fitting request, retained as provenance.
    pub input_sha256: String,
}

fn bad(message: &str) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
        .repair("use an intact ACCEPTED report from ftx measure fit-body and its exact model file")
}

fn finite(v: &Value) -> Result<f64, Refusal> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| bad("body-fit shape receipt needs finite numbers"))
}

fn array(v: &Value) -> Result<&Vec<Value>, Refusal> {
    v.as_array()
        .ok_or_else(|| bad("body-fit shape receipt has a missing or malformed array"))
}

/// Shape coefficients and bounds lie in [-1, 1]. JSON writers may spell their
/// integral values as either integers or floats. Preserve exact structure and values.
fn same_shape_data(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|other| same_shape_data(v, other)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_shape_data(x, y))
        }
        (Value::Number(a), Value::Number(b)) => {
            a == b
                || a.as_f64()
                    .is_some_and(|x| (-1.0..=1.0).contains(&x) && Some(x) == b.as_f64())
        }
        _ => a == b,
    }
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn set(params: &mut BodyParams, labels: &[String], name: &str, value: f64) -> Result<(), Refusal> {
    let target = match name {
        "height" => Some(&mut params.phenotype.height),
        "weight" => Some(&mut params.phenotype.weight),
        "muscle" => Some(&mut params.phenotype.muscle),
        "proportions" => Some(&mut params.phenotype.proportions),
        _ => None,
    };
    if let Some(target) = target {
        if !(0.0..=1.0).contains(&value) {
            return Err(bad("body-fit phenotype would require clamping"));
        }
        *target = value;
    } else {
        let i = labels
            .iter()
            .position(|label| label == name)
            .ok_or_else(|| bad("body-fit shape names a local change absent from this model"))?;
        if !(-1.0..=1.0).contains(&value) {
            return Err(bad("body-fit local change is outside its authored range"));
        }
        params.local_changes[i] = value;
    }
    Ok(())
}

impl AcceptedShape {
    /// Read `ftx-body-fit/1` from `ftx measure fit-body`. The caller supplies the SHA-256 and labels
    /// from the SAME verified model bytes it will evaluate. No file access, solver, or evidence
    /// fusion occurs here. A CLI envelope is not a report and is deliberately rejected.
    ///
    /// Reconstruct all parameters from the fixed configuration and accepted shape vector, then
    /// compare against the saved expanded parameters. Never trust an unlabelled vector alone.
    /// All starts/checks must have passed; rejected, incomplete, or contradictory receipts refuse.
    /// This does not rerun residuals or prove that a hand-edited report came from the fitter.
    pub fn read(report: &Value, model_sha256: &str, labels: &[String]) -> Result<Self, Refusal> {
        let config = &report["anny_configuration"];
        let solution = &report["solution"];
        if report["schema"] != "ftx-body-fit/1"
            || report["status"] != "ACCEPTED"
            || !solution.is_object()
            || !digest(model_sha256)
            || config["model_sha256"].as_str() != Some(model_sha256)
            || report["model"]["model_id"] != format!("anny/0.6.1/sha256:{model_sha256}")
        {
            return Err(bad(
                "body-fit is not an accepted Anny shape for this exact model",
            ));
        }
        let input_sha256 = report["input_sha256"]
            .as_str()
            .filter(|s| digest(s))
            .ok_or_else(|| bad("body-fit request digest is missing or malformed"))?;
        if labels.len() > 4096 || labels.iter().collect::<BTreeSet<_>>().len() != labels.len() {
            return Err(bad("model local-change labels must be unique and bounded"));
        }
        let years = finite(&config["age_years"])?;
        let gender = finite(&config["gender"])?;
        if !(0.0..=110.0).contains(&years) || !(0.0..=1.0).contains(&gender) {
            return Err(bad("body-fit age or gender is outside the modelled range"));
        }
        let mut params = BodyParams {
            phenotype: Phenotype {
                age: age_parameter_for_years(years),
                gender,
                ..Phenotype::default()
            },
            // The photo fit has no cup parameter, so its shapes keep the package's average.
            cupsize: 0.5,
            local_changes: vec![0.0; labels.len()],
        };
        let fixed = config["fixed_shape"]
            .as_object()
            .ok_or_else(|| bad("body-fit fixed-shape configuration is missing"))?;
        for (name, v) in fixed {
            set(&mut params, labels, name, finite(v)?)?;
        }
        let shape = array(&solution["shape"])?;
        let variables = array(&config["shape_parameters"])?;
        if !(1..=12).contains(&shape.len())
            || shape.len() != variables.len()
            || !same_shape_data(&report["model"]["shape"], &config["shape_parameters"])
        {
            return Err(bad("body-fit shape vector and named layout disagree"));
        }
        let mut seen = BTreeSet::new();
        for (v, p) in shape.iter().zip(variables) {
            let name = p["name"]
                .as_str()
                .ok_or_else(|| bad("unnamed shape parameter"))?;
            let (lo, hi, value) = (finite(&p["lower"])?, finite(&p["upper"])?, finite(v)?);
            let min = if ["height", "weight", "muscle", "proportions"].contains(&name) {
                0.0
            } else {
                -1.0
            };
            if !seen.insert(name)
                || fixed.contains_key(name)
                || lo < min
                || hi > 1.0
                || !(lo < value && value < hi)
            {
                return Err(bad(
                    "body-fit shape is duplicated, fixed twice, or outside its declared bounds",
                ));
            }
            set(&mut params, labels, name, value)?;
        }
        let p = params.phenotype;
        let expanded = json!({"provenance":"MODEL_FIT", "phenotype":{
            "gender":p.gender,"age":p.age,"muscle":p.muscle,"weight":p.weight,
            "height":p.height,"proportions":p.proportions},"local_changes":params.local_changes});
        if !same_shape_data(&solution["anny_parameters"], &expanded) {
            return Err(bad(
                "body-fit expanded parameters do not reproduce its named shared shape",
            ));
        }
        let attempts = array(&report["attempts"])?;
        if !(2..=4).contains(&attempts.len())
            || array(&report["input"]["starts"])?.len() != attempts.len()
            || !(2..=8).contains(&array(&report["input"]["frames"])?.len())
        {
            return Err(bad(
                "body-fit is missing its multi-frame/multistart evidence",
            ));
        }
        for attempt in attempts {
            if attempt["status"] != "CONVERGED" || !array(&attempt["flags"])?.is_empty() {
                return Err(bad("body-fit contains a failed initialization"));
            }
            let checks = array(&attempt["checks"])?;
            if checks.is_empty() {
                return Err(bad("body-fit is missing residual checks"));
            }
            for check in checks {
                let (residual, limit) = (finite(&check["residual"])?, finite(&check["limit"])?);
                let upper = match check.get("prediction_error_bound_px") {
                    None => residual,
                    Some(v) => {
                        let bound = finite(v)?;
                        if check["unit"] != "px" || bound < 0.0 {
                            return Err(bad(
                                "body-fit contains a failed or invalid residual check",
                            ));
                        }
                        if bound == 0.0 {
                            residual
                        } else {
                            (residual + bound).next_up()
                        }
                    }
                };
                if check["passed"] != true
                    || residual < 0.0
                    || limit <= 0.0
                    || !upper.is_finite()
                    || upper > limit
                    || !matches!(check["unit"].as_str(), Some("px" | "m"))
                    || (check["unit"] == "px" && limit != 3.0)
                {
                    return Err(bad("body-fit contains a failed or invalid residual check"));
                }
            }
        }
        let spread = array(&report["shape_spread_fraction"])?;
        let limit = finite(&report["options"]["max_shape_spread_fraction"])?;
        if !(0.0..=0.01).contains(&limit) || limit == 0.0 || spread.len() != shape.len() {
            return Err(bad(
                "body-fit shared-shape agreement policy is missing or weakened",
            ));
        }
        for v in spread {
            if !(0.0..=limit).contains(&finite(v)?) {
                return Err(bad("body-fit shared shapes do not agree across starts"));
            }
        }
        Ok(Self {
            params,
            years,
            input_sha256: input_sha256.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt() -> Value {
        let hash = "a".repeat(64);
        let parameters = json!([{"name":"height","lower":0.0,"upper":1.0},
            {"name":"belly","lower":-1.0,"upper":1.0}]);
        let attempt = json!({"status":"CONVERGED","flags":[],
            "checks":[{"unit":"px","residual":0.4,"limit":3.0,"passed":true}]});
        json!({"schema":"ftx-body-fit/1","status":"ACCEPTED","input_sha256":"b".repeat(64),
            "input":{"starts":[{},{}],"frames":[{},{}]},"attempts":[attempt,attempt],
            "options":{"max_shape_spread_fraction":0.01},"shape_spread_fraction":[0.0,0.002],
            "model":{"model_id":format!("anny/0.6.1/sha256:{hash}"),"shape":parameters},
            "anny_configuration":{"model_sha256":hash,"age_years":2.5,"gender":1.0,
                "fixed_shape":{"muscle":0.25},"shape_parameters":parameters},
            "solution":{"shape":[0.6,-0.2],"anny_parameters":{"provenance":"MODEL_FIT",
                "phenotype":{"gender":1.0,"age":age_parameter_for_years(2.5),"height":0.6,
                    "weight":0.5,"muscle":0.25,"proportions":0.5},"local_changes":[-0.2,0.0]}}})
    }
    fn read(v: &Value) -> Result<AcceptedShape, Refusal> {
        AcceptedShape::read(v, &"a".repeat(64), &["belly".into(), "head".into()])
    }
    #[test]
    fn shared_shape_is_reconstructed_without_rounding_or_refitting() {
        let v = receipt();
        let accepted = read(&v).unwrap();
        assert_eq!(accepted.params.phenotype.height, 0.6);
        assert_eq!(accepted.params.phenotype.muscle, 0.25);
        assert_eq!(accepted.params.local_changes, [-0.2, 0.0]);
        assert_eq!(accepted.years, 2.5);
        assert_eq!(accepted.input_sha256, "b".repeat(64));
        assert_eq!(v, receipt());
    }
    #[test]
    fn saved_shape_accepts_integral_json_spellings_without_rounding() {
        let mut v = receipt();
        v["model"]["shape"][1]["lower"] = json!(-1);
        let expanded = &mut v["solution"]["anny_parameters"];
        expanded["phenotype"]["gender"] = json!(1);
        expanded["local_changes"][1] = json!(0);
        assert_eq!(read(&v).unwrap().params.local_changes, [-0.2, 0.0]);
        v["solution"]["anny_parameters"]["phenotype"]["gender"] = json!(1.0_f64.next_down());
        assert!(read(&v).is_err());
    }
    #[test]
    fn rejected_missing_or_contradictory_evidence_never_yields_a_shape() {
        for (pointer, value) in [
            ("/status", json!("AMBIGUOUS")),
            ("/solution", Value::Null),
            ("/input_sha256", json!("bad")),
            ("/attempts", json!([])),
            ("/attempts/1/status", json!("BUDGET_STOP")),
            ("/attempts/0/checks/0/passed", json!(false)),
            ("/attempts/0/checks/0/residual", json!(3.1)),
            ("/attempts/0/checks/0/limit", json!(300.0)),
            ("/shape_spread_fraction/0", json!(0.02)),
            ("/options/max_shape_spread_fraction", json!(1.0)),
            ("/solution/shape/0", json!(1.0)),
            ("/solution/anny_parameters/local_changes/0", json!(0.2)),
            (
                "/solution/anny_parameters/provenance",
                json!("MEASURED_TAPE"),
            ),
            ("/anny_configuration/age_years", json!(5.0)),
            ("/anny_configuration/fixed_shape/age", json!(0.5)),
        ] {
            let mut v = receipt();
            if pointer.ends_with("/age") {
                v["anny_configuration"]["fixed_shape"]["age"] = value;
            } else {
                *v.pointer_mut(pointer).unwrap() = value;
            }
            assert!(read(&v).is_err(), "accepted {pointer}");
        }
    }
    #[test]
    fn wrong_model_label_order_and_duplicate_definitions_refuse() {
        let v = receipt();
        assert!(
            AcceptedShape::read(&v, &"c".repeat(64), &["belly".into(), "head".into()]).is_err()
        );
        assert!(
            AcceptedShape::read(&v, &"a".repeat(64), &["head".into(), "belly".into()]).is_err()
        );
        assert!(
            AcceptedShape::read(&v, &"a".repeat(64), &["belly".into(), "belly".into()]).is_err()
        );
        let mut v = v;
        v["anny_configuration"]["fixed_shape"]["height"] = json!(0.6);
        assert!(read(&v).is_err());
        assert!(read(&json!({"result":receipt()})).is_err());
    }

    #[test]
    fn prediction_error_bound_is_enforced_against_pixel_gate() {
        let mut ok = receipt();
        ok["attempts"][0]["checks"][0]["residual"] = json!(2.9);
        ok["attempts"][0]["checks"][0]["prediction_error_bound_px"] = json!(1e-9);
        assert!(read(&ok).is_ok());

        let mut exceeds = receipt();
        exceeds["attempts"][0]["checks"][0]["residual"] = json!(3.0);
        exceeds["attempts"][0]["checks"][0]["prediction_error_bound_px"] = json!(1e-9);
        assert!(read(&exceeds).is_err());

        let mut negative = receipt();
        negative["attempts"][0]["checks"][0]["prediction_error_bound_px"] = json!(-1e-9);
        assert!(read(&negative).is_err());

        let mut wrong_unit = receipt();
        wrong_unit["attempts"][0]["checks"][0]["unit"] = json!("m");
        wrong_unit["attempts"][0]["checks"][0]["limit"] = json!(0.01);
        wrong_unit["attempts"][0]["checks"][0]["residual"] = json!(0.001);
        wrong_unit["attempts"][0]["checks"][0]["prediction_error_bound_px"] = json!(0.0);
        assert!(read(&wrong_unit).is_err());
    }
}
