//! FrankenTextiles in the browser (plan §15): the page's round (body, measured draft or someone else's
//! pattern, flat checks, measurement gate, every export with its acceptance checks, one zip) in [`page`],
//! testable natively against the reference's `webapp.py`, and the fold-up on a fitted body in [`fold`]
//! (`ftx drape` without files), behind a thin `wasm-bindgen` boundary (`web`, wasm32 only) so the numerical
//! crates never see browser types.
#![forbid(unsafe_code)]

pub mod alteration;
pub mod body_fit;
pub mod fold;
pub mod knit;
pub mod knit_body;
pub mod knit_drape;
pub mod knit_outline;
pub mod knit_shape;
pub mod knit_shell;
pub mod manufacturing;
pub mod materials;
pub mod page;
pub mod photo;
pub mod session;
pub mod stock_pricing;
pub mod thermal;
pub mod tracing;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(target_arch = "wasm32")]
pub mod web_tracing;
pub mod zip;

/// Deterministic source-to-bundle interface stamp checked at Worker boot by `web/worker.js`,
/// `web/materials-worker.js`, `web/photo-worker.js`, `web/trace-worker.js`, and
/// `web/knit-worker.js` so a stale local `web/pkg/` bundle fails fast with `./tools/build_web.sh`
/// instead of cryptic mid-workflow schema errors.
pub const WASM_INTERFACE_STAMP: &str = "ftx-wasm-interface/2026-12-08.1";

/// Return [`WASM_INTERFACE_STAMP`] for native and browser callers.
#[must_use]
pub const fn wasm_interface_stamp() -> &'static str {
    WASM_INTERFACE_STAMP
}

/// Browser export of [`wasm_interface_stamp`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = wasm_interface_stamp)]
pub fn web_wasm_interface_stamp() -> String {
    WASM_INTERFACE_STAMP.to_owned()
}

/// Maximum admitted NeDO weight binary size in the browser (16 MiB; pinned `nedo-2026-12-05.ftxnedo` is ~423 KiB).
pub const MAX_NEDO_WEIGHTS_BYTES: usize = 16 * 1024 * 1024;

/// Validate a local `.ftxnedo` or `NEDW` (raw or gzipped) NeDO weight binary completely in
/// local memory (zero uploads) and return its verified header metadata and SHA-256 payload digest.
///
/// # Errors
/// Fails closed on oversized buffers, unrecognized format, truncated payload, SHA-256 / CRC32
/// mismatch, or any non-finite weight parameter.
pub fn validate_nedo_weights(bytes: &[u8]) -> Result<serde_json::Value, ftx_core::Refusal> {
    if bytes.len() > MAX_NEDO_WEIGHTS_BYTES {
        return Err(ftx_core::Refusal::new(
            ftx_core::RefusalCode::BudgetExceeded,
            format!(
                "NeDO weight binary ({} bytes) exceeds browser {MAX_NEDO_WEIGHTS_BYTES}-byte limit",
                bytes.len()
            ),
        ));
    }
    let weights = ftx_drape::NedoWeights::from_auto_bytes(bytes)?;
    Ok(serde_json::json!({
        "schema": "ftx-nedo-weights-inspect/1",
        "header": weights.header(),
        "param_count": weights.param_count(),
        "payload_sha256": weights.payload_sha256(),
    }))
}

/// Import evaluated GarmentCode JSON without files or network access. Returns the native pattern
/// and review report, including hashes of the exact input texts. The additional `pattern_json`,
/// `report_json` and optional `fit_spec_json` strings match native artifact bytes, preserving Rust's
/// floating-point serialization without a JavaScript rewrite. Annotations are optional native
/// manufacturing semantics; conversion never certifies garment completeness or physical fit.
///
/// # Errors
/// Unsupported or invalid geometry, annotations, units, or the shared input/work budgets.
pub fn import_garmentcode(
    input: &str,
    annotations: Option<&str>,
) -> Result<String, ftx_core::Refusal> {
    let imported = ftx_pattern::garmentcode_import::import_garmentcode_json(input, annotations)?;
    let native_json = |value: &serde_json::Value| -> Result<String, ftx_core::Refusal> {
        let mut text = serde_json::to_string_pretty(value).map_err(|e| {
            ftx_core::Refusal::new(ftx_core::RefusalCode::InvalidDocument, e.to_string())
        })?;
        text.push('\n');
        Ok(text)
    };
    #[derive(serde::Serialize)]
    struct Download<'a> {
        pattern: &'a serde_json::Value,
        report: &'a serde_json::Value,
        pattern_json: String,
        report_json: String,
        fit_spec_json: Option<String>,
    }
    let download = Download {
        pattern: &imported.pattern,
        report: &imported.report,
        pattern_json: native_json(&imported.pattern)?,
        report_json: native_json(&imported.report)?,
        fit_spec_json: imported
            .report
            .get("fit_spec")
            .filter(|value| !value.is_null())
            .map(native_json)
            .transpose()?,
    };
    let text = serde_json::to_string(&download).map_err(|e| {
        ftx_core::Refusal::new(ftx_core::RefusalCode::InvalidDocument, e.to_string())
    })?;
    if text.len() > 16 * 1024 * 1024 {
        return Err(ftx_core::Refusal::new(
            ftx_core::RefusalCode::BudgetExceeded,
            "GarmentCode import output exceeds 16 MiB",
        ));
    }
    Ok(text)
}

/// Browser binding for the same bounded GarmentCode conversion used by the CLI.
///
/// # Errors
/// The same refusals as [`import_garmentcode`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = import_garmentcode)]
pub fn web_import_garmentcode(
    input: &str,
    annotations: Option<String>,
) -> Result<String, wasm_bindgen::JsError> {
    import_garmentcode(input, annotations.as_deref())
        .map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}

/// Select a complete source-qualified sewing recipe using the same bounded native planner.
/// Returns the report and lossless selected options text; never authorizes machine execution.
///
/// # Errors
/// Invalid search inputs, JSON or the shared input/output budgets.
pub fn sew_select(pattern: &str, request: &str) -> Result<String, ftx_core::Refusal> {
    ftx_export::sewing_selection::select_json(pattern, request)
}

/// Browser export of [`sew_select`].
///
/// # Errors
/// The same refusals as the native, file-free entry point.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = sew_select)]
pub fn web_sew_select(pattern: &str, request: &str) -> Result<String, wasm_bindgen::JsError> {
    sew_select(pattern, request).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}
