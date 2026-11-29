//! Portable anatomical target extraction using the same source-bound body path as the CLI.

use ftx_body::knit_shell::{
    AcceptedAnatomicalShellRequest, AnatomicalShellRequest, MAX_ANATOMICAL_INPUT_BYTES,
    build_accepted_anatomical_shell, serialize_anatomical_shell, validate_ease_profile,
};
use ftx_body::{AnnyData, AnnyModel};
use ftx_core::receipt::sha256_hex;
use ftx_core::shaping::{EaseShellMesh, KnitShellRegion};
use ftx_core::{Refusal, RefusalCode};

const MAX_ANNY_MODEL_BYTES: usize = 512 * 1024 * 1024;
#[cfg(any(target_arch = "wasm32", test))]
const MAX_WEB_SHELL_RESPONSE_BYTES: usize = 48 * 1024 * 1024;

fn build_explicit_shell(request_json: &str) -> Result<EaseShellMesh, Refusal> {
    if request_json.len() > MAX_ANATOMICAL_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "anatomical shell input exceeds 16 MiB",
        ));
    }
    let request: AnatomicalShellRequest = serde_json::from_str(request_json).map_err(|e| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            format!("anatomical shell input: {e}"),
        )
    })?;
    request.build()
}

fn build_anny_shell(
    model_bytes: &[u8],
    accepted_report: &str,
    request_json: &str,
) -> Result<EaseShellMesh, Refusal> {
    if model_bytes.len() > MAX_ANNY_MODEL_BYTES
        || accepted_report.len() > MAX_ANATOMICAL_INPUT_BYTES
        || request_json.len() > MAX_ANATOMICAL_INPUT_BYTES
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "anatomical model/request exceeds its input budget",
        ));
    }
    let request: AcceptedAnatomicalShellRequest =
        serde_json::from_str(request_json).map_err(|e| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("anatomical shell request: {e}"),
            )
        })?;
    // Fail fast on ease/region/report errors before decoding up to 512 MiB of Anny model tensors.
    validate_ease_profile(&request.ease)?;
    if request.region == KnitShellRegion::Tube {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "an anatomical shell requires a named body region",
        )
        .repair("Use build_ease_shell_from_mesh for an explicitly supplied generic tube."));
    }
    let report_value: serde_json::Value = serde_json::from_str(accepted_report).map_err(|e| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            format!("accepted body report: {e}"),
        )
    })?;
    if !report_value.is_object() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "accepted body report must be a JSON object",
        ));
    }
    drop(report_value);
    let model = AnnyModel::from_data(AnnyData::from_bytes(model_bytes, true)?)?;
    build_accepted_anatomical_shell(
        &model,
        &sha256_hex(model_bytes),
        accepted_report.as_bytes(),
        &request,
    )
}

/// Extract explicit source anatomy as canonical `EaseShellMesh` JSON.
///
/// # Errors
/// The shared bounded source admission and anatomical geometry refusals.
pub fn knit_shell_json(request_json: &str) -> Result<String, Refusal> {
    let shell = build_explicit_shell(request_json)?;
    serialize_anatomical_shell(&shell)
}

/// Extract a named region from an accepted, source-matched Anny shape without refitting.
/// Model and report remain their exact bytes; the request contains region/ease/pose choices.
///
/// # Errors
/// Budgets, malformed or changed model/report inputs and the shared anatomical refusals.
pub fn knit_anny_shell_json(
    model_bytes: &[u8],
    accepted_report: &str,
    request_json: &str,
) -> Result<String, Refusal> {
    let shell = build_anny_shell(model_bytes, accepted_report, request_json)?;
    serialize_anatomical_shell(&shell)
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(serde::Serialize)]
struct WebShellRingSummary<'a> {
    name: &'a str,
    is_start: bool,
    vertices: usize,
    perimeter_m: f64,
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(serde::Serialize)]
struct WebShellResult<'a> {
    shell_json: &'a str,
    shell_sha256: String,
    source_body_sha256: &'a str,
    vertices: usize,
    triangles: usize,
    boundary_rings: Vec<WebShellRingSummary<'a>>,
    hardware_execution_authorized: bool,
    physical_knitting_validated: bool,
    fit_claimed: bool,
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(serde::Serialize)]
struct WebShellOkEnvelope<'a> {
    ok: bool,
    result: WebShellResult<'a>,
}

#[cfg(any(target_arch = "wasm32", test))]
fn web_envelope(shell_result: Result<EaseShellMesh, Refusal>) -> String {
    let encoded = shell_result.and_then(|shell| {
        let shell_json = serialize_anatomical_shell(&shell)?;
        let shell_sha256 = sha256_hex(shell_json.as_bytes());
        let boundary_rings = shell
            .boundary_rings
            .iter()
            .map(|ring| WebShellRingSummary {
                name: &ring.name,
                is_start: ring.is_start,
                vertices: ring.vertices.len(),
                perimeter_m: ring.perimeter_m,
            })
            .collect();
        let envelope = WebShellOkEnvelope {
            ok: true,
            result: WebShellResult {
                shell_json: &shell_json,
                shell_sha256,
                source_body_sha256: &shell.source_body_sha256,
                vertices: shell.vertices_m.len(),
                triangles: shell.triangles.len(),
                boundary_rings,
                hardware_execution_authorized: false,
                physical_knitting_validated: false,
                fit_claimed: false,
            },
        };
        let payload = serde_json::to_string(&envelope)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        if payload.len() > MAX_WEB_SHELL_RESPONSE_BYTES {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "anatomical shell browser envelope exceeds 48 MiB",
            ));
        }
        Ok(payload)
    });
    match encoded {
        Ok(payload) => payload,
        Err(refusal) => serde_json::json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

/// Browser entry for explicit anatomical geometry, with structured refusals.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_shell_json)]
pub fn web_knit_shell_json(request_json: &str) -> String {
    web_envelope(build_explicit_shell(request_json))
}

/// Browser entry for an accepted Anny shape and its actual model bytes.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_anny_shell_json)]
pub fn web_knit_anny_shell_json(
    model_bytes: &[u8],
    accepted_report: &str,
    request_json: &str,
) -> String {
    web_envelope(build_anny_shell(model_bytes, accepted_report, request_json))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_body::knit_shell::{
        AnatomicalCut, AnatomicalSection, AnatomicalShellSpec, anatomical_shell_json,
        body_mesh_sha256,
    };
    use ftx_core::Vec3;

    #[test]
    fn portable_anatomical_inputs_keep_structured_refusals() {
        assert_eq!(
            knit_shell_json("{}").unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            knit_anny_shell_json(&[], "{}", "{}").unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            knit_shell_json(&" ".repeat(MAX_ANATOMICAL_INPUT_BYTES + 1))
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
        // Invalid ease, unsupported generic tube region, and malformed report JSON must fail
        // before attempting to parse model_bytes.
        let neg_ease = r#"{"region":"left_sleeve","ease":{"torso_radial_mm":12,"limb_radial_mm":-2,"min_clearance_mm":2,"allow_negative_ease":false}}"#;
        let err = knit_anny_shell_json(&[], "{}", neg_ease).unwrap_err();
        assert_eq!(err.code, RefusalCode::OutOfRange);
        assert!(err.message.contains("allow_negative_ease"));

        let tube_req = r#"{"region":"tube","ease":{"torso_radial_mm":12,"limb_radial_mm":8,"min_clearance_mm":2,"allow_negative_ease":false}}"#;
        let err = knit_anny_shell_json(&[], "{}", tube_req).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("named body region"));

        let valid_req = r#"{"region":"left_sleeve","ease":{"torso_radial_mm":12,"limb_radial_mm":8,"min_clearance_mm":2,"allow_negative_ease":false}}"#;
        let err = knit_anny_shell_json(&[], "not-json", valid_req).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("accepted body report"));
    }

    #[test]
    fn web_envelope_preserves_exact_shell_json_digest_and_honesty_flags() {
        let mut vertices_m = Vec::new();
        for z in [0.0, 1.0] {
            for (x, y) in [(-0.1, -0.1), (0.1, -0.1), (0.1, 0.1), (-0.1, 0.1)] {
                vertices_m.push([x, y, z]);
            }
        }
        let mut triangles = Vec::new();
        for a in 0..4 {
            let b = (a + 1) % 4;
            triangles.extend([[a, b, b + 4], [a, b + 4, a + 4]]);
        }
        triangles.extend([[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7]]);
        let vertices: Vec<_> = vertices_m.iter().copied().map(Vec3::from).collect();
        let indices: Vec<_> = triangles.iter().map(|t| t.map(|v| v as usize)).collect();
        let body_sha = body_mesh_sha256(&vertices, &indices).unwrap();
        let request = AnatomicalShellRequest {
            vertices_m,
            triangles,
            spec: AnatomicalShellSpec {
                cuts: [("hem", 0.2, true), ("neck", 0.8, false)]
                    .map(|(name, z, start)| AnatomicalCut {
                        name: name.into(),
                        is_start: start,
                        keep_positive: start,
                        section: AnatomicalSection::Plane {
                            origin_m: [0.0, 0.0, z],
                            normal: [0.0, 0.0, 1.0],
                        },
                    })
                    .to_vec(),
                radial_offsets_m: vec![0.0; 8],
                min_clearance_m: 0.0,
                allow_negative_ease: false,
            },
            expected_body_mesh_sha256: Some(body_sha.clone()),
        };
        let source = serde_json::to_string(&request).unwrap();
        let expected_shell_json = anatomical_shell_json(&source).unwrap();
        assert_eq!(knit_shell_json(&source).unwrap(), expected_shell_json);

        let raw = web_envelope(build_explicit_shell(&source));
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["ok"], true);
        let result = &parsed["result"];
        assert_eq!(result["shell_json"], expected_shell_json);
        assert_eq!(
            result["shell_sha256"],
            sha256_hex(expected_shell_json.as_bytes())
        );
        assert_eq!(result["source_body_sha256"], body_sha);
        assert!(result["vertices"].as_u64().unwrap() > 0);
        assert!(result["triangles"].as_u64().unwrap() > 0);
        assert_eq!(result["boundary_rings"].as_array().unwrap().len(), 2);
        assert_eq!(result["hardware_execution_authorized"], false);
        assert_eq!(result["physical_knitting_validated"], false);
        assert_eq!(result["fit_claimed"], false);

        let err_raw = web_envelope(build_explicit_shell("{}"));
        let err_parsed: serde_json::Value = serde_json::from_str(&err_raw).unwrap();
        assert_eq!(err_parsed["ok"], false);
        assert_eq!(err_parsed["refusal"]["code"], "invalid_document");
    }
}
