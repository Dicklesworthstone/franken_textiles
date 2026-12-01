//! Outline-driven flat knitting in the browser: the same `draft_outline_panel` the native code uses, returned with
//! its comparison against the outline. Machine checks stay with `knit_export_json` (the compiler and VM).

use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::knit::{GaugeSpec, OutlinePanelSpec, draft_outline_panel};
use serde::Deserialize;
use serde_json::json;

use crate::knit::resolve_knit_machine;

const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KnitOutlineRequest {
    machine: String,
    gauge: GaugeSpec,
    panel: OutlinePanelSpec,
}

/// Drafts a flat panel from its outline and returns the stitch graph with its fidelity report.
///
/// # Errors
/// Budget, JSON, machine, outline-geometry and tolerance refusals (never a clamped shape).
pub fn knit_outline_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit outline request exceeds 1 MiB",
        ));
    }
    let req: KnitOutlineRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let profile = resolve_knit_machine(&req.machine)?;
    let draft = draft_outline_panel(&req.panel, &req.gauge, &profile)?;
    let output = serde_json::to_string(&json!({
        "doc_sha256": draft.doc.canonical_sha256()?,
        "pattern_json": serde_json::to_string(&draft.doc)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        "stitch_count": draft.doc.stitches.len(),
        "metadata": draft.doc.metadata,
        "fidelity": draft.fidelity,
        "fit_claimed": false,
        "hardware_execution_authorized": false,
    }))
    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if output.len() > MAX_RESPONSE_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit outline response exceeds 32 MiB",
        ));
    }
    Ok(output)
}

/// Browser entry with structured refusals and the standard knitting result envelope.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_outline_json)]
pub fn web_knit_outline_json(request_json: &str) -> String {
    match knit_outline_json(request_json) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => json!({"ok":false,"refusal":refusal}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_a_trapezoid_and_refuses_a_crossing_outline() {
        let gauge = json!({"wales_per_100mm":22.0,"courses_per_100mm":30.0,"needle_pitch_mm":25.4/7.0,"yarn_tex":200.0,"relaxed_after_wash":false});
        let panel = |outline: serde_json::Value| json!({"machine":"kniterate-7e","gauge":gauge,"panel":{
            "name":"t","wearer_age_class":"child3_to14","outline_mm":outline,"rib_hem_courses":0,"cam_setting":7.0,
            "yarn_id":"merino-200tex","carrier_id":"1"}}).to_string();
        let ok = knit_outline_json(&panel(json!([[-80,0],[80,0],[200,300],[-200,300]]))).unwrap();
        let v: serde_json::Value = serde_json::from_str(&ok).unwrap();
        assert!(v["fidelity"]["max_edge_error_mm"].as_f64().unwrap() < 2.5);
        assert!(knit_outline_json(&panel(json!([[0,0],[100,100],[100,0],[0,100]]))).is_err());
    }
}
