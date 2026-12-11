//! Bounded file adapter for the fresh-state material scenario shared by both native binaries.
use std::sync::Arc;

use ftx_body::{AnnyData, AnnyModel};
use ftx_core::{Refusal, RefusalCode, receipt::sha256_hex};
use ftx_drape::drafting::PreparedPatternBody;
use ftx_drape::nedo::NedoWeights;
use ftx_drape::study::{
    Scenario, Session,
    fitted::{BodyRequest, FittedBody},
    matrix,
};
use ftx_drape::study_input::PreparedInput;
use ftx_export::material_study::{Request, design::fit::Context};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn load_scenario_nedo_weights(
    any_nedo: bool,
    path_opt: Option<&str>,
) -> Result<Option<Arc<NedoWeights>>, Refusal> {
    if !any_nedo {
        if path_opt.is_some() {
            return Err(invalid(
                "--nedo-weights requires a scenario with options.newton_strategy set to nedo",
            ));
        }
        return Ok(None);
    }
    let resolved = match path_opt {
        Some(p) if !p.trim().is_empty() => p.to_owned(),
        _ => match std::env::var("FTX_NEDO_WEIGHTS") {
            Ok(v) if !v.trim().is_empty() => v,
            _ => {
                return Err(invalid(
                    "scenario selected NewtonStrategy::Nedo; supply weights via --nedo-weights PATH or FTX_NEDO_WEIGHTS",
                )
                .repair("convert checkpoints/2026-12-05.pt with tools/nedo/convert_nedo.py and pass --nedo-weights PATH"));
            }
        },
    };
    Ok(Some(Arc::new(NedoWeights::from_file(&resolved)?)))
}

fn invalid(e: impl std::fmt::Display) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, e.to_string())
}
fn bytes(path: &str, remaining: &mut u64) -> Result<Vec<u8>, Refusal> {
    let bytes = super::calibration::read_bounded_bytes(
        path,
        *remaining,
        "scenario input",
        RefusalCode::BudgetExceeded,
        "scenario file budget exceeded",
    )?;
    *remaining -= bytes.len() as u64;
    Ok(bytes)
}
fn read<T: DeserializeOwned>(path: &str, remaining: &mut u64) -> Result<T, Refusal> {
    serde_json::from_slice(&bytes(path, remaining)?).map_err(invalid)
}

pub(super) fn read_body_request(input: &Value) -> Result<BodyRequest, Refusal> {
    // Source records govern fitting and passage; keep the untouched input for the replay report.
    // Fused-only callers deliberately supply their own targets and retain that contract.
    let mut current = input.clone();
    let measurements = if input["schema"] == "ftx-scenario-body/1" {
        current.get_mut("measurements")
    } else {
        Some(&mut current)
    };
    if let Some(measurements) = measurements
        && measurements.get("records").is_some()
    {
        *measurements = ftx_measure::fuse(measurements, true)?;
    }
    BodyRequest::read(&current)
}

fn prepare_fit_body(
    fitted: &FittedBody,
    model: &AnnyModel,
    digest: &str,
    measurements: &Value,
    fit_spec: &Value,
) -> Result<(PreparedPatternBody, Value), Refusal> {
    let passage: Vec<_> = ["hand_pass", "foot_pass"]
        .into_iter()
        .filter(|name| {
            fit_spec["points"]
                .as_array()
                .is_some_and(|points| points.iter().any(|point| point["body"] == *name))
        })
        .collect();
    let body = PreparedPatternBody::from_fitted(model, digest, fitted, measurements, &passage)?;
    let identity = body.flat_fit_identity();
    Ok((body, identity))
}

/// Existing selected-body/flat-fit manufacturing, without a numerical scenario session.
pub(super) fn manufacturing(
    pattern: &str,
    request: &str,
    body_input: &str,
    model: &str,
) -> Result<Value, Refusal> {
    let mut remaining = 64 * 1024 * 1024;
    let source = ftx_pattern::Pattern::new(read(pattern, &mut remaining)?);
    let request: Request = read(request, &mut remaining)?;
    let fit_spec = &request
        .design_fit
        .as_ref()
        .ok_or_else(|| {
            invalid("selected-body manufacturing requires an explicit design_fit contract")
        })?
        .fit_spec;
    if let Some(policy) = &request.comparison {
        policy.validate(&request, false)?;
    }
    let input: Value = read(body_input, &mut remaining)?;
    let body = read_body_request(&input)?;
    let bytes = bytes(model, &mut (512 * 1024 * 1024))?;
    let digest = sha256_hex(&bytes);
    let model = AnnyModel::from_data(AnnyData::from_bytes(&bytes, true)?)?;
    let fitted = FittedBody::prepare(&model, &digest, &body)?;
    let (reference, identity) =
        prepare_fit_body(&fitted, &model, &digest, &body.measurements, fit_spec)?;
    serde_json::to_value(request.evaluate_with_fit_body(
        &source,
        Some(&Context {
            body: &reference,
            identity: &identity,
        }),
    )?)
    .map_err(invalid)
}

pub(super) fn run(
    pattern: &str,
    request: &str,
    scenario: &str,
    measurements: &str,
    model: &str,
    nedo_weights_path: Option<&str>,
) -> Result<Value, Refusal> {
    let mut remaining = 64 * 1024 * 1024;
    let source: Value = read(pattern, &mut remaining)?;
    let request: Request = read(request, &mut remaining)?;
    let scenario_input: Value = read(scenario, &mut remaining)?;
    run_loaded(
        source,
        request,
        scenario_input,
        || read(measurements, &mut remaining),
        || bytes(model, &mut (512 * 1024 * 1024)),
        nedo_weights_path,
    )
}

/// Compose already bounded CLI inputs through the ordinary fixed-body scenario authority.
/// Every alternative still starts from a fresh solver and retains its own consumer refusals.
pub(super) fn run_inputs(
    source: Value,
    request: Request,
    scenario_input: Value,
    body_input: Value,
    model_bytes: Vec<u8>,
    nedo_weights_path: Option<&str>,
) -> Result<Value, Refusal> {
    run_loaded(
        source,
        request,
        scenario_input,
        || Ok(body_input),
        || Ok(model_bytes),
        nedo_weights_path,
    )
}

fn run_loaded(
    source: Value,
    request: Request,
    scenario_input: Value,
    load_body: impl FnOnce() -> Result<Value, Refusal>,
    load_model: impl FnOnce() -> Result<Vec<u8>, Refusal>,
    nedo_weights_path: Option<&str>,
) -> Result<Value, Refusal> {
    // File callers keep model loading after scenario, comparison and pattern admission. Preloaded
    // callers reuse that same ordering rather than maintaining a second fit/drape composition.
    if scenario_input["schema"] == "ftx-drape-scenario-matrix/1" {
        let matrix: matrix::Request = serde_json::from_value(scenario_input).map_err(invalid)?;
        matrix.validate()?;
        let any_nedo = matrix.cases.iter().any(|case| {
            matches!(
                case.scenario.options.newton_strategy,
                ftx_drape::NewtonStrategy::Nedo { .. }
            )
        });
        let nedo_weights = load_scenario_nedo_weights(any_nedo, nedo_weights_path)?;
        let policies = matrix
            .cases
            .iter()
            .map(|case| {
                let policy: Option<ftx_export::material_study::comparison::Policy> = case
                    .comparison
                    .as_ref()
                    .map(|value| serde_json::from_value(value.clone()).map_err(invalid))
                    .transpose()?;
                if let Some(effective) = policy.as_ref().or(request.comparison.as_ref()) {
                    effective.validate(&request, true)?;
                }
                Ok(policy)
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        let prepared = matrix.prepare(source)?;
        let body_input = load_body()?;
        let bytes = load_model()?;
        return run_matrix(
            request,
            matrix,
            policies,
            prepared,
            body_input,
            bytes,
            nedo_weights,
        );
    }
    if let Some(policy) = &request.comparison {
        policy.validate(&request, true)?;
    }
    let scenario: Scenario = serde_json::from_value(scenario_input).map_err(invalid)?;
    scenario.validate()?;
    let any_nedo = matches!(
        scenario.options.newton_strategy,
        ftx_drape::NewtonStrategy::Nedo { .. }
    );
    let nedo_weights = load_scenario_nedo_weights(any_nedo, nedo_weights_path)?;
    let prepared = PreparedInput::new(source, &scenario.options)?;
    let body_input = load_body()?;
    let bytes = load_model()?;
    let model_sha256 = sha256_hex(&bytes);
    let model = AnnyData::from_bytes(&bytes, false).and_then(AnnyModel::from_data);
    let body_request = read_body_request(&body_input);
    let fitted = body_request
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|request| {
            model
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|model| FittedBody::prepare(model, &model_sha256, request))
        });
    let fit_body = request.design_fit.as_ref().map(|fit| {
        fitted.as_ref().map_err(Clone::clone).and_then(|fitted| {
            model.as_ref().map_err(Clone::clone).and_then(|model| {
                prepare_fit_body(
                    fitted,
                    model,
                    &model_sha256,
                    &body_request.as_ref().map_err(Clone::clone)?.measurements,
                    &fit.fit_spec,
                )
            })
        })
    });
    let fit = fit_body
        .as_ref()
        .and_then(|body| body.as_ref().ok())
        .map(|(body, identity)| Context { body, identity });
    let body = fitted.as_ref().map(FittedBody::body).map_err(Clone::clone);
    let mut session = body
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|body| Session::new(&scenario, body));
    if let (Ok(session), Some(weights)) = (&mut session, &nedo_weights) {
        session.set_nedo_weights(Arc::clone(weights))?;
    }
    if let (Ok(session), Ok(fitted), Ok(model), Some(motion)) =
        (&mut session, &fitted, &model, &scenario.motion)
    {
        session.set_motion_path(fitted.motion_path(model, &model_sha256, motion))?;
    }
    let mut descriptor = match &session {
        Ok(session) => session.descriptor(),
        Err(refusal) => json!({"scenario":scenario,"body_setup_refusal":refusal}),
    };
    descriptor["model_sha256"] = json!(model_sha256);
    descriptor["measurements"] = body_request
        .as_ref()
        .map_or(Value::Null, |request| request.measurements.clone());
    descriptor["body_input"] = body_input;
    descriptor["body_fit"] = fitted
        .as_ref()
        .map_or(Value::Null, |body| body.report.clone());
    match &fit_body {
        Some(Ok((_, identity))) => descriptor["design_fit_body"] = identity.clone(),
        Some(Err(refusal)) => descriptor["design_fit_setup_refusal"] = json!(refusal),
        None => {}
    }
    prepared.annotate(&mut descriptor)?;
    let report = request.evaluate_with_fit(
        prepared.pattern(),
        &descriptor,
        fit.as_ref(),
        |key, pattern| {
            session
                .as_mut()
                .map_err(|e| e.clone())?
                .evaluate(pattern, |line| {
                    eprintln!("{key}: {line}");
                })
        },
    )?;
    serde_json::to_value(report).map_err(invalid)
}

fn run_matrix(
    request: Request,
    matrix: matrix::Request,
    policies: Vec<Option<ftx_export::material_study::comparison::Policy>>,
    prepared: PreparedInput,
    body_input: Value,
    bytes: Vec<u8>,
    nedo_weights: Option<Arc<NedoWeights>>,
) -> Result<Value, Refusal> {
    let model_sha256 = sha256_hex(&bytes);
    let model = AnnyData::from_bytes(&bytes, false).and_then(AnnyModel::from_data);
    let body_request = read_body_request(&body_input);
    let fitted = body_request
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|request| {
            model
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|model| FittedBody::prepare(model, &model_sha256, request))
        });
    // The reference-pose readings belong to the common selected shape, not a case's posed mesh.
    let fit_body = request.design_fit.as_ref().map(|fit| {
        fitted.as_ref().map_err(Clone::clone).and_then(|fitted| {
            model.as_ref().map_err(Clone::clone).and_then(|model| {
                prepare_fit_body(
                    fitted,
                    model,
                    &model_sha256,
                    &body_request.as_ref().map_err(Clone::clone)?.measurements,
                    &fit.fit_spec,
                )
            })
        })
    });
    let fit = fit_body
        .as_ref()
        .and_then(|body| body.as_ref().ok())
        .map(|(body, identity)| Context { body, identity });
    let body = fitted.as_ref().map(FittedBody::body).map_err(Clone::clone);
    let mut sessions = matrix
        .cases
        .iter()
        .map(|case| {
            body.as_ref()
                .map_err(Clone::clone)
                .and_then(|body| Session::new(&case.scenario, body))
        })
        .collect::<Vec<_>>();
    let mut cases = Vec::with_capacity(matrix.cases.len());
    for ((case, session), comparison) in matrix.cases.iter().zip(&mut sessions).zip(policies) {
        if let (Ok(session), Some(weights)) = (&mut *session, &nedo_weights)
            && matches!(
                case.scenario.options.newton_strategy,
                ftx_drape::NewtonStrategy::Nedo { .. }
            )
        {
            session.set_nedo_weights(Arc::clone(weights))?;
        }
        if let (Ok(session), Ok(fitted), Ok(model), Some(motion)) =
            (&mut *session, &fitted, &model, &case.scenario.motion)
        {
            session.set_motion_path(fitted.motion_path(model, &model_sha256, motion))?;
        }
        let mut descriptor = match session {
            Ok(session) => session.descriptor(),
            Err(refusal) => json!({"scenario":case.scenario,"body_setup_refusal":refusal}),
        };
        descriptor["model_sha256"] = json!(model_sha256);
        descriptor["measurements"] = body_request
            .as_ref()
            .map_or(Value::Null, |request| request.measurements.clone());
        descriptor["body_input"] = body_input.clone();
        descriptor["body_fit"] = fitted
            .as_ref()
            .map_or(Value::Null, |body| body.report.clone());
        match &fit_body {
            Some(Ok((_, identity))) => descriptor["design_fit_body"] = identity.clone(),
            Some(Err(refusal)) => descriptor["design_fit_setup_refusal"] = json!(refusal),
            None => {}
        }
        prepared.annotate(&mut descriptor)?;
        cases.push(ftx_export::material_study::matrix::Case {
            key: case.key.clone(),
            scenario: descriptor,
            comparison,
        });
    }
    let mut work = matrix::Budget::default();
    let report = request.evaluate_matrix_with_fit(
        prepared.pattern(),
        &cases,
        matrix.max_evaluations,
        fit.as_ref(),
        |index, key, pattern| {
            work.evaluate(
                sessions[index].as_mut().map_err(|e| e.clone())?,
                pattern,
                |line| eprintln!("{} / {key}: {line}", cases[index].key),
            )
        },
    )?;
    serde_json::to_value(report).map_err(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_refuses_directories_and_oversized_files_without_consuming_budget() {
        let dir = std::env::temp_dir().join(format!(
            "ftx-scenario-bytes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let mut remaining = 16;
        let dir_err = bytes(dir.to_str().unwrap(), &mut remaining).unwrap_err();
        assert_eq!(dir_err.code, RefusalCode::InvalidDocument);
        assert_eq!(remaining, 16);

        let oversized = dir.join("oversized.json");
        std::fs::write(&oversized, b"0123456789abcdef0").unwrap();
        let budget_err = bytes(oversized.to_str().unwrap(), &mut remaining).unwrap_err();
        assert_eq!(budget_err.code, RefusalCode::BudgetExceeded);
        assert_eq!(remaining, 16);

        let exact = dir.join("exact.json");
        std::fs::write(&exact, b"0123456789abcdef").unwrap();
        assert_eq!(
            bytes(exact.to_str().unwrap(), &mut remaining).unwrap(),
            b"0123456789abcdef"
        );
        assert_eq!(remaining, 0);
    }

    #[test]
    fn scenario_nedo_weights_loader_refuses_misuse_and_loads_valid_ftxnedo() {
        // Non-NeDO scenario refuses explicit --nedo-weights fail-closed.
        let err = load_scenario_nedo_weights(false, Some("/tmp/unused.ftxnedo")).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("--nedo-weights requires a scenario"));
        assert!(load_scenario_nedo_weights(false, None).unwrap().is_none());

        // Valid .ftxnedo loads cleanly when any_nedo == true.
        let n = ftx_drape::nedo::expected_param_count(8, 1);
        let params: Vec<f32> = (0..n).map(|i| ((i % 29) as f32 - 14.0) * 0.01).collect();
        let w = NedoWeights::from_raw_params(
            8,
            1,
            1e-4,
            1e-5,
            params,
            ftx_drape::nedo::NedoUpstreamProvenance {
                repo: "synthetic".into(),
                commit: "test".into(),
                checkpoint: "test".into(),
                checkpoint_sha256: "0".repeat(64),
                license: "Apache-2.0".into(),
            },
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!(
            "ftx-scenario-nedo-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("w.ftxnedo");
        std::fs::write(&path, w.to_ftxnedo_bytes(true).unwrap()).unwrap();
        let loaded = load_scenario_nedo_weights(true, Some(path.to_str().unwrap()))
            .unwrap()
            .expect("loaded weights");
        assert_eq!(loaded.payload_sha256(), w.payload_sha256());
    }
}
