//! Browser & portable knitting + programmed continuous yarn dyeing bindings (`FTX-K18`).
//!
//! All functions accept and return bounded deterministic UTF-8 JSON (strictly respecting native
//! refusal codes, `hardware_execution_authorized: false`, and zero browser-type leakage into
//! numerical crates).

use ftx_core::receipt::sha256_hex;
use ftx_core::{Refusal, RefusalCode, TargetRaster};
use ftx_drape::dye::{
    CapillaryTransportConfig, DriftParameters, DyeInverseConfig, DyeOpticsModel,
    DyeUncertaintyContext, KnitStitchMap, Stage1TransportModel, StitchMapBudget,
    knit_doc_to_stitch_map, optimize_yarn_dye_program_with_transport, rank_five_regime_pareto,
    srgb_u8_to_xyz_d65, stretch_and_pore_from_drape_receipt,
};
use ftx_export::dye::{export_exp4_bleed_swatch_kit, verify_and_export_dye_program_with_receipt};
use ftx_export::knit::{
    check_hand_knit_svg, export_brother_ayab, export_calibration_swatch_kit,
    export_hand_knit_document, export_knit_document, export_kniterate_kc, export_seamed_pullover,
    export_tier_b_vendor_handoff,
};
use ftx_pattern::dye::{
    DyeMachineProfile, DyePlanUncertaintyReceipt, DyeingRegime, YarnDyeProgram,
    YarnDyeingQualification,
};
use ftx_pattern::knit::{
    CarrierId, DrapeUncertaintyReceipt, GaugeSpec, KnitDoc, KnitInspectOptions,
    KnitSwatchQualification, MachineBackendKind, MachineProfile, ParametricPanelSpec, RibKind,
    SeamedPulloverSpec, StitchTexture, TextureZone, WearerAgeClass, apply_stitch_texture,
    compile_knit_doc, default_colorwork_end_before_split, draft_connected_neckline_panel,
    draft_seamed_pullover, draft_short_row_neckline_panel, format_knit_inspection_text,
    inspect_knit_doc,
};
use ftx_trace::raster::load_target_raster_with_limit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
const MAX_TARGET_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_TARGET_IMAGE_PIXELS: usize = 1_048_576;
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_PULLOVER_ARTIFACT_BYTES: usize = 64 * 1024 * 1024;
const MAX_PULLOVER_RESPONSE_BYTES: usize = 96 * 1024 * 1024;
const MAX_DYE_PRIMARY_CHANNELS: usize = 16;
const SWATCH_MATERIAL_PLACEHOLDER: &str = "browser-unqualified-yarn-placeholder";

/// Request payload for [`knit_swatch_json`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitSwatchRequest {
    /// Target machine ID (`"kniterate-7e"`, `"brother-kh930-ayab"`, `"brother-kh270-ayab"`, `"shima-seiki-12e-handoff"`, `"stoll-12e-handoff"`, `"hand-knit"`).
    pub machine: String,
    /// Yarn identifier label.
    pub yarn_id: String,
    /// Optional independent source material digest retained in the blank qualification template.
    #[serde(default)]
    pub material_sha256: Option<String>,
    /// Active needle width (`4..=80`).
    pub needles: u32,
    /// Courses per stepped cam zone.
    pub courses_per_zone: u32,
    /// Dimensionless cam stitch settings to step across.
    pub cam_settings: Vec<f64>,
    /// Deterministic creation date (`YYYY-MM-DDTHH:MM`).
    #[serde(default = "default_created")]
    pub created: String,
}

/// Swatch-backed alternative to an authored preview gauge.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSwatch {
    /// Original qualification JSON text; its gauge, cam setting and lot drive the draft.
    pub qualification_json: String,
    /// Independently selected material digest to check against the qualification.
    pub material_sha256: String,
}

/// Request payload for [`knit_panel_preview_json`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitPanelPreviewRequest {
    /// Target machine ID.
    pub machine: String,
    /// Panel specification (`ftx-knit/1` measured drafting inputs).
    pub panel: ParametricPanelSpec,
    /// Use connected split increases on widening edges of a double-bed panel.
    #[serde(default)]
    pub connected_increases: bool,
    /// Authored preview gauge. Supply exactly one of `gauge` and `swatch`.
    pub gauge: Option<GaugeSpec>,
    /// Draft using the selected swatch and retain its identity for later machine export.
    pub swatch: Option<PanelSwatch>,
    /// Optional tuck-and-return shoulder wedges inside the requested neck depth.
    #[serde(default)]
    pub shoulder_short_row_pairs: u32,
    /// Optional border rib kind for `panel.rib_hem_courses` (`rib_1x1` by default).
    #[serde(default)]
    pub rib_kind: RibKind,
    /// Optional stitch texture or 2-color motif overlay applied after drafting.
    #[serde(default)]
    pub texture: Option<StitchTexture>,
    /// Optional zone bounds for `texture` (defaults to interior body above any rib hem).
    #[serde(default)]
    pub texture_zone: Option<TextureZone>,
    /// Deterministic creation date (`YYYY-MM-DDTHH:MM`).
    #[serde(default = "default_created")]
    pub created: String,
}

/// Request payload for [`knit_inspect_json`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitInspectRequest {
    /// Saved `ftx-knit/1` document JSON text.
    pub pattern_json: String,
    /// Optional actual-swatch gauge, skein sizing, waste factor, and target machine subset.
    #[serde(default)]
    pub options: KnitInspectOptions,
    /// Original qualification text, parsed in Rust to preserve its exact numeric values.
    /// Must not be supplied together with `options.qualification`.
    pub qualification_json: Option<String>,
}

/// A saved pattern and optional measured evidence for [`knit_export_json`].
///
/// Sealed documents remain raw JSON strings across the JavaScript boundary: parsing and
/// reserializing their floating-point fields in JavaScript can change the bytes being verified.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitExportRequest {
    /// Built-in target machine ID.
    pub machine: String,
    /// Complete `ftx-knit/1` document, as read from disk.
    pub pattern_json: String,
    /// Complete measured swatch qualification, as read from disk.
    pub qualification_json: Option<String>,
    /// Material identity expected by the selected qualification and drape receipt.
    pub material_sha256: Option<String>,
    /// Complete sealed drape receipt, as read from disk.
    pub drape_receipt_json: Option<String>,
    /// Deterministic artifact creation date (`YYYY-MM-DDTHH:MM`).
    #[serde(default = "default_created")]
    pub created: String,
}

/// Complete garment drafting inputs for [`knit_pullover_json`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnitPulloverRequest {
    /// Target machine ID; each of the four pieces is compiled independently.
    pub machine: String,
    /// Explicit finished dimensions, seam tolerance, wearer and yarn settings.
    pub spec: SeamedPulloverSpec,
    /// Relaxed gauge shared by the four pieces.
    pub gauge: GaugeSpec,
    /// Optional measured qualification retained as raw JSON across JavaScript.
    pub qualification_json: Option<String>,
    /// Independently selected source material identity.
    pub material_sha256: Option<String>,
    /// Optional JSON map from piece role to its exact sealed drape receipt.
    pub drape_receipts_json: Option<String>,
    /// Deterministic artifact creation date.
    #[serde(default = "default_created")]
    pub created: String,
}

/// Request payload for [`dye_optimize_json`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DyeOptimizeRequest {
    /// Dye machine preset (`"piezo-cmyk"` or `"dip-3bath"`).
    pub machine: String,
    /// Optional custom dye machine JSON (replaces `machine` preset without fallback; 1..=4
    /// primaries on the synthetic cotton baseline, or 1..=16 primaries when every primary supplies
    /// 31-node `k_spectrum`/`s_spectrum` cards).
    #[serde(default)]
    pub machine_json: Option<String>,
    /// Required wearer age class (non-defaulting).
    pub wearer_age_class: WearerAgeClass,
    /// Target dyeing regime.
    pub regime: DyeingRegime,
    /// Optional Knitout v2 program text required for Regime III inline dancer-arm intake synthesis.
    #[serde(default)]
    pub knitout_text: Option<String>,
    /// Optional knitting machine ID overriding the Knitout header when synthesizing Regime III intake.
    #[serde(default)]
    pub knit_machine: Option<String>,
    /// Optional real `ftx-knit/1` pattern JSON; when supplied, maps the garment's actual stitch
    /// formation order and yarn lengths instead of a synthetic regular grid (`max 40x40`).
    #[serde(default)]
    pub pattern_json: Option<String>,
    /// Optional yarn run ID selecting one yarn path in `pattern_json` (required for multi-run
    /// patterns; refused when supplied without `pattern_json`).
    #[serde(default)]
    pub yarn_run_id: Option<u32>,
    /// Optional sealed `ftx-drape-uncertainty/1` receipt JSON (or drape `sim_report.json` carrying
    /// `drape_uncertainty_receipt`) bound to `pattern_json` (refused without `pattern_json` or on
    /// seal/digest mismatch).
    #[serde(default)]
    pub drape_receipt_json: Option<String>,
    /// Optional base64-encoded PNG, JPEG, or WebP motif file (up to 2 MiB decoded / 1M pixels),
    /// decoded deterministically via `ftx_trace::raster::load_target_raster_with_limit` preserving
    /// straight sRGB and PNG/WebP transparency (`alpha_weight`). Mutually exclusive with inline
    /// `width`/`height`/`srgb_u8`/`alpha_weight`.
    #[serde(default)]
    pub target_image_base64: Option<String>,
    /// Target raster width (`1..=64` in interactive inline mode; omit/0 with `target_image_base64`).
    #[serde(default)]
    pub width: u32,
    /// Target raster height (`1..=64` in interactive inline mode; omit/0 with `target_image_base64`).
    #[serde(default)]
    pub height: u32,
    /// Straight sRGB pixels (`width * height`; omit/empty with `target_image_base64`).
    #[serde(default)]
    pub srgb_u8: Vec<[u8; 3]>,
    /// Optional alpha weights (`0..=1`, defaults to all `1.0`).
    #[serde(default)]
    pub alpha_weight: Vec<f32>,
    /// Knitted grid dimensions `[courses, wales]`.
    pub grid: [u32; 2],
    /// True for circular tubular knitting; false for flatbed boustrophedon.
    pub is_circular: bool,
    /// Systematic drift `epsilon`.
    pub drift_eps: f64,
    /// Stochastic Brownian per-stitch drift `sigma_eta`.
    pub drift_sigma_eta: f64,
    /// Capillary wicking half-width in mm.
    pub wick_mm: f64,
    /// Maximum optimizer iterations (`1..=40`).
    #[serde(default = "default_iters")]
    pub max_iters: usize,
    /// Stage 1 capillary/fixation transport backend (defaults to `GaussianCapillary`).
    #[serde(default)]
    pub transport_model: Stage1TransportModel,
}

/// Saved dye-program inputs for [`dye_export_json`].
/// Sealed source documents stay raw strings across JavaScript and in the download.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DyeExportRequest {
    /// Built-in dye machine ID; an explicit `machine_json` takes precedence.
    pub machine: String,
    /// Optional original custom machine profile, as read from disk.
    pub machine_json: Option<String>,
    /// Complete `ftx-dye-program/1` document, as read from disk.
    pub program_json: String,
    /// Optional original Exp-4 qualification document.
    pub qualification_json: Option<String>,
    /// Independently selected source material identity.
    pub material_sha256: Option<String>,
    /// Optional original sealed dye-plan uncertainty receipt.
    pub uncertainty_receipt_json: Option<String>,
    /// Deterministic archive creation date (`YYYY-MM-DDTHH:MM`).
    #[serde(default = "default_created")]
    pub created: String,
}

/// Bounded local Exp-4 calibration-kit inputs for [`dye_swatch_json`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DyeSwatchRequest {
    /// Built-in dye machine ID; an explicit `machine_json` takes precedence.
    pub machine: String,
    /// Optional original custom machine profile, as read from disk.
    pub machine_json: Option<String>,
    /// Source yarn identifier retained in the program and qualification template.
    pub yarn_id: String,
    /// Optional selected source material identity; omission retains an unqualified placeholder.
    pub material_sha256: Option<String>,
    /// Deterministic archive creation date (`YYYY-MM-DDTHH:MM`).
    #[serde(default = "default_created")]
    pub created: String,
}

/// Structured browser output envelope.
#[derive(Clone, Debug, Serialize)]
pub struct KnitWasmEnvelope {
    /// True on success.
    pub ok: bool,
    /// Result payload when `ok == true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Structured refusal when `ok == false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
}

pub(crate) fn default_created() -> String {
    "2026-11-27T08:00".to_string()
}

const fn default_iters() -> usize {
    20
}

/// Resolves a named built-in knitting [`MachineProfile`].
///
/// # Errors
/// [`RefusalCode::UnknownParameter`] for unrecognized machine IDs.
pub fn resolve_knit_machine(id: &str) -> Result<MachineProfile, Refusal> {
    MachineProfile::from_id(id).ok_or_else(|| {
        Refusal::new(
            RefusalCode::UnknownParameter,
            format!("unknown knitting machine profile '{id}'"),
        )
        .repair("choose one of: kniterate-7e, brother-kh930-ayab, brother-kh270-ayab, generic-vbed-12e, generic-slider-12e, shima-seiki-12e-handoff, stoll-12e-handoff, hand-knit, or hand-knit-<pitch>mm")
    })
}

/// Resolves a named built-in [`DyeMachineProfile`].
///
/// # Errors
/// [`RefusalCode::UnknownParameter`] for unrecognized dye machine IDs.
pub fn resolve_dye_machine(id: &str) -> Result<DyeMachineProfile, Refusal> {
    match id {
        "piezo-cmyk" | "benchtop-piezo-cmyk-v1" => Ok(DyeMachineProfile::benchtop_piezo_cmyk()),
        "dip-3bath" | "multi-bath-dip-v1" => Ok(DyeMachineProfile::multi_bath_dip_rig()),
        _ => Err(Refusal::new(
            RefusalCode::UnknownParameter,
            format!("unknown dye machine profile '{id}'"),
        )
        .repair("choose one of: piezo-cmyk, dip-3bath")),
    }
}

/// Generates a verified `CalibrationSwatchOnly` kit (Knitout v2, target backend file, vector CYC
/// SVG chart, sealed `ftx-machine-cert/1`, and blank swatch qualification template) as JSON.
///
/// # Errors
/// Budget, JSON, or safety-cap refusals.
pub fn knit_swatch_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit swatch request exceeds 4 MiB budget",
        ));
    }
    let req: KnitSwatchRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let profile = resolve_knit_machine(&req.machine)?;
    let material_sha256 = match req.material_sha256.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "material_sha256 must identify the selected source material",
            ));
        }
        Some(value) => value,
        None => SWATCH_MATERIAL_PLACEHOLDER,
    };
    let kit = export_calibration_swatch_kit(
        &profile,
        &req.yarn_id,
        material_sha256,
        req.needles,
        req.courses_per_zone,
        &req.cam_settings,
    )?;
    let compiled = compile_knit_doc(&kit.doc, &profile, None, Some(material_sha256), None)?;
    if compiled.cert.cert_sha256 != kit.knitout.cert.cert_sha256 {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "calibration swatch kit certificate digest disagreed with compiled bundle",
        ));
    }
    let hand = export_hand_knit_document(&kit.doc, &req.created)?;
    let svg_checks = check_hand_knit_svg(&hand.svg_text, "swatch.svg");
    let mut backend_export_refusal = None;
    let kc = if profile.backend_kind == MachineBackendKind::KniterateKc {
        match export_kniterate_kc(&compiled, &profile) {
            Ok(bundle) => Some(bundle),
            Err(refusal) if refusal.code == RefusalCode::UnqualifiedProcess => {
                backend_export_refusal = Some(refusal);
                None
            }
            Err(refusal) => return Err(refusal),
        }
    } else {
        None
    };
    let ayab = if profile.backend_kind == MachineBackendKind::BrotherAyab {
        Some(export_brother_ayab(&kit.doc, &profile, &compiled)?)
    } else {
        None
    };
    let vendor_handoff_manifest = if profile.backend_kind.is_opaque_proprietary() {
        let fmt = match profile.backend_kind {
            MachineBackendKind::ShimaSeikiHandoff => ".dat",
            MachineBackendKind::StollHandoff => "SINTRAL",
            _ => "proprietary",
        };
        Some(export_tier_b_vendor_handoff(&compiled, &profile, fmt)?.manifest)
    } else {
        None
    };

    let payload = json!({
        "machine": profile,
        "pattern_json": serde_json::to_string_pretty(&kit.doc)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        "pattern_sha256": kit.doc.canonical_sha256()?,
        "knitout_text": kit.knitout.knitout_text,
        "knitout_sha256": kit.knitout.knitout_sha256,
        "kc_text": kc.as_ref().map(|bundle| &bundle.kc_text),
        "kc_sha256": kc.as_ref().map(|bundle| &bundle.kc_sha256),
        "kcode_verification": kc.as_ref().map(|bundle| &bundle.verification),
        "backend_export_refusal": backend_export_refusal,
        "machine_executable": false,
        "ayab_checklist": ayab.as_ref().map(|b| &b.checklist),
        "ayab_instructions_text": ayab.as_ref().map(|b| &b.instructions_text),
        "ayab_schedule_csv": ayab.as_ref().map(|b| &b.schedule_csv),
        "ayab_png_base64": ayab.as_ref().map(|b| encode_base64(&b.png_bytes)),
        "ayab_png_sha256": ayab.as_ref().map(|b| &b.png_sha256),
        "vendor_handoff_manifest": vendor_handoff_manifest,
        "chart_svg": hand.svg_text,
        "instructions_text": hand.instructions_text,
        "svg_checks_passed": svg_checks.iter().all(|c| c.ok),
        "cert": kit.knitout.cert,
        "qualification_template": kit.qualification_template,
    });
    encode_bounded_json(&payload)
}

/// Drafts a measured fully-fashioned panel and exports its pure-vector CYC SVG chart & written guide
/// (plus child-safety validation) as bounded JSON.
///
/// # Errors
/// Budget, JSON, or child-safety/geometry refusals.
pub fn knit_panel_preview_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit panel request exceeds 4 MiB budget",
        ));
    }
    let req: KnitPanelPreviewRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let profile = resolve_knit_machine(&req.machine)?;
    let mut panel = req.panel;
    let (gauge, evidence) = match (req.gauge, req.swatch) {
        (Some(gauge), None) => (gauge, None),
        (None, Some(source)) => {
            let material = source.material_sha256;
            if material.len() != 64 || !material.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(Refusal::new(
                    RefusalCode::UnqualifiedProcess,
                    "swatch-backed drafting requires an independently selected material SHA-256",
                ));
            }
            let q: KnitSwatchQualification = serde_json::from_str(&source.qualification_json)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
            q.validate_for_production(&material, &profile.canonical_sha256()?)?;
            panel.cam_setting = q.cam_stitch_setting;
            panel.yarn_id.clone_from(&q.yarn_lot_id);
            let gauge = GaugeSpec {
                wales_per_100mm: q.wales_per_100mm,
                courses_per_100mm: q.courses_per_100mm,
                needle_pitch_mm: profile.needle_pitch_mm,
                thickness_mm: Some(q.thickness_mm),
                yarn_tex: None,
                relaxed_after_wash: q.was_washed_and_blocked,
            };
            (gauge, Some((material, q)))
        }
        _ => {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "panel drafting requires exactly one gauge source: gauge or swatch",
            ));
        }
    };
    if panel.rib_hem_courses == 0 && req.rib_kind != RibKind::Rib1x1 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "rib_kind '{}' requires panel.rib_hem_courses > 0",
                req.rib_kind.name()
            ),
        )
        .repair("supply panel.rib_hem_courses > 0 or omit rib_kind"));
    }
    let mut doc = if req.connected_increases {
        draft_connected_neckline_panel(&panel, &gauge, &profile, req.shoulder_short_row_pairs)?
    } else {
        draft_short_row_neckline_panel(&panel, &gauge, &profile, req.shoulder_short_row_pairs)?
    };
    if req.rib_kind != RibKind::Rib1x1 && panel.rib_hem_courses > 0 {
        let rib_tex = match req.rib_kind {
            RibKind::Rib1x1 => StitchTexture::Rib1x1,
            RibKind::Rib2x2 => StitchTexture::Rib2x2,
            RibKind::Garter => StitchTexture::Garter,
            RibKind::Seed => StitchTexture::Seed,
        };
        let rib_zone = TextureZone {
            start_course: Some(1),
            end_course: Some(panel.rib_hem_courses),
            start_wale: None,
            end_wale: None,
            preserve_selvedge_wales: 0,
        };
        doc = apply_stitch_texture(&doc, &rib_tex, &rib_zone, &profile)?.doc;
        doc.metadata.remove("stitch_texture");
        doc.metadata
            .insert("rib_kind".to_string(), req.rib_kind.name().to_string());
    }
    let mut texture_report = None;
    if let Some(texture) = req.texture {
        let mut zone = req.texture_zone.unwrap_or_default();
        if zone.start_course.is_none() && panel.rib_hem_courses > 0 {
            // Preserve the drafted bottom rib hem by default when applying a body texture.
            zone.start_course = Some(panel.rib_hem_courses.saturating_add(1));
        }
        let mut scope_note = None;
        if zone.end_course.is_none()
            && let Some(sh_start) = doc
                .metadata
                .get("shoulder_start_course")
                .and_then(|s| s.parse::<u32>().ok())
        {
            let z0 = zone.start_course.unwrap_or(1);
            if let Some(z1) = default_colorwork_end_before_split(
                &doc,
                &texture,
                &zone,
                z0,
                sh_start,
                "lower rib_hem_courses or neck_depth_mm, or supply an explicit texture_zone",
            )? {
                zone.end_course = Some(z1);
                scope_note = Some(format!(
                    "Panel colourwork covers courses {z0}..={z1}; split shoulders beginning at course {sh_start} retain their separate original yarns."
                ));
            }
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
    let cert = if let Some((material, q)) = evidence {
        doc.metadata
            .insert("material_sha256".into(), material.clone());
        doc.metadata
            .insert("yarn_lot_id".into(), q.yarn_lot_id.clone());
        doc.metadata
            .insert("qualification_sha256".into(), q.canonical_sha256()?);
        Some(compile_knit_doc(&doc, &profile, Some(&q), Some(&material), None)?.cert)
    } else {
        None
    };
    let hand = export_hand_knit_document(&doc, &req.created)?;
    let svg_checks = check_hand_knit_svg(&hand.svg_text, "panel.svg");
    let payload = json!({
        "doc_sha256": doc.canonical_sha256()?,
        "cert": cert,
        "pattern_json": serde_json::to_string_pretty(&doc)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        "stitch_count": doc.stitches.len(),
        "short_row_turns": doc.short_row_turns.len(),
        "metadata": doc.metadata,
        "texture_report": texture_report,
        "chart_svg": hand.svg_text,
        "instructions_text": hand.instructions_text,
        "svg_checks_passed": svg_checks.iter().all(|c| c.ok),
        "fit_claimed": false,
        "hardware_execution_authorized": false,
    });
    encode_bounded_json(&payload)
}

/// Inspects any saved `ftx-knit/1` document: computes dimensions, stitch breakdown, shaping
/// cadence, yarn/skein BOM, optional actual-swatch gauge drift, and a multi-machine compatibility
/// matrix with software-scheduled timing estimates.
///
/// # Errors
/// Budget, JSON, document validation, or invalid inspection option refusals.
pub fn knit_inspect_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit inspect request exceeds 4 MiB budget",
        ));
    }
    let mut req: KnitInspectRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if let Some(raw) = req.qualification_json {
        if req.options.qualification.is_some() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "supply qualification_json or options.qualification, not both",
            ));
        }
        req.options.qualification = Some(
            serde_json::from_str(&raw)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        );
    }
    let doc: KnitDoc = serde_json::from_str(&req.pattern_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let report = inspect_knit_doc(&doc, &req.options)?;
    let text = format_knit_inspection_text(&report);
    let payload = json!({
        "report": report,
        "text": text,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    encode_bounded_json(&payload)
}

/// Exports a saved pattern to the same verified artifacts as `ftx knit export`, in a ZIP archive.
///
/// Production machine targets require measured qualification. Any supplied drape receipt must
/// be sealed, match the pattern and material, and contain no unresolved gating flags. These
/// checks never authorize hardware execution or imply physical fit validation.
///
/// # Errors
/// Input/output budget, document, qualification, machine, or evidence-binding refusals.
pub fn knit_export_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit export request exceeds 4 MiB budget",
        ));
    }
    let req: KnitExportRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if req
        .material_sha256
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "material_sha256 must identify the independently selected source material",
        ));
    }
    let doc: KnitDoc = serde_json::from_str(&req.pattern_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let qualification: Option<KnitSwatchQualification> = req
        .qualification_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let receipt: Option<DrapeUncertaintyReceipt> = req
        .drape_receipt_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let profile = resolve_knit_machine(&req.machine)?;
    let bundle = export_knit_document(
        &doc,
        &profile,
        qualification.as_ref(),
        req.material_sha256.as_deref(),
        receipt.as_ref(),
        &req.created,
    )?;
    let files: Vec<(String, Vec<u8>)> = bundle.files.into_iter().collect();
    let total_bytes: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
    if total_bytes > MAX_OUTPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knit export artifacts exceed 16 MiB uncompressed budget",
        ));
    }
    let manifest: Vec<Value> = files
        .iter()
        .map(|(name, bytes)| {
            json!({
                "name": name,
                "bytes": bytes.len(),
                "sha256": sha256_hex(bytes),
            })
        })
        .collect();
    let archive = crate::zip::zip(&files, &req.created);
    encode_bounded_json(&json!({
        "machine": profile.id,
        "pattern_sha256": doc.canonical_sha256()?,
        "files": manifest,
        "archive_base64": encode_base64(&archive),
        "archive_sha256": sha256_hex(&archive),
        "vm_report": bundle.compiled.vm_report,
        "cert": bundle.compiled.cert,
        "backend_export_refusal": bundle.backend_export_refusal,
        "kcode_verification": bundle.kcode_verification,
        "machine_executable": false,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    }))
}

/// Draft, check and package a complete four-piece pullover for local download.
/// The ZIP includes independent pattern/chart/program directories and exact manual seam groups.
/// Production machine gates are identical to saved-document export.
///
/// # Errors
/// Input/output budgets, garment geometry/seam mismatch, qualification or per-piece export failure.
pub fn knit_pullover_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "pullover request exceeds 4 MiB budget",
        ));
    }
    let req: KnitPulloverRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if req
        .material_sha256
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "material_sha256 must identify the independently selected source material",
        ));
    }
    let qualification: Option<KnitSwatchQualification> = req
        .qualification_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let receipts: std::collections::BTreeMap<String, DrapeUncertaintyReceipt> = req
        .drape_receipts_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?
        .unwrap_or_default();
    let profile = resolve_knit_machine(&req.machine)?;
    let draft = draft_seamed_pullover(&req.spec, &req.gauge, &profile)?;
    let bundle = export_seamed_pullover(
        &draft,
        &profile,
        qualification.as_ref(),
        req.material_sha256.as_deref(),
        &receipts,
        &req.created,
    )?;
    let files: Vec<(String, Vec<u8>)> = bundle.files.into_iter().collect();
    let total_bytes: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
    if total_bytes > MAX_PULLOVER_ARTIFACT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "pullover artifacts exceed 64 MiB uncompressed budget",
        ));
    }
    let manifest: Vec<Value> = files
        .iter()
        .map(|(name, bytes)| json!({"name":name, "bytes":bytes.len(), "sha256":sha256_hex(bytes)}))
        .collect();
    let archive = crate::zip::zip(&files, &req.created);
    let payload = json!({
        "machine":profile.id,
        "pieces":bundle.piece_certificates,
        "files":manifest,
        "archive_base64":encode_base64(&archive),
        "archive_sha256":sha256_hex(&archive),
        "seam_count":draft.seams.len(),
        "openings":draft.openings,
        "residuals_mm":draft.residuals_mm,
        "backend_export_refusals":bundle.backend_export_refusals,
        "assembly":"four separate pieces joined manually",
        "machine_executable":false,
        "hardware_execution_authorized":false,
        "physical_knitting_validated":false,
        "fit_claimed":false,
    });
    let output = serde_json::to_string(&payload)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if output.len() > MAX_PULLOVER_RESPONSE_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "pullover WASM response exceeds 96 MiB budget",
        ));
    }
    Ok(output)
}

fn portable_dye_machine(
    id: &str,
    original_json: Option<&str>,
) -> Result<(DyeMachineProfile, String), Refusal> {
    let machine = match original_json {
        Some(text) => serde_json::from_str(text)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        None => resolve_dye_machine(id)?,
    };
    // The swatch emits a dose vector for each primary at every pulse. Bound that
    // quadratic allocation before delegating to the shared native generator.
    if machine.primaries.len() > MAX_DYE_PRIMARY_CHANNELS {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "browser dye machine exceeds the 16-primary-channel budget",
        ));
    }
    machine.validate()?;
    let text = match original_json {
        Some(text) => text.to_string(),
        None => serde_json::to_string_pretty(&machine)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
    };
    Ok((machine, text))
}

fn dye_material_identity(value: Option<&str>) -> Result<Option<&str>, Refusal> {
    if value.is_some_and(|value| value.trim().is_empty()) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "material_sha256 must identify the selected source material",
        ));
    }
    Ok(value)
}

fn encode_dye_archive(
    mut files: Vec<(String, Vec<u8>)>,
    created: &str,
    mut payload: Value,
) -> Result<String, Refusal> {
    if files.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() > MAX_OUTPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "dye artifacts exceed 16 MiB uncompressed budget",
        ));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    payload["files"] = json!(
        files
            .iter()
            .map(|(name, bytes)| {
                json!({"name": name, "bytes": bytes.len(), "sha256": sha256_hex(bytes)})
            })
            .collect::<Vec<_>>()
    );
    let archive = crate::zip::zip(&files, created);
    payload["archive_base64"] = json!(encode_base64(&archive));
    payload["archive_sha256"] = json!(sha256_hex(&archive));
    payload["hardware_execution_authorized"] = json!(false);
    payload["physical_dyeing_validated"] = json!(false);
    payload["fit_claimed"] = json!(false);
    encode_bounded_json(&payload)
}

/// Verify and package a saved dye program using the native qualification, receipt,
/// machine-hazard and independent controller read-back checks.
/// Original source JSON is retained byte-for-byte alongside the verified outputs.
///
/// # Errors
/// Input/output budgets, invalid source documents, missing qualification, source
/// mismatches, edited receipts or any shared native process refusal.
pub fn dye_export_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "dye export request exceeds 4 MiB budget",
        ));
    }
    let req: DyeExportRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let program: YarnDyeProgram = serde_json::from_str(&req.program_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let qualification: Option<YarnDyeingQualification> = req
        .qualification_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let receipt: Option<DyePlanUncertaintyReceipt> = req
        .uncertainty_receipt_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let (machine, machine_json) = portable_dye_machine(&req.machine, req.machine_json.as_deref())?;
    let material_sha256 = dye_material_identity(req.material_sha256.as_deref())?;
    if qualification.is_some() && material_sha256.is_none() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "a dye qualification requires an independently selected material_sha256",
        ));
    }
    if qualification.is_none() && material_sha256.is_some() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "material_sha256 requires a dye qualification_json to verify against",
        ));
    }
    let bundle = verify_and_export_dye_program_with_receipt(
        &program,
        &machine,
        qualification.as_ref(),
        material_sha256,
        receipt.as_ref(),
    )?;
    let mut files = vec![
        (
            "dye_program.json".into(),
            req.program_json.as_bytes().to_vec(),
        ),
        ("dye_machine.json".into(), machine_json.as_bytes().to_vec()),
        (
            "dye_schedule.csv".into(),
            bundle.schedule_csv.as_bytes().to_vec(),
        ),
        (
            "dye_controller.gcode".into(),
            bundle.controller_gcode.as_bytes().to_vec(),
        ),
        ("dye_cert.json".into(), bundle.cert_json.as_bytes().to_vec()),
    ];
    if let Some(text) = &req.qualification_json {
        files.push(("dye_qualification.json".into(), text.as_bytes().to_vec()));
    }
    if let Some(text) = &req.uncertainty_receipt_json {
        files.push((
            "dye_uncertainty_receipt.json".into(),
            text.as_bytes().to_vec(),
        ));
    }
    encode_dye_archive(
        files,
        &req.created,
        json!({
            "machine": machine.id,
            "program_sha256": program.canonical_sha256()?,
            "material_sha256": material_sha256,
            "program_json": req.program_json,
            "uncertainty_receipt_json": req.uncertainty_receipt_json,
            "cert_json": bundle.cert_json,
            "cert": bundle.cert,
            "hazards": bundle.cert.hazard_report,
            "gcode_sha256": bundle.gcode_sha256,
            "not_for_garment_wear": program.not_for_garment_wear,
            "zip_name": "dye-export.zip",
        }),
    )
}

/// Generate the same bounded Exp-4 pulse program and unmeasured qualification
/// template as `ftx dye swatch`, including the exact selected machine profile.
///
/// # Errors
/// Input/output budgets, invalid source identity or machine, and native calibration
/// cap, dwell, tension or controller read-back refusals.
pub fn dye_swatch_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "dye swatch request exceeds 4 MiB budget",
        ));
    }
    let req: DyeSwatchRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let (machine, machine_json) = portable_dye_machine(&req.machine, req.machine_json.as_deref())?;
    let material_sha256 = dye_material_identity(req.material_sha256.as_deref())?
        .unwrap_or(SWATCH_MATERIAL_PLACEHOLDER);
    let kit = export_exp4_bleed_swatch_kit(&machine, &req.yarn_id, material_sha256)?;
    let program_json = serde_json::to_string_pretty(&kit.program)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let files = vec![
        (
            "exp4_dye_program.json".into(),
            program_json.as_bytes().to_vec(),
        ),
        ("dye_machine.json".into(), machine_json.as_bytes().to_vec()),
        (
            "exp4_schedule.csv".into(),
            kit.export.schedule_csv.as_bytes().to_vec(),
        ),
        (
            "exp4_controller.gcode".into(),
            kit.export.controller_gcode.as_bytes().to_vec(),
        ),
        (
            "exp4_cert.json".into(),
            kit.export.cert_json.as_bytes().to_vec(),
        ),
        (
            "qualification_template.json".into(),
            kit.qualification_template_json.as_bytes().to_vec(),
        ),
    ];
    encode_dye_archive(
        files,
        &req.created,
        json!({
            "machine": machine.id,
            "program_json": program_json,
            "qualification_template_json": kit.qualification_template_json,
            "cert_json": kit.export.cert_json,
            "cert": kit.export.cert,
            "hazards": kit.export.cert.hazard_report,
            "gcode_sha256": kit.export.gcode_sha256,
            "wearer_age_class": "calibration_swatch_only",
            "not_for_garment_wear": true,
            "zip_name": "exp4-dye-swatch.zip",
        }),
    )
}

fn parse_browser_drape_receipt_context(
    raw_json: &str,
    expected_pattern_sha256: &str,
) -> Result<(f64, f64), Refusal> {
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let receipt: DrapeUncertaintyReceipt = if val.get("schema").and_then(Value::as_str)
        == Some(ftx_pattern::knit::DRAPE_UNCERTAINTY_SCHEMA)
    {
        serde_json::from_value(val)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?
    } else if let Some(receipt_val) = val.get("drape_uncertainty_receipt")
        && receipt_val.is_object()
    {
        serde_json::from_value(receipt_val.clone())
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?
    } else {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "drape_receipt_json must be a sealed ftx-drape-uncertainty/1 receipt or drape report containing drape_uncertainty_receipt",
        )
        .repair("pass the knit_drape_receipt.json or sim_report.json produced by knit draping"));
    };
    stretch_and_pore_from_drape_receipt(&receipt, Some(expected_pattern_sha256))
}

struct DecodedTargetImagePreview {
    sha256: String,
    dimensions: [u32; 2],
    preview_grid: [u32; 2],
    preview_srgb: Vec<[u8; 3]>,
}

fn build_target_image_preview(target: &TargetRaster) -> DecodedTargetImagePreview {
    let preview_w = target.width.clamp(1, 64);
    let preview_h = target.height.clamp(1, 64);
    let mut preview_srgb = Vec::with_capacity((preview_w as usize) * (preview_h as usize));
    let w_src = target.width as usize;
    let h_src = target.height as usize;
    let pw = preview_w as usize;
    let ph = preview_h as usize;
    for py in 0..ph {
        let sy = (((2 * (py as u64) + 1) * (h_src as u64)) / (2 * (ph as u64)))
            .min((h_src - 1) as u64) as usize;
        for px in 0..pw {
            let sx = (((2 * (px as u64) + 1) * (w_src as u64)) / (2 * (pw as u64)))
                .min((w_src - 1) as u64) as usize;
            let idx = sy * w_src + sx;
            let [r, g, b] = target.srgb_u8[idx];
            let a = f64::from(target.alpha_weight[idx]).clamp(0.0, 1.0);
            let blend = |c: u8| -> u8 {
                let v = f64::from(c) * a + 220.0 * (1.0 - a);
                v.round().clamp(0.0, 255.0) as u8
            };
            preview_srgb.push([blend(r), blend(g), blend(b)]);
        }
    }
    let mut sha256 = String::with_capacity(64);
    for byte in target.source_sha256 {
        use std::fmt::Write as _;
        let _ = write!(&mut sha256, "{byte:02x}");
    }
    DecodedTargetImagePreview {
        sha256,
        dimensions: [target.width, target.height],
        preview_grid: [preview_h, preview_w],
        preview_srgb,
    }
}

/// Runs the 4-stage radiometric Kubelka–Munk + Sobol-CVaR Bertsekas L-BFGS continuous yarn dyeing
/// optimizer and 5-regime Pareto ranker in-browser, returning predicted stitch colors, CIEDE2000
/// percentiles, coherent horizons, and (for swatch mode) verified `.csv`/`.gcode`/cert!
///
/// # Errors
/// Budget, JSON, or optimization/hazard refusals.
pub fn dye_optimize_json(request_json: &str) -> Result<String, Refusal> {
    if request_json.len() > MAX_INPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "dye optimize request exceeds 4 MiB budget",
        ));
    }
    let req: DyeOptimizeRequest = serde_json::from_str(request_json)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    req.transport_model.validate()?;
    if req.target_image_base64.is_some() {
        if req.width != 0
            || req.height != 0
            || !req.srgb_u8.is_empty()
            || !req.alpha_weight.is_empty()
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "supply either target_image_base64 or inline width/height/srgb_u8 pixels, not both",
            ));
        }
    } else if req.width == 0 || req.height == 0 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "supply either target_image_base64 or non-zero inline width/height/srgb_u8 target raster",
        ));
    } else if req.width > 64 || req.height > 64 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "interactive browser dye target raster must be within 1..=64 x 1..=64 pixels",
        ));
    }
    if !(1..=40).contains(&req.max_iters) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "interactive browser dye max_iters {} must be within 1..=40",
                req.max_iters
            ),
        ));
    }
    Refusal::finite("drift_eps", req.drift_eps)?;
    Refusal::finite("drift_sigma_eta", req.drift_sigma_eta)?;
    Refusal::finite("wick_mm", req.wick_mm)?;
    if req.drift_sigma_eta < 0.0 || req.wick_mm < 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "drift_sigma_eta and wick_mm cannot be negative",
        ));
    }
    let (machine, _) = portable_dye_machine(&req.machine, req.machine_json.as_deref())?;
    let resolved_optics = DyeOpticsModel::from_machine_profile(&machine)?;
    if req.regime == DyeingRegime::Regime2FiducialSynced && !machine.has_optical_fiducial_sensor {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "Regime II fiducial-synced dyeing refused: machine profile lacks optical fiducial sensor",
        ));
    }
    if req.knitout_text.is_some() {
        if req.regime != DyeingRegime::Regime3InlineDancer {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "knitout_text is only valid with regime3_inline_dancer (Regime III dancer-arm intake synthesis)",
            ));
        }
    } else {
        if req
            .knit_machine
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "knit_machine requires knitout_text",
            ));
        }
        if req.regime == DyeingRegime::Regime3InlineDancer {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "Regime III inline dancer dyeing requires explicit knitout_text to synthesize the downstream intake timeline",
            ));
        }
    }
    if req.regime == DyeingRegime::Regime3InlineDancer && machine.accumulator.is_none() {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "Regime III inline dyeing refused: machine profile lacks dancer-arm accumulator",
        ));
    }
    let optics_matched = &resolved_optics.model;
    let n_p = optics_matched.primaries.len();

    let (
        knit_doc,
        knit_pattern_sha256,
        source_yarn_run,
        stitch_map,
        w_min,
        courses,
        wales,
        aspect_ratio_stretch_bound,
        program_name,
        yarn_id,
    ) = if let Some(pattern_txt) = req.pattern_json.as_deref() {
        let doc: KnitDoc = serde_json::from_str(pattern_txt).map_err(|e| {
            Refusal::new(RefusalCode::InvalidDocument, format!("pattern_json: {e}"))
        })?;
        doc.validate()?;
        if req.wearer_age_class != doc.wearer_age_class {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "wearer_age_class {:?} conflicts with knit pattern wearer_age_class {:?}",
                    req.wearer_age_class, doc.wearer_age_class
                ),
            )
            .repair("select the same wearer age class as the supplied knit pattern"));
        }
        if req.regime == DyeingRegime::Regime3InlineDancer && doc.yarn_runs.len() != 1 {
            return Err(Refusal::new(
                RefusalCode::UnqualifiedProcess,
                "inline dyeing requires a single-run knitting intake schedule; a multi-run garment cannot stand in for the selected carrier",
            ));
        }
        let pattern_sha = doc.canonical_sha256()?;
        let (stretch, pore) = match req.drape_receipt_json.as_deref() {
            Some(receipt_txt) => parse_browser_drape_receipt_context(receipt_txt, &pattern_sha)?,
            None => (1.0, 0.05),
        };
        let mapped = knit_doc_to_stitch_map(
            &doc,
            req.yarn_run_id,
            req.is_circular,
            pore,
            StitchMapBudget::BROWSER,
        )?;
        let mapped_courses = mapped.stitch_map.courses;
        let mapped_wales = mapped.stitch_map.stitches_per_course;
        let name = doc.name.clone();
        let yarn = mapped.yarn_run.yarn_id.clone();
        (
            Some(doc),
            Some(pattern_sha),
            Some(mapped.yarn_run),
            mapped.stitch_map,
            mapped.w_min,
            mapped_courses,
            mapped_wales,
            stretch,
            name,
            yarn,
        )
    } else {
        if req.yarn_run_id.is_some() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "yarn_run_id requires pattern_json",
            ));
        }
        if req.drape_receipt_json.is_some() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "drape_receipt_json requires pattern_json",
            ));
        }
        let [courses, wales] = req.grid;
        if !(2..=40).contains(&courses) || !(2..=40).contains(&wales) {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "interactive browser dye grid [{courses}, {wales}] must be within 2..=40 x 2..=40"
                ),
            ));
        }
        (
            None,
            None,
            None,
            KnitStitchMap::regular_grid(0, courses, wales, 0.010, req.is_circular, 0.06),
            0,
            courses,
            wales,
            1.0,
            "browser-dye-program".to_string(),
            "cotton-120tex".to_string(),
        )
    };

    let (target, target_image_meta) = if let Some(b64) = req.target_image_base64.as_deref() {
        let raw_bytes = decode_base64_strict(b64, MAX_TARGET_IMAGE_BYTES)?;
        let decoded = load_target_raster_with_limit(&raw_bytes, MAX_TARGET_IMAGE_PIXELS)?;
        let preview = build_target_image_preview(&decoded);
        (decoded, Some(preview))
    } else if req.alpha_weight.is_empty() {
        (
            TargetRaster::from_opaque_srgb(req.width, req.height, req.srgb_u8)?,
            None,
        )
    } else {
        let mut h = ftx_core::receipt::Sha256::new();
        h.update(&req.width.to_le_bytes());
        h.update(&req.height.to_le_bytes());
        for px in &req.srgb_u8 {
            h.update(px);
        }
        for &a in &req.alpha_weight {
            let norm = if a == 0.0 { 0.0_f32 } else { a };
            h.update(&norm.to_le_bytes());
        }
        (
            TargetRaster::new(
                req.width,
                req.height,
                req.srgb_u8,
                req.alpha_weight,
                h.finalize(),
            )?,
            None,
        )
    };

    let regime3_intake_timeline = if let Some(knitout_txt) = req.knitout_text.as_deref() {
        let knitout_prog = ftx_pattern::knit::parse_knitout(knitout_txt)?;
        let knit_profile = if let Some(mid) = req
            .knit_machine
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            resolve_knit_machine(mid)?
        } else if let Some(prof) = knit_doc
            .as_ref()
            .and_then(|d| d.stitches.first())
            .and_then(|s| resolve_knit_machine(&s.cam_stitch_setting.machine_family).ok())
        {
            prof
        } else if let Ok(prof) = resolve_knit_machine(&knitout_prog.header.machine) {
            prof
        } else {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "cannot infer knitting machine profile from Knitout header '{}'; supply knit_machine",
                    knitout_prog.header.machine
                ),
            ));
        };
        let mean_loop_mm =
            (stitch_map.total_yarn_length_m / (stitch_map.stitches.len().max(1) as f64)) * 1000.0;
        Some(ftx_pattern::knit::synthesize_regime3_intake_timeline(
            &knitout_prog,
            &knit_profile,
            mean_loop_mm,
            0.05,
        )?)
    } else {
        None
    };
    let n_cells = (stitch_map.stitches.len() / 2).clamp(8, 128);
    let shrinkage_axial_frac = 0.02;
    let tr_cfg = CapillaryTransportConfig {
        ds_m: stitch_map.total_yarn_length_m / ((n_cells as f64) * (1.0 - shrinkage_axial_frac)),
        sigma_wick_m: req.wick_mm * 0.001,
        rf_retardations: machine
            .primaries
            .iter()
            .take(n_p)
            .map(|p| p.rf_retardation)
            .collect(),
        fixation_efficiency: vec![0.94; n_p],
        shrinkage_axial_frac,
    };
    let drift = DriftParameters {
        systematic_eps: req.drift_eps,
        stochastic_sigma_eta: req.drift_sigma_eta,
    };
    let inv_cfg = DyeInverseConfig {
        name: program_name,
        yarn_id,
        wearer_age_class: req.wearer_age_class,
        regime: req.regime,
        n_cells,
        n_sobol_scenarios: DyeInverseConfig::DEFAULT_SOBOL_SCENARIOS,
        cvar_alpha: 0.90,
        cvar_tau: 0.5,
        lambda_smooth: 0.05,
        lambda_switch: 0.02,
        max_iters: req.max_iters,
        skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
        ciede_eps_c: 1e-4,
        drift,
    };
    let uncertainty_ctx = DyeUncertaintyContext {
        aspect_ratio_stretch_bound,
        regime3_intake_timeline,
        ..DyeUncertaintyContext::default()
    };
    let opt = optimize_yarn_dye_program_with_transport(
        &target,
        &stitch_map,
        &machine,
        optics_matched,
        &tr_cfg,
        &inv_cfg,
        &uncertainty_ctx,
        req.transport_model,
    )?;
    let pareto = rank_five_regime_pareto(&target, &stitch_map, &machine, drift, 4);

    // Emit controller G-code/CSV automatically for CalibrationSwatchOnly; wearable garments require Exp-4 qual!
    // Surface any physical hazard refusal explicitly rather than swallowing it behind `.ok()`.
    let (verified_export, controller_export_refusal) =
        if req.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
            match verify_and_export_dye_program_with_receipt(
                &opt.program,
                &machine,
                None,
                None,
                Some(&opt.uncertainty_receipt),
            ) {
                Ok(bundle) => (Some(bundle), None),
                Err(refusal) => (None, Some(refusal)),
            }
        } else {
            (None, None)
        };

    // Re-index yarn-path stitch predictions into canonical `(course, wale - w_min)` row-major grid
    // order so flatbed boustrophedon and shifted-wale KnitDocs render at true physical positions.
    let grid_courses = courses as usize;
    let grid_wales = wales as usize;
    let mut predicted_grid = vec![[220_u8, 220, 220]; grid_courses * grid_wales];
    for (st, &rgb) in stitch_map.stitches.iter().zip(&opt.predicted_stitch_srgb) {
        if let Ok(col) = usize::try_from(i64::from(st.wale) - i64::from(w_min)) {
            let row = st.course as usize;
            if row < grid_courses && col < grid_wales {
                predicted_grid[row * grid_wales + col] = rgb;
            }
        }
    }

    let payload = json!({
        "machine": machine.id,
        "uses_machine_spectra": resolved_optics.uses_machine_spectra,
        "is_circular": stitch_map.is_circular,
        "stage1_transport_model": req.transport_model.metadata_tag(),
        "regime3_intake_events": opt.program.regime3_intake_timeline.as_ref().map(|t| t.events.len()),
        "knit_pattern_sha256": knit_pattern_sha256,
        "source_yarn_run": source_yarn_run,
        "mapped_stitches": stitch_map.stitches.len(),
        "aspect_ratio_stretch_bound": aspect_ratio_stretch_bound,
        "target_image_sha256": target_image_meta.as_ref().map(|m| &m.sha256),
        "target_image_dimensions": target_image_meta.as_ref().map(|m| m.dimensions),
        "target_preview_grid": target_image_meta.as_ref().map(|m| m.preview_grid),
        "target_preview_srgb": target_image_meta.as_ref().map(|m| &m.preview_srgb),
        "delta_e00_p50": opt.delta_e00_p50,
        "delta_e00_p95": opt.delta_e00_p95,
        "gamut_floor_delta_e00": opt.gamut_floor_delta_e00,
        "unreproducible_energy_fraction": opt.unreproducible_energy_fraction,
        "coherent_horizon_circular_stitches": opt.coherent_horizons.0,
        "coherent_horizon_flatbed_stitches": opt.coherent_horizons.1,
        "iterations": opt.iterations,
        "grid": [courses, wales],
        "predicted_stitch_srgb": predicted_grid,
        "pareto_regimes": pareto,
        "program": opt.program,
        "program_json": serde_json::to_string_pretty(&opt.program)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        "uncertainty_receipt": opt.uncertainty_receipt,
        "uncertainty_receipt_json": serde_json::to_string_pretty(&opt.uncertainty_receipt)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        "schedule_csv": verified_export.as_ref().map(|b| &b.schedule_csv),
        "controller_gcode": verified_export.as_ref().map(|b| &b.controller_gcode),
        "cert": verified_export.as_ref().map(|b| &b.cert),
        "cert_json": verified_export.as_ref().map(|b| &b.cert_json),
        "controller_export_refusal": controller_export_refusal,
        "hardware_execution_authorized": false,
        "physical_dyeing_validated": false,
        "fit_claimed": false,
    });
    encode_bounded_json(&payload)
}

/// Default built-in carrier helper for tests.
#[must_use]
pub fn default_carrier() -> CarrierId {
    CarrierId("1".to_string())
}

pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (chunks, rem) = bytes.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
    }
    if rem.len() == 1 {
        let n = u32::from(rem[0]) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push('=');
    }
    out
}

fn decode_base64_strict(input: &str, max_decoded_bytes: usize) -> Result<Vec<u8>, Refusal> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "target_image_base64 must be non-empty canonical standard base64",
        ));
    }
    let pad = if bytes.ends_with(b"==") {
        2
    } else if bytes.ends_with(b"=") {
        1
    } else {
        0
    };
    let decoded_len = (bytes.len() / 4) * 3 - pad;
    if decoded_len == 0 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "target_image_base64 decoded to zero bytes",
        ));
    }
    if decoded_len > max_decoded_bytes {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "target motif image ({decoded_len} bytes) exceeds the {max_decoded_bytes}-byte browser budget"
            ),
        ));
    }
    let decode_val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(decoded_len);
    let (chunks, _) = bytes.as_chunks::<4>();
    let last_chunk_idx = chunks.len() - 1;
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx == last_chunk_idx;
        let v0 = decode_val(chunk[0]).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "invalid base64 character in target_image_base64",
            )
        })?;
        let v1 = decode_val(chunk[1]).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "invalid base64 character in target_image_base64",
            )
        })?;
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' || (v1 & 0x0f) != 0 {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "malformed base64 padding in target_image_base64",
                ));
            }
            let n = (v0 << 18) | (v1 << 12);
            out.push(((n >> 16) & 0xff) as u8);
            break;
        }
        let v2 = decode_val(chunk[2]).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "invalid base64 character in target_image_base64",
            )
        })?;
        if chunk[3] == b'=' {
            if !is_last || (v2 & 0x03) != 0 {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "malformed base64 padding in target_image_base64",
                ));
            }
            let n = (v0 << 18) | (v1 << 12) | (v2 << 6);
            out.push(((n >> 16) & 0xff) as u8);
            out.push(((n >> 8) & 0xff) as u8);
            break;
        }
        let v3 = decode_val(chunk[3]).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "invalid base64 character in target_image_base64",
            )
        })?;
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
    }
    Ok(out)
}

fn encode_bounded_json(payload: &Value) -> Result<String, Refusal> {
    let text = serde_json::to_string(payload)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if text.len() > MAX_OUTPUT_BYTES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "knitting/dyeing WASM response exceeds 16 MiB budget",
        ));
    }
    Ok(text)
}

/// Browser export wrapping [`knit_swatch_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_swatch_json)]
pub fn web_knit_swatch_json(request_json: &str) -> String {
    match knit_swatch_json(request_json) {
        Ok(json_str) => format!(r#"{{"ok":true,"result":{json_str}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .unwrap_or_else(|_| {
            r#"{"ok":false,"refusal":{"code":"invalid_document","message":"serialization error"}}"#
                .to_string()
        }),
    }
}

/// Browser export wrapping [`knit_panel_preview_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_panel_preview_json)]
pub fn web_knit_panel_preview_json(request_json: &str) -> String {
    match knit_panel_preview_json(request_json) {
        Ok(json_str) => format!(r#"{{"ok":true,"result":{json_str}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .unwrap_or_else(|_| {
            r#"{"ok":false,"refusal":{"code":"invalid_document","message":"serialization error"}}"#
                .to_string()
        }),
    }
}

/// Browser export wrapping [`knit_inspect_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_inspect_json)]
pub fn web_knit_inspect_json(request_json: &str) -> String {
    match knit_inspect_json(request_json) {
        Ok(json_str) => format!(r#"{{"ok":true,"result":{json_str}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .unwrap_or_else(|_| {
            r#"{"ok":false,"refusal":{"code":"invalid_document","message":"serialization error"}}"#
                .to_string()
        }),
    }
}

/// Browser export wrapping [`knit_export_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_export_json)]
pub fn web_knit_export_json(request_json: &str) -> String {
    match knit_export_json(request_json) {
        Ok(json_str) => format!(r#"{{"ok":true,"result":{json_str}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .unwrap_or_else(|_| {
            r#"{"ok":false,"refusal":{"code":"invalid_document","message":"serialization error"}}"#
                .to_string()
        }),
    }
}

/// Browser export wrapping [`knit_pullover_json`] with structured refusal JSON.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = knit_pullover_json)]
pub fn web_knit_pullover_json(request_json: &str) -> String {
    match knit_pullover_json(request_json) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .expect("structured pullover refusal serializes"),
    }
}

/// Browser export wrapping [`dye_export_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = dye_export_json)]
pub fn web_dye_export_json(request_json: &str) -> String {
    match dye_export_json(request_json) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .expect("structured dye export refusal serializes"),
    }
}

/// Browser export wrapping [`dye_swatch_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = dye_swatch_json)]
pub fn web_dye_swatch_json(request_json: &str) -> String {
    match dye_swatch_json(request_json) {
        Ok(result) => format!(r#"{{"ok":true,"result":{result}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .expect("structured dye swatch refusal serializes"),
    }
}

/// Browser export wrapping [`dye_optimize_json`] with structured refusal JSON errors.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = dye_optimize_json)]
pub fn web_dye_optimize_json(request_json: &str) -> String {
    match dye_optimize_json(request_json) {
        Ok(json_str) => format!(r#"{{"ok":true,"result":{json_str}}}"#),
        Err(refusal) => serde_json::to_string(&KnitWasmEnvelope {
            ok: false,
            result: None,
            refusal: Some(refusal),
        })
        .unwrap_or_else(|_| {
            r#"{"ok":false,"refusal":{"code":"invalid_document","message":"serialization error"}}"#
                .to_string()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_inspection_preserves_raw_qualification_and_source_bindings() {
        let profile = MachineProfile::kniterate_7e();
        let material = "synthetic-inspection-material";
        let kit = export_calibration_swatch_kit(&profile, "synthetic-yarn", material, 8, 4, &[7.0])
            .unwrap();
        let mut doc = kit.doc;
        let mut qualification = kit.qualification_template;
        doc.wearer_age_class = WearerAgeClass::Adult;
        doc.gauge.relaxed_after_wash = true;
        doc.gauge.wales_per_100mm = 23.5;
        doc.gauge.courses_per_100mm = 31.5;
        doc.gauge.thickness_mm = Some(1.25);
        qualification.yarn_lot_id = "synthetic-inspection-lot".into();
        qualification.was_washed_and_blocked = true;
        qualification.wales_per_100mm = doc.gauge.wales_per_100mm;
        qualification.courses_per_100mm = doc.gauge.courses_per_100mm;
        qualification.thickness_mm = 1.25;
        qualification.cam_stitch_setting = 7.0;
        qualification.source.reference = "test:synthetic-inspection".into();
        qualification.evidence = ftx_pattern::materials::Evidence::Estimate;
        qualification.allow_estimates = true;
        doc.metadata
            .insert("material_sha256".into(), material.into());
        doc.metadata
            .insert("yarn_lot_id".into(), qualification.yarn_lot_id.clone());
        doc.metadata.insert(
            "qualification_sha256".into(),
            qualification.canonical_sha256().unwrap(),
        );
        let source = format!("\n{}\n", serde_json::to_string_pretty(&doc).unwrap());
        let qualification_json = format!(
            "\n{}\n",
            serde_json::to_string_pretty(&qualification).unwrap(),
        );
        let options = KnitInspectOptions {
            machines: vec![profile.id.clone(), "generic-vbed-12e".into()],
            qualification: Some(qualification.clone()),
            material_sha256: Some(material.into()),
            ..KnitInspectOptions::default()
        };
        let native = inspect_knit_doc(&doc, &options).unwrap();
        let request = json!({
            "pattern_json": source,
            "qualification_json": qualification_json,
            "options": {"machines": options.machines, "material_sha256": material},
        });
        let result: Value =
            serde_json::from_str(&knit_inspect_json(&request.to_string()).unwrap()).unwrap();
        assert_eq!(result["report"], serde_json::to_value(&native).unwrap());
        assert_eq!(
            result["report"]["pattern_sha256"],
            doc.canonical_sha256().unwrap()
        );
        assert_eq!(request["pattern_json"], source);
        assert_eq!(request["qualification_json"], qualification_json);
        let rows = result["report"]["machine_compatibility"]
            .as_array()
            .unwrap();
        assert_eq!(rows[0]["hardware_compatible"], true);
        assert_eq!(rows[0]["estimated_time"]["software_estimate_only"], true);
        assert_eq!(rows[1]["hardware_compatible"], false);
        assert!(rows[1].get("estimated_time").is_none());
        for flag in [
            "hardware_execution_authorized",
            "physical_knitting_validated",
            "fit_claimed",
        ] {
            assert_eq!(result[flag], false);
            assert_eq!(result["report"][flag], false);
        }
        assert!(!result["text"].as_str().unwrap().is_empty());

        let mut duplicate = request.clone();
        duplicate["options"]["qualification"] = serde_json::to_value(&qualification).unwrap();
        let refused = knit_inspect_json(&duplicate.to_string()).unwrap_err();
        assert_eq!(refused.code, RefusalCode::InvalidDocument);
        assert!(refused.message.contains("not both"));

        // Changing the observation invalidates its source binding; inspection reports the blocker.
        qualification
            .source
            .note
            .push_str(" changed synthetic observation");
        let mut stale = request.clone();
        stale["qualification_json"] = json!(serde_json::to_string(&qualification).unwrap());
        let stale: Value =
            serde_json::from_str(&knit_inspect_json(&stale.to_string()).unwrap()).unwrap();
        let row = &stale["report"]["machine_compatibility"][0];
        assert_eq!(row["hardware_compatible"], false);
        assert!(row.get("estimated_time").is_none());
        assert!(
            row["blockers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|reason| { reason.as_str().unwrap().contains("verification_mismatch") })
        );
        assert_eq!(stale["report"]["pattern_sha256"], native.pattern_sha256);

        let mut missing_material = request;
        missing_material["options"]
            .as_object_mut()
            .unwrap()
            .remove("material_sha256");
        let missing_material: Value =
            serde_json::from_str(&knit_inspect_json(&missing_material.to_string()).unwrap())
                .unwrap();
        assert_eq!(
            missing_material["report"]["machine_compatibility"][0]["hardware_compatible"],
            false
        );
        assert_eq!(
            missing_material["report"]["pattern_sha256"],
            native.pattern_sha256
        );
    }

    #[test]
    fn portable_inspection_defaults_and_refusals_are_bounded() {
        let profile = MachineProfile::kniterate_7e();
        let doc =
            ftx_pattern::knit::draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[7.0])
                .unwrap();
        let source = serde_json::to_string(&doc).unwrap();
        let out: Value = serde_json::from_str(
            &knit_inspect_json(&json!({"pattern_json": source}).to_string()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            out["report"]["machine_compatibility"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
        assert_eq!(out["report"]["schema"], "ftx-knit-inspect/1");
        for request in [
            json!({}),
            json!({"pattern_json": "{broken"}),
            json!({"pattern_json": source, "qualification_json": "{broken"}),
            json!({"pattern_json": source, "unexpected": true}),
            json!({"pattern_json": source, "options": {"unexpected": true}}),
            json!({"pattern_json": source, "options": {"machines": ["unknown-machine"]}}),
        ] {
            assert_eq!(
                knit_inspect_json(&request.to_string()).unwrap_err().code,
                RefusalCode::InvalidDocument,
                "{request}",
            );
        }
        assert_eq!(
            knit_inspect_json(
                &json!({"pattern_json": source, "options": {"skein_length_m": 0}}).to_string()
            )
            .unwrap_err()
            .code,
            RefusalCode::OutOfRange,
        );
        assert_eq!(
            knit_inspect_json(&" ".repeat(MAX_INPUT_BYTES + 1))
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded,
        );
    }

    #[test]
    fn portable_dye_swatch_packages_native_bytes_and_replays_saved_sources() {
        let created = "2026-11-28T17:00";
        for id in ["piezo-cmyk", "dip-3bath"] {
            let machine = resolve_dye_machine(id).unwrap();
            let material = "synthetic-exp4-material";
            let native =
                export_exp4_bleed_swatch_kit(&machine, "synthetic-yarn", material).unwrap();
            let request = json!({
                "machine": id, "yarn_id": "synthetic-yarn",
                "material_sha256": material, "created": created,
            })
            .to_string();
            let raw = dye_swatch_json(&request).unwrap();
            assert_eq!(raw, dye_swatch_json(&request).unwrap());
            let out: Value = serde_json::from_str(&raw).unwrap();
            let program_json = serde_json::to_string_pretty(&native.program).unwrap();
            let machine_json = serde_json::to_string_pretty(&machine).unwrap();
            assert_eq!(out["program_json"], program_json);
            assert_eq!(
                out["qualification_template_json"],
                native.qualification_template_json
            );
            assert_eq!(out["cert_json"], native.export.cert_json);
            assert!(
                native.program.startup_leader_m
                    + native.program.active_yarn_length_m()
                    + native.program.shutdown_trailer_m
                    <= 40.0
            );
            assert_eq!(out["not_for_garment_wear"], true);
            assert_eq!(out["hardware_execution_authorized"], false);
            assert_eq!(out["physical_dyeing_validated"], false);
            assert_eq!(out["fit_claimed"], false);
            let mut expected: Vec<(String, Vec<u8>)> = vec![
                (
                    "exp4_dye_program.json".into(),
                    program_json.as_bytes().to_vec(),
                ),
                ("dye_machine.json".into(), machine_json.as_bytes().to_vec()),
                (
                    "exp4_schedule.csv".into(),
                    native.export.schedule_csv.as_bytes().to_vec(),
                ),
                (
                    "exp4_controller.gcode".into(),
                    native.export.controller_gcode.as_bytes().to_vec(),
                ),
                (
                    "exp4_cert.json".into(),
                    native.export.cert_json.as_bytes().to_vec(),
                ),
                (
                    "qualification_template.json".into(),
                    native.qualification_template_json.as_bytes().to_vec(),
                ),
            ];
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(
                out["archive_base64"],
                encode_base64(&crate::zip::zip(&expected, created))
            );

            // Custom machine JSON is authoritative; its exact whitespace and the
            // source's signed zero survive the adapter and the archive unchanged.
            let mut source = native.program.clone();
            source.segments[0].s_start_m = -0.0;
            let source_json = format!("\n{}\n", serde_json::to_string_pretty(&source).unwrap());
            let profile_json = format!(" {machine_json}\n");
            let replay = json!({
                "machine": "ignored-with-explicit-profile",
                "machine_json": profile_json,
                "program_json": source_json,
                "created": created,
            });
            let exported: Value =
                serde_json::from_str(&dye_export_json(&replay.to_string()).unwrap()).unwrap();
            let verified =
                verify_and_export_dye_program_with_receipt(&source, &machine, None, None, None)
                    .unwrap();
            assert_eq!(exported["machine"], machine.id);
            assert_eq!(exported["program_json"], source_json);
            assert_eq!(exported["cert_json"], verified.cert_json);
            let mut expected: Vec<(String, Vec<u8>)> = vec![
                ("dye_program.json".into(), source_json.as_bytes().to_vec()),
                ("dye_machine.json".into(), profile_json.as_bytes().to_vec()),
                (
                    "dye_schedule.csv".into(),
                    verified.schedule_csv.into_bytes(),
                ),
                (
                    "dye_controller.gcode".into(),
                    verified.controller_gcode.into_bytes(),
                ),
                ("dye_cert.json".into(), verified.cert_json.into_bytes()),
            ];
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            let archive = crate::zip::zip(&expected, created);
            assert_eq!(exported["archive_base64"], encode_base64(&archive));
            assert_eq!(exported["archive_sha256"], sha256_hex(&archive));
            for (name, bytes) in expected {
                let entry = exported["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|entry| entry["name"] == name)
                    .unwrap();
                assert_eq!(entry["sha256"], sha256_hex(&bytes));
                assert_eq!(entry["bytes"], bytes.len());
            }
        }
    }

    #[test]
    fn portable_dye_export_requires_independent_qualification_and_preserves_refusals() {
        use ftx_pattern::dye::OpticalMeasurementBasis;
        use ftx_pattern::materials::Evidence;

        let machine = resolve_dye_machine("piezo-cmyk").unwrap();
        let kit =
            export_exp4_bleed_swatch_kit(&machine, "synthetic-yarn", "synthetic-material").unwrap();
        // A caller-supplied material_sha256 must never be silently ignored and echoed unverified
        // on a CalibrationSwatchOnly export without a qualification_json.
        let orphan_material_request = json!({
            "machine": "piezo-cmyk",
            "program_json": serde_json::to_string_pretty(&kit.program).unwrap(),
            "material_sha256": "synthetic-material",
        });
        assert_eq!(
            dye_export_json(&orphan_material_request.to_string())
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        let mut program = kit.program;
        program.wearer_age_class = WearerAgeClass::Child3To14;
        program.not_for_garment_wear = false;
        let mut request = json!({
            "machine": "piezo-cmyk",
            "program_json": serde_json::to_string_pretty(&program).unwrap(),
        });
        assert_eq!(
            dye_export_json(&request.to_string()).unwrap_err().code,
            RefusalCode::UnqualifiedProcess
        );
        let mut qualification = kit.qualification_template;
        qualification.evidence = Evidence::Measured;
        qualification.optical_measurement_basis =
            OpticalMeasurementBasis::SpectrophotometerD65_2Deg;
        qualification.source.reference = "synthetic:portable-export-test".into();
        request["qualification_json"] =
            json!(serde_json::to_string_pretty(&qualification).unwrap());
        assert_eq!(
            dye_export_json(&request.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        request["material_sha256"] = json!("synthetic-material");
        assert_eq!(
            dye_export_json(&request.to_string()).unwrap_err().code,
            RefusalCode::MaterialProcessHazard
        );
        qualification.washing_off_validated = true;
        qualification.iso_105_c06_grade = Some(4.5);
        program.qualification_sha256 = Some(qualification.canonical_sha256().unwrap());
        let original_qualification = format!(
            "\n{}\n",
            serde_json::to_string_pretty(&qualification).unwrap()
        );
        request["qualification_json"] = json!(original_qualification);
        request["program_json"] = json!(serde_json::to_string_pretty(&program).unwrap());
        let out: Value =
            serde_json::from_str(&dye_export_json(&request.to_string()).unwrap()).unwrap();
        let cert: ftx_export::dye::DyeMachineCert =
            serde_json::from_str(out["cert_json"].as_str().unwrap()).unwrap();
        cert.verify_integrity().unwrap();
        assert_eq!(cert.qualification_sha256, program.qualification_sha256);
        assert_eq!(out["physical_dyeing_validated"], false);
        let entry = out["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "dye_qualification.json")
            .unwrap();
        assert_eq!(
            entry["sha256"],
            sha256_hex(original_qualification.as_bytes())
        );

        request["material_sha256"] = json!("different-material");
        assert_eq!(
            dye_export_json(&request.to_string()).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        request["material_sha256"] = json!("synthetic-material");
        qualification.wick_dispersion_mm += 0.5;
        request["qualification_json"] = json!(serde_json::to_string(&qualification).unwrap());
        assert_eq!(
            dye_export_json(&request.to_string()).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        request["qualification_json"] = json!(original_qualification);
        request["machine"] = json!("dip-3bath");
        assert_eq!(
            dye_export_json(&request.to_string()).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn portable_dye_artifacts_refuse_invalid_sources_and_work_budgets() {
        let mut request = json!({"machine":"piezo-cmyk", "yarn_id":"synthetic-yarn"});
        request["material_sha256"] = json!(" ");
        assert_eq!(
            dye_swatch_json(&request.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        request["material_sha256"] = Value::Null;
        request["machine_json"] = json!("{");
        assert_eq!(
            dye_swatch_json(&request.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut profile = resolve_dye_machine("piezo-cmyk").unwrap();
        let primary = profile.primaries[0].clone();
        profile.primaries = (0..=MAX_DYE_PRIMARY_CHANNELS)
            .map(|i| {
                let mut p = primary.clone();
                p.id = format!("channel-{i}");
                p
            })
            .collect();
        request["machine_json"] = json!(serde_json::to_string(&profile).unwrap());
        assert_eq!(
            dye_swatch_json(&request.to_string()).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        let oversized = " ".repeat(MAX_INPUT_BYTES + 1);
        assert_eq!(
            dye_swatch_json(&oversized).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        assert_eq!(
            dye_export_json(&oversized).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
    }

    #[test]
    fn pullover_portable_export_packages_each_piece_and_refuses_unaccepted_seam_ease() {
        let profile = MachineProfile::hand_knit(4.0);
        let mut request = json!({
            "machine":"hand-knit",
            "spec":{
                "name":"synthetic-portable-pullover",
                "wearer_age_class":"child3_to14",
                "chest_girth_mm":150.0,
                "hem_girth_mm":140.0,
                "body_length_mm":80.0,
                "armhole_depth_mm":24.0,
                "sleeve_length_mm":60.0,
                "cuff_girth_mm":30.0,
                "neck_width_mm":25.0,
                "front_neck_depth_mm":0.0,
                "back_neck_depth_mm":0.0,
                "body_rib_courses":0,
                "cuff_rib_courses":0,
                "cam_setting":0.5 * (profile.cam_setting_range[0] + profile.cam_setting_range[1]),
                "yarn_id":"synthetic-test-yarn",
                "carrier_id":"1",
                "max_seam_length_mismatch_mm":1.0,
                "has_hood_or_neck_drawstring":false
            },
            "gauge":{
                "wales_per_100mm":20.0,
                "courses_per_100mm":25.0,
                "needle_pitch_mm":profile.needle_pitch_mm,
                "yarn_tex":180.0,
                "thickness_mm":2.0,
                "relaxed_after_wash":true
            },
            "created":"2026-11-27T12:00"
        });
        let output: Value =
            serde_json::from_str(&knit_pullover_json(&request.to_string()).unwrap()).unwrap();
        let req: KnitPulloverRequest = serde_json::from_value(request.clone()).unwrap();
        let draft = draft_seamed_pullover(&req.spec, &req.gauge, &profile).unwrap();
        let bundle = export_seamed_pullover(
            &draft,
            &profile,
            None,
            None,
            &std::collections::BTreeMap::new(),
            &req.created,
        )
        .unwrap();
        let files: Vec<_> = bundle.files.into_iter().collect();
        assert_eq!(
            output["archive_base64"],
            encode_base64(&crate::zip::zip(&files, &req.created))
        );
        assert_eq!(output["pieces"].as_object().unwrap().len(), 4);
        assert_eq!(output["seam_count"], 10);
        assert_eq!(output["openings"].as_array().unwrap().len(), 4);
        assert_eq!(output["hardware_execution_authorized"], false);
        assert_eq!(output["fit_claimed"], false);
        for role in ["front", "back", "left_sleeve", "right_sleeve"] {
            let path = format!("{role}/pattern.knit.json");
            assert!(
                output["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|file| { file["name"].as_str() == Some(path.as_str()) })
            );
        }
        let mut blank_mat = request.clone();
        blank_mat["material_sha256"] = json!("   ");
        assert_eq!(
            knit_pullover_json(&blank_mat.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        request["spec"]["max_seam_length_mismatch_mm"] = json!(0.5);
        assert_eq!(
            knit_pullover_json(&request.to_string()).unwrap_err().code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn swatch_sized_panel_replays_through_saved_export() {
        use ftx_pattern::materials::Evidence;

        let profile = MachineProfile::kniterate_7e();
        let material = "a".repeat(64);
        let mut q = export_calibration_swatch_kit(&profile, "test-lot", &material, 8, 4, &[7.0])
            .unwrap()
            .qualification_template;
        let mut request = json!({
            "machine": "kniterate-7e",
            "panel": {
                "name": "swatch-panel", "wearer_age_class": "adult",
                "hem_width_mm": 60.0, "chest_width_mm": 60.0, "length_mm": 50.0,
                "armhole_depth_mm": 10.0, "armhole_inset_total_mm": 0.0,
                "neck_width_mm": 0.0, "neck_depth_mm": 0.0, "rib_hem_courses": 0,
                "cam_setting": 2.0, "yarn_id": "preview-yarn", "carrier_id": "1",
                "has_hood_or_neck_drawstring": false
            },
            "swatch": {
                "qualification_json": serde_json::to_string(&q).unwrap(),
                "material_sha256": material
            }
        });
        assert_eq!(
            knit_panel_preview_json(&request.to_string())
                .unwrap_err()
                .code,
            RefusalCode::UnqualifiedProcess
        );
        q.evidence = Evidence::Measured;
        q.was_washed_and_blocked = true;
        q.yarn_lot_id = "synthetic-lot".into();
        q.source.reference = "synthetic:panel-gauge".into();
        q.wales_per_100mm = 23.5;
        q.courses_per_100mm = 31.5;
        q.thickness_mm = 1.25;
        let qualification = serde_json::to_string_pretty(&q).unwrap();
        request["swatch"]["qualification_json"] = json!(qualification);
        let result: Value =
            serde_json::from_str(&knit_panel_preview_json(&request.to_string()).unwrap()).unwrap();
        let saved: KnitDoc =
            serde_json::from_str(result["pattern_json"].as_str().unwrap()).unwrap();
        assert_eq!(saved.gauge.wales_per_100mm, q.wales_per_100mm);
        assert_eq!(saved.gauge.courses_per_100mm, q.courses_per_100mm);
        assert_eq!(saved.gauge.thickness_mm, Some(q.thickness_mm));
        assert_eq!(saved.gauge.yarn_tex, None);
        assert!(saved.gauge.relaxed_after_wash);
        assert_eq!(saved.metadata["yarn_lot_id"], q.yarn_lot_id);
        assert_eq!(
            saved.metadata["qualification_sha256"],
            q.canonical_sha256().unwrap()
        );
        assert_eq!(saved.metadata["material_sha256"], material);
        let mut replay = json!({
            "machine": "kniterate-7e", "pattern_json": result["pattern_json"],
            "qualification_json": qualification, "material_sha256": material
        });
        let exported: Value =
            serde_json::from_str(&knit_export_json(&replay.to_string()).unwrap()).unwrap();
        assert_eq!(exported["cert"], result["cert"]);
        assert_eq!(exported["cert"]["hardware_execution_authorized"], false);
        q.source.note.push_str(" changed observation");
        replay["qualification_json"] = json!(serde_json::to_string(&q).unwrap());
        assert_eq!(
            knit_export_json(&replay.to_string()).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        request["swatch"]["material_sha256"] = json!("b".repeat(64));
        assert_eq!(
            knit_panel_preview_json(&request.to_string())
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        request["gauge"] = serde_json::to_value(&saved.gauge).unwrap();
        assert_eq!(
            knit_panel_preview_json(&request.to_string())
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn saved_export_zip_contains_exact_native_files_and_binds_raw_receipt() {
        use ftx_pattern::knit::draft_calibration_swatch;
        use ftx_pattern::materials::Evidence;

        let profile = MachineProfile::kniterate_7e();
        let doc = draft_calibration_swatch(&profile, "synthetic-yarn", 8, 4, &[7.0]).unwrap();
        let receipt = DrapeUncertaintyReceipt::seal(
            doc.canonical_sha256().unwrap(),
            "synthetic-material".into(),
            1.0000000000000002,
            0.1,
            0.0,
            0.0,
            vec![],
            Evidence::Estimate,
        )
        .unwrap();
        let created = "2026-11-27T08:00";
        let request = json!({
            "machine": "kniterate-7e",
            "pattern_json": serde_json::to_string_pretty(&doc).unwrap(),
            "drape_receipt_json": serde_json::to_string_pretty(&receipt).unwrap(),
            "material_sha256": "synthetic-material",
            "created": created,
        })
        .to_string();
        let raw = knit_export_json(&request).unwrap();
        assert_eq!(raw, knit_export_json(&request).unwrap());
        let out: Value = serde_json::from_str(&raw).unwrap();
        let native = export_knit_document(
            &doc,
            &profile,
            None,
            Some("synthetic-material"),
            Some(&receipt),
            created,
        )
        .unwrap();
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut archive = Vec::new();
        for group in out["archive_base64"]
            .as_str()
            .unwrap()
            .as_bytes()
            .as_chunks::<4>()
            .0
        {
            let mut n = 0_u32;
            for &byte in group {
                let digit = if byte == b'=' {
                    0
                } else {
                    table.iter().position(|&v| v == byte).unwrap()
                };
                n = (n << 6) | digit as u32;
            }
            archive.push((n >> 16) as u8);
            if group[2] != b'=' {
                archive.push((n >> 8) as u8);
            }
            if group[3] != b'=' {
                archive.push(n as u8);
            }
        }
        assert_eq!(out["archive_sha256"], sha256_hex(&archive));
        let u16_at =
            |offset| u16::from_le_bytes(archive[offset..offset + 2].try_into().unwrap()) as usize;
        let u32_at =
            |offset| u32::from_le_bytes(archive[offset..offset + 4].try_into().unwrap()) as usize;
        let mut offset = 0;
        let mut observed = std::collections::BTreeMap::new();
        while archive[offset..offset + 4] == [0x50, 0x4b, 3, 4] {
            assert_eq!(u16_at(offset + 8), 8, "ZIP entries must use deflate");
            let packed = u32_at(offset + 18);
            let unpacked = u32_at(offset + 22);
            let name_len = u16_at(offset + 26);
            let extra_len = u16_at(offset + 28);
            let name = std::str::from_utf8(&archive[offset + 30..offset + 30 + name_len]).unwrap();
            let start = offset + 30 + name_len + extra_len;
            let bytes =
                miniz_oxide::inflate::decompress_to_vec(&archive[start..start + packed]).unwrap();
            assert_eq!(bytes.len(), unpacked);
            assert!(observed.insert(name.to_string(), bytes).is_none());
            offset = start + packed;
        }
        assert_eq!(observed, native.files);
        assert_eq!(out["cert"]["drape_receipt_sha256"], receipt.payload_sha256);
        assert!(out["backend_export_refusal"].is_null());
        assert!(observed.contains_key("program.kc"));
        assert_eq!(
            out["kcode_verification"]["kc_sha256"],
            sha256_hex(&observed["program.kc"])
        );
        assert!(observed.contains_key("kcode_verification.json"));
        assert_eq!(out["machine_executable"], false);
        assert_eq!(out["fit_claimed"], false);

        let mut stale: Value = serde_json::from_str(&request).unwrap();
        stale["material_sha256"] = json!("other-material");
        assert_eq!(
            knit_export_json(&stale.to_string()).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        let mut blank_mat = json!({
            "machine": "hand-knit",
            "pattern_json": serde_json::to_string_pretty(&doc).unwrap(),
            "material_sha256": "   ",
            "created": created,
        });
        assert_eq!(
            knit_export_json(&blank_mat.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        blank_mat["material_sha256"] = json!("");
        assert_eq!(
            knit_export_json(&blank_mat.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            resolve_knit_machine("hand-knit-4.0mm").unwrap().id,
            "hand-knit-4.0mm"
        );
        assert_eq!(
            resolve_knit_machine("hand-knit-5.5mm")
                .unwrap()
                .needle_pitch_mm,
            5.5
        );
        assert_eq!(
            resolve_knit_machine("hand-knit-0.5mm").unwrap_err().code,
            RefusalCode::UnknownParameter
        );
        assert_eq!(
            resolve_knit_machine("hand-knit-bogus").unwrap_err().code,
            RefusalCode::UnknownParameter
        );
        assert_eq!(
            knit_export_json(&" ".repeat(MAX_INPUT_BYTES + 1))
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
    }

    #[test]
    fn wasm_knit_swatch_and_dye_optimize_round_trip_cleanly() {
        let swatch_req = json!({
            "machine": "kniterate-7e",
            "yarn_id": "merino-200tex",
            "needles": 24,
            "courses_per_zone": 10,
            "cam_settings": [6.0, 8.0]
        })
        .to_string();
        let sw_out: Value = serde_json::from_str(&knit_swatch_json(&swatch_req).unwrap()).unwrap();
        assert_eq!(sw_out["svg_checks_passed"], true);
        assert_eq!(sw_out["cert"]["hardware_execution_authorized"], false);
        assert!(
            sw_out["kc_text"]
                .as_str()
                .unwrap()
                .starts_with("HOME\nRACK:0\n")
        );
        assert_eq!(
            sw_out["kcode_verification"]["program_sha256"],
            sw_out["knitout_sha256"]
        );
        assert!(
            sw_out["knitout_text"]
                .as_str()
                .unwrap()
                .starts_with(";!knitout-2")
        );
        assert_eq!(sw_out["machine_executable"], false);
        assert!(sw_out["backend_export_refusal"].is_null());

        let mut pixels = Vec::with_capacity(16);
        for y in 0..4 {
            for _x in 0..4 {
                pixels.push(if y < 2 {
                    [30, 120, 190]
                } else {
                    [220, 160, 40]
                });
            }
        }
        let dye_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "width": 4,
            "height": 4,
            "srgb_u8": pixels,
            "grid": [6, 6],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 12
        })
        .to_string();
        let dye_out: Value = serde_json::from_str(&dye_optimize_json(&dye_req).unwrap()).unwrap();
        assert_eq!(dye_out["hardware_execution_authorized"], false);
        assert_eq!(dye_out["program"]["metadata"]["sobol_scenarios"], "16");
        assert_eq!(
            dye_out["program"]["metadata"]["drift_sampler"],
            "joe_kuo_d6_16d_bounded_bias_kl15_arc_v1"
        );
        assert_eq!(dye_out["pareto_regimes"].as_array().unwrap().len(), 5);
        assert!(
            dye_out["controller_gcode"]
                .as_str()
                .unwrap()
                .contains("G1 E")
        );
        assert!(dye_out["controller_export_refusal"].is_null());

        // The downloaded raw JSON must replay through the same native verifier
        // without JavaScript reserializing sealed floating-point fields.
        let receipt: DyePlanUncertaintyReceipt =
            serde_json::from_str(dye_out["uncertainty_receipt_json"].as_str().unwrap()).unwrap();
        receipt.verify_integrity().unwrap();
        let mut export_request = json!({
            "machine": "piezo-cmyk",
            "program_json": dye_out["program_json"],
            "uncertainty_receipt_json": dye_out["uncertainty_receipt_json"],
        });
        let replay: Value =
            serde_json::from_str(&dye_export_json(&export_request.to_string()).unwrap()).unwrap();
        assert_eq!(replay["cert_json"], dye_out["cert_json"]);
        assert_eq!(
            replay["uncertainty_receipt_json"],
            dye_out["uncertainty_receipt_json"]
        );
        let mut tampered = receipt;
        tampered.payload_sha256 = "0".repeat(64);
        export_request["uncertainty_receipt_json"] =
            json!(serde_json::to_string(&tampered).unwrap());
        assert_eq!(
            dye_export_json(&export_request.to_string())
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // Verify exact browser knit-page.js panel preview & Pareto fields round-trip cleanly.
        let panel_req = json!({
            "machine": "brother-kh930-ayab",
            "panel": {
                "name": "workbench_panel",
                "wearer_age_class": "infant_under3",
                "hem_width_mm": 250.0,
                "chest_width_mm": 280.0,
                "length_mm": 310.0,
                "armhole_depth_mm": 95.0,
                "armhole_inset_total_mm": 36.0,
                "neck_width_mm": 0.0,
                "neck_depth_mm": 0.0,
                "rib_hem_courses": 0,
                "cam_setting": 7.0,
                "yarn_id": "merino-200tex",
                "carrier_id": "A",
                "has_hood_or_neck_drawstring": false
            },
            "gauge": {
                "wales_per_100mm": 22.0,
                "courses_per_100mm": 30.0,
                "needle_pitch_mm": 4.5,
                "yarn_tex": 200.0,
                "relaxed_after_wash": false
            }
        })
        .to_string();
        let panel_out: Value =
            serde_json::from_str(&knit_panel_preview_json(&panel_req).unwrap()).unwrap();
        assert_eq!(panel_out["svg_checks_passed"], true);
        assert_eq!(panel_out["fit_claimed"], false);
        assert_eq!(panel_out["hardware_execution_authorized"], false);
        let mut connected: Value = serde_json::from_str(&panel_req).unwrap();
        connected["connected_increases"] = json!(true);
        assert_eq!(
            knit_panel_preview_json(&connected.to_string())
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        connected["machine"] = json!("kniterate-7e");
        connected["gauge"]["needle_pitch_mm"] = json!(25.4 / 7.0);
        connected["panel"]["carrier_id"] = json!("1");
        let result: Value =
            serde_json::from_str(&knit_panel_preview_json(&connected.to_string()).unwrap())
                .unwrap();
        let saved: KnitDoc =
            serde_json::from_str(result["pattern_json"].as_str().unwrap()).unwrap();
        let request: KnitPanelPreviewRequest = serde_json::from_value(connected.clone()).unwrap();
        let native = ftx_pattern::knit::draft_connected_panel(
            &request.panel,
            request.gauge.as_ref().unwrap(),
            &resolve_knit_machine(&request.machine).unwrap(),
        )
        .unwrap();
        assert_eq!(
            saved.canonical_sha256().unwrap(),
            native.canonical_sha256().unwrap()
        );
        assert!(
            saved
                .stitches
                .iter()
                .any(|stitch| stitch.split_to.is_some())
        );
        assert!(
            result["instructions_text"]
                .as_str()
                .unwrap()
                .contains("retained loops")
        );
        connected["shoulder_short_row_pairs"] = json!(2);
        assert_eq!(
            knit_panel_preview_json(&connected.to_string())
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        connected["panel"]["neck_width_mm"] = json!(105.0);
        connected["panel"]["neck_depth_mm"] = json!(24.0);
        let combined: Value =
            serde_json::from_str(&knit_panel_preview_json(&connected.to_string()).unwrap())
                .unwrap();
        let saved: KnitDoc =
            serde_json::from_str(combined["pattern_json"].as_str().unwrap()).unwrap();
        assert_eq!(saved.short_row_turns.len(), 4);
        assert!(
            saved
                .stitches
                .iter()
                .any(|stitch| stitch.split_to.is_some())
        );
        let guide = combined["instructions_text"].as_str().unwrap();
        assert!(guide.contains("Split increases and retained loops"));
        assert!(guide.contains("Short-row turns"));
        assert!(guide.contains("Held neckline source stitch IDs"));

        let mut shaped_neck: Value = serde_json::from_str(&panel_req).unwrap();
        shaped_neck["panel"]["neck_width_mm"] = json!(105.0);
        shaped_neck["panel"]["neck_depth_mm"] = json!(24.0);
        shaped_neck["shoulder_short_row_pairs"] = json!(2);
        let neckline: Value =
            serde_json::from_str(&knit_panel_preview_json(&shaped_neck.to_string()).unwrap())
                .unwrap();
        assert_eq!(neckline["svg_checks_passed"], true);
        let doc: KnitDoc =
            serde_json::from_str(neckline["pattern_json"].as_str().unwrap()).unwrap();
        assert!(doc.metadata.contains_key("held_neck_stitch_ids"));
        assert_eq!(doc.short_row_turns.len(), 4);
        assert!(doc.short_row_turns.iter().all(|turn| turn.anchored));
        assert!(
            doc.stitches
                .iter()
                .any(|stitch| stitch.carrier_ids != doc.stitches[0].carrier_ids)
        );
        let mut impossible_neck = shaped_neck;
        impossible_neck["panel"]["neck_width_mm"] = json!(260.0);
        assert_eq!(
            knit_panel_preview_json(&impossible_neck.to_string())
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );

        let first_pareto = &dye_out["pareto_regimes"][0];
        assert!(first_pareto["expected_delta_e00_p95"].as_f64().is_some());
        assert!(first_pareto["complexity_rank"].as_u64().is_some());
        assert!(first_pareto["feasible"].as_bool().is_some());

        // Refuse out-of-range grid / negative wick / zero max_iters instead of silently clamping.
        let bad_grid = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_b_circular_pooling",
            "width": 4,
            "height": 4,
            "srgb_u8": pixels,
            "grid": [0, 6],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 12
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&bad_grid).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );

        let bad_wick = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_b_circular_pooling",
            "width": 4,
            "height": 4,
            "srgb_u8": pixels,
            "grid": [6, 6],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": -0.5,
            "max_iters": 12
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&bad_wick).unwrap_err().code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn brother_ayab_swatch_emits_png_base64_and_consistent_cert_material_sha() {
        fn decode_base64(input: &str) -> Vec<u8> {
            let val = |b: u8| -> Option<u8> {
                match b {
                    b'A'..=b'Z' => Some(b - b'A'),
                    b'a'..=b'z' => Some(b - b'a' + 26),
                    b'0'..=b'9' => Some(b - b'0' + 52),
                    b'+' => Some(62),
                    b'/' => Some(63),
                    _ => None,
                }
            };
            let (chunks, rem) = input.as_bytes().as_chunks::<4>();
            assert!(rem.is_empty());
            let mut out = Vec::with_capacity(chunks.len() * 3);
            for chunk in chunks {
                let a = val(chunk[0]).unwrap();
                let b = val(chunk[1]).unwrap();
                out.push((a << 2) | (b >> 4));
                if chunk[2] != b'=' {
                    let c = val(chunk[2]).unwrap();
                    out.push((b << 4) | (c >> 2));
                    if chunk[3] != b'=' {
                        let d = val(chunk[3]).unwrap();
                        out.push((c << 6) | d);
                    }
                }
            }
            out
        }

        let req = json!({
            "machine": "brother-kh930-ayab",
            "yarn_id": "merino-200tex",
            "needles": 20,
            "courses_per_zone": 8,
            "cam_settings": [4.0, 6.0]
        })
        .to_string();
        let out: Value = serde_json::from_str(&knit_swatch_json(&req).unwrap()).unwrap();
        assert_eq!(
            out["qualification_template"]["material_sha256"].as_str(),
            Some(SWATCH_MATERIAL_PLACEHOLDER)
        );
        assert_eq!(out["cert"]["automated_carriage_control"], false);
        for field in ["ayab_instructions_text", "ayab_schedule_csv"] {
            assert!(!out[field].as_str().unwrap().is_empty());
        }
        let b64 = out["ayab_png_base64"].as_str().unwrap();
        let png = decode_base64(b64);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let sha = ftx_core::receipt::sha256_hex(&png);
        assert_eq!(out["ayab_png_sha256"].as_str(), Some(sha.as_str()));
        assert_eq!(
            out["ayab_checklist"]["png_sha256"].as_str(),
            Some(sha.as_str())
        );

        // Tier-B Stoll 12E swatch emits verified Knitout v2 + vendor_handoff_manifest (machine_executable=false).
        let stoll_req = json!({
            "machine": "stoll-12e-handoff",
            "yarn_id": "merino-120tex",
            "needles": 16,
            "courses_per_zone": 6,
            "cam_settings": [10.0, 12.0]
        })
        .to_string();
        let stoll_out: Value =
            serde_json::from_str(&knit_swatch_json(&stoll_req).unwrap()).unwrap();
        assert_eq!(
            stoll_out["vendor_handoff_manifest"]["machine_executable"],
            false
        );
        assert_eq!(
            stoll_out["vendor_handoff_manifest"]["hardware_execution_authorized"],
            false
        );
        assert_eq!(
            stoll_out["vendor_handoff_manifest"]["withheld_binary_format"],
            "SINTRAL"
        );
    }

    #[test]
    fn swatch_template_preserves_an_independently_supplied_material_identity() {
        let digest = "a".repeat(64);
        let mut request = json!({
            "machine": "kniterate-7e",
            "yarn_id": "synthetic-yarn-lot",
            "material_sha256": digest,
            "needles": 8,
            "courses_per_zone": 2,
            "cam_settings": [6.0]
        });
        let result: Value =
            serde_json::from_str(&knit_swatch_json(&request.to_string()).unwrap()).unwrap();
        assert_eq!(result["qualification_template"]["material_sha256"], digest);
        assert_eq!(result["cert"]["hardware_execution_authorized"], false);
        assert!(result["kc_text"].is_string());
        assert_eq!(
            result["kcode_verification"]["hardware_execution_authorized"],
            false
        );
        assert!(result["backend_export_refusal"].is_null());
        request["material_sha256"] = json!(" ");
        assert_eq!(
            knit_swatch_json(&request.to_string()).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn flatbed_dye_optimize_orders_predicted_srgb_in_canonical_course_wale_grid() {
        // Left half crisp blue, right half crisp gold across all rows.
        // In flatbed boustrophedon knitting, odd courses traverse right-to-left along the yarn,
        // so returning raw yarn-path order would mirror odd rows horizontally!
        let mut pixels = Vec::with_capacity(36);
        for _y in 0..6 {
            for x in 0..6 {
                pixels.push(if x < 3 { [25, 95, 195] } else { [225, 175, 40] });
            }
        }
        let req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_b_circular_pooling",
            "width": 6,
            "height": 6,
            "srgb_u8": pixels,
            "grid": [4, 6],
            "is_circular": false,
            "drift_eps": 0.0,
            "drift_sigma_eta": 0.0,
            "wick_mm": 0.2,
            "max_iters": 16
        })
        .to_string();
        let out: Value = serde_json::from_str(&dye_optimize_json(&req).unwrap()).unwrap();
        assert!(out["controller_export_refusal"].is_null());
        assert_eq!(
            out["uncertainty_receipt"]["four_claims"]["color_fidelity_claimed"],
            false
        );
        assert_eq!(
            out["uncertainty_receipt"]["drift_ledger"]["topology_multiplier"],
            2.0
        );
        assert_eq!(
            out["cert"]["uncertainty_receipt_sha256"].as_str(),
            out["uncertainty_receipt"]["payload_sha256"].as_str()
        );
        // Emitted wet dye program must pre-compensate 2% axial shrinkage so dry length equals 24 * 0.010 m.
        let wet_end_m = out["program"]["segments"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["s_end_m"]
            .as_f64()
            .unwrap();
        assert!(
            ((wet_end_m * 0.98) - 0.24).abs() < 1e-6,
            "shrunk dry yarn length must match 0.24 m, got wet={wet_end_m}"
        );
        let grid = out["predicted_stitch_srgb"].as_array().unwrap();
        assert_eq!(grid.len(), 24);
        for c in 0..4 {
            let left = grid[c * 6].as_array().unwrap();
            let right = grid[c * 6 + 5].as_array().unwrap();
            let left_b_minus_r = left[2].as_i64().unwrap() - left[0].as_i64().unwrap();
            let right_b_minus_r = right[2].as_i64().unwrap() - right[0].as_i64().unwrap();
            assert!(
                left_b_minus_r > right_b_minus_r,
                "course {c} should be bluer on the left than the right (left={left:?}, right={right:?})"
            );
        }

        // Requesting Regime II optical fiducial sync on sensorless piezo-cmyk must fail fast before L-BFGS.
        let sensorless_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime2_fiducial_synced",
            "width": 6,
            "height": 6,
            "srgb_u8": pixels,
            "grid": [4, 6],
            "is_circular": false,
            "drift_eps": 0.0,
            "drift_sigma_eta": 0.0,
            "wick_mm": 0.2,
            "max_iters": 8
        })
        .to_string();
        let sensorless_err = dye_optimize_json(&sensorless_req).unwrap_err();
        assert_eq!(sensorless_err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            sensorless_err.message.contains("optical fiducial sensor"),
            "unexpected sensorless refusal: {}",
            sensorless_err.message
        );

        // Requesting the lifted `fs-transport::kernel` porous PDE works deterministically in WASM
        // and rejects invalid step counts fail-closed.
        let porous_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 8,
            "transport_model": { "model": "porous_yarn_pde", "n_steps": 4, "total_time_s": 1.0 }
        })
        .to_string();
        let porous_out: Value =
            serde_json::from_str(&dye_optimize_json(&porous_req).unwrap()).unwrap();
        assert_eq!(
            porous_out["stage1_transport_model"],
            "lifted_fs_transport_porous_pde"
        );
        assert_eq!(
            porous_out["program"]["metadata"]["stage1_transport_model"],
            "lifted_fs_transport_porous_pde"
        );
        let bad_porous_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4,
            "transport_model": { "model": "porous_yarn_pde", "n_steps": 0, "total_time_s": 1.0 }
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&bad_porous_req).unwrap_err().code,
            RefusalCode::OutOfRange
        );

        // Custom dye machine JSON + Knitout v2 text unlock Regime II & Regime III inline dancer
        // optimization in browser mode, and emit fit_claimed: false and intake event counts.
        let mut inline_machine = DyeMachineProfile::benchtop_piezo_cmyk();
        inline_machine.id = "custom-inline-piezo".into();
        inline_machine.has_optical_fiducial_sensor = true;
        inline_machine.accumulator =
            Some(ftx_pattern::dye::DancerAccumulatorSpec::standard(4.0, 2.0));
        let inline_machine_json = serde_json::to_string(&inline_machine).unwrap();
        let swatch_req = json!({
            "machine": "kniterate-7e",
            "yarn_id": "cotton-120tex",
            "needles": 8,
            "courses_per_zone": 4,
            "cam_settings": [6.0]
        })
        .to_string();
        let swatch_out: Value =
            serde_json::from_str(&knit_swatch_json(&swatch_req).unwrap()).unwrap();
        let knitout_text = swatch_out["knitout_text"].as_str().unwrap();

        let regime3_req = json!({
            "machine": "piezo-cmyk",
            "machine_json": inline_machine_json,
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime3_inline_dancer",
            "knitout_text": knitout_text,
            "knit_machine": "kniterate-7e",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        let regime3_out: Value =
            serde_json::from_str(&dye_optimize_json(&regime3_req).unwrap()).unwrap();
        assert_eq!(regime3_out["machine"], "custom-inline-piezo");
        assert_eq!(regime3_out["fit_claimed"], false);
        assert_eq!(regime3_out["hardware_execution_authorized"], false);
        assert_eq!(regime3_out["physical_dyeing_validated"], false);
        assert!(regime3_out["regime3_intake_events"].as_u64().unwrap() > 0);
        assert!(regime3_out["program"]["regime3_intake_timeline"].is_object());

        // Knitout text passed with a non-Regime-III regime must refuse fail-closed.
        let misplaced_knitout = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "knitout_text": knitout_text,
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&misplaced_knitout).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn dye_optimize_json_supports_real_knit_doc_and_sealed_drape_receipt_coupling() {
        use ftx_pattern::knit::{
            DrapeUncertaintyReceipt, ParametricPanelSpec, draft_short_row_neckline_panel,
        };
        use ftx_pattern::materials::Evidence;

        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let doc = draft_short_row_neckline_panel(
            &ParametricPanelSpec {
                name: "browser_dye_panel".to_string(),
                wearer_age_class: WearerAgeClass::Adult,
                hem_width_mm: 60.0,
                chest_width_mm: 60.0,
                length_mm: 48.0,
                armhole_depth_mm: 16.0,
                armhole_inset_total_mm: 0.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 0,
                cam_setting: 4.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
            0,
        )
        .unwrap();
        let pattern_json = serde_json::to_string(&doc).unwrap();
        let pattern_sha = doc.canonical_sha256().unwrap();
        let receipt = DrapeUncertaintyReceipt::seal(
            pattern_sha.clone(),
            "synthetic-material-sha".to_string(),
            1.18,
            0.42,
            0.05,
            0.01,
            Vec::new(),
            Evidence::Estimate,
        )
        .unwrap();
        let receipt_json = serde_json::to_string(&receipt).unwrap();

        // 1. Supplying yarn_run_id or drape_receipt_json without pattern_json must refuse.
        let orphan_run = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "yarn_run_id": 0,
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&orphan_run).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        let orphan_receipt = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "drape_receipt_json": receipt_json,
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&orphan_receipt).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // 2. Age-class conflict between request and pattern_json must refuse VerificationMismatch.
        let age_conflict = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "infant_under3",
            "regime": "regime1_a_stripes",
            "pattern_json": pattern_json,
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&age_conflict).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        // 3. Mismatched drape receipt pattern_sha256 must refuse VerificationMismatch.
        let wrong_receipt = DrapeUncertaintyReceipt::seal(
            "f".repeat(64),
            "synthetic-material-sha".to_string(),
            1.18,
            0.42,
            0.05,
            0.01,
            Vec::new(),
            Evidence::Estimate,
        )
        .unwrap();
        let bad_receipt_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "adult",
            "regime": "regime1_a_stripes",
            "pattern_json": pattern_json,
            "drape_receipt_json": serde_json::to_string(&wrong_receipt).unwrap(),
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&bad_receipt_req).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        // 4. Valid KnitDoc + sealed drape receipt couples stretch/pore, preserves exact pattern SHA,
        //    and withholds controller export for Adult without Exp-4 qualification.
        let coupled_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "adult",
            "regime": "regime1_a_stripes",
            "pattern_json": pattern_json,
            "drape_receipt_json": receipt_json,
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        let out: Value = serde_json::from_str(&dye_optimize_json(&coupled_req).unwrap()).unwrap();
        assert_eq!(out["knit_pattern_sha256"], pattern_sha);
        assert_eq!(out["is_circular"], false);
        assert!(out["target_image_sha256"].is_null());
        assert_eq!(
            out["mapped_stitches"].as_u64().unwrap() as usize,
            doc.stitches.len()
        );
        assert!((out["aspect_ratio_stretch_bound"].as_f64().unwrap() - 1.18).abs() < 1e-12);
        assert_eq!(out["program"]["name"], "browser_dye_panel");
        assert_eq!(out["program"]["yarn_id"], "merino-200tex");
        assert_eq!(out["hardware_execution_authorized"], false);
        assert_eq!(out["physical_dyeing_validated"], false);
        assert_eq!(out["fit_claimed"], false);
        assert!(out["controller_gcode"].is_null());
    }

    fn encode_test_rgba_png(width: u32, height: u32, rgba: &[[u8; 4]]) -> Vec<u8> {
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = 0xffff_ffff_u32;
            for &b in bytes {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xedb8_8320 & mask);
                }
            }
            !crc
        }
        fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(data);
            let mut crc_in = Vec::with_capacity(4 + data.len());
            crc_in.extend_from_slice(tag);
            crc_in.extend_from_slice(data);
            out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
        }
        assert_eq!(rgba.len(), (width as usize) * (height as usize));
        let mut raw = Vec::with_capacity((height as usize) * (1 + (width as usize) * 4));
        for y in 0..height as usize {
            raw.push(0); // filter type None
            for x in 0..width as usize {
                raw.extend_from_slice(&rgba[y * (width as usize) + x]);
            }
        }
        let idat = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
        push_chunk(&mut out, b"IHDR", &ihdr);
        push_chunk(&mut out, b"IDAT", &idat);
        push_chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn dye_optimize_decodes_target_image_base64_and_refuses_conflicts_or_bad_base64() {
        // 4x4 RGBA PNG: top row transparent (alpha=0), bottom 3 rows opaque cobalt/amber.
        let mut rgba = Vec::with_capacity(16);
        for y in 0..4 {
            for _x in 0..4 {
                if y == 0 {
                    rgba.push([255, 0, 0, 0]);
                } else if y < 2 {
                    rgba.push([35, 130, 185, 255]);
                } else {
                    rgba.push([215, 165, 45, 255]);
                }
            }
        }
        let png_bytes = encode_test_rgba_png(4, 4, &rgba);
        let png_sha = sha256_hex(&png_bytes);
        let png_b64 = encode_base64(&png_bytes);

        let ok_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_b_circular_pooling",
            "target_image_base64": png_b64,
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        let out: Value = serde_json::from_str(&dye_optimize_json(&ok_req).unwrap()).unwrap();
        assert_eq!(out["is_circular"], true);
        assert_eq!(out["target_image_sha256"], png_sha);
        assert_eq!(out["target_image_dimensions"], json!([4, 4]));
        assert_eq!(out["target_preview_grid"], json!([4, 4]));
        let preview = out["target_preview_srgb"].as_array().unwrap();
        assert_eq!(preview.len(), 16);
        // Transparent top row composites to neutral [220, 220, 220] in preview; opaque rows stay exact.
        assert_eq!(preview[0], json!([220, 220, 220]));
        assert_eq!(preview[4], json!([35, 130, 185]));
        assert_eq!(preview[8], json!([215, 165, 45]));
        assert_eq!(out["hardware_execution_authorized"], false);
        assert_eq!(out["physical_dyeing_validated"], false);
        assert_eq!(out["fit_claimed"], false);

        // Supplying both target_image_base64 and inline pixels must refuse InvalidDocument.
        let conflict_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "target_image_base64": png_b64,
            "width": 1,
            "height": 1,
            "srgb_u8": [[35, 130, 185]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&conflict_req).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // Non-canonical base64 padding (non-zero unused low bits) and corrupt image bytes must refuse.
        for bad_b64 in [
            "",
            "ABC",
            "AB==",
            "!!!!",
            encode_base64(b"not an image").as_str(),
        ] {
            let bad_req = json!({
                "machine": "piezo-cmyk",
                "wearer_age_class": "calibration_swatch_only",
                "regime": "regime1_a_stripes",
                "target_image_base64": bad_b64,
                "grid": [4, 4],
                "is_circular": true,
                "drift_eps": 0.002,
                "drift_sigma_eta": 0.015,
                "wick_mm": 1.5,
                "max_iters": 4
            })
            .to_string();
            assert_eq!(
                dye_optimize_json(&bad_req).unwrap_err().code,
                RefusalCode::InvalidDocument,
                "expected InvalidDocument for bad base64/image '{bad_b64}'"
            );
        }

        // Oversized base64 payload (> 2 MiB decoded) must refuse BudgetExceeded.
        let oversized_b64 = "A".repeat((MAX_TARGET_IMAGE_BYTES + 3).div_ceil(3) * 4);
        assert_eq!(
            decode_base64_strict(&oversized_b64, MAX_TARGET_IMAGE_BYTES)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );

        // Omitting both target_image_base64 and inline width/height must refuse InvalidDocument (not BudgetExceeded).
        let missing_target_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&missing_target_req).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // Oversized inline raster (> 64px) still refuses BudgetExceeded.
        let oversized_inline_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "width": 65,
            "height": 1,
            "srgb_u8": vec![[35, 130, 185]; 65],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&oversized_inline_req).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );

        // Cell-center preview downsampling on 128x128 -> 64x64 samples pixel (1, 1) for cell (0, 0).
        let mut big_pixels = vec![[10, 20, 30]; 128 * 128];
        big_pixels[128 + 1] = [200, 100, 50];
        let big_target = TargetRaster::from_opaque_srgb(128, 128, big_pixels).unwrap();
        let big_preview = build_target_image_preview(&big_target);
        assert_eq!(big_preview.dimensions, [128, 128]);
        assert_eq!(big_preview.preview_grid, [64, 64]);
        assert_eq!(big_preview.preview_srgb[0], [200, 100, 50]);
    }

    #[test]
    fn dye_optimize_fails_fast_on_optics_and_regime_hardware_before_pattern_parsing() {
        let mut five_primary = DyeMachineProfile::benchtop_piezo_cmyk();
        five_primary.id = "five-primary-rig".to_string();
        let mut extra = five_primary.primaries[0].clone();
        extra.id = "orange".to_string();
        five_primary.primaries.push(extra);
        let five_req = json!({
            "machine": "piezo-cmyk",
            "machine_json": serde_json::to_string(&five_primary).unwrap(),
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "pattern_json": "{not-json",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&five_req).unwrap_err().code,
            RefusalCode::UnqualifiedProcess
        );

        let missing_knitout_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime3_inline_dancer",
            "pattern_json": "{not-json",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&missing_knitout_req).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        let no_acc_req = json!({
            "machine": "dip-3bath",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime3_inline_dancer",
            "knitout_text": ";!knitout-2\n",
            "pattern_json": "{not-json",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&no_acc_req).unwrap_err().code,
            RefusalCode::MachineStateInfeasible
        );

        let sensorless_r2_req = json!({
            "machine": "piezo-cmyk",
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime2_fiducial_synced",
            "pattern_json": "{not-json",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": false,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&sensorless_r2_req).unwrap_err().code,
            RefusalCode::MachineStateInfeasible
        );

        // Partial and wrong-length machine K/S spectra must refuse InvalidDocument before pattern_json parsing.
        let mut partial_spec = five_primary.clone();
        partial_spec.primaries.truncate(3);
        partial_spec.primaries[0].k_spectrum = vec![1.0; 31];
        partial_spec.primaries[0].s_spectrum = vec![0.0; 31];
        let partial_req = json!({
            "machine": "piezo-cmyk",
            "machine_json": serde_json::to_string(&partial_spec).unwrap(),
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "pattern_json": "{not-json",
            "width": 2,
            "height": 2,
            "srgb_u8": [[35, 130, 185], [35, 130, 185], [215, 165, 45], [215, 165, 45]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        assert_eq!(
            dye_optimize_json(&partial_req).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // Complete 31-node K/S spectra on all 5 primaries enables 5-channel browser optimization & swatch export.
        let synth = DyeOpticsModel::synthetic_cmyk_cotton();
        for (idx, p) in five_primary.primaries.iter_mut().enumerate() {
            if idx < synth.primaries.len() {
                p.k_spectrum = synth.primaries[idx].k_unit.to_vec();
                p.s_spectrum = synth.primaries[idx].s_unit.to_vec();
            } else {
                p.k_spectrum = (0..31).map(|i| if i <= 14 { 10.0 } else { 0.3 }).collect();
                p.s_spectrum = vec![0.0; 31];
            }
        }
        let five_ks_req = json!({
            "machine": "piezo-cmyk",
            "machine_json": serde_json::to_string(&five_primary).unwrap(),
            "wearer_age_class": "calibration_swatch_only",
            "regime": "regime1_a_stripes",
            "width": 2,
            "height": 2,
            "srgb_u8": [[210, 130, 50], [210, 130, 50], [35, 130, 185], [35, 130, 185]],
            "grid": [4, 4],
            "is_circular": true,
            "drift_eps": 0.002,
            "drift_sigma_eta": 0.015,
            "wick_mm": 1.5,
            "max_iters": 4
        })
        .to_string();
        let five_out: Value =
            serde_json::from_str(&dye_optimize_json(&five_ks_req).unwrap()).unwrap();
        assert_eq!(five_out["uses_machine_spectra"], true);
        assert_eq!(
            five_out["program"]["segments"][0]["doses"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert!(
            five_out["controller_gcode"]
                .as_str()
                .unwrap()
                .contains("P4=")
        );
        assert_eq!(five_out["hardware_execution_authorized"], false);
        assert_eq!(five_out["physical_dyeing_validated"], false);
        assert_eq!(five_out["fit_claimed"], false);
    }

    #[test]
    fn panel_preview_supports_rib_kind_open_neck_colorwork_and_brother_ayab_pullover() {
        let hand = MachineProfile::hand_knit(4.0);
        let base_req = |rib_courses: u32, rib_kind: Option<&str>, texture: Option<Value>| {
            let mut req = json!({
                "machine": "hand-knit",
                "gauge": {
                    "wales_per_100mm": 22.0,
                    "courses_per_100mm": 30.0,
                    "needle_pitch_mm": hand.needle_pitch_mm,
                    "yarn_tex": 200.0,
                    "relaxed_after_wash": true
                },
                "shoulder_short_row_pairs": 2,
                "panel": {
                    "name": "open_neck_colorwork_panel",
                    "wearer_age_class": "infant_under3",
                    "hem_width_mm": 220.0,
                    "chest_width_mm": 220.0,
                    "length_mm": 180.0,
                    "armhole_depth_mm": 50.0,
                    "armhole_inset_total_mm": 0.0,
                    "neck_width_mm": 80.0,
                    "neck_depth_mm": 20.0,
                    "rib_hem_courses": rib_courses,
                    "cam_setting": 7.0,
                    "yarn_id": "merino-200tex",
                    "carrier_id": "1",
                    "has_hood_or_neck_drawstring": false
                }
            });
            if let Some(kind) = rib_kind {
                req["rib_kind"] = json!(kind);
            }
            if let Some(tex) = texture {
                req["texture"] = tex;
            }
            req.to_string()
        };

        // Non-default rib_kind without rib courses must refuse fail-closed.
        let bad_rib = knit_panel_preview_json(&base_req(0, Some("seed"), None)).unwrap_err();
        assert_eq!(bad_rib.code, RefusalCode::InvalidDocument);
        assert!(bad_rib.message.contains("rib_kind 'seed'"));

        // 2x2 rib hem + open neckline with 2 short-row pairs + infant trapped Fair Isle (default zone).
        let fi_tex = json!({
            "kind": "stranded_fair_isle",
            "secondary_carrier": "3",
            "secondary_yarn_id": "merino-contrast",
            "motif_rows": ["#.....#.", ".#.....#"],
            "tile_wales": true,
            "tile_courses": true,
            "trap_long_floats": true
        });
        let fi_out: Value = serde_json::from_str(
            &knit_panel_preview_json(&base_req(4, Some("rib_2x2"), Some(fi_tex))).unwrap(),
        )
        .unwrap();
        assert_eq!(fi_out["svg_checks_passed"], true);
        assert_eq!(fi_out["short_row_turns"], 4);
        assert_eq!(fi_out["metadata"]["rib_kind"], "rib_2x2");
        assert_eq!(fi_out["metadata"]["stitch_texture"], "stranded_fair_isle");
        assert!(
            fi_out["texture_report"]["modified_stitches"]
                .as_u64()
                .unwrap()
                > 0
        );
        let fi_doc: KnitDoc =
            serde_json::from_str(fi_out["pattern_json"].as_str().unwrap()).unwrap();
        let fi_compiled = compile_knit_doc(&fi_doc, &hand, None, None, None).unwrap();
        assert!(fi_compiled.vm_report.max_float_mm <= hand.child_float_cap_mm);

        // Horizontal stripes (2+2) on the same open-neck short-row panel also stay below shoulders.
        let stripe_tex = json!({
            "kind": "horizontal_stripes",
            "secondary_carrier": "3",
            "secondary_yarn_id": "merino-contrast",
            "primary_courses": 2,
            "secondary_courses": 2
        });
        let stripe_out: Value = serde_json::from_str(
            &knit_panel_preview_json(&base_req(4, Some("garter"), Some(stripe_tex))).unwrap(),
        )
        .unwrap();
        assert_eq!(stripe_out["metadata"]["rib_kind"], "garter");
        assert_eq!(
            stripe_out["metadata"]["stitch_texture"],
            "horizontal_stripes"
        );
        let stripe_doc: KnitDoc =
            serde_json::from_str(stripe_out["pattern_json"].as_str().unwrap()).unwrap();
        compile_knit_doc(&stripe_doc, &hand, None, None, None).unwrap();

        // Four-piece Brother KH-930 Fair Isle seamed pullover through knit_pullover_json.
        let kh930 = MachineProfile::brother_kh930_ayab();
        let pitch = kh930.needle_pitch_mm;
        let height = pitch * 0.8;
        let mat_sha = "a".repeat(64);
        let qual = KnitSwatchQualification {
            id: "wasm-ayab-pullover-qual".into(),
            material_sha256: mat_sha.clone(),
            machine_sha256: kh930.canonical_sha256().unwrap(),
            yarn_lot_id: "merino-main".into(),
            was_washed_and_blocked: true,
            wales_per_100mm: 100.0 / pitch,
            courses_per_100mm: 100.0 / height,
            thickness_mm: 2.0,
            cam_stitch_setting: 6.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: None,
            yarn_intake_drift_sigma_eta: None,
            evidence: ftx_pattern::materials::Evidence::Estimate,
            source: ftx_pattern::materials::Source {
                reference: "test:wasm-ayab-pullover".into(),
                accessed_on: "2026-12-01".into(),
                note: "Synthetic software test fixture; no physical knitting experiment.".into(),
            },
            method: "synthetic software admission".into(),
            conditioning: std::collections::BTreeMap::new(),
            allow_estimates: true,
        };
        let pullover_req = json!({
            "machine": "brother-kh930-ayab",
            "qualification_json": serde_json::to_string(&qual).unwrap(),
            "material_sha256": mat_sha,
            "gauge": {
                "wales_per_100mm": 100.0 / pitch,
                "courses_per_100mm": 100.0 / height,
                "needle_pitch_mm": pitch,
                "yarn_tex": 180.0,
                "thickness_mm": 2.0,
                "relaxed_after_wash": true
            },
            "spec": {
                "name": "wasm-ayab-fair-isle",
                "wearer_age_class": "infant_under3",
                "chest_girth_mm": 2.0 * 24.0 * pitch,
                "hem_girth_mm": 2.0 * 24.0 * pitch,
                "body_length_mm": 20.0 * height,
                "armhole_depth_mm": 10.0 * height,
                "sleeve_length_mm": 16.0 * height,
                "cuff_girth_mm": 16.0 * pitch,
                "neck_width_mm": 8.0 * pitch,
                "front_neck_depth_mm": 0.0,
                "back_neck_depth_mm": 0.0,
                "body_rib_courses": 0,
                "cuff_rib_courses": 0,
                "body_texture": {
                    "kind": "stranded_fair_isle",
                    "secondary_carrier": "B",
                    "secondary_yarn_id": "merino-contrast",
                    "motif_rows": ["#......#", ".#....#."],
                    "tile_wales": true,
                    "tile_courses": true,
                    "trap_long_floats": true
                },
                "cam_setting": 6.0,
                "yarn_id": "merino-main",
                "carrier_id": "A",
                "max_seam_length_mismatch_mm": 0.01,
                "has_hood_or_neck_drawstring": false
            }
        })
        .to_string();
        let pullover_out: Value =
            serde_json::from_str(&knit_pullover_json(&pullover_req).unwrap()).unwrap();
        assert_eq!(pullover_out["machine"], "brother-kh930-ayab");
        assert_eq!(pullover_out["seam_count"], 10);
        assert_eq!(pullover_out["backend_export_refusals"], json!({}));
        assert_eq!(pullover_out["hardware_execution_authorized"], false);
        assert_eq!(pullover_out["fit_claimed"], false);
        let file_names: Vec<&str> = pullover_out["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["name"].as_str())
            .collect();
        for role in ["front", "back", "left_sleeve", "right_sleeve"] {
            assert!(file_names.contains(&format!("{role}/pattern_ayab.png").as_str()));
            assert!(file_names.contains(&format!("{role}/ayab_session_checklist.json").as_str()));
        }
    }

    #[test]
    fn panel_preview_fair_isle_with_plain_rows_before_split_compiles_cleanly() {
        let profile = resolve_knit_machine("hand-knit").unwrap();
        for neck_depth in [32.0, 36.0, 40.0, 44.0] {
            let req = json!({
                "machine": "hand-knit",
                "created": "2026-12-03T15:30",
                "gauge": {
                    "wales_per_100mm": 25.0,
                    "courses_per_100mm": 25.0,
                    "needle_pitch_mm": profile.needle_pitch_mm,
                    "yarn_tex": 200.0,
                    "thickness_mm": 2.0,
                    "relaxed_after_wash": true
                },
                "panel": {
                    "name": "nordic-front",
                    "wearer_age_class": "child3_to14",
                    "hem_width_mm": 200.0,
                    "chest_width_mm": 200.0,
                    "length_mm": 160.0,
                    "armhole_depth_mm": 60.0,
                    "armhole_inset_total_mm": 20.0,
                    "neck_width_mm": 80.0,
                    "neck_depth_mm": neck_depth,
                    "rib_hem_courses": 0,
                    "cam_setting": 7.0,
                    "yarn_id": "merino-main",
                    "carrier_id": "1",
                    "has_hood_or_neck_drawstring": false
                },
                "texture": {
                    "kind": "stranded_fair_isle",
                    "secondary_carrier": "6",
                    "secondary_yarn_id": "merino-contrast",
                    "motif_rows": ["........", ".#.#.#.#", "#.#.#.#.", "........"],
                    "tile_wales": true,
                    "tile_courses": true,
                    "trap_long_floats": true
                }
            })
            .to_string();
            let out: Value = serde_json::from_str(&knit_panel_preview_json(&req).unwrap()).unwrap();
            let doc: KnitDoc = serde_json::from_str(out["pattern_json"].as_str().unwrap()).unwrap();
            let split: u32 = doc.metadata["shoulder_start_course"].parse().unwrap();
            let two_color: std::collections::BTreeSet<u32> = doc
                .stitches
                .iter()
                .filter(|st| st.course < split && st.yarn_id == "merino-contrast")
                .map(|st| st.course)
                .collect();
            assert!(two_color.len() >= 2 && two_color.len().is_multiple_of(2));
            let notes: Vec<&str> = out["texture_report"]["notes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect();
            assert!(
                notes
                    .iter()
                    .any(|n| n.contains(&format!("split shoulders beginning at course {split}"))),
                "expected split-shoulder scope note, got {notes:?}"
            );
            compile_knit_doc(&doc, &profile, None, None, None)
                .unwrap_or_else(|e| panic!("neck_depth={neck_depth} compile failed: {e}"));
        }

        // Supplying texture_zone without texture must refuse fail-closed (matching knit_outline_json).
        let orphan = json!({
            "machine": "hand-knit",
            "created": "2026-12-03T15:30",
            "gauge": {
                "wales_per_100mm": 25.0,
                "courses_per_100mm": 25.0,
                "needle_pitch_mm": profile.needle_pitch_mm,
                "yarn_tex": 200.0,
                "thickness_mm": 2.0,
                "relaxed_after_wash": true
            },
            "panel": {
                "name": "orphan-zone",
                "wearer_age_class": "child3_to14",
                "hem_width_mm": 200.0,
                "chest_width_mm": 200.0,
                "length_mm": 160.0,
                "armhole_depth_mm": 60.0,
                "armhole_inset_total_mm": 20.0,
                "neck_width_mm": 80.0,
                "neck_depth_mm": 36.0,
                "rib_hem_courses": 0,
                "cam_setting": 7.0,
                "yarn_id": "merino-main",
                "carrier_id": "1",
                "has_hood_or_neck_drawstring": false
            },
            "texture_zone": {"start_course": 2, "end_course": 10}
        })
        .to_string();
        let err = knit_panel_preview_json(&orphan).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(
            err.message.contains("texture_zone requires a texture"),
            "{err}"
        );
    }
}
