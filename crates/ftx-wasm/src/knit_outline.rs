//! Outline-driven flat knitting in the browser: the same `draft_outline_panel` the native code uses, returned with
//! its comparison against the outline. Machine checks stay with `knit_export_json` (the compiler and VM).

use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::knit::{
    GaugeSpec, OutlinePanelSpec, StitchTexture, TextureZone, apply_stitch_texture,
    draft_outline_panel,
};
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
    #[serde(default)]
    texture: Option<StitchTexture>,
    #[serde(default)]
    texture_zone: Option<TextureZone>,
}

/// Drafts a flat panel from its outline and returns the stitch graph with its fidelity report.
///
/// Optional texture and texture_zone inputs use the canonical stitch overlay. The default zone
/// preserves the rib hem and ends colourwork before separately knitted shoulders, retaining a
/// return path for each yarn. The response reports modifications, float warnings and scope notes;
/// its pattern text, hash and metadata describe the transformed graph. Fidelity still describes
/// the outline at the supplied gauge, not the measured dimensions of a newly textured swatch.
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
    let mut doc = draft.doc;
    let mut texture_report = None;
    if let Some(texture) = req.texture {
        let mut zone = req.texture_zone.unwrap_or_default();
        if zone.start_course.is_none() && req.panel.rib_hem_courses > 0 {
            zone.start_course = Some(req.panel.rib_hem_courses.saturating_add(1));
        }
        // The outline's separate shoulder yarns must not be replaced by a float across the neck.
        // As in the measured-panel consumer, a default colourwork zone ends before that split.
        let mut scope_note = None;
        if zone.end_course.is_none()
            && matches!(
                texture,
                StitchTexture::HorizontalStripes { .. } | StitchTexture::StrandedFairIsle { .. }
            )
            && let Some(split) = doc
                .metadata
                .get("shoulder_start_course")
                .and_then(|s| s.parse::<u32>().ok())
        {
            let first = zone.start_course.unwrap_or(1);
            let mut last = split.saturating_sub(1);
            if let StitchTexture::StrandedFairIsle {
                motif_rows,
                tile_courses: false,
                ..
            } = &texture
                && !motif_rows.is_empty()
            {
                let count = u32::try_from(motif_rows.len()).map_err(|_| {
                    Refusal::new(
                        RefusalCode::BudgetExceeded,
                        "motif course count exceeds u32",
                    )
                })?;
                let finite_end = first.checked_add(count - 1).ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::BudgetExceeded,
                        "motif course range exceeds u32",
                    )
                })?;
                last = last.min(finite_end);
            }
            if last >= first {
                match &texture {
                    StitchTexture::StrandedFairIsle { .. } if (last - first + 1) % 2 == 1 => {
                        last = last.saturating_sub(1);
                    }
                    StitchTexture::HorizontalStripes {
                        primary_courses,
                        secondary_courses,
                        ..
                    } if *primary_courses > 0
                        && *secondary_courses > 0
                        && *primary_courses % 2 == 0
                        && *secondary_courses % 2 == 0 =>
                    {
                        let period = primary_courses.saturating_add(*secondary_courses);
                        let phase = (last - first) % period;
                        if phase >= *primary_courses && (phase - *primary_courses + 1) % 2 == 1 {
                            last = last.saturating_sub(1);
                        }
                    }
                    _ => {}
                }
            }
            zone.end_course = Some(last);
            scope_note = Some(format!(
                "Outline colourwork covers courses {first}..={last}; split shoulders beginning at course {split} retain their separate original yarns."
            ));
        }
        let mut overlaid = apply_stitch_texture(&doc, &texture, &zone, &profile)?;
        if let Some(note) = scope_note {
            overlaid.report.notes.push(note);
        }
        doc = overlaid.doc;
        texture_report = Some(overlaid.report);
    } else if req.texture_zone.is_some() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "texture_zone requires a texture",
        ));
    }
    let output = serde_json::to_string(&json!({
        "doc_sha256": doc.canonical_sha256()?,
        "pattern_json": serde_json::to_string(&doc)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        "stitch_count": doc.stitches.len(),
        "metadata": doc.metadata,
        "texture_report": texture_report,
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

    fn request() -> serde_json::Value {
        json!({"machine":"kniterate-7e",
            "gauge":{"wales_per_100mm":22.0,"courses_per_100mm":30.0,"needle_pitch_mm":25.4/7.0,"yarn_tex":200.0,"relaxed_after_wash":false},
            "panel":{"name":"painted","wearer_age_class":"child3_to14",
                "outline_mm":[[-50,0],[50,0],[50,80],[-50,80]],
                "rib_hem_courses":2,"cam_setting":7.0,"yarn_id":"studio-yarn","carrier_id":"1"}})
    }

    fn draft(request: &serde_json::Value) -> serde_json::Value {
        serde_json::from_str(&knit_outline_json(&request.to_string()).unwrap()).unwrap()
    }

    fn document(result: &serde_json::Value) -> serde_json::Value {
        serde_json::from_str(result["pattern_json"].as_str().unwrap()).unwrap()
    }

    fn fair_isle(trap: bool) -> serde_json::Value {
        json!({"kind":"stranded_fair_isle","secondary_carrier":"6",
            "secondary_yarn_id":"studio-contrast-yarn","motif_rows":["#.......","#......."],
            "tile_wales":true,"tile_courses":true,"trap_long_floats":trap})
    }

    #[test]
    fn outline_textures_preserve_gauge_geometry_fidelity_and_rib() {
        let mut input = request();
        let original = draft(&input);
        let plain = document(&original);
        input["texture"] = json!({"kind":"seed"});
        let textured = draft(&input);
        let changed = document(&textured);
        assert_eq!(textured["fidelity"], original["fidelity"]);
        assert_eq!(changed["gauge"], plain["gauge"]);
        assert_eq!(textured["stitch_count"], original["stitch_count"]);
        assert_ne!(textured["doc_sha256"], original["doc_sha256"]);
        assert!(
            textured["texture_report"]["modified_stitches"]
                .as_u64()
                .unwrap()
                > 0
        );
        for (a, b) in plain["stitches"]
            .as_array()
            .unwrap()
            .iter()
            .zip(changed["stitches"].as_array().unwrap())
        {
            for key in ["id", "course", "wale"] {
                assert_eq!(a[key], b[key]);
            }
            if a["course"].as_u64().unwrap() <= 2 {
                assert_eq!(a, b, "the requested rib hem must be retained");
            }
        }
        assert_eq!(textured["fit_claimed"], false);
        assert_eq!(textured["hardware_execution_authorized"], false);
    }

    #[test]
    fn outline_colourwork_uses_real_carriers_and_canonical_float_export_gate() {
        let mut input = request();
        input["texture"] = fair_isle(false);
        let untrapped = draft(&input);
        assert!(
            !untrapped["texture_report"]["float_warnings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let export = |result: &serde_json::Value| {
            crate::knit::knit_export_json(
                &json!({"machine":"hand-knit", "pattern_json":result["pattern_json"]}).to_string(),
            )
        };
        let refusal = export(&untrapped).unwrap_err();
        assert!(refusal.message.contains("float"), "{}", refusal.message);
        input["texture"] = fair_isle(true);
        let trapped = draft(&input);
        assert_eq!(trapped["fidelity"], untrapped["fidelity"]);
        assert!(
            trapped["texture_report"]["trapped_float_cells"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(
            trapped["texture_report"]["float_warnings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let doc = document(&trapped);
        assert!(doc["stitches"].as_array().unwrap().iter().any(|s| {
            s["yarn_id"] == "studio-contrast-yarn" && s["carrier_ids"] == json!(["6"])
        }));
        export(&trapped).unwrap();
    }

    #[test]
    fn outline_colourwork_keeps_the_separate_neckline_shoulders_plain() {
        let mut input = request();
        input["panel"]["outline_mm"] = json!([
            [-50, 0],
            [50, 0],
            [50, 100],
            [15, 100],
            [15, 60],
            [-15, 60],
            [-15, 100],
            [-50, 100]
        ]);
        let original = draft(&input);
        input["texture"] = fair_isle(true);
        let textured = draft(&input);
        assert_eq!(textured["fidelity"], original["fidelity"]);
        let split: u64 = original["metadata"]["shoulder_start_course"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let doc = document(&textured);
        for stitch in doc["stitches"].as_array().unwrap() {
            if stitch["course"].as_u64().unwrap() >= split {
                assert_eq!(stitch["yarn_id"], "studio-yarn");
            }
        }
        assert!(
            textured["texture_report"]["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|note| note.as_str().unwrap().contains("split shoulders"))
        );
        input["texture_zone"] = json!({"start_course":1,"end_course":100});
        assert!(knit_outline_json(&input.to_string()).is_err());
        input.as_object_mut().unwrap().remove("texture");
        assert!(
            knit_outline_json(&input.to_string())
                .unwrap_err()
                .message
                .contains("requires a texture")
        );
    }

    #[test]
    fn default_neckline_zones_keep_stripe_and_finite_motif_carriers_on_the_correct_edge() {
        let mut input = request();
        input["panel"]["outline_mm"] = json!([
            [-50, 0],
            [50, 0],
            [50, 100],
            [15, 100],
            [15, 58],
            [-15, 58],
            [-15, 100],
            [-50, 100]
        ]);
        input["texture"] = json!({
            "kind":"horizontal_stripes", "secondary_carrier":"6",
            "secondary_yarn_id":"studio-contrast-yarn", "primary_courses":2, "secondary_courses":2
        });
        let striped = draft(&input);
        assert_eq!(striped["metadata"]["shoulder_start_course"], "18");
        let doc = document(&striped);
        let first = 3_u64;
        let last_contrast = doc["stitches"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["yarn_id"] == "studio-contrast-yarn")
            .map(|s| s["course"].as_u64().unwrap())
            .max()
            .unwrap();
        assert_eq!(
            (last_contrast - first) % 4,
            3,
            "a contrast stripe ends after both courses"
        );
        input["texture"] = json!({
            "kind":"stranded_fair_isle", "secondary_carrier":"6",
            "secondary_yarn_id":"studio-contrast-yarn", "motif_rows":[".#",".#",".#"],
            "tile_wales":true, "tile_courses":false, "trap_long_floats":true
        });
        let finite = document(&draft(&input));
        let last_contrast = finite["stitches"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["yarn_id"] == "studio-contrast-yarn")
            .map(|s| s["course"].as_u64().unwrap())
            .max()
            .unwrap();
        assert_eq!(last_contrast, first + 1);
    }

    #[test]
    fn drafts_a_trapezoid_and_refuses_a_crossing_outline() {
        let gauge = json!({"wales_per_100mm":22.0,"courses_per_100mm":30.0,"needle_pitch_mm":25.4/7.0,"yarn_tex":200.0,"relaxed_after_wash":false});
        let panel = |outline: serde_json::Value| {
            json!({"machine":"kniterate-7e","gauge":gauge,"panel":{
            "name":"t","wearer_age_class":"child3_to14","outline_mm":outline,"rib_hem_courses":0,"cam_setting":7.0,
            "yarn_id":"merino-200tex","carrier_id":"1"}}).to_string()
        };
        let ok =
            knit_outline_json(&panel(json!([[-80, 0], [80, 0], [200, 300], [-200, 300]]))).unwrap();
        let v: serde_json::Value = serde_json::from_str(&ok).unwrap();
        assert!(v["fidelity"]["max_edge_error_mm"].as_f64().unwrap() < 2.5);
        assert!(
            knit_outline_json(&panel(json!([[0, 0], [100, 100], [100, 0], [0, 100]]))).is_err()
        );
    }
}
