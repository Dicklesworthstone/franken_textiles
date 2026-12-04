//! Outline-driven flat knitting in the browser: the same textured outline drafter the native code uses, returned with
//! its comparison against the outline. Machine checks stay with `knit_export_json` (the compiler and VM).

use ftx_core::{Refusal, RefusalCode};
use ftx_pattern::knit::{
    GaugeSpec, OutlinePanelSpec, SVG_OUTLINE_FLATNESS_MM, StitchTexture, TextureZone,
    draft_outline_panel_with_texture, parse_svg_outline_path,
};
use serde::Deserialize;
use serde_json::{Value, json};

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
/// Geometry may be supplied either as `panel.outline_mm` (pattern-space vertices in mm, y up) or
/// as a top-level `svg_path` string (a single closed SVG 2 §9.3 path in mm, y down, flattened to
/// within [`SVG_OUTLINE_FLATNESS_MM`]). Supplying both is refused. When `svg_path` is used, the
/// response also includes `svg_flattening_max_error_mm` and `flattened_outline_mm`.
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
    let decode = |e: serde_json::Error| Refusal::new(RefusalCode::InvalidDocument, e.to_string());
    let mut raw: Value = serde_json::from_str(request_json).map_err(decode)?;
    let used_svg_path = if let Some(obj) = raw.as_object_mut() {
        match obj.remove("svg_path") {
            None | Some(Value::Null) => false,
            Some(Value::String(data)) => {
                let panel = obj
                    .get_mut("panel")
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| {
                        Refusal::new(
                            RefusalCode::InvalidDocument,
                            "outline request requires a panel object",
                        )
                    })?;
                if panel.contains_key("outline_mm") {
                    return Err(Refusal::new(
                        RefusalCode::InvalidDocument,
                        "supply geometry once: either panel.outline_mm or svg_path",
                    ));
                }
                panel.insert("outline_mm".into(), json!(parse_svg_outline_path(&data)?));
                true
            }
            Some(_) => {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "svg_path must be a string",
                ));
            }
        }
    } else {
        false
    };
    let req: KnitOutlineRequest = serde_json::from_value(raw).map_err(decode)?;
    let profile = resolve_knit_machine(&req.machine)?;
    let draft = draft_outline_panel_with_texture(
        &req.panel,
        &req.gauge,
        &profile,
        req.texture.as_ref(),
        req.texture_zone.as_ref(),
    )?;
    let doc = draft.doc;
    let mut response = json!({
        "doc_sha256": doc.canonical_sha256()?,
        "pattern_json": serde_json::to_string(&doc).map_err(decode)?,
        "stitch_count": doc.stitches.len(),
        "metadata": doc.metadata,
        "texture_report": draft.texture_report,
        "fidelity": draft.fidelity,
        "fit_claimed": false,
        "hardware_execution_authorized": false,
    });
    if used_svg_path {
        response["svg_flattening_max_error_mm"] = json!(SVG_OUTLINE_FLATNESS_MM);
        response["flattened_outline_mm"] = json!(req.panel.outline_mm);
    }
    let output = serde_json::to_string(&response).map_err(decode)?;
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

    fn star_request(valley_radius: f64) -> serde_json::Value {
        let outline: Vec<[f64; 2]> = (0..10)
            .map(|i| {
                let angle = std::f64::consts::FRAC_PI_2 + f64::from(i) * std::f64::consts::PI / 5.0;
                let radius = if i % 2 == 0 { 110.0 } else { valley_radius };
                // Match Shape Studio's millimetre request precision.
                [
                    (100.0 * radius * angle.cos()).round() / 100.0,
                    (100.0 * radius * angle.sin()).round() / 100.0,
                ]
            })
            .collect();
        let mut input = request();
        input["panel"]["name"] = json!("synthetic-five-point-star");
        input["panel"]["rib_hem_courses"] = json!(0);
        input["panel"]["outline_mm"] = json!(outline);
        input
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
    fn upright_star_joins_both_lower_points_and_textures_only_the_joined_body() {
        for machine in ["kniterate-7e", "hand-knit"] {
            let mut input = star_request(65.0);
            input["machine"] = json!(machine);
            if machine == "hand-knit" {
                input["gauge"]["needle_pitch_mm"] = json!(4.0);
            }
            let original = draft(&input);
            let plain: ftx_pattern::knit::KnitDoc =
                serde_json::from_str(original["pattern_json"].as_str().unwrap()).unwrap();
            let join: u32 = plain.metadata["hem_join_course"].parse().unwrap();
            assert!(join > 0);
            assert_ne!(
                plain.metadata["hem_left_carrier"],
                plain.metadata["hem_right_carrier"]
            );
            assert!(original["fidelity"]["area_overlap"].as_f64().unwrap() >= 0.95);
            assert_eq!(original["fidelity"]["held_loops"], 0);
            let profile = resolve_knit_machine("hand-knit").unwrap();
            let plain_bundle =
                ftx_pattern::knit::compile_knit_doc(&plain, &profile, None, None, None).unwrap();
            assert!(plain_bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
            plain_bundle.cert.verify_integrity().unwrap();

            for texture in [
                json!({"kind":"seed"}),
                json!({
                    "kind":"horizontal_stripes", "secondary_carrier":"6",
                    "secondary_yarn_id":"studio-contrast-yarn",
                    "primary_courses":2, "secondary_courses":2
                }),
            ] {
                input["texture"] = texture;
                let textured = draft(&input);
                let changed: ftx_pattern::knit::KnitDoc =
                    serde_json::from_str(textured["pattern_json"].as_str().unwrap()).unwrap();
                assert_eq!(textured["fidelity"], original["fidelity"]);
                assert_ne!(textured["doc_sha256"], original["doc_sha256"]);
                assert_eq!(textured["doc_sha256"], changed.canonical_sha256().unwrap());
                if input["texture"]["kind"] == "horizontal_stripes" {
                    assert!(
                        changed.stitches.iter().any(|st| {
                            st.kind == ftx_pattern::knit::LoopKind::Decrease
                                && st.yarn_id == "studio-contrast-yarn"
                                && st.carrier_ids.len() == 1
                                && st.carrier_ids[0].as_str() == "6"
                        }),
                        "the shaped stripe must exercise decreases with the contrast carrier"
                    );
                }
                assert!(
                    textured["texture_report"]["modified_stitches"]
                        .as_u64()
                        .unwrap()
                        > 0
                );
                assert_eq!(
                    changed
                        .stitches
                        .iter()
                        .filter(|st| st.course <= join)
                        .collect::<Vec<_>>(),
                    plain
                        .stitches
                        .iter()
                        .filter(|st| st.course <= join)
                        .collect::<Vec<_>>()
                );
                assert!(
                    textured["texture_report"]["notes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|note| {
                            note.as_str()
                                .unwrap()
                                .contains("preserving both lower hems")
                        })
                );
                let compiled =
                    ftx_pattern::knit::compile_knit_doc(&changed, &profile, None, None, None);
                if input["texture"]["kind"] == "horizontal_stripes" {
                    // A carrier parked for two rows cannot follow the star's changing width
                    // without a long float. The graph remains reviewable, but export refuses.
                    let refusal = compiled.unwrap_err();
                    assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
                    assert!(refusal.message.contains("interior float"));
                    assert!(refusal.message.contains("finger-snag cap"));
                } else {
                    let bundle = compiled.unwrap();
                    assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
                    bundle.cert.verify_integrity().unwrap();
                }
                assert_eq!(textured["fit_claimed"], false);
                assert_eq!(textured["hardware_execution_authorized"], false);
            }

            input["texture"] = fair_isle(true);
            let refusal = knit_outline_json(&input.to_string()).unwrap_err();
            assert!(refusal.message.contains("explicit carrier passes"));
        }
    }

    #[test]
    fn sharp_star_preserves_the_kniterate_geometry_refusal() {
        let input = star_request(45.0);
        let refusal = knit_outline_json(&input.to_string()).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::OutOfRange);
        assert!(
            refusal
                .message
                .contains("the knitted edge lands 10.6 mm from the outline")
        );
        assert!(refusal.message.contains("the tolerance is 9.1 mm"));
        assert!(refusal.message.contains("at most 2 stitches in per course"));
    }

    #[test]
    fn bounded_star_stripes_preserve_unselected_courses_and_compile() {
        for machine in ["kniterate-7e", "hand-knit"] {
            let mut input = star_request(65.0);
            input["machine"] = json!(machine);
            if machine == "hand-knit" {
                input["gauge"]["needle_pitch_mm"] = json!(4.0);
            }
            let original = draft(&input);
            let plain: ftx_pattern::knit::KnitDoc =
                serde_json::from_str(original["pattern_json"].as_str().unwrap()).unwrap();
            assert_eq!(plain.metadata["hem_join_course"], "8");
            input["texture"] = json!({
                "kind":"horizontal_stripes", "secondary_carrier":"6",
                "secondary_yarn_id":"studio-contrast-yarn",
                "primary_courses":2, "secondary_courses":2
            });
            input["texture_zone"] = json!({"start_course":9,"end_course":32});
            let textured = draft(&input);
            let changed: ftx_pattern::knit::KnitDoc =
                serde_json::from_str(textured["pattern_json"].as_str().unwrap()).unwrap();
            assert_eq!(textured["fidelity"], original["fidelity"]);
            assert_eq!(textured["doc_sha256"], changed.canonical_sha256().unwrap());
            assert_ne!(textured["doc_sha256"], original["doc_sha256"]);
            assert_eq!(changed.stitches.len(), plain.stitches.len());
            for key in ["hem_join_course", "hem_left_carrier", "hem_right_carrier"] {
                assert_eq!(changed.metadata[key], plain.metadata[key]);
            }
            for (before, after) in plain.stitches.iter().zip(&changed.stitches) {
                assert_eq!(before.id, after.id);
                if !(9..=32).contains(&before.course) {
                    assert_eq!(
                        before, after,
                        "course {} outside the chosen stripe zone",
                        before.course
                    );
                }
            }
            // This portion widens into the arms; its structural edge stitches are cast-ons.
            assert!(changed.stitches.iter().any(|st| {
                (9..=32).contains(&st.course)
                    && st.kind == ftx_pattern::knit::LoopKind::CastOn
                    && st.yarn_id == "studio-contrast-yarn"
                    && st.carrier_ids.len() == 1
                    && st.carrier_ids[0].as_str() == "6"
            }));
            let profile = resolve_knit_machine("hand-knit").unwrap();
            let bundle =
                ftx_pattern::knit::compile_knit_doc(&changed, &profile, None, None, None).unwrap();
            assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
            bundle.cert.verify_integrity().unwrap();
            assert_eq!(textured["fit_claimed"], false);
            assert_eq!(textured["hardware_execution_authorized"], false);
        }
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

    #[test]
    fn sweater_front_preset_fair_isle_roundtrips_through_wasm_outline_and_brother_ayab_export() {
        use ftx_pattern::knit::{KnitSwatchQualification, MachineProfile};
        use ftx_pattern::materials::{Evidence, Source};

        let hem = [150.0_f64, 0.0];
        let arm = [160.0_f64, 210.0];
        let tip = [125.0_f64, 307.0];
        let neck = [55.0_f64, 335.0];
        let low = [0.0_f64, 280.0];
        let ctrl = [tip[0] + 4.0, arm[1] + (tip[1] - arm[1]) * 0.35];
        let mut right = vec![hem, [150.0, 30.0], arm];
        for i in 1..=14 {
            let t = f64::from(i) / 14.0;
            let u = 1.0 - t;
            right.push([
                u * u * arm[0] + 2.0 * u * t * ctrl[0] + t * t * tip[0],
                u * u * arm[1] + 2.0 * u * t * ctrl[1] + t * t * tip[1],
            ]);
        }
        right.push(neck);
        let depth = neck[1] - low[1];
        let mut middle = Vec::new();
        for i in 1..18 {
            let t = (f64::from(i) / 18.0) * std::f64::consts::PI;
            middle.push([neck[0] * t.cos(), neck[1] - depth * t.sin()]);
        }
        let left: Vec<[f64; 2]> = right.iter().rev().map(|&[x, y]| [-x, y]).collect();
        let outline: Vec<[f64; 2]> = right.into_iter().chain(middle).chain(left).collect();

        let kh930 = MachineProfile::brother_kh930_ayab();
        let mat_sha = "c".repeat(64);
        let qual = KnitSwatchQualification {
            id: "wasm-kh930-scoop".to_string(),
            material_sha256: mat_sha.clone(),
            machine_sha256: kh930.canonical_sha256().unwrap(),
            yarn_lot_id: "studio-yarn".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 7.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: Some(0.0),
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "test:wasm-sweater-front-ayab".to_string(),
                accessed_on: "2026-12-02".to_string(),
                note: "Synthetic software test fixture; no physical swatch or fit claim."
                    .to_string(),
            },
            method: "synthetic software test fixture".to_string(),
            conditioning: std::collections::BTreeMap::new(),
            allow_estimates: true,
        };
        let qual_json = serde_json::to_string(&qual).unwrap();

        let base_req = |trap: bool| {
            json!({
                "machine": "brother-kh930-ayab",
                "gauge": {
                    "wales_per_100mm": 22.0,
                    "courses_per_100mm": 30.0,
                    "needle_pitch_mm": 4.5,
                    "yarn_tex": 200.0,
                    "thickness_mm": 2.0,
                    "relaxed_after_wash": true
                },
                "panel": {
                    "name": "shape_scoop",
                    "wearer_age_class": "child3_to14",
                    "outline_mm": outline,
                    "rib_hem_courses": 0,
                    "cam_setting": 7.0,
                    "yarn_id": "studio-yarn",
                    "carrier_id": "A"
                },
                "texture": {
                    "kind": "stranded_fair_isle",
                    "secondary_carrier": "B",
                    "secondary_yarn_id": "studio-contrast-yarn",
                    "motif_rows": ["#.......", "#......."],
                    "tile_wales": true,
                    "tile_courses": true,
                    "trap_long_floats": trap
                }
            })
        };

        // Untrapped wide floats appear in texture_report and refuse Brother AYAB export.
        let untrapped = draft(&base_req(false));
        assert!(
            !untrapped["texture_report"]["float_warnings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let export_err = crate::knit::knit_export_json(
            &json!({
                "machine": "brother-kh930-ayab",
                "pattern_json": untrapped["pattern_json"],
                "qualification_json": qual_json,
                "material_sha256": mat_sha,
            })
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(export_err.code, RefusalCode::MaterialProcessHazard);
        assert!(
            export_err.message.contains("float"),
            "{}",
            export_err.message
        );

        // Trapped motif on the sweater-front preset exports Brother AYAB PNG + checklist + CSV.
        let trapped = draft(&base_req(true));
        assert!(
            trapped["texture_report"]["float_warnings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let exported: serde_json::Value = serde_json::from_str(
            &crate::knit::knit_export_json(
                &json!({
                    "machine": "brother-kh930-ayab",
                    "pattern_json": trapped["pattern_json"],
                    "qualification_json": qual_json,
                    "material_sha256": mat_sha,
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(exported["machine"], "brother-kh930-ayab");
        assert!(exported["backend_export_refusal"].is_null());
        assert_eq!(exported["hardware_execution_authorized"], false);
        assert_eq!(exported["fit_claimed"], false);
        let file_names: Vec<&str> = exported["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["name"].as_str())
            .collect();
        for expected_file in [
            "pattern_ayab.png",
            "ayab_session_checklist.json",
            "ayab_instructions.txt",
            "ayab_schedule.csv",
            "program.k",
            "cert.json",
            "chart.svg",
            "chart.pdf",
        ] {
            assert!(
                file_names.contains(&expected_file),
                "missing {expected_file} in {file_names:?}"
            );
        }
    }

    #[test]
    fn svg_path_drafts_curved_outline_and_refuses_ambiguous_or_malformed_requests() {
        let mut svg_req = request();
        svg_req["panel"]
            .as_object_mut()
            .unwrap()
            .remove("outline_mm");
        svg_req["panel"]["rib_hem_courses"] = json!(0);
        // Gentle curved waist panel in SVG y-down coordinates (y in [-100, 0] -> pattern [0, 100]).
        svg_req["svg_path"] = json!("M -50 0 L 50 0 Q 46 -50 50 -100 L -50 -100 Q -46 -50 -50 0 Z");
        let res = draft(&svg_req);
        assert_eq!(
            res["svg_flattening_max_error_mm"],
            json!(SVG_OUTLINE_FLATNESS_MM)
        );
        let flattened = res["flattened_outline_mm"].as_array().unwrap();
        assert!(
            flattened.len() > 6,
            "curved SVG path must flatten to multiple vertices"
        );
        assert_eq!(res["fit_claimed"], false);
        assert_eq!(res["hardware_execution_authorized"], false);

        // Equivalent polygon request must produce the exact same stitch graph and no SVG fields.
        let mut poly_req = request();
        poly_req["panel"]["rib_hem_courses"] = json!(0);
        poly_req["panel"]["outline_mm"] = res["flattened_outline_mm"].clone();
        let poly_res = draft(&poly_req);
        assert_eq!(poly_res["doc_sha256"], res["doc_sha256"]);
        assert!(poly_res.get("svg_flattening_max_error_mm").is_none());
        assert!(poly_res.get("flattened_outline_mm").is_none());

        // Explicit `"svg_path": null` alongside `panel.outline_mm` is treated as omitted.
        poly_req["svg_path"] = Value::Null;
        assert_eq!(draft(&poly_req)["doc_sha256"], res["doc_sha256"]);

        // Supplying both `panel.outline_mm` and `svg_path` must refuse fail-closed.
        let mut both = request();
        both["svg_path"] = json!("M -50 0 L 50 0 L 50 -80 L -50 -80 Z");
        let err = knit_outline_json(&both.to_string()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("supply geometry once"));

        // Non-string `svg_path` refuses.
        let mut wrong_type = svg_req.clone();
        wrong_type["svg_path"] = json!(42);
        let err = knit_outline_json(&wrong_type.to_string()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("svg_path must be a string"));

        // Unknown top-level fields still refuse alongside `svg_path`.
        let mut unknown = svg_req.clone();
        unknown["unexpected_extra"] = json!(true);
        assert_eq!(
            knit_outline_json(&unknown.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // Elliptical arcs refuse via the shared parser.
        let mut arc = svg_req;
        arc["svg_path"] = json!("M -50 0 A 50 50 0 0 0 50 0 Z");
        let err = knit_outline_json(&arc.to_string()).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("elliptical arcs"));
    }
}
