//! `ftx knit` and `ftx dye` subcommands (`FTX-K17`):
//! - `ftx knit swatch` — hard-capped `CalibrationSwatchOnly` kit (`.k`, AYAB, CYC SVG/PDF, cert, template)
//! - `ftx knit draft` — measured flat panel or shaped torso tube with child-safety gates
//! - `ftx knit verify` — 7-check V-bed VM & child-safety verifier for any `ftx-knit/1` document
//! - `ftx knit inspect` — gauge dimensions, complete yarn estimates and machine admission
//! - `ftx knit export` — recompile and export a saved document with its current qualification
//! - `ftx knit pullover` — four-piece garment with checked manual seam assembly
//! - `ftx knit shape` — source-bound annular shell to verified knit program
//! - `ftx knit poincloux` — published sliding-swatch comparison or explicitly unvalidated legacy surrogate
//! - `ftx dye optimize` — 4-stage radiometric KM + Sobol-CVaR Bertsekas L-BFGS + 5-regime Pareto
//! - `ftx dye verify` — physical dye-rig Capstan/dwell/Tg/accumulator/fastness verifier + `.csv`/`.gcode`/cert

mod body_draft;
mod outline;
mod shape;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ftx_body::knit_shell::{
    AnnyAnatomicalShell, AnnyKnitShell, anatomical_shell_json, body_mesh_sha256,
    validate_ease_profile,
};
use ftx_body::{
    BodyFrames, clothing_collider, clothing_skin_with_hands, displayed_skin, skin_mesh,
};
use ftx_core::receipt::sha256_hex;
use ftx_core::shaping::{EaseProfile, EaseShellMesh, KnitShellRegion, ShapingSurface};
use ftx_core::{Refusal, RefusalCode, TargetRaster};
use ftx_drape::cloth::local_patch_audit::{LocalPatchAuditConfig, audit_flagged_patch};
use ftx_drape::dye::{
    CapillaryTransportConfig, DriftParameters, DyeInverseConfig, DyeOpticsModel,
    DyeUncertaintyContext, KnitStitchMap, Stage1TransportModel, StitchMapBudget,
    knit_doc_to_stitch_map as shared_knit_doc_to_stitch_map,
    optimize_yarn_dye_program_with_transport, rank_five_regime_pareto,
    select_dye_yarn_run as shared_select_dye_yarn_run, srgb_u8_to_xyz_d65,
    stretch_and_pore_from_drape_receipt,
};
use ftx_drape::knit::{
    KnitDrapeOptions, PoinclouxParams, audit_solver_knit_patch, drape_knit_doc_with_nedo,
    mesh_knit_doc, poincloux_uniaxial_curve,
};
use ftx_export::dye::{export_exp4_bleed_swatch_kit, verify_and_export_dye_program_with_receipt};
use ftx_export::knit::{
    check_hand_knit_pdf, check_hand_knit_svg, export_brother_ayab, export_calibration_swatch_kit,
    export_hand_knit_document, export_knit_document, export_kniterate_kc, export_knitout_v2,
    export_seamed_pullover, export_tier_b_vendor_handoff, refuse_proprietary_binary_target,
    verify_knitout_v2_readback,
};
use ftx_pattern::dye::{
    DyeMachineProfile, DyePlanUncertaintyReceipt, DyeingRegime, YarnDyeProgram,
    YarnDyeingQualification,
};
use ftx_pattern::knit::{
    AutoKnitConfig, BranchedPulloverSpec, CableGroup, CalibrationSwatchCaps, CarrierId,
    DrapeUncertaintyReceipt, GaugeSpec, KnitDoc, KnitInspectOptions, KnitSafetyContext,
    KnitSwatchQualification, MachineBackendKind, MachineProfile, ParametricPanelSpec,
    RaglanPulloverSpec, RibKind, SeamedPulloverSpec, StitchTexture, TextureZone, WearerAgeClass,
    apply_cable_crossings, apply_stitch_texture, compile_knit_doc, draft_autoknit_from_shell,
    draft_branched_raglan_pullover, draft_connected_neckline_panel, draft_seamed_pullover,
    draft_seamless_raglan_tube, draft_short_row_neckline_panel, format_knit_inspection_text,
    inspect_knit_doc,
};
use ftx_pattern::{
    material_catalog::{
        ResolvedMaterial, Selection as MaterialSelection, rve_import::import_rve_card_json,
    },
    textile_import::resolve_fabric,
};
use ftx_trace::raster::load_target_raster_with_limit;
use serde_json::{Value, json};

use super::{
    Args, bad_input, body_source, current_measurements, export, known_options, obj,
    pose_fitted_body, read_json, required, reserve_drape_output, reserve_output, workspace,
    write_drape_output,
};

const MAX_KNIT_FILE_BYTES: u64 = 64 * 1024 * 1024;
const SWATCH_MATERIAL_PLACEHOLDER: &str = "unmeasured-yarn-lot-placeholder";

/// Boolean flags accepted by `ftx knit` and `ftx dye` without a following value.
pub(super) const BOOLEAN_OPTIONS: &[&str] = &[
    "circular",
    "has-drawstring",
    "allow-proprietary-binary",
    "strict-knitout",
    "allow-negative-ease",
    "connected-increases",
    "trap-floats",
    "no-tile-wales",
    "no-tile-courses",
    "allow-excess-girth-residual",
];

fn parse_machine(id: &str) -> Result<MachineProfile, Refusal> {
    MachineProfile::from_id(id).ok_or_else(|| {
        bad_input(format!(
            "unknown --machine '{id}' (expected kniterate-7e, brother-kh930, brother-kh270, generic-vbed-12e, generic-slider-12e, shima-12e, stoll-12e, hand-knit, or hand-knit-<pitch>mm)"
        ))
    })
}

fn default_cam_setting(profile: &MachineProfile) -> f64 {
    let mid = 0.5 * (profile.cam_setting_range[0] + profile.cam_setting_range[1]);
    if profile.backend_kind == MachineBackendKind::KniterateKc {
        mid.floor()
    } else {
        mid
    }
}

fn parse_dye_machine(id: &str) -> Result<DyeMachineProfile, Refusal> {
    match id {
        "piezo-cmyk" | "benchtop-piezo-cmyk-v1" => Ok(DyeMachineProfile::benchtop_piezo_cmyk()),
        "dip-3bath" | "multi-bath-dip-v1" => Ok(DyeMachineProfile::multi_bath_dip_rig()),
        _ => Err(bad_input(format!(
            "unknown --machine '{id}' (expected piezo-cmyk or dip-3bath)"
        ))),
    }
}

fn parse_age_class(raw: &str) -> Result<WearerAgeClass, Refusal> {
    match raw {
        "infant" | "infant_under3" => Ok(WearerAgeClass::InfantUnder3),
        "child" | "child3_to14" | "child_3_to_14" => Ok(WearerAgeClass::Child3To14),
        "adult" => Ok(WearerAgeClass::Adult),
        "swatch" | "calibration_swatch_only" => Ok(WearerAgeClass::CalibrationSwatchOnly),
        _ => Err(bad_input(format!(
            "invalid --age-class '{raw}' (expected infant, child, adult, or swatch)"
        ))),
    }
}

fn parse_regime(raw: &str) -> Result<DyeingRegime, Refusal> {
    match raw {
        "stripes" | "1a" | "regime1_a_stripes" => Ok(DyeingRegime::Regime1AStripes),
        "pooling" | "1b" | "regime1_b_circular_pooling" => {
            Ok(DyeingRegime::Regime1BCircularPooling)
        }
        "fiducial" | "2" | "regime2_fiducial_synced" => Ok(DyeingRegime::Regime2FiducialSynced),
        "inline" | "3" | "regime3_inline_dancer" => Ok(DyeingRegime::Regime3InlineDancer),
        "jacquard" | "4" | "regime4_multi_carrier_jacquard" => {
            Ok(DyeingRegime::Regime4MultiCarrierJacquard)
        }
        _ => Err(bad_input(format!(
            "invalid --regime '{raw}' (expected stripes, pooling, fiducial, inline, or jacquard)"
        ))),
    }
}

fn opt_f64(args: &Args, key: &str, default: f64) -> Result<f64, Refusal> {
    match args.options.get(key) {
        Some(v) => v
            .parse::<f64>()
            .map_err(|_| bad_input(format!("--{key} must be a number, got '{v}'"))),
        None => Ok(default),
    }
}

fn opt_u32(args: &Args, key: &str, default: u32) -> Result<u32, Refusal> {
    match args.options.get(key) {
        Some(v) => v
            .parse::<u32>()
            .map_err(|_| bad_input(format!("--{key} must be an integer, got '{v}'"))),
        None => Ok(default),
    }
}

fn write_file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<(), Refusal> {
    workspace::write_new(&dir.join(name), bytes)
}

fn preflight_new_file_output(raw_out: &str, subcommand: &str) -> Result<PathBuf, Refusal> {
    if raw_out.trim().is_empty() {
        return Err(bad_input(format!(
            "`ftx knit {subcommand}` --out must not be empty"
        )));
    }
    let path = PathBuf::from(raw_out);
    if crate::round::has_trailing_dir_syntax(&path) || path.file_name().is_none() {
        return Err(bad_input(format!(
            "{}: --out must name a new regular file",
            path.display()
        )));
    }
    match crate::round::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() || m.is_dir() => Err(bad_input(format!(
            "{}: --out must name a new regular file",
            path.display()
        ))),
        Ok(_) => Err(workspace::io_error(
            &path,
            std::io::Error::new(std::io::ErrorKind::AlreadyExists, "file already exists"),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(e) => Err(workspace::io_error(&path, e)),
    }
}

fn write_new_file_output(path: &std::path::Path, bytes: &[u8]) -> Result<String, Refusal> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        crate::make_dir(parent)?;
    }
    workspace::write_new(path, bytes)?;
    Ok(path.display().to_string())
}

fn read_utf8(path: &std::path::Path, label: &str) -> Result<String, Refusal> {
    let bytes = crate::read_regular_bounded(path, MAX_KNIT_FILE_BYTES, label)?;
    String::from_utf8(bytes).map_err(|e| bad_input(format!("{}: {e}", path.display())))
}

fn read_knit_qualification(args: &Args) -> Result<Option<KnitSwatchQualification>, Refusal> {
    args.options
        .get("qual")
        .map(|path| {
            let txt = read_utf8(&PathBuf::from(path), "knit swatch qualification")?;
            serde_json::from_str(&txt)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))
        })
        .transpose()
}

fn expected_knit_material(args: &Args) -> Result<Option<&str>, Refusal> {
    match args.options.get("material-sha256") {
        Some(value) if value.trim().is_empty() => Err(bad_input(
            "--material-sha256 must identify the selected source material",
        )),
        Some(value) => Ok(Some(value.as_str())),
        None => Ok(None),
    }
}

fn no_extra_positional(args: &Args, expected: usize, usage: &str) -> Result<(), Refusal> {
    if args.positional.len() != expected {
        return Err(bad_input(format!("usage: {usage}")));
    }
    Ok(())
}

/// Dispatches the native knitting workflows and read-only pattern inspection.
pub(super) fn cmd_knit(args: &Args) -> Result<(Value, i32, String), Refusal> {
    match args.positional.get(1).map(String::as_str) {
        Some("swatch") => cmd_knit_swatch(args),
        Some("draft") => cmd_knit_draft(args),
        Some("measured") => body_draft::cmd_knit_measured(args),
        Some("outline") => outline::cmd_knit_outline(args),
        Some("pullover") => cmd_knit_pullover(args),
        Some("shape") if args.positional.len() > 2 || args.options.contains_key("config") => {
            shape::cmd_knit_shape(args)
        }
        Some("shape") => cmd_knit_shape(args),
        Some("verify") => cmd_knit_verify(args),
        Some("surface") => cmd_knit_surface(args),
        Some("inspect") => cmd_knit_inspect(args),
        Some("texture") => cmd_knit_texture(args),
        Some("export") => cmd_knit_export(args),
        Some("shell") => crate::knit_shell::cmd_knit_shell(args),
        Some("poincloux") => cmd_knit_poincloux(args),
        Some("import-rve") => cmd_knit_import_rve(args),
        _ => Err(bad_input(
            "expected `ftx knit swatch|draft|measured|pullover|outline|shape|verify|surface|inspect|texture|export|shell|poincloux|import-rve`",
        )),
    }
}

fn cmd_knit_swatch(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit swatch",
        &[
            "machine",
            "yarn",
            "needles",
            "courses-per-zone",
            "cams",
            "material-sha256",
            "created",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        2,
        "ftx knit swatch --out NEW_DIR [--machine ID] [--yarn ID] [--needles N] [--courses-per-zone N] [--cams A,B] [--created YYYY-MM-DDTHH:MM]",
    )?;
    let machine_id = args
        .options
        .get("machine")
        .map(String::as_str)
        .unwrap_or("kniterate-7e");
    let profile = parse_machine(machine_id)?;
    let yarn_id = args
        .options
        .get("yarn")
        .map(String::as_str)
        .unwrap_or("merino-200tex");
    let needles = opt_u32(args, "needles", 40)?;
    let courses_per_zone = opt_u32(args, "courses-per-zone", 20)?;
    let cams: Vec<f64> = match args.options.get("cams") {
        Some(s) => {
            let parsed = s
                .split(',')
                .map(|tok| {
                    let v = tok
                        .trim()
                        .parse::<f64>()
                        .map_err(|_| bad_input(format!("invalid cam setting '{tok}'")))?;
                    Refusal::finite("cam setting", v)?;
                    Ok(v)
                })
                .collect::<Result<Vec<_>, Refusal>>()?;
            if parsed.is_empty() {
                return Err(bad_input("--cams must list at least one cam setting"));
            }
            parsed
        }
        // Choose representable defaults; explicit --cams values above remain unchanged.
        None if profile.backend_kind == MachineBackendKind::KniterateKc => vec![5.0, 8.0],
        None => [0.35, 0.55]
            .into_iter()
            .map(|fraction| {
                let setting = profile.cam_setting_range[0]
                    + fraction * (profile.cam_setting_range[1] - profile.cam_setting_range[0]);
                (setting * 10.0).round() / 10.0
            })
            .collect(),
    };
    let created = match args.options.get("created") {
        Some(c) => c.clone(),
        None => export::utc_minute()?,
    };
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx knit swatch` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "knit swatch")?;

    let material_sha256 = expected_knit_material(args)?.unwrap_or(SWATCH_MATERIAL_PLACEHOLDER);
    let kit = export_calibration_swatch_kit(
        &profile,
        yarn_id,
        material_sha256,
        needles,
        courses_per_zone,
        &cams,
    )?;
    let compiled = compile_knit_doc(&kit.doc, &profile, None, Some(material_sha256), None)?;
    if compiled.cert.cert_sha256 != kit.knitout.cert.cert_sha256 {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "calibration swatch kit certificate digest disagreed with compiled bundle",
        ));
    }
    let hand = export_hand_knit_document(&kit.doc, &created)?;
    let svg_checks = check_hand_knit_svg(&hand.svg_text, "swatch_chart.svg");
    let pdf_checks = check_hand_knit_pdf(&hand.pdf_bytes, "swatch_chart.pdf");
    if !svg_checks.iter().all(|c| c.ok) || !pdf_checks.iter().all(|c| c.ok) {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "hand-knit chart acceptance check failed",
        ));
    }
    // Prepare all backend outputs and serialized JSON before reserving --out so failures leave no partial directory.
    let doc_json = serde_json::to_string_pretty(&kit.doc)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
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
    let handoff = if profile.backend_kind.is_opaque_proprietary() {
        let fmt = match profile.backend_kind {
            MachineBackendKind::ShimaSeikiHandoff => ".dat",
            MachineBackendKind::StollHandoff => "SINTRAL",
            _ => "proprietary",
        };
        Some(export_tier_b_vendor_handoff(&compiled, &profile, fmt)?)
    } else {
        None
    };

    reserve_output(&out_dir, "knit swatch")?;
    let mut files = vec![
        "swatch.knit.json".to_string(),
        "swatch.k".to_string(),
        "cert.json".to_string(),
        "qualification_template.json".to_string(),
        "swatch_chart.svg".to_string(),
        "swatch_chart.pdf".to_string(),
        "swatch_instructions.txt".to_string(),
    ];
    write_file(&out_dir, "swatch.knit.json", doc_json.as_bytes())?;
    write_file(&out_dir, "swatch.k", kit.knitout.knitout_text.as_bytes())?;
    write_file(&out_dir, "cert.json", kit.knitout.cert_json.as_bytes())?;
    write_file(
        &out_dir,
        "qualification_template.json",
        kit.qualification_template_json.as_bytes(),
    )?;
    write_file(&out_dir, "swatch_chart.svg", hand.svg_text.as_bytes())?;
    write_file(&out_dir, "swatch_chart.pdf", &hand.pdf_bytes)?;
    write_file(
        &out_dir,
        "swatch_instructions.txt",
        hand.instructions_text.as_bytes(),
    )?;

    if let Some(kc) = &kc {
        write_file(&out_dir, "swatch.kc", kc.kc_text.as_bytes())?;
        let verification = serde_json::to_vec_pretty(&kc.verification)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        write_file(&out_dir, "kcode_verification.json", &verification)?;
        files.push("swatch.kc".to_string());
        files.push("kcode_verification.json".to_string());
    } else if let Some(ayab) = ayab {
        write_file(&out_dir, "swatch_ayab.png", &ayab.png_bytes)?;
        write_file(
            &out_dir,
            "ayab_session_checklist.json",
            ayab.checklist_json.as_bytes(),
        )?;
        write_file(
            &out_dir,
            "ayab_instructions.txt",
            ayab.instructions_text.as_bytes(),
        )?;
        write_file(&out_dir, "ayab_schedule.csv", ayab.schedule_csv.as_bytes())?;
        files.push("swatch_ayab.png".to_string());
        files.push("ayab_session_checklist.json".to_string());
        files.push("ayab_instructions.txt".to_string());
        files.push("ayab_schedule.csv".to_string());
    } else if let Some(handoff) = handoff {
        write_file(
            &out_dir,
            "vendor_handoff_manifest.json",
            handoff.manifest_json.as_bytes(),
        )?;
        files.push("vendor_handoff_manifest.json".to_string());
    }

    let conversion_notice = backend_export_refusal
        .as_ref()
        .map_or_else(String::new, |refusal| {
            format!("\nMachine conversion required: {}", refusal.message)
        });
    let result = json!({
        "machine": profile.id,
        "wearer_age_class": "calibration_swatch_only",
        "out_dir": out_dir.display().to_string(),
        "files": files,
        "knitout_sha256": kit.knitout.knitout_sha256,
        "kcode_verification": kc.as_ref().map(|bundle| &bundle.verification),
        "cert_sha256": kit.knitout.cert.cert_sha256,
        "backend_export_refusal": backend_export_refusal,
        "machine_executable": false,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
    });
    let text = format!(
        "Generated CalibrationSwatchOnly kit for {} in {} ({} files; hardware_execution_authorized=false){conversion_notice}",
        profile.id,
        out_dir.display(),
        files.len()
    );
    Ok((result, 0, text))
}

fn body_readings_mm(
    description: &serde_json::Map<String, Value>,
) -> Option<&serde_json::Map<String, Value>> {
    description.get("readings_mm").and_then(Value::as_object)
}

fn reading_or(readings: Option<&serde_json::Map<String, Value>>, key: &str, fallback: f64) -> f64 {
    readings
        .and_then(|m| m.get(key))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(fallback)
}

fn cmd_knit_draft(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit draft",
        &[
            "style",
            "machine",
            "allow-proprietary-binary",
            "age-class",
            "measurements",
            "body-fit",
            "model",
            "pose",
            "skinning",
            "thumb-pose",
            "wales",
            "courses",
            "yarn-tex",
            "thickness-mm",
            "yarn",
            "cam",
            "has-drawstring",
            "name",
            "width-mm",
            "chest-mm",
            "length-mm",
            "armhole-mm",
            "armhole-inset-mm",
            "neck-mm",
            "neck-depth-mm",
            "shoulder-short-row-pairs",
            "connected-increases",
            "rib-courses",
            "rib-kind",
            "back-neck-short-rows",
            "yoke-mm",
            "collar-rib",
            "sleeve-cuff-mm",
            "upper-arm-mm",
            "sleeve-length-mm",
            "cuff-rib",
            "cables",
            "qual",
            "material-sha256",
            "drape-receipt",
            "created",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        2,
        "ftx knit draft --age-class infant|child|adult --out NEW_DIR [--style panel|tube|pullover|rib] [--measurements M] [--body-fit REPORT] [--machine ID] [--qual SWATCH.json --material-sha256 SOURCE_DIGEST]",
    )?;
    let style = args
        .options
        .get("style")
        .map(String::as_str)
        .unwrap_or("panel");
    if !matches!(style, "panel" | "tube" | "raglan" | "pullover" | "rib") {
        return Err(bad_input(format!(
            "unknown --style '{style}' (expected panel, tube, pullover, or rib; raglan is a legacy tube alias)"
        )));
    }
    let machine_id = args
        .options
        .get("machine")
        .map(String::as_str)
        .unwrap_or("kniterate-7e");
    let profile = parse_machine(machine_id)?;
    if args.options.contains_key("allow-proprietary-binary") {
        refuse_proprietary_binary_target(&profile, "proprietary_binary")?;
    }
    let age_str = args.options.get("age-class").ok_or_else(|| {
        bad_input("`ftx knit draft` requires explicit --age-class infant|child|adult")
    })?;
    let wearer_age_class = parse_age_class(age_str)?;
    let qual = read_knit_qualification(args)?;
    let expected_material_sha256 = expected_knit_material(args)?;
    let default_gauge = profile.default_uncalibrated_gauge();
    let wales_per_100mm = opt_f64(
        args,
        "wales",
        qual.as_ref()
            .map_or(default_gauge.wales_per_100mm, |q| q.wales_per_100mm),
    )?;
    let courses_per_100mm = opt_f64(
        args,
        "courses",
        qual.as_ref()
            .map_or(default_gauge.courses_per_100mm, |q| q.courses_per_100mm),
    )?;
    let yarn_tex = args
        .options
        .get("yarn-tex")
        .map(|s| {
            let v = s
                .parse::<f64>()
                .map_err(|_| bad_input(format!("--yarn-tex must be a number, got '{s}'")))?;
            Refusal::finite("yarn-tex", v)?;
            if v <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    "--yarn-tex must be positive",
                ));
            }
            Ok(v)
        })
        .transpose()?;
    let gauge = GaugeSpec {
        wales_per_100mm,
        courses_per_100mm,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex,
        thickness_mm: Some(opt_f64(
            args,
            "thickness-mm",
            qual.as_ref().map_or(2.0, |q| q.thickness_mm),
        )?),
        relaxed_after_wash: qual.as_ref().is_some_and(|q| q.was_washed_and_blocked),
    };
    let yarn_id = args.options.get("yarn").cloned().unwrap_or_else(|| {
        qual.as_ref()
            .map_or_else(|| "unspecified-yarn".to_string(), |q| q.yarn_lot_id.clone())
    });
    let cam = opt_f64(
        args,
        "cam",
        qual.as_ref()
            .map_or_else(|| default_cam_setting(&profile), |q| q.cam_stitch_setting),
    )?;
    let has_drawstring = args.options.contains_key("has-drawstring");
    let shoulder_short_row_pairs = opt_u32(args, "shoulder-short-row-pairs", 0)?;
    let connected_increases = args.options.contains_key("connected-increases");
    if connected_increases && style != "panel" {
        return Err(bad_input("--connected-increases requires --style panel"));
    }
    if shoulder_short_row_pairs != 0 && style != "panel" {
        return Err(bad_input(
            "--shoulder-short-row-pairs requires --style panel",
        ));
    }

    if style != "panel"
        && [
            "width-mm",
            "armhole-mm",
            "armhole-inset-mm",
            "neck-depth-mm",
        ]
        .iter()
        .any(|key| args.options.contains_key(*key))
    {
        return Err(bad_input(
            "panel shaping options (--width-mm, --armhole-mm, --armhole-inset-mm, --neck-depth-mm) require --style panel",
        ));
    }
    if style == "panel"
        && ["yoke-mm", "collar-rib", "back-neck-short-rows"]
            .iter()
            .any(|key| args.options.contains_key(*key))
    {
        return Err(bad_input(
            "tubular options (--yoke-mm, --collar-rib, --back-neck-short-rows) apply only to tubular styles (tube, raglan, pullover, rib)",
        ));
    }
    if style != "pullover"
        && [
            "sleeve-cuff-mm",
            "upper-arm-mm",
            "sleeve-length-mm",
            "cuff-rib",
        ]
        .iter()
        .any(|key| args.options.contains_key(*key))
    {
        return Err(bad_input(
            "sleeve dimensions and --cuff-rib require --style pullover",
        ));
    }
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx knit draft` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "knit draft")?;
    let prepared_body =
        if args.options.contains_key("measurements") || args.options.contains_key("body-fit") {
            let meas = args
                .options
                .get("measurements")
                .map(|p| read_json(p).and_then(|(v, _)| current_measurements(v)))
                .transpose()?;
            Some(body_source::prepare_bound(args, meas.as_ref(), None)?)
        } else {
            None
        };
    let readings = prepared_body
        .as_ref()
        .and_then(|b| body_readings_mm(&b.description));
    let body_chest_girth_mm = reading_or(readings, "chest", 560.0);
    let body_stature_mm = reading_or(readings, "stature", 950.0);
    let body_torso_len_mm = reading_or(
        readings,
        "back_neck_to_waist",
        (0.25 * body_stature_mm).max(160.0),
    );
    let body_arm_len_mm = reading_or(readings, "arm_length", 200.0);
    let body_upper_arm_mm = reading_or(readings, "upper_arm", 220.0);
    let body_wrist_mm = reading_or(readings, "wrist", 150.0);

    let mut doc = match style {
        "panel" => {
            let rib_kind = args
                .options
                .get("rib-kind")
                .map(|raw| RibKind::parse(raw))
                .transpose()?
                .unwrap_or_default();
            let manual_brother_ayab = profile.backend_kind == MachineBackendKind::BrotherAyab
                && !profile.automated_carriage_control;
            let panel_chest_default = if readings.is_some() {
                0.5 * body_chest_girth_mm + 15.0
            } else {
                280.0
            };
            let panel_hem_default = if manual_brother_ayab {
                panel_chest_default
            } else if readings.is_some() {
                (panel_chest_default - 20.0).max(120.0)
            } else {
                260.0
            };
            let panel_len_default = if readings.is_some() {
                body_torso_len_mm
            } else {
                320.0
            };
            let spec = ParametricPanelSpec {
                name: args
                    .options
                    .get("name")
                    .cloned()
                    .unwrap_or_else(|| "knitted_panel".to_string()),
                wearer_age_class,
                hem_width_mm: opt_f64(args, "width-mm", panel_hem_default)?,
                chest_width_mm: opt_f64(args, "chest-mm", panel_chest_default)?,
                length_mm: opt_f64(args, "length-mm", panel_len_default)?,
                armhole_depth_mm: opt_f64(
                    args,
                    "armhole-mm",
                    if manual_brother_ayab { 0.0 } else { 110.0 },
                )?,
                armhole_inset_total_mm: opt_f64(
                    args,
                    "armhole-inset-mm",
                    if manual_brother_ayab { 0.0 } else { 35.0 },
                )?,
                neck_width_mm: opt_f64(args, "neck-mm", 0.0)?,
                neck_depth_mm: opt_f64(args, "neck-depth-mm", 0.0)?,
                rib_hem_courses: opt_u32(
                    args,
                    "rib-courses",
                    if profile.has_back_bed && !manual_brother_ayab {
                        8
                    } else {
                        0
                    },
                )?,
                cam_setting: cam,
                yarn_id,
                carrier_id: profile.carrier_ids[0].clone(),
                has_hood_or_neck_drawstring: has_drawstring,
            };
            if spec.rib_hem_courses == 0 && rib_kind != RibKind::Rib1x1 {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("rib_kind '{}' requires --rib-courses > 0", rib_kind.name()),
                )
                .repair("supply --rib-courses > 0 or omit --rib-kind"));
            }
            let mut panel_doc = if connected_increases {
                draft_connected_neckline_panel(&spec, &gauge, &profile, shoulder_short_row_pairs)?
            } else {
                draft_short_row_neckline_panel(&spec, &gauge, &profile, shoulder_short_row_pairs)?
            };
            if rib_kind != RibKind::Rib1x1 && spec.rib_hem_courses > 0 {
                let rib_tex = match rib_kind {
                    RibKind::Rib1x1 => StitchTexture::Rib1x1,
                    RibKind::Rib2x2 => StitchTexture::Rib2x2,
                    RibKind::Garter => StitchTexture::Garter,
                    RibKind::Seed => StitchTexture::Seed,
                };
                let rib_zone = TextureZone {
                    start_course: Some(1),
                    end_course: Some(spec.rib_hem_courses),
                    start_wale: None,
                    end_wale: None,
                    preserve_selvedge_wales: 0,
                };
                panel_doc = apply_stitch_texture(&panel_doc, &rib_tex, &rib_zone, &profile)?.doc;
                panel_doc.metadata.remove("stitch_texture");
                panel_doc
                    .metadata
                    .insert("rib_kind".to_string(), rib_kind.name().to_string());
            }
            panel_doc
        }
        "tube" | "raglan" | "pullover" | "rib" => {
            let chest_default = if readings.is_some() {
                body_chest_girth_mm + 24.0
            } else {
                560.0
            };
            let neck_default = if readings.is_some() {
                (0.5 * body_chest_girth_mm).clamp(180.0, chest_default - 20.0)
            } else {
                280.0
            };
            let len_default = if readings.is_some() {
                (body_torso_len_mm * 0.65).max(80.0)
            } else {
                200.0
            };
            let default_rib = if style == "rib" { 8 } else { 0 };
            let rib_kind = args
                .options
                .get("rib-kind")
                .map(|raw| RibKind::parse(raw))
                .transpose()?
                .unwrap_or_default();
            let back_neck_short_row_pairs = opt_u32(args, "back-neck-short-rows", 0)?;
            let torso = RaglanPulloverSpec {
                name: args.options.get("name").cloned().unwrap_or_else(|| {
                    match style {
                        "pullover" => "branched_raglan_pullover",
                        "rib" => "ribbed_knit_tube",
                        _ => "shaped_torso_tube",
                    }
                    .to_string()
                }),
                wearer_age_class,
                neck_girth_mm: opt_f64(args, "neck-mm", neck_default)?,
                chest_girth_mm: opt_f64(args, "chest-mm", chest_default)?,
                yoke_depth_mm: opt_f64(args, "yoke-mm", 120.0)?,
                body_length_below_arm_mm: opt_f64(args, "length-mm", len_default)?,
                collar_rib_courses: opt_u32(args, "collar-rib", default_rib)?,
                hem_rib_courses: opt_u32(args, "rib-courses", default_rib)?,
                rib_kind,
                back_neck_short_row_pairs,
                cam_setting: cam,
                yarn_id,
                carrier_id: profile.carrier_ids[0].clone(),
                has_hood_or_neck_drawstring: has_drawstring,
            };
            if style == "pullover" {
                let missing_carriers =
                    || bad_input("a branched pullover requires three available yarn carriers");
                draft_branched_raglan_pullover(
                    &BranchedPulloverSpec {
                        torso,
                        sleeve_cuff_girth_mm: opt_f64(
                            args,
                            "sleeve-cuff-mm",
                            if readings.is_some() {
                                body_wrist_mm + 12.0
                            } else {
                                150.0
                            },
                        )?,
                        sleeve_upper_arm_girth_mm: opt_f64(
                            args,
                            "upper-arm-mm",
                            if readings.is_some() {
                                body_upper_arm_mm + 16.0
                            } else {
                                220.0
                            },
                        )?,
                        sleeve_length_mm: opt_f64(
                            args,
                            "sleeve-length-mm",
                            if readings.is_some() {
                                body_arm_len_mm
                            } else {
                                200.0
                            },
                        )?,
                        cuff_rib_courses: opt_u32(args, "cuff-rib", 0)?,
                        left_sleeve_carrier: profile
                            .carrier_ids
                            .get(1)
                            .ok_or_else(missing_carriers)?
                            .clone(),
                        right_sleeve_carrier: profile
                            .carrier_ids
                            .get(2)
                            .ok_or_else(missing_carriers)?
                            .clone(),
                    },
                    &gauge,
                    &profile,
                )?
            } else {
                draft_seamless_raglan_tube(&torso, &gauge, &profile)?
            }
        }
        _ => {
            return Err(bad_input(format!(
                "unknown --style '{style}' (expected panel, tube, pullover, or rib; raglan is a legacy tube alias)"
            )));
        }
    };

    if let Some(groups) =
        read_optional_knit_json::<Vec<CableGroup>>(args, "cables", "cable groups")?
    {
        doc = apply_cable_crossings(&doc, &groups)?;
    }

    let receipt: Option<DrapeUncertaintyReceipt> =
        read_optional_knit_json(args, "drape-receipt", "knit drape receipt")?;
    if let Some(material_sha256) = expected_material_sha256 {
        doc.metadata
            .insert("material_sha256".to_string(), material_sha256.to_string());
    }
    if let Some(q) = &qual {
        doc.metadata
            .insert("yarn_lot_id".to_string(), q.yarn_lot_id.clone());
        doc.metadata
            .insert("qualification_sha256".to_string(), q.canonical_sha256()?);
    }
    let created = match args.options.get("created") {
        Some(c) => c.clone(),
        None => export::utc_minute()?,
    };
    let bundle = export_knit_document(
        &doc,
        &profile,
        qual.as_ref(),
        expected_material_sha256,
        receipt.as_ref(),
        &created,
    )?;

    reserve_output(&out_dir, "knit draft")?;
    for (name, bytes) in &bundle.files {
        write_file(&out_dir, name, bytes)?;
    }

    let conversion_notice = bundle
        .backend_export_refusal
        .as_ref()
        .map_or_else(String::new, |refusal| {
            format!("\nMachine conversion required: {}", refusal.message)
        });
    let result = json!({
        "style": style,
        "machine": profile.id,
        "wearer_age_class": doc.wearer_age_class,
        "stitches": doc.stitches.len(),
        "transfers": bundle.compiled.vm_report.total_transfers,
        "kcode_verification": bundle.kcode_verification,
        "max_float_mm": bundle.compiled.vm_report.max_float_mm,
        "files": bundle.files.keys().collect::<Vec<_>>(),
        "metadata": doc.metadata,
        "cert": bundle.compiled.cert,
        "backend_export_refusal": bundle.backend_export_refusal,
        "body": prepared_body.as_ref().map(|b| &b.description),
        "machine_executable": false,
        "out_dir": out_dir.display().to_string(),
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Drafted & verified {style} knit ({} stitches, {} transfers) for {} -> {}{conversion_notice}",
        doc.stitches.len(),
        bundle.compiled.vm_report.total_transfers,
        profile.id,
        out_dir.display()
    );
    Ok((result, 0, text))
}

fn parse_ease_profile(args: &Args) -> Result<EaseProfile, Refusal> {
    let mut ease = match args.options.get("ease").map(String::as_str) {
        None | Some("relaxed" | "relaxed_pullover") => EaseProfile::relaxed_pullover(),
        Some("fitted") => EaseProfile {
            torso_radial_mm: 4.0,
            limb_radial_mm: 3.0,
            min_clearance_mm: 1.0,
            allow_negative_ease: false,
        },
        Some(path) => {
            let txt = read_utf8(Path::new(path), "knit ease profile")?;
            serde_json::from_str(&txt)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?
        }
    };
    if args.options.contains_key("allow-negative-ease") {
        ease.allow_negative_ease = true;
    }
    Ok(ease)
}

fn parse_shell_region(raw: &str) -> Result<KnitShellRegion, Refusal> {
    match raw {
        "torso" => Ok(KnitShellRegion::Torso),
        "left_sleeve" | "left-sleeve" => Ok(KnitShellRegion::LeftSleeve),
        "right_sleeve" | "right-sleeve" => Ok(KnitShellRegion::RightSleeve),
        "full_upper_body" | "full-upper-body" => Ok(KnitShellRegion::FullUpperBody),
        "full_lower_body" | "full-lower-body" => Ok(KnitShellRegion::FullLowerBody),
        "tube" => Ok(KnitShellRegion::Tube),
        _ => Err(bad_input(format!(
            "invalid --region '{raw}' (expected torso, left_sleeve, right_sleeve, full_upper_body, full_lower_body, or tube)"
        ))),
    }
}

fn cmd_knit_shape(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit shape",
        &[
            "measurements",
            "body-fit",
            "model",
            "pose",
            "skinning",
            "thumb-pose",
            "region",
            "ease",
            "allow-negative-ease",
            "input",
            "shell",
            "qual",
            "material-sha256",
            "drape-receipt",
            "machine",
            "allow-proprietary-binary",
            "age-class",
            "wales",
            "courses",
            "yarn-tex",
            "thickness-mm",
            "yarn",
            "cam",
            "has-drawstring",
            "max-idt-flips",
            "allow-excess-girth-residual",
            "name",
            "created",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        2,
        "ftx knit shape --age-class infant|child|adult --out NEW_DIR (--measurements M | --body-fit REPORT | --shell SHELL.json | --input ANATOMY.json) [--region REGION] [--ease EASE.json] [--qual SWATCH.json --material-sha256 SHA]",
    )?;
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx knit shape` requires --out NEW_DIR"))?,
    );
    let age_str = args.options.get("age-class").ok_or_else(|| {
        bad_input("`ftx knit shape` requires explicit --age-class infant|child|adult")
    })?;
    let wearer_age_class = parse_age_class(age_str)?;
    let machine_id = args
        .options
        .get("machine")
        .map(String::as_str)
        .unwrap_or("kniterate-7e");
    let profile = parse_machine(machine_id)?;
    if args.options.contains_key("allow-proprietary-binary") {
        refuse_proprietary_binary_target(&profile, "proprietary_binary")?;
    }
    preflight_new_output(&out_dir, "knit shape")?;
    let qual = read_knit_qualification(args)?;
    let expected_material_sha256 = expected_knit_material(args)?;
    let receipt: Option<DrapeUncertaintyReceipt> =
        read_optional_knit_json(args, "drape-receipt", "knit drape receipt")?;

    let default_gauge = profile.default_uncalibrated_gauge();
    let wales_per_100mm = opt_f64(
        args,
        "wales",
        qual.as_ref()
            .map_or(default_gauge.wales_per_100mm, |q| q.wales_per_100mm),
    )?;
    let courses_per_100mm = opt_f64(
        args,
        "courses",
        qual.as_ref()
            .map_or(default_gauge.courses_per_100mm, |q| q.courses_per_100mm),
    )?;
    let yarn_tex = args
        .options
        .get("yarn-tex")
        .map(|s| {
            let v = s
                .parse::<f64>()
                .map_err(|_| bad_input(format!("--yarn-tex must be a number, got '{s}'")))?;
            Refusal::finite("yarn-tex", v)?;
            if v <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    "--yarn-tex must be positive",
                ));
            }
            Ok(v)
        })
        .transpose()?;
    let gauge = GaugeSpec {
        wales_per_100mm,
        courses_per_100mm,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex,
        thickness_mm: Some(opt_f64(
            args,
            "thickness-mm",
            qual.as_ref().map_or(2.0, |q| q.thickness_mm),
        )?),
        relaxed_after_wash: qual.as_ref().is_some_and(|q| q.was_washed_and_blocked),
    };
    let yarn_id = args.options.get("yarn").cloned().unwrap_or_else(|| {
        qual.as_ref()
            .map_or_else(|| "unspecified-yarn".to_string(), |q| q.yarn_lot_id.clone())
    });
    let cam = opt_f64(
        args,
        "cam",
        qual.as_ref()
            .map_or_else(|| default_cam_setting(&profile), |q| q.cam_stitch_setting),
    )?;
    let has_hood_or_neck_drawstring = args.options.contains_key("has-drawstring");
    // Real Anny anatomical shells (~2.7k-6k triangles for torso / full_upper_body / full_lower_body)
    // routinely need 450-1,000+ intrinsic Delaunay flips; default to 4,096 while still allowing
    // callers to tighten or raise `--max-idt-flips` up to AutoKnit's 100,000 cap.
    let max_idt_flips = opt_u32(args, "max-idt-flips", 4096)? as usize;

    let has_shell = args.options.contains_key("shell");
    let has_input = args.options.contains_key("input");
    let has_body =
        args.options.contains_key("measurements") || args.options.contains_key("body-fit");
    if usize::from(has_shell) + usize::from(has_input) + usize::from(has_body) > 1 {
        return Err(bad_input(
            "`ftx knit shape` accepts exactly one geometry source: --shell, --input, or --measurements/--body-fit",
        ));
    }
    if (has_shell || has_input)
        && [
            "model",
            "pose",
            "skinning",
            "thumb-pose",
            "region",
            "ease",
            "allow-negative-ease",
        ]
        .iter()
        .any(|key| args.options.contains_key(*key))
    {
        return Err(bad_input(
            "body/region/ease options (--model, --pose, --skinning, --thumb-pose, --region, --ease, --allow-negative-ease) apply only to the --measurements/--body-fit route",
        ));
    }

    let (shell, source_description) = if let Some(shell_path) = args.options.get("shell") {
        let txt = read_utf8(Path::new(shell_path), "ease shell mesh")?;
        let shell: EaseShellMesh = serde_json::from_str(&txt)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        let desc = json!({"kind": "ease_shell_mesh", "shell_sha256": sha256_hex(txt.as_bytes())});
        (shell, desc)
    } else if let Some(input_path) = args.options.get("input") {
        let txt = read_utf8(Path::new(input_path), "anatomical shell request")?;
        let shell_json = anatomical_shell_json(&txt)?;
        let shell: EaseShellMesh = serde_json::from_str(&shell_json)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        let desc = json!({"kind": "explicit_anatomy", "source_sha256": sha256_hex(txt.as_bytes())});
        (shell, desc)
    } else if has_body {
        let region_raw = args
            .options
            .get("region")
            .map(String::as_str)
            .unwrap_or("torso");
        let region = parse_shell_region(region_raw)?;
        let ease = parse_ease_profile(args)?;
        validate_ease_profile(&ease)?;
        let pose = crate::drape_pose(args)?;
        let skinning = crate::parse_skinning(args)?;
        let thumbs = crate::parse_thumb_pose(args)?;
        let meas = args
            .options
            .get("measurements")
            .map(|p| read_json(p).and_then(|(v, _)| current_measurements(v)))
            .transpose()?;
        let prepared = body_source::prepare_bound(args, meas.as_ref(), None)?;
        let rest = prepared.model.rest(&prepared.params)?;
        let posed = pose_fitted_body(&prepared.model, &rest, &pose, skinning, thumbs)?;
        let full = skin_mesh(&posed.vertices, &prepared.model.data().faces)?;
        let source_body_sha256 = body_mesh_sha256(&full.vertices, &full.triangles)?;
        let shell = if region == KnitShellRegion::Tube {
            let frames = BodyFrames::new(&prepared.model, &posed)?;
            let skin = clothing_skin_with_hands(
                &prepared.model,
                &posed.vertices,
                ftx_body::HandCollider::Wrist,
            )?;
            AnnyKnitShell {
                skin: &skin,
                frames: &frames,
                source_body_sha256,
            }
            .build_ease_shell(region, &ease)?
        } else {
            AnnyAnatomicalShell {
                model: &prepared.model,
                posed: &posed,
                source_body_sha256,
            }
            .build_ease_shell(region, &ease)?
        };
        let desc = json!({
            "kind": "anny_shaping_surface",
            "region": region,
            "ease": ease,
            "body": prepared.description,
        });
        (shell, desc)
    } else {
        return Err(bad_input(
            "`ftx knit shape` requires --measurements/--body-fit, --shell SHELL.json, or --input ANATOMY.json",
        ));
    };

    let cfg = AutoKnitConfig {
        name: args
            .options
            .get("name")
            .cloned()
            .unwrap_or_else(|| "autoknit_shaped_garment".to_string()),
        wearer_age_class,
        yarn_id,
        carrier_id: profile.carrier_ids[0].clone(),
        cam_setting: cam,
        max_idt_flips,
        has_hood_or_neck_drawstring,
        allow_excess_girth_residual: args.options.contains_key("allow-excess-girth-residual"),
    };
    let mut rep = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg)?;
    if let Some(material_sha256) = expected_material_sha256 {
        rep.doc
            .metadata
            .insert("material_sha256".to_string(), material_sha256.to_string());
    }
    if let Some(q) = &qual {
        rep.doc
            .metadata
            .insert("yarn_lot_id".to_string(), q.yarn_lot_id.clone());
    }
    let created = match args.options.get("created") {
        Some(c) => c.clone(),
        None => export::utc_minute()?,
    };
    let export_bundle =
        if qual.is_some() || receipt.is_some() || !profile.requires_calibration_swatch {
            Some(export_knit_document(
                &rep.doc,
                &profile,
                qual.as_ref(),
                expected_material_sha256,
                receipt.as_ref(),
                &created,
            )?)
        } else {
            None
        };

    let doc_json = serde_json::to_vec_pretty(&rep.doc)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let shell_json = serde_json::to_vec_pretty(&shell)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let shape_report_val = json!({
        "schema": "ftx-autoknit-report/1",
        "pattern_sha256": rep.doc.canonical_sha256()?,
        "source_body_sha256": shell.source_body_sha256,
        "source_shell_sha256": rep.source_shell_sha256,
        "geometry_method": rep.geometry_method,
        "source": source_description,
        "shell_height_mm": rep.shell_height_mm,
        "course_count": rep.course_count,
        "height_residual_mm": rep.height_residual_mm,
        "courses": rep.courses,
        "surface_topology": rep.doc.metadata.get("surface_topology"),
        "course_growth_direction": rep.doc.metadata.get("course_growth_direction"),
        "idt_flips_applied": rep.idt_flips_applied,
        "min_cotangent_weight": rep.min_cotangent_weight,
        "max_abs_girth_residual_mm": rep.max_abs_girth_residual_mm,
        "stitches": rep.doc.stitches.len(),
        "boundary_rings": shell.boundary_rings.iter().map(|r| json!({
            "name": r.name,
            "is_start": r.is_start,
            "perimeter_m": r.perimeter_m,
        })).collect::<Vec<_>>(),
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let shape_report_bytes = serde_json::to_vec_pretty(&shape_report_val)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;

    reserve_output(&out_dir, "knit shape")?;
    let mut files = Vec::new();
    if let Some(bundle) = &export_bundle {
        for (name, bytes) in &bundle.files {
            write_file(&out_dir, name, bytes)?;
            files.push(name.clone());
        }
    } else {
        write_file(&out_dir, "pattern.knit.json", &doc_json)?;
        files.push("pattern.knit.json".to_string());
    }
    write_file(&out_dir, "shell.json", &shell_json)?;
    files.push("shell.json".to_string());
    write_file(&out_dir, "autoknit_report.json", &shape_report_bytes)?;
    files.push("autoknit_report.json".to_string());

    let result = json!({
        "machine": profile.id,
        "wearer_age_class": rep.doc.wearer_age_class,
        "pattern_sha256": rep.doc.canonical_sha256()?,
        "source_shell_sha256": rep.source_shell_sha256,
        "geometry_method": rep.geometry_method,
        "stitches": rep.doc.stitches.len(),
        "shell_height_mm": rep.shell_height_mm,
        "course_count": rep.course_count,
        "height_residual_mm": rep.height_residual_mm,
        "surface_topology": rep.doc.metadata.get("surface_topology"),
        "course_growth_direction": rep.doc.metadata.get("course_growth_direction"),
        "idt_flips_applied": rep.idt_flips_applied,
        "min_cotangent_weight": rep.min_cotangent_weight,
        "max_abs_girth_residual_mm": rep.max_abs_girth_residual_mm,
        "boundary_rings": shape_report_val["boundary_rings"],
        "exported": export_bundle.is_some(),
        "cert": export_bundle.as_ref().map(|b| &b.compiled.cert),
        "backend_export_refusal": export_bundle.as_ref().and_then(|b| b.backend_export_refusal.as_ref()),
        "files": files,
        "out_dir": out_dir.display().to_string(),
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Shaped 3D knit ({} courses, {} stitches, max girth residual {:.2} mm, iDT flips {}) -> {}",
        rep.course_count,
        rep.doc.stitches.len(),
        rep.max_abs_girth_residual_mm,
        rep.idt_flips_applied,
        out_dir.display()
    );
    Ok((result, 0, text))
}

fn cmd_knit_pullover(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit pullover",
        &[
            "gauge",
            "machine",
            "qual",
            "material-sha256",
            "drape-receipts",
            "created",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        3,
        "ftx knit pullover SPEC.json --gauge GAUGE.json --out NEW_DIR [--machine ID] [--qual SWATCH.json --material-sha256 SHA] [--drape-receipts RECEIPTS.json]",
    )?;
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx knit pullover` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "knit pullover")?;
    let spec: SeamedPulloverSpec = serde_json::from_str(&read_utf8(
        &PathBuf::from(&args.positional[2]),
        "seamed pullover specification",
    )?)
    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let gauge: GaugeSpec = read_optional_knit_json(args, "gauge", "pullover gauge")?
        .ok_or_else(|| bad_input("`ftx knit pullover` requires --gauge GAUGE.json"))?;
    let profile = parse_machine(
        args.options
            .get("machine")
            .map(String::as_str)
            .unwrap_or("hand-knit"),
    )?;
    let qualification = read_knit_qualification(args)?;
    let material_sha256 = expected_knit_material(args)?;
    let receipts =
        read_optional_knit_json(args, "drape-receipts", "per-piece pullover drape receipts")?
            .unwrap_or_default();
    let created = match args.options.get("created") {
        Some(created) => created.clone(),
        None => export::utc_minute()?,
    };
    let draft = draft_seamed_pullover(&spec, &gauge, &profile)?;
    let bundle = export_seamed_pullover(
        &draft,
        &profile,
        qualification.as_ref(),
        material_sha256,
        &receipts,
        &created,
    )?;
    reserve_output(&out_dir, "knit pullover")?;
    for piece in &draft.pieces {
        reserve_output(&out_dir.join(piece.role.as_str()), "pullover piece")?;
    }
    for (name, bytes) in &bundle.files {
        write_file(&out_dir, name, bytes)?;
    }
    let result = json!({
        "machine":profile.id,
        "pieces":bundle.piece_certificates,
        "seam_count":draft.seams.len(),
        "openings":draft.openings,
        "residuals_mm":draft.residuals_mm,
        "backend_export_refusals":bundle.backend_export_refusals,
        "files":bundle.files.keys().collect::<Vec<_>>(),
        "out_dir":out_dir.display().to_string(),
        "assembly":"four separate pieces joined manually",
        "hardware_execution_authorized":false,
        "physical_knitting_validated":false,
        "fit_claimed":false,
    });
    let text = format!(
        "Exported four-piece pullover '{}' into {} ({} artifacts, {} checked seams). Manual assembly required.",
        spec.name,
        out_dir.display(),
        bundle.files.len(),
        draft.seams.len(),
    );
    Ok((result, 0, text))
}

fn knitout_v2_generic_profile() -> MachineProfile {
    let mut p = MachineProfile::kniterate_7e();
    p.id = "knitout-v2".to_string();
    p.name = "Generic V-Bed (CMU Knitout v2)".to_string();
    p.backend_kind = MachineBackendKind::KnitoutV2;
    p
}

fn resolve_export_profile(args: &Args) -> Result<MachineProfile, Refusal> {
    let machine_opt = args.options.get("machine").map(String::as_str);
    let profile = match args.options.get("target").map(String::as_str) {
        None => parse_machine(machine_opt.unwrap_or("kniterate-7e"))?,
        Some("shima-dat" | "dat") => {
            refuse_proprietary_binary_target(&MachineProfile::shima_seiki_12e_handoff(), ".dat")?;
            unreachable!("refuse_proprietary_binary_target always errors on Tier-B")
        }
        Some("stoll-sintral" | "sintral") => {
            refuse_proprietary_binary_target(&MachineProfile::stoll_12e_handoff(), "SINTRAL")?;
            unreachable!("refuse_proprietary_binary_target always errors on Tier-B")
        }
        Some("knitout" | "knitout-v2") => match machine_opt {
            Some(m) => parse_machine(m)?,
            None => knitout_v2_generic_profile(),
        },
        Some("kniterate" | "kniterate-7e") => {
            let p = parse_machine(machine_opt.unwrap_or("kniterate-7e"))?;
            if p.backend_kind != MachineBackendKind::KniterateKc {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target kniterate",
                    p.id
                )));
            }
            p
        }
        Some("ayab") => {
            let p = parse_machine(machine_opt.unwrap_or("brother-kh930"))?;
            if p.backend_kind != MachineBackendKind::BrotherAyab {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target ayab",
                    p.id
                )));
            }
            p
        }
        Some("brother-kh930" | "brother-kh930-ayab") => {
            let p = parse_machine(machine_opt.unwrap_or("brother-kh930"))?;
            if p.id != "brother-kh930-ayab" {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target brother-kh930",
                    p.id
                )));
            }
            p
        }
        Some("brother-kh270" | "brother-kh270-ayab") => {
            let p = parse_machine(machine_opt.unwrap_or("brother-kh270"))?;
            if p.id != "brother-kh270-ayab" {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target brother-kh270",
                    p.id
                )));
            }
            p
        }
        Some("hand-pdf" | "hand-knit" | "hand") => {
            let p = parse_machine(machine_opt.unwrap_or("hand-knit"))?;
            if p.backend_kind != MachineBackendKind::HandKnitChart {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target hand-pdf",
                    p.id
                )));
            }
            p
        }
        Some("shima-handoff" | "shima-seiki-handoff" | "shima-12e" | "shima") => {
            let p = parse_machine(machine_opt.unwrap_or("shima-12e"))?;
            if p.backend_kind != MachineBackendKind::ShimaSeikiHandoff {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target shima-handoff",
                    p.id
                )));
            }
            p
        }
        Some("stoll-handoff" | "stoll-12e" | "stoll") => {
            let p = parse_machine(machine_opt.unwrap_or("stoll-12e"))?;
            if p.backend_kind != MachineBackendKind::StollHandoff {
                return Err(bad_input(format!(
                    "--machine '{}' conflicts with --target stoll-handoff",
                    p.id
                )));
            }
            p
        }
        Some(other) => {
            return Err(bad_input(format!(
                "unknown --target '{other}' (expected knitout, kniterate, ayab, hand-pdf, shima-handoff, stoll-handoff, shima-dat, or stoll-sintral)"
            )));
        }
    };
    if args.options.contains_key("allow-proprietary-binary") {
        refuse_proprietary_binary_target(&profile, "proprietary_binary")?;
    }
    Ok(profile)
}

fn cmd_knit_export(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit export",
        &[
            "machine",
            "target",
            "allow-proprietary-binary",
            "qual",
            "material-sha256",
            "drape-receipt",
            "created",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        3,
        "ftx knit export PATTERN.knit.json --out NEW_DIR [--target knitout|kniterate|ayab|hand-pdf|shima-handoff|stoll-handoff] [--machine ID] [--qual SWATCH.json] [--material-sha256 SHA] [--drape-receipt RECEIPT.json] [--created YYYY-MM-DDTHH:MM]",
    )?;
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx knit export` requires --out NEW_DIR"))?,
    );
    let profile = resolve_export_profile(args)?;
    preflight_new_output(&out_dir, "knit export")?;
    let doc: KnitDoc = serde_json::from_str(&read_utf8(
        &PathBuf::from(&args.positional[2]),
        "knit pattern document",
    )?)
    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let qualification: Option<KnitSwatchQualification> =
        read_optional_knit_json(args, "qual", "knit swatch qualification")?;
    let expected_material_sha256 = expected_knit_material(args)?;
    let receipt: Option<DrapeUncertaintyReceipt> =
        read_optional_knit_json(args, "drape-receipt", "knit drape receipt")?;
    let created = match args.options.get("created") {
        Some(created) => created.clone(),
        None => export::utc_minute()?,
    };
    let bundle = export_knit_document(
        &doc,
        &profile,
        qualification.as_ref(),
        expected_material_sha256,
        receipt.as_ref(),
        &created,
    )?;
    // Validation, all target exporters and read-back checks finish before creating a directory.
    reserve_output(&out_dir, "knit export")?;
    for (name, bytes) in &bundle.files {
        write_file(&out_dir, name, bytes)?;
    }
    let gauge_assumption_disclosed =
        profile.backend_kind == MachineBackendKind::HandKnitChart && qualification.is_none();
    let result = json!({
        "machine": profile.id,
        "target": args.options.get("target").cloned().unwrap_or_else(|| profile.id.clone()),
        "pattern_sha256": doc.canonical_sha256()?,
        "stitches": doc.stitches.len(),
        "vm_report": bundle.compiled.vm_report,
        "kcode_verification": bundle.kcode_verification,
        "cert": bundle.compiled.cert,
        "backend_export_refusal": bundle.backend_export_refusal,
        "gauge_assumption_disclosed": gauge_assumption_disclosed,
        "machine_executable": false,
        "files": bundle.files.keys().collect::<Vec<_>>(),
        "out_dir": out_dir.display().to_string(),
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let conversion_notice = bundle
        .backend_export_refusal
        .as_ref()
        .map_or_else(String::new, |refusal| {
            format!("\nMachine conversion required: {}", refusal.message)
        });
    let text = format!(
        "Exported '{}' for {} into {} ({} verified artifacts){conversion_notice}",
        doc.name,
        profile.id,
        out_dir.display(),
        bundle.files.len(),
    );
    Ok((result, 0, text))
}

fn read_optional_knit_json<T: serde::de::DeserializeOwned>(
    args: &Args,
    option: &str,
    label: &str,
) -> Result<Option<T>, Refusal> {
    args.options
        .get(option)
        .map(|path| {
            serde_json::from_str(&read_utf8(&PathBuf::from(path), label)?)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))
        })
        .transpose()
}

fn cmd_knit_surface(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "knit surface", &["out", "max-vertices"])?;
    no_extra_positional(
        args,
        3,
        "ftx knit surface PATTERN.knit.json [--out NEW_DIR] [--max-vertices N] [--json]",
    )?;
    let out_dir = args.options.get("out").map(PathBuf::from);
    if let Some(out) = &out_dir {
        preflight_new_output(out, "knit surface")?;
    }
    const DEFAULT_MAX_SURFACE_VERTICES: usize = 50_000;
    let max_vertices = match args.options.get("max-vertices") {
        Some(raw) => {
            let n = raw.parse::<usize>().map_err(|_| {
                bad_input(format!(
                    "invalid --max-vertices '{raw}' (expected positive integer)"
                ))
            })?;
            if n == 0 {
                return Err(bad_input("--max-vertices must be positive"));
            }
            n
        }
        None => DEFAULT_MAX_SURFACE_VERTICES,
    };
    let doc: KnitDoc = serde_json::from_str(&read_utf8(
        Path::new(&args.positional[2]),
        "knit pattern document",
    )?)
    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let surface = mesh_knit_doc(&doc, max_vertices)?;
    let area_m2 = surface.intrinsic_area_m2();
    let positions_m = surface.rest_positions_m();

    let mut obj = String::new();
    let _ = writeln!(obj, "# FrankenTextiles source-bound 3D stitch-centre mesh");
    let _ = writeln!(obj, "# pattern: {}", doc.name.replace(['\r', '\n'], " "));
    let _ = writeln!(obj, "# pattern_sha256: {}", surface.pattern_sha256);
    let _ = writeln!(
        obj,
        "# units: metres (z up, wearer facing -y); rest-gauge geometry only, no draping or fit claimed"
    );
    let _ = writeln!(obj, "# boundary_loops: {}", surface.boundary_loops.len());
    for [x, y, z] in &positions_m {
        let _ = writeln!(obj, "v {x:.6} {y:.6} {z:.6}");
    }
    for tri in &surface.triangles {
        let _ = writeln!(obj, "f {} {} {}", tri[0] + 1, tri[1] + 1, tri[2] + 1);
    }

    let mut result = json!({
        "schema": "ftx-knit-surface/1",
        "pattern_name": doc.name,
        "pattern_sha256": surface.pattern_sha256,
        "topology": surface.topology,
        "placement": surface.placement,
        "course_growth_upward": surface.course_growth_upward,
        "course_range": surface.course_range,
        "wale_range": surface.wale_range,
        "wale_pitch_m": surface.wale_pitch_m,
        "course_height_m": surface.course_height_m,
        "vertex_count": surface.vertices.len(),
        "triangle_count": surface.triangles.len(),
        "boundary_loop_count": surface.boundary_loops.len(),
        "area_m2": area_m2,
        "scope": "Source-bound stitch-centre continuum mesh from ftx-drape::knit::mesh_knit_doc; blocked-gauge rest geometry only, without cloth draping, swatch qualification, or fit claims.",
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let mut summary = format!(
        "{}: {} stitch vertices, {} triangles, {} open boundary {}, {:.1} cm² intrinsic area ({:.2} x {:.2} mm gauge cell).",
        doc.name,
        surface.vertices.len(),
        surface.triangles.len(),
        surface.boundary_loops.len(),
        if surface.boundary_loops.len() == 1 {
            "loop"
        } else {
            "loops"
        },
        area_m2 * 1e4,
        surface.wale_pitch_m * 1000.0,
        surface.course_height_m * 1000.0,
    );
    if let Some(out) = &out_dir {
        let surface_bytes = serde_json::to_vec_pretty(&surface)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        let obj_bytes = obj.as_bytes();
        reserve_output(out, "knit surface")?;
        write_file(out, "knit_surface.json", &surface_bytes)?;
        write_file(out, "surface.obj", obj_bytes)?;
        result["out_dir"] = json!(out);
        result["files"] = json!([
            {"name": "knit_surface.json", "bytes": surface_bytes.len(), "sha256": sha256_hex(&surface_bytes)},
            {"name": "surface.obj", "bytes": obj_bytes.len(), "sha256": sha256_hex(obj_bytes)},
        ]);
        let _ = write!(summary, " Wrote {}.", out.display());
    }
    Ok((result, 0, summary))
}

fn cmd_knit_inspect(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit inspect",
        &[
            "actual-gauge",
            "skein-length-m",
            "skein-weight-g",
            "waste-pct",
            "machines",
            "qual",
            "material-sha256",
        ],
    )?;
    no_extra_positional(
        args,
        3,
        "ftx knit inspect PATTERN.knit.json [--actual-gauge GAUGE.json] [--skein-length-m M | --skein-weight-g G] [--waste-pct PCT] [--machines ID,ID] [--qual SWATCH.json --material-sha256 SHA256] [--json]",
    )?;
    let doc: KnitDoc = serde_json::from_str(&read_utf8(
        Path::new(&args.positional[2]),
        "knit pattern document",
    )?)
    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let numeric = |key: &str| {
        args.options
            .get(key)
            .map(|_| opt_f64(args, key, 0.0))
            .transpose()
    };
    let options = KnitInspectOptions {
        actual_gauge: read_optional_knit_json(args, "actual-gauge", "actual swatch gauge")?,
        skein_length_m: numeric("skein-length-m")?,
        skein_weight_g: numeric("skein-weight-g")?,
        waste_factor_pct: numeric("waste-pct")?,
        machines: args.options.get("machines").map_or_else(Vec::new, |value| {
            value.split(',').map(|id| id.trim().to_owned()).collect()
        }),
        qualification: read_knit_qualification(args)?,
        material_sha256: expected_knit_material(args)?.map(str::to_owned),
    };
    let report = inspect_knit_doc(&doc, &options)?;
    let text = format_knit_inspection_text(&report);
    let result = serde_json::to_value(report)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    Ok((result, 0, text))
}

fn opt_opt_u32(args: &Args, key: &str) -> Result<Option<u32>, Refusal> {
    args.options
        .get(key)
        .map(|s| {
            s.parse::<u32>().map_err(|_| {
                bad_input(format!(
                    "invalid --{key} '{s}' (expected non-negative integer)"
                ))
            })
        })
        .transpose()
}

fn opt_opt_i32(args: &Args, key: &str) -> Result<Option<i32>, Refusal> {
    args.options
        .get(key)
        .map(|s| {
            s.parse::<i32>()
                .map_err(|_| bad_input(format!("invalid --{key} '{s}' (expected signed integer)")))
        })
        .transpose()
}

fn cmd_knit_texture(args: &Args) -> Result<(Value, i32, String), Refusal> {
    no_extra_positional(
        args,
        3,
        "ftx knit texture PATTERN.knit.json --texture KIND [--machine ID] [--out NEW_FILE.json] [--start-course N] [--end-course N] [--start-wale N] [--end-wale N] [--selvedge N] [--block-wales N --block-courses N] [--secondary-carrier ID --secondary-yarn ID] [--primary-courses N --secondary-courses N] [--motif R1/R2/... | --motif-file FILE] [--max-float N] [--trap-floats] [--no-tile-wales] [--no-tile-courses] [--json]",
    )?;
    let kind = required(args, "texture")?;
    let allowed: &[&str] = match kind {
        "stockinette" | "garter" | "seed" | "double_moss" | "rib_1x1" | "rib_2x2"
        | "waffle_tuck" | "linen_slip" => &[
            "texture",
            "machine",
            "out",
            "start-course",
            "end-course",
            "start-wale",
            "end-wale",
            "selvedge",
        ],
        "basketweave" => &[
            "texture",
            "machine",
            "out",
            "start-course",
            "end-course",
            "start-wale",
            "end-wale",
            "selvedge",
            "block-wales",
            "block-courses",
        ],
        "horizontal_stripes" => &[
            "texture",
            "machine",
            "out",
            "start-course",
            "end-course",
            "start-wale",
            "end-wale",
            "selvedge",
            "secondary-carrier",
            "secondary-yarn",
            "primary-courses",
            "secondary-courses",
        ],
        "stranded_fair_isle" => &[
            "texture",
            "machine",
            "out",
            "start-course",
            "end-course",
            "start-wale",
            "end-wale",
            "selvedge",
            "secondary-carrier",
            "secondary-yarn",
            "motif",
            "motif-file",
            "max-float",
            "trap-floats",
            "no-tile-wales",
            "no-tile-courses",
        ],
        other => {
            return Err(bad_input(format!(
                "unknown --texture '{other}' (expected stockinette, garter, seed, double_moss, rib_1x1, rib_2x2, basketweave, waffle_tuck, linen_slip, horizontal_stripes, or stranded_fair_isle)"
            )));
        }
    };
    known_options(args, "knit texture", allowed)?;
    let out_target = args
        .options
        .get("out")
        .map(|raw| preflight_new_file_output(raw, "texture"))
        .transpose()?;
    let doc: KnitDoc = serde_json::from_str(&read_utf8(
        Path::new(&args.positional[2]),
        "knit pattern document",
    )?)
    .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let machine_id = args
        .options
        .get("machine")
        .map(String::as_str)
        .unwrap_or("hand-knit");
    let profile = parse_machine(machine_id)?;
    let req_secondary = || -> Result<(CarrierId, String), Refusal> {
        let cid = CarrierId::new(required(args, "secondary-carrier")?)?;
        let yid = required(args, "secondary-yarn")?.to_string();
        Ok((cid, yid))
    };
    let texture = match kind {
        "stockinette" => StitchTexture::Stockinette,
        "garter" => StitchTexture::Garter,
        "seed" => StitchTexture::Seed,
        "double_moss" => StitchTexture::DoubleMoss,
        "rib_1x1" => StitchTexture::Rib1x1,
        "rib_2x2" => StitchTexture::Rib2x2,
        "basketweave" => StitchTexture::Basketweave {
            block_wales: opt_u32(args, "block-wales", 3)?,
            block_courses: opt_u32(args, "block-courses", 3)?,
        },
        "waffle_tuck" => StitchTexture::WaffleTuck,
        "linen_slip" => StitchTexture::LinenSlip,
        "horizontal_stripes" => {
            let (secondary_carrier, secondary_yarn_id) = req_secondary()?;
            StitchTexture::HorizontalStripes {
                secondary_carrier,
                secondary_yarn_id,
                primary_courses: opt_u32(args, "primary-courses", 2)?,
                secondary_courses: opt_u32(args, "secondary-courses", 2)?,
            }
        }
        "stranded_fair_isle" => {
            let (secondary_carrier, secondary_yarn_id) = req_secondary()?;
            let motif_rows: Vec<String> =
                match (args.options.get("motif"), args.options.get("motif-file")) {
                    (Some(inline), None) => inline.split('/').map(|row| row.to_string()).collect(),
                    (None, Some(path)) => {
                        let raw = read_utf8(Path::new(path), "Fair Isle motif file")?;
                        if raw.trim_start().starts_with('[') {
                            serde_json::from_str(&raw).map_err(|e| {
                                Refusal::new(
                                    RefusalCode::InvalidDocument,
                                    format!("motif JSON: {e}"),
                                )
                            })?
                        } else {
                            raw.lines()
                                .filter(|line| !line.is_empty())
                                .map(ToOwned::to_owned)
                                .collect()
                        }
                    }
                    (Some(_), Some(_)) => {
                        return Err(bad_input("supply either --motif or --motif-file, not both"));
                    }
                    (None, None) => {
                        return Err(bad_input(
                            "stranded_fair_isle requires --motif R1/R2/... or --motif-file FILE",
                        ));
                    }
                };
            StitchTexture::StrandedFairIsle {
                secondary_carrier,
                secondary_yarn_id,
                motif_rows,
                tile_wales: !args.options.contains_key("no-tile-wales"),
                tile_courses: !args.options.contains_key("no-tile-courses"),
                max_float_stitches: opt_opt_u32(args, "max-float")?,
                trap_long_floats: args.options.contains_key("trap-floats"),
            }
        }
        other => {
            return Err(bad_input(format!(
                "unknown --texture '{other}' (expected stockinette, garter, seed, double_moss, rib_1x1, rib_2x2, basketweave, waffle_tuck, linen_slip, horizontal_stripes, or stranded_fair_isle)"
            )));
        }
    };

    doc.validate()?;
    profile.validate()?;
    let mut zone = TextureZone {
        start_course: opt_opt_u32(args, "start-course")?,
        end_course: opt_opt_u32(args, "end-course")?,
        start_wale: opt_opt_i32(args, "start-wale")?,
        end_wale: opt_opt_i32(args, "end-wale")?,
        preserve_selvedge_wales: opt_u32(args, "selvedge", 1)?,
    };
    let mut auto_scope_notes: Vec<String> = Vec::new();
    let hem_join = match doc.metadata.get("hem_join_course") {
        Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("invalid hem_join_course metadata '{raw}'"),
            )
        })?),
        None => None,
    };
    let shoulder_start = match doc.metadata.get("shoulder_start_course") {
        Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("invalid shoulder_start_course metadata '{raw}'"),
            )
        })?),
        None => None,
    };
    // Mirror outline/garment/browser defaults: when the caller omits --start-course on Fair Isle
    // for a ribbed flat panel, preserve contiguous leading back-bed rib courses before front-bed
    // jersey begins; explicit --start-course still refuses fail-closed on back-bed stitches.
    if zone.start_course.is_none() && matches!(texture, StitchTexture::StrandedFairIsle { .. }) {
        let mut by_course: std::collections::BTreeMap<u32, (bool, bool)> =
            std::collections::BTreeMap::new();
        for st in &doc.stitches {
            let entry = by_course.entry(st.course).or_insert((true, false));
            if st.kind != ftx_pattern::knit::LoopKind::CastOn {
                entry.0 = false;
            }
            if st.bed == ftx_pattern::knit::Bed::Back {
                entry.1 = true;
            }
        }
        let body_start_floor = hem_join.map_or(0, |j| j.saturating_add(1));
        let mut rib_first: Option<u32> = None;
        let mut rib_last: Option<u32> = None;
        let mut first_front_body: Option<u32> = None;
        for (&c, &(all_cast_on, has_back)) in &by_course {
            if all_cast_on || c < body_start_floor {
                continue;
            }
            if zone.end_course.is_some_and(|end| c > end)
                || shoulder_start.is_some_and(|sh| c >= sh)
            {
                break;
            }
            if has_back {
                if rib_first.is_none() {
                    rib_first = Some(c);
                }
                rib_last = Some(c);
            } else {
                first_front_body = Some(c);
                break;
            }
        }
        if let (Some(r0), Some(r1), Some(front_start)) = (rib_first, rib_last, first_front_body) {
            zone.start_course = Some(front_start);
            auto_scope_notes.push(format!(
                "Default CLI Fair Isle zone starts at course {front_start}, preserving leading back-bed rib courses {r0}..={r1}."
            ));
        }
    }
    if zone.end_course.is_none()
        && let Some(split) = shoulder_start
    {
        let first = zone.start_course.unwrap_or_else(|| {
            let first_non_cast = doc
                .stitches
                .iter()
                .filter(|st| st.kind != ftx_pattern::knit::LoopKind::CastOn)
                .map(|st| st.course)
                .min()
                .unwrap_or(1);
            hem_join.map_or(first_non_cast, |j| first_non_cast.max(j.saturating_add(1)))
        });
        if let Some(last) = ftx_pattern::knit::default_colorwork_end_before_split(
            &doc,
            &texture,
            &zone,
            first,
            split,
            "supply --start-course / --end-course before shoulder_start_course",
        )? {
            zone.end_course = Some(last);
            auto_scope_notes.push(format!(
                "Default CLI colourwork covers courses {first}..={last}; split shoulders beginning at course {split} retain their separate original yarns."
            ));
        }
    }

    let mut overlaid = apply_stitch_texture(&doc, &texture, &zone, &profile)?;
    overlaid.report.notes.extend(auto_scope_notes);
    let pattern_sha256 = overlaid.doc.canonical_sha256()?;
    let out_path = if let Some(path) = out_target {
        let bytes = serde_json::to_vec_pretty(&overlaid.doc)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        Some(write_new_file_output(&path, &bytes)?)
    } else {
        None
    };

    let result = json!({
        "pattern_sha256": pattern_sha256,
        "machine": profile.id,
        "stitch_count": overlaid.doc.stitches.len(),
        "out": out_path,
        "texture_report": overlaid.report,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Applied texture '{}' for {}: {} stitches modified, {} structural stitches preserved, max float {:.1} mm{}",
        overlaid.report.texture_name,
        profile.id,
        overlaid.report.modified_stitches,
        overlaid.report.preserved_structural_stitches,
        overlaid.report.max_float_mm,
        out_path
            .as_deref()
            .map_or_else(String::new, |p| format!(" -> {p}"))
    );
    Ok((result, 0, text))
}

fn cmd_knit_verify(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit verify",
        &[
            "machine",
            "age-class",
            "qual",
            "material-sha256",
            "strict-knitout",
        ],
    )?;
    no_extra_positional(
        args,
        3,
        "ftx knit verify PATTERN.knit.json [--machine ID] [--age-class CLASS] [--strict-knitout] [--qual SWATCH.json --material-sha256 SOURCE_DIGEST] [--json]",
    )?;
    let doc_path = PathBuf::from(&args.positional[2]);
    let txt = read_utf8(&doc_path, "knit pattern document")?;
    let machine_id = args
        .options
        .get("machine")
        .map(String::as_str)
        .unwrap_or("kniterate-7e");
    let profile = parse_machine(machine_id)?;
    let strict_knitout = args.options.contains_key("strict-knitout");

    if txt.trim_start().starts_with(";!knitout-2") {
        if args.options.contains_key("qual") || args.options.contains_key("material-sha256") {
            return Err(bad_input(
                "--qual and --material-sha256 apply to PATTERN.knit.json verification; raw Knitout v2 streams do not carry swatch qualification or material identity metadata",
            )
            .repair("verify the source PATTERN.knit.json to check swatch qualification and material bindings"));
        }
        let wearer_age_class = match args.options.get("age-class") {
            Some(raw) => parse_age_class(raw)?,
            None => WearerAgeClass::Adult,
        };
        let ctx = KnitSafetyContext {
            wearer_age_class,
            blocked_wale_pitch_mm: profile.needle_pitch_mm,
            source_doc: None,
            speed_fraction: if wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
                Some(CalibrationSwatchCaps::MAX_SPEED_FRACTION)
            } else {
                None
            },
            takedown_fraction: if wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
                Some(CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION)
            } else {
                None
            },
        };
        let (_program, vm_report) = verify_knitout_v2_readback(&txt, &profile, &ctx)?;
        let result = json!({
            "verified": true,
            "strict_knitout": true,
            "wearer_age_class": wearer_age_class,
            "vm_report": vm_report,
            "hardware_execution_authorized": false,
            "physical_knitting_validated": false,
            "fit_claimed": false,
        });
        let text = format!(
            "Verified Knitout v2 stream for {}: {} ops, {} transfers, max float {:.2} mm (hardware_execution_authorized=false)",
            profile.id, vm_report.op_count, vm_report.total_transfers, vm_report.max_float_mm
        );
        return Ok((result, 0, text));
    }

    let doc: KnitDoc = serde_json::from_str(&txt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    if let Some(raw_age) = args.options.get("age-class") {
        let expected_age = parse_age_class(raw_age)?;
        if expected_age != doc.wearer_age_class {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "--age-class {:?} conflicts with knit document wearer_age_class {:?}",
                    expected_age, doc.wearer_age_class
                ),
            )
            .repair("omit --age-class to verify the document's declared wearer_age_class or match it exactly"));
        }
    }
    let qual = read_knit_qualification(args)?;
    let compiled = compile_knit_doc(
        &doc,
        &profile,
        qual.as_ref(),
        expected_knit_material(args)?,
        None,
    )?;
    let knitout = export_knitout_v2(&compiled)?;
    if strict_knitout {
        let ctx = KnitSafetyContext {
            wearer_age_class: doc.wearer_age_class,
            blocked_wale_pitch_mm: doc.gauge.blocked_wale_pitch_mm(),
            source_doc: Some(&doc),
            speed_fraction: if doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
                Some(CalibrationSwatchCaps::MAX_SPEED_FRACTION)
            } else {
                None
            },
            takedown_fraction: if doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
                Some(CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION)
            } else {
                None
            },
        };
        let (_reparsed, readback_report) =
            verify_knitout_v2_readback(&knitout.knitout_text, &profile, &ctx)?;
        if readback_report.program_sha256 != compiled.vm_report.program_sha256 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "strict Knitout v2 read-back digest disagreed with compiled VM report",
            ));
        }
    }
    let result = json!({
        "verified": true,
        "strict_knitout": strict_knitout,
        "vm_report": compiled.vm_report,
        "cert": compiled.cert,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Verified '{}' for {}: {} ops, {} transfers, max float {:.2} mm (hardware_execution_authorized=false)",
        doc.name,
        profile.id,
        compiled.vm_report.op_count,
        compiled.vm_report.total_transfers,
        compiled.vm_report.max_float_mm
    );
    Ok((result, 0, text))
}

fn validate_drape_material_binding(
    doc: &KnitDoc,
    material: &ResolvedMaterial,
    qualification: Option<&KnitSwatchQualification>,
    expected_sha256: Option<&str>,
) -> Result<(), Refusal> {
    for (source, digest) in [
        ("--material-sha256", expected_sha256),
        (
            "KnitDoc material_sha256",
            doc.metadata.get("material_sha256").map(String::as_str),
        ),
    ] {
        if let Some(digest) = digest
            && digest != material.sha256()
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("{source} disagrees with the material selected by --fabric"),
            )
            .repair("select the exact source material used to draft this garment"));
        }
    }
    let Some(qualification) = qualification else {
        return Ok(());
    };
    let family = &doc.stitches[0].cam_stitch_setting.machine_family;
    let profile = parse_machine(family)?;
    qualification.validate_for_production(material.sha256(), &profile.canonical_sha256()?)?;
    if !doc.gauge.relaxed_after_wash {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "supplied --qual describes washed and blocked gauge, but the KnitDoc does not",
        )
        .repair(
            "redraft with the selected swatch's relaxed gauge before using its qualification",
        ));
    }
    for (field, actual, qualified) in [
        (
            "needle_pitch_mm",
            doc.gauge.needle_pitch_mm,
            profile.needle_pitch_mm,
        ),
        (
            "wales_per_100mm",
            doc.gauge.wales_per_100mm,
            qualification.wales_per_100mm,
        ),
        (
            "courses_per_100mm",
            doc.gauge.courses_per_100mm,
            qualification.courses_per_100mm,
        ),
    ] {
        if actual != qualified {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!("KnitDoc {field} ({actual}) disagrees with supplied --qual ({qualified})"),
            )
            .repair("use the gauge and machine recorded for the selected material's swatch"));
        }
    }
    if doc
        .gauge
        .thickness_mm
        .is_some_and(|thickness| thickness != qualification.thickness_mm)
        || doc.stitches.iter().any(|stitch| {
            stitch.cam_stitch_setting.setting != qualification.cam_stitch_setting
                || stitch.cam_stitch_setting.machine_family != profile.id
        })
        || doc
            .metadata
            .get("yarn_lot_id")
            .is_some_and(|lot| lot != &qualification.yarn_lot_id)
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "KnitDoc thickness, stitch-cam process, or retained yarn lot disagrees with supplied --qual",
        )
        .repair("retain the exact swatch process and yarn lot, or qualify the changed process"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cmd_drape_knit(
    args: &Args,
    pattern_path: &str,
    pat: &Value,
    opts: &ftx_drape::run::DrapeOptions,
    nedo_weights: Option<std::sync::Arc<ftx_drape::nedo::NedoWeights>>,
    pose: ftx_body::Pose,
    thumbs: Option<ftx_body::ThumbPose>,
    skinning: ftx_body::SkinningMode,
    hands: ftx_body::HandCollider,
    feet: ftx_body::FootCollider,
    expected_model_sha256: Option<&str>,
) -> Result<(Value, i32, String), Refusal> {
    let doc: KnitDoc = serde_json::from_value(pat.clone())
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, format!("knit pattern: {e}")))?;
    doc.validate()?;

    let audit_zone = args.options.get("audit-patch").map(String::as_str);
    if let Some(zone) = audit_zone {
        let norm = zone.trim().to_ascii_lowercase();
        if !matches!(norm.as_str(), "all" | "boundary" | "selvedge") {
            return Err(bad_input(format!(
                "--audit-patch '{zone}' must be one of all, boundary, or selvedge"
            )));
        }
    }
    let audit_zone_rung1 = args.options.get("audit-patch-rung1").map(String::as_str);
    if let Some(zone) = audit_zone_rung1 {
        let norm = zone.trim().to_ascii_lowercase();
        if !matches!(norm.as_str(), "all" | "boundary" | "selvedge" | "cable") {
            return Err(bad_input(format!(
                "--audit-patch-rung1 '{zone}' must be one of all, boundary, selvedge, or cable"
            )));
        }
    }

    // Freeze the existing whole-fabric selection without adding woven fields to KnitDoc.
    // A gauge qualification never supplies or upgrades the constitutive material model.
    let mut material_pattern = json!({});
    let selected_fabric = super::fabric::load(args)?
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::UnqualifiedProcess,
                "ftx-knit/1 drapes require --fabric with a source-bearing coupled knit material",
            )
            .repair("supply a fabric.material selection containing the constitutive law, mass, thickness, and active contact properties")
        })?
        .apply(&mut material_pattern)?;
    let material = resolve_fabric(&material_pattern["fabric"])?
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::UnqualifiedProcess,
                "a legacy scalar --fabric does not identify a coupled knit material",
            )
            .repair("select a source-bearing fabric.material record with knit_response; estimates require explicit allow_estimates in the selection")
        })?;
    if material.coupled_knit()?.is_none() {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "selected --fabric has no coupled knit constitutive law",
        )
        .repair("select a material record with an independently sourced or explicitly estimated knit_response"));
    }
    let qual = read_knit_qualification(args)?;
    validate_drape_material_binding(
        &doc,
        &material,
        qual.as_ref(),
        expected_knit_material(args)?,
    )?;
    // Resolve all active mechanical/contact capabilities and knit-law solver compatibility before
    // reserving an output directory or decoding the body model.
    ftx_drape::material::resolve(&ftx_pattern::Pattern::new(material_pattern), opts)?;
    let knit_opts = KnitDrapeOptions {
        drape_opts: *opts,
        material: material.clone(),
    };
    ftx_drape::knit::validate_knit_drape_inputs(&doc, &knit_opts)?;
    // The shared source-surface authority admits anatomy and topology before model loading or
    // output creation, identically to the portable route. Unknown annuli never fall back to torso.
    mesh_knit_doc(&doc, 12_000)?;

    let meas_path = required(args, "measurements")?;
    let (meas, meas_bytes) = read_json(meas_path)?;
    let meas = current_measurements(meas)?;
    let out = PathBuf::from(required(args, "out")?);
    reserve_drape_output(&out)?;

    let body_source::PreparedBody {
        model,
        params,
        description,
        source_bytes,
    } = body_source::prepare_bound(args, Some(&meas), expected_model_sha256)?;
    let rest = model.rest(&params)?;
    let posed = pose_fitted_body(&model, &rest, &pose, skinning, thumbs)?;
    let skin = clothing_collider(&model, &posed.vertices, hands, feet)?;
    let full = displayed_skin(&posed.vertices, &model.data().faces, &skin)?;
    let frames = BodyFrames::new(&model, &posed)?;
    let posed_frames = ftx_drape::scene::PosedFrames::new(&frames, pose.arm_pose);
    let body = ftx_drape::run::DrapeBody {
        frames: &posed_frames,
        collision: (&skin.vertices, &skin.triangles),
        display: (&full.vertices, &full.triangles),
        arm_deg: pose.arm_abduction_deg.unwrap_or(ftx_body::Pose::A_POSE_DEG),
        arm_pose: pose.arm_pose,
    };

    let started = std::time::Instant::now();
    let drape_res = drape_knit_doc_with_nedo(&doc, &body, &knit_opts, nedo_weights)?;

    let patch_audit = if let Some(zone) = audit_zone {
        Some(audit_solver_knit_patch(
            &drape_res.solver,
            zone,
            &material,
            doc.gauge.blocked_wale_pitch_mm() * 0.001,
        )?)
    } else {
        None
    };
    let patch_audit_rung1 = if let Some(zone) = audit_zone_rung1 {
        Some(audit_flagged_patch(
            &drape_res,
            &doc,
            zone,
            &LocalPatchAuditConfig::reference_worsted_estimate(),
        )?)
    } else {
        None
    };

    let receipt = &drape_res.assessment.receipt;
    let gating = receipt.gating_flags.clone();
    let receipt_bytes = serde_json::to_vec_pretty(receipt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let surface_bytes = serde_json::to_vec_pretty(&drape_res.surface)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let surface_summary = json!({
        "file": "knit_surface.json",
        "sha256": sha256_hex(&surface_bytes),
        "pattern_sha256": drape_res.surface.pattern_sha256,
        "topology": drape_res.surface.topology,
        "placement": drape_res.surface.placement,
        "vertices": drape_res.surface.vertices.len(),
        "triangles": drape_res.surface.triangles.len(),
        "boundary_loops": drape_res.surface.boundary_loops.len(),
        "course_growth_upward": drape_res.surface.course_growth_upward,
        "basis": "one vertex per source stitch; intrinsic charts and uncapped boundaries from actual parent-loop topology",
    });

    let mut files = vec![
        ("drape_uncertainty_receipt.json", receipt_bytes),
        ("knit_surface.json", surface_bytes),
        (
            "garment.obj",
            obj(&drape_res.solver.x, &drape_res.triangles, None).into_bytes(),
        ),
        (
            "body.obj",
            obj(&full.vertices, &full.triangles, None).into_bytes(),
        ),
    ];
    files.extend(selected_fabric.entries()?);
    if let Some(qualification) = &qual {
        files.push((
            "swatch_qualification.json",
            workspace::json_bytes(&json!(qualification))?,
        ));
    }
    if let Some(source) = source_bytes {
        files.push(("body_fit.json", source));
    }
    let patch_audit_val = if let Some(audit) = &patch_audit {
        let bytes = serde_json::to_vec_pretty(audit)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        files.push(("patch_audit.json", bytes));
        Some(
            serde_json::to_value(audit)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        )
    } else {
        None
    };
    let patch_audit_rung1_val = if let Some(audit) = &patch_audit_rung1 {
        let bytes = serde_json::to_vec_pretty(audit)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        files.push(("patch_audit_rung1.json", bytes));
        Some(
            serde_json::to_value(audit)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
        )
    } else {
        None
    };

    let mut report = json!({
        "schema": "ftx-knit-drape/1",
        "pattern": pattern_path,
        "pattern_schema": ftx_pattern::knit::KNIT_SCHEMA,
        "pattern_name": doc.name,
        "pattern_sha256": receipt.pattern_sha256,
        "material_sha256": receipt.material_sha256,
        "material": drape_res.material_report,
        "fabric_override": selected_fabric.receipt(),
        "swatch_qualification_sha256": qual.as_ref().map(KnitSwatchQualification::canonical_sha256).transpose()?,
        "swatch_qualification_scope": "optional gauge/process identity check; does not qualify constitutive response, physical garment performance, or fit",
        "measurements_sha256": sha256_hex(&meas_bytes),
        "body": description,
        "is_tubular": drape_res.is_tubular,
        "surface": surface_summary,
        "course_range": drape_res.course_range,
        "wale_range": drape_res.wale_range,
        "steps_run": drape_res.steps_run,
        "sew_steps_run": drape_res.sew_steps_run,
        "drape_steps_run": drape_res.drape_steps_run,
        "quiet_gravity_steps": drape_res.quiet_gravity_steps,
        "newton_iterations": drape_res.newton_iterations,
        "unconverged_steps": drape_res.unconverged_steps,
        "max_speed_m_s": drape_res.max_speed_m_s,
        "settled": drape_res.settled,
        "wall_s": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        "flags": gating,
        "gating": gating,
        "drape_uncertainty_receipt": receipt,
        "receipt_sha256": receipt.payload_sha256,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    attach_knit_drape_solver_options(&mut report, opts);
    if !hands.is_wrist() {
        report["hand_collider"] = json!(hands.as_str());
    }
    if !feet.is_ankle() {
        report["foot_collider"] = json!(feet.as_str());
    }
    if let Some(nedo) = drape_res.numerical_nedo_json(opts.newton_strategy) {
        report["numerical"] = json!({ "nedo": nedo });
    }
    if let Some(audit) = &patch_audit_val {
        report["patch_audit"] = audit.clone();
    }
    if let Some(audit) = &patch_audit_rung1_val {
        report["patch_audit_rung1"] = audit.clone();
    }
    write_drape_output(&out, &report, &files)?;

    let code = if gating.is_empty() && drape_res.settled {
        0
    } else {
        2
    };
    let mut file_names: Vec<&str> = std::iter::once("sim_report.json")
        .chain(files.iter().map(|(name, _)| *name))
        .collect();
    file_names.sort();
    file_names.dedup();
    let mut result = json!({
        "out": out,
        "schema": ftx_pattern::knit::KNIT_SCHEMA,
        "gating": gating,
        "settled": drape_res.settled,
        "is_tubular": drape_res.is_tubular,
        "surface": surface_summary,
        "steps_run": drape_res.steps_run,
        "sew_steps_run": drape_res.sew_steps_run,
        "drape_steps_run": drape_res.drape_steps_run,
        "quiet_gravity_steps": drape_res.quiet_gravity_steps,
        "max_speed_m_s": drape_res.max_speed_m_s,
        "material_sha256": receipt.material_sha256,
        "material": drape_res.material_report,
        "fabric_override": selected_fabric.receipt(),
        "drape_uncertainty_receipt": receipt,
        "receipt_sha256": receipt.payload_sha256,
        "files": file_names,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    attach_knit_drape_solver_options(&mut result, opts);
    if !hands.is_wrist() {
        result["hand_collider"] = json!(hands.as_str());
    }
    if !feet.is_ankle() {
        result["foot_collider"] = json!(feet.as_str());
    }
    if let Some(nedo) = drape_res.numerical_nedo_json(opts.newton_strategy) {
        result["numerical"] = json!({ "nedo": nedo });
    }
    if let Some(audit) = patch_audit_val {
        result["patch_audit"] = audit;
    }
    if let Some(audit) = patch_audit_rung1_val {
        result["patch_audit_rung1"] = audit;
    }
    let text = format!(
        "knit drape '{}': {} gating flag(s), {} steps, jamming_margin={:.3}, max_strain_ratio={:.3}\nwrote {}",
        doc.name,
        gating.len(),
        drape_res.steps_run,
        receipt.jamming_margin,
        receipt.max_strain_ratio,
        out.display()
    );
    Ok((result, code, text))
}

fn attach_knit_drape_solver_options(target: &mut Value, opts: &ftx_drape::run::DrapeOptions) {
    if !opts.newton_strategy.is_default() {
        target["newton_strategy"] = json!(opts.newton_strategy);
    }
    if !opts.integrator.is_default() {
        target["integrator"] = json!(opts.integrator);
    }
    if !opts.bending_model.is_default() {
        target["bending_model"] = json!(opts.bending_model);
    }
    if !opts.damping.is_default() {
        target["damping"] = json!(opts.damping);
    }
    if let Some(policy) = opts.adaptive_barrier {
        target["adaptive_barrier"] = json!(policy);
    }
    if let Some(policy) = opts.time_subdivision {
        target["time_subdivision"] = json!(policy);
    }
}

fn cmd_knit_poincloux(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "knit poincloux",
        &[
            "mu",
            "dataset",
            "fit-min-strain",
            "fit-max-strain",
            "check-max-strain",
            "rmse-limit-n",
            "max-error-limit-n",
        ],
    )?;
    no_extra_positional(
        args,
        2,
        "ftx knit poincloux [--mu MU] [--dataset published-sliding] [--json]",
    )?;
    if let Some(dataset) = args.options.get("dataset") {
        if dataset != "published-sliding" {
            return Err(bad_input("--dataset must be published-sliding"));
        }
        if args.options.contains_key("mu") {
            return Err(bad_input(
                "--mu belongs to the legacy surrogate; the published equation fits separate effective branch moduli",
            ));
        }
        use ftx_drape::knit::poincloux_measured::{ComparisonSettings, compare_measured_sliding};
        use ftx_pattern::material_catalog::poincloux::{BoundaryCondition, published_force_data};
        let data = published_force_data(BoundaryCondition::Sliding)?;
        let settings = ComparisonSettings {
            fit_strain_range: [
                opt_f64(args, "fit-min-strain", 0.02)?,
                opt_f64(args, "fit-max-strain", 0.15)?,
            ],
            check_max_strain: opt_f64(args, "check-max-strain", 1.0)?,
            max_rmse_n: opt_f64(args, "rmse-limit-n", 0.1)?,
            max_abs_error_n: opt_f64(args, "max-error-limit-n", 0.25)?,
        };
        let report = compare_measured_sliding(&data, settings)?;
        let code = if report.held_out_agreement { 0 } else { 2 };
        let text = format!(
            "Published sliding-swatch comparison: {} original measurements; FIT cycles 1-3, CHECK cycles 4-5; held-out criteria {}. Local production and wearer fit remain unqualified.",
            report.source_rows,
            if report.held_out_agreement {
                "passed"
            } else {
                "failed (inspect branch refusals and force residuals)"
            },
        );
        return Ok((
            serde_json::to_value(report)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?,
            code,
            text,
        ));
    }
    if [
        "fit-min-strain",
        "fit-max-strain",
        "check-max-strain",
        "rmse-limit-n",
        "max-error-limit-n",
    ]
    .iter()
    .any(|key| args.options.contains_key(*key))
    {
        return Err(bad_input(
            "measurement comparison options require --dataset published-sliding",
        ));
    }
    let mut params = PoinclouxParams::reference_monofilament();
    params.mu_friction = opt_f64(args, "mu", params.mu_friction)?;
    Refusal::finite("mu", params.mu_friction)?;
    if params.mu_friction < 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "--mu cannot be negative",
        ));
    }
    let strains = [0.0, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30];
    let curve = poincloux_uniaxial_curve(&params, &strains)?;
    let rows: Vec<Value> = curve
        .iter()
        .map(|pt| {
            json!({
                "strain_wale": pt.strain_wale,
                "strain_course_free": pt.strain_course_free,
                "tension_frictionless_n_m": pt.tension_frictionless_n_m,
                "tension_loading_n_m": pt.tension_loading_n_m,
                "tension_unloading_n_m": pt.tension_unloading_n_m,
                "jamming_ratio": pt.jamming_ratio,
            })
        })
        .collect();
    let result = json!({
        "model": "legacy_knit_elastica_surrogate",
        "independently_validated": false,
        "published_equation_6": false,
        "mu_friction": params.mu_friction,
        "points": rows,
        "comparison_command": "ftx knit poincloux --dataset published-sliding --json",
    });
    let text = format!(
        "Legacy knit surrogate (mu={:.2}): {} points, peak loading tension {:.2} N/m at strain 0.30. Use --dataset published-sliding for the published equation and measured force comparison.",
        params.mu_friction,
        curve.len(),
        curve.last().map_or(0.0, |p| p.tension_loading_n_m)
    );
    Ok((result, 0, text))
}

fn cmd_knit_import_rve(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(args, "knit import-rve", &["out", "card-sha256"])?;
    no_extra_positional(
        args,
        3,
        "ftx knit import-rve RVE_CARD.json [--card-sha256 HEX] [--out NEW_FILE.json] [--json]",
    )?;
    let out_target = args
        .options
        .get("out")
        .map(|raw| preflight_new_file_output(raw, "import-rve"))
        .transpose()?;
    let card_path = PathBuf::from(&args.positional[2]);
    let txt = read_utf8(&card_path, "offline fs-homog RVE knit card")?;
    // Pin the exact file being parsed. The solve digest inside it is only a source citation.
    let card_sha256 = sha256_hex(txt.as_bytes());
    let expected = args.options.get("card-sha256");
    if expected.is_some_and(|digest| digest != &card_sha256) {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!("RVE card differs from --card-sha256 (read {card_sha256})"),
        )
        .repair("select the original card and its independently recorded lowercase SHA-256"));
    }
    let (card, material) = import_rve_card_json(&txt)?;
    let material_bytes = serde_json::to_vec_pretty(&material)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let material_record_sha256 = sha256_hex(&material_bytes);
    let selection = MaterialSelection {
        id: material.id.clone(),
        record: Some(material.clone()),
        allow_estimates: false,
        ..MaterialSelection::default()
    };
    let resolved = resolve_fabric(&json!({ "material": selection }))?.ok_or_else(|| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            "failed to resolve imported RVE material record into a canonical selection",
        )
    })?;
    let material_sha256 = resolved.sha256().to_string();
    let frozen_selection = serde_json::to_value(resolved.frozen_selection())
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let out_path = if let Some(path) = out_target {
        Some(write_new_file_output(&path, &material_bytes)?)
    } else {
        None
    };
    let rve_claim_basis = material
        .structure
        .get("rve_claim_basis")
        .cloned()
        .unwrap_or_else(|| "MODEL_FIT_ESTIMATE_ONLY".to_string());
    let material_val = serde_json::to_value(&material)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let result = json!({
        "schema": card.schema,
        "id": card.id,
        "name": material.name,
        "evidence": card.evidence,
        "rve_claim_basis": rve_claim_basis,
        "card_sha256": card_sha256,
        "card_sha256_verified": expected.is_some(),
        "mechanics_readiness_promoted": false,
        "hill_mandel_residual": card.hill_mandel_residual,
        "frankensim_rve_sha256": card.frankensim_rve_sha256,
        "material_sha256": material_sha256,
        "material_record_sha256": material_record_sha256,
        "selection": frozen_selection,
        "out": out_path,
        "material": material_val,
        "hardware_execution_authorized": false,
        "physical_knitting_validated": false,
        "fit_claimed": false,
    });
    let text = match &out_path {
        Some(p) => format!(
            "Imported offline fs-homog RVE card '{}' ({:?}, {}, Hill-Mandel {:.2e}) -> {p}",
            card.id, card.evidence, rve_claim_basis, card.hill_mandel_residual
        ),
        None => format!(
            "Validated offline fs-homog RVE card '{}' ({:?}, {}, Hill-Mandel {:.2e}, sha256={material_sha256})",
            card.id, card.evidence, rve_claim_basis, card.hill_mandel_residual
        ),
    };
    let verification = if expected.is_some() {
        "verified"
    } else {
        "unpinned"
    };
    Ok((
        result,
        0,
        format!("{text}\nCard SHA-256 {card_sha256} ({verification})"),
    ))
}

fn validate_dye_qualification_for_plan(
    qual: &YarnDyeingQualification,
    machine: &DyeMachineProfile,
    wearer_age_class: WearerAgeClass,
    expected_material_sha256: Option<&str>,
) -> Result<(), Refusal> {
    let expected_machine_sha256 = machine.canonical_sha256()?;
    let expected_material = expected_material_sha256.unwrap_or(&qual.material_sha256);
    qual.validate_for_wearer(
        wearer_age_class,
        expected_material,
        &expected_machine_sha256,
    )
}

fn validate_dye_regime_preconditions(
    args: &Args,
    regime: DyeingRegime,
    machine: &DyeMachineProfile,
) -> Result<(), Refusal> {
    if regime == DyeingRegime::Regime2FiducialSynced && !machine.has_optical_fiducial_sensor {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "Regime II fiducial-synced dyeing refused: machine profile lacks optical fiducial sensor",
        )
        .repair(
            "supply a --machine-json profile with has_optical_fiducial_sensor: true or switch regimes",
        ));
    }
    if args.options.contains_key("knitout") {
        if regime != DyeingRegime::Regime3InlineDancer {
            return Err(bad_input(
                "--knitout is only valid with --regime inline (Regime III dancer-arm intake synthesis)",
            ));
        }
    } else {
        if args.options.contains_key("knit-machine") {
            return Err(bad_input("--knit-machine requires --knitout PROGRAM.k"));
        }
        if regime == DyeingRegime::Regime3InlineDancer {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "Regime III inline dancer dyeing requires --knitout PROGRAM.k to synthesize the downstream knitting intake timeline",
            )
            .repair(
                "compile the knit pattern to Knitout v2 (`ftx knit swatch` or `ftx knit export`) and pass --knitout PROGRAM.k [--knit-machine ID]",
            ));
        }
    }
    if regime == DyeingRegime::Regime3InlineDancer && machine.accumulator.is_none() {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "Regime III inline dyeing refused: machine profile lacks dancer-arm accumulator",
        )
        .repair("supply a --machine-json profile with a dancer-arm accumulator or choose an offline regime"));
    }
    Ok(())
}

const MAX_DYE_PRIMARY_CHANNELS: usize = 16;

fn optics_for_machine(
    machine: &DyeMachineProfile,
) -> Result<ftx_drape::dye::ResolvedDyeOptics, Refusal> {
    DyeOpticsModel::from_machine_profile(machine)
}

fn preflight_new_output(out: &Path, command: &str) -> Result<(), Refusal> {
    if out.as_os_str().is_empty() {
        return Err(bad_input(format!(
            "`ftx {command}` requires a non-empty --out NEW_DIR"
        )));
    }
    crate::check_new_dir_path(out, command)?;
    match crate::round::symlink_metadata(out) {
        Ok(_) => Err(bad_input(format!(
            "{}: {command} output already exists; use a new directory for every run",
            out.display()
        ))
        .repair("choose a fresh --out path; completed and failed runs are never reused")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(workspace::io_error(out, e)),
    }
}

fn resolve_dye_machine(args: &Args) -> Result<DyeMachineProfile, Refusal> {
    if let Some(path) = args.options.get("machine-json") {
        if args.options.contains_key("machine") || args.options.contains_key("applicator") {
            return Err(bad_input(
                "--machine-json cannot be combined with --machine or --applicator",
            ));
        }
        let txt = read_utf8(Path::new(path), "dye machine profile")?;
        let machine: DyeMachineProfile = serde_json::from_str(&txt)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        if machine.primaries.len() > MAX_DYE_PRIMARY_CHANNELS {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "dye machine '{}' exceeds the {MAX_DYE_PRIMARY_CHANNELS}-primary-channel budget",
                    machine.id
                ),
            ));
        }
        machine.validate()?;
        return Ok(machine);
    }
    let app_machine = match args.options.get("applicator").map(String::as_str) {
        None => None,
        Some("dip" | "dip-3bath" | "multi-bath-dip-v1") => Some("dip-3bath"),
        Some("piezo" | "piezo-cmyk" | "benchtop-piezo-cmyk-v1") => Some("piezo-cmyk"),
        Some(other) => {
            return Err(bad_input(format!(
                "unknown --applicator '{other}' (expected dip or piezo)"
            )));
        }
    };
    let explicit_machine = args.options.get("machine").map(String::as_str);
    let selected = match (app_machine, explicit_machine) {
        (Some(a), Some(m)) => {
            let pa = parse_dye_machine(a)?;
            let pm = parse_dye_machine(m)?;
            if pa.id != pm.id {
                return Err(bad_input(format!(
                    "--applicator '{a}' conflicts with --machine '{m}'"
                )));
            }
            return Ok(pm);
        }
        (Some(a), None) => a,
        (None, Some(m)) => m,
        (None, None) => "piezo-cmyk",
    };
    parse_dye_machine(selected)
}

fn read_dye_qualification_opt(args: &Args) -> Result<Option<YarnDyeingQualification>, Refusal> {
    let path = match (args.options.get("qual"), args.options.get("dye-qual")) {
        (Some(_), Some(_)) => {
            return Err(bad_input("supply either --qual or --dye-qual, not both"));
        }
        (Some(p), None) | (None, Some(p)) => p,
        (None, None) => return Ok(None),
    };
    let txt = read_utf8(&PathBuf::from(path), "yarn dyeing qualification")?;
    let q = serde_json::from_str(&txt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    Ok(Some(q))
}

/// Dispatches `ftx dye <swatch|plan|optimize|verify|export> ...`.
pub(super) fn cmd_dye(args: &Args) -> Result<(Value, i32, String), Refusal> {
    match args.positional.get(1).map(String::as_str) {
        Some("swatch") => cmd_dye_swatch(args),
        Some("plan") => cmd_dye_plan(args),
        Some("optimize") => cmd_dye_optimize(args),
        Some("verify") => cmd_dye_verify(args),
        Some("export") => cmd_dye_export(args),
        _ => Err(bad_input(
            "expected `ftx dye swatch|plan|optimize|verify|export`",
        )),
    }
}

fn cmd_dye_swatch(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "dye swatch",
        &[
            "machine",
            "machine-json",
            "applicator",
            "yarn",
            "material-sha256",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        2,
        "ftx dye swatch --out NEW_DIR [--applicator dip|piezo] [--machine piezo-cmyk|dip-3bath | --machine-json PROFILE.json] [--yarn ID] [--material-sha256 SHA256] [--json]",
    )?;
    let machine = resolve_dye_machine(args)?;
    let yarn_id = args
        .options
        .get("yarn")
        .map(String::as_str)
        .unwrap_or("cotton-120tex");
    let material_sha256 = expected_knit_material(args)?.unwrap_or(SWATCH_MATERIAL_PLACEHOLDER);
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx dye swatch` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "dye swatch")?;
    let kit = export_exp4_bleed_swatch_kit(&machine, yarn_id, material_sha256)?;
    let prog_json = serde_json::to_string_pretty(&kit.program)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;

    reserve_output(&out_dir, "dye swatch")?;
    let files = vec![
        "exp4_dye_program.json".to_string(),
        "exp4_schedule.csv".to_string(),
        "exp4_controller.gcode".to_string(),
        "exp4_cert.json".to_string(),
        "qualification_template.json".to_string(),
    ];
    write_file(&out_dir, "exp4_dye_program.json", prog_json.as_bytes())?;
    write_file(
        &out_dir,
        "exp4_schedule.csv",
        kit.export.schedule_csv.as_bytes(),
    )?;
    write_file(
        &out_dir,
        "exp4_controller.gcode",
        kit.export.controller_gcode.as_bytes(),
    )?;
    write_file(&out_dir, "exp4_cert.json", kit.export.cert_json.as_bytes())?;
    write_file(
        &out_dir,
        "qualification_template.json",
        kit.qualification_template_json.as_bytes(),
    )?;

    let result = json!({
        "machine": machine.id,
        "wearer_age_class": "calibration_swatch_only",
        "not_for_garment_wear": true,
        "out_dir": out_dir.display().to_string(),
        "files": files,
        "gcode_sha256": kit.export.gcode_sha256,
        "cert_sha256": kit.export.cert.cert_sha256,
        "hardware_execution_authorized": false,
        "physical_dyeing_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Generated Exp-4 dye bleed/fastness swatch kit for {} in {} ({} files; not_for_garment_wear=true)",
        machine.id,
        out_dir.display(),
        files.len()
    );
    Ok((result, 0, text))
}

fn select_dye_yarn_run(
    doc: &KnitDoc,
    run_id: Option<u32>,
) -> Result<&ftx_pattern::knit::YarnRun, Refusal> {
    shared_select_dye_yarn_run(doc, run_id)
}

fn knit_doc_to_stitch_map(
    doc: &KnitDoc,
    run_id: Option<u32>,
    force_circular: bool,
    pore_open_fraction: f64,
) -> Result<(KnitStitchMap, i32), Refusal> {
    let mapped = shared_knit_doc_to_stitch_map(
        doc,
        run_id,
        force_circular,
        pore_open_fraction,
        StitchMapBudget::CLI,
    )?;
    Ok((mapped.stitch_map, mapped.w_min))
}

fn render_dye_preview_png(
    stitch_map: &KnitStitchMap,
    w_min: i32,
    predicted_srgb: &[[u8; 3]],
) -> Vec<u8> {
    let w = stitch_map.stitches_per_course.max(1) as usize;
    let h = stitch_map.courses.max(1) as usize;
    let mut rgb = vec![220u8; w * h * 3];
    for (st, color) in stitch_map.stitches.iter().zip(predicted_srgb) {
        let col = (i64::from(st.wale) - i64::from(w_min)).clamp(0, w as i64 - 1) as usize;
        let row = h
            .saturating_sub(1)
            .saturating_sub((st.course as usize).min(h.saturating_sub(1)));
        let base = (row * w + col) * 3;
        rgb[base] = color[0];
        rgb[base + 1] = color[1];
        rgb[base + 2] = color[2];
    }
    ftx_drape::render::png(w, h, &rgb)
}

fn parse_drape_dye_context(
    path: &Path,
    expected_pattern_sha256: Option<&str>,
) -> Result<(f64, f64), Refusal> {
    let txt = read_utf8(path, "knit drape report or receipt")?;
    let val: Value = serde_json::from_str(&txt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let verify_receipt = |receipt: &DrapeUncertaintyReceipt| -> Result<(f64, f64), Refusal> {
        stretch_and_pore_from_drape_receipt(receipt, expected_pattern_sha256)
    };
    if val.get("schema").and_then(Value::as_str)
        == Some(ftx_pattern::knit::DRAPE_UNCERTAINTY_SCHEMA)
    {
        let receipt: DrapeUncertaintyReceipt = serde_json::from_value(val)
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        return verify_receipt(&receipt);
    }
    if let Some(receipt_val) = val.get("drape_uncertainty_receipt")
        && receipt_val.is_object()
    {
        let receipt: DrapeUncertaintyReceipt = serde_json::from_value(receipt_val.clone())
            .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
        return verify_receipt(&receipt);
    }
    if let Some(stretch) = val
        .get("knit_shell")
        .and_then(|k| k.get("maximum_principal_stretch"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        if let Some(expected) = expected_pattern_sha256 {
            let actual = val
                .get("pattern_sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::VerificationMismatch,
                        "drape report is missing pattern_sha256 required to verify against the supplied knit pattern",
                    )
                    .repair("pass the sealed drape_uncertainty_receipt.json or sim_report.json generated from this exact knit pattern")
                })?;
            if actual != expected {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "drape report pattern_sha256 '{actual}' does not match supplied knit pattern '{expected}'"
                    ),
                )
                .repair("pass the sim_report.json or drape_uncertainty_receipt.json generated from this exact knit pattern"));
            }
        }
        let s = stretch.max(1.0);
        let pore = (0.05 + 0.35 * (s - 1.0)).clamp(0.0, 0.95);
        return Ok((s, pore));
    }
    Err(Refusal::new(
        RefusalCode::InvalidDocument,
        format!(
            "{}: --drape must be a sealed ftx-drape-uncertainty/1 receipt or knit drape sim_report.json",
            path.display()
        ),
    )
    .repair("pass drape_uncertainty_receipt.json or sim_report.json produced by `ftx drape`"))
}

fn resolve_regime3_intake_timeline(
    args: &Args,
    regime: DyeingRegime,
    knit_doc: Option<&KnitDoc>,
    stitch_map: &KnitStitchMap,
) -> Result<Option<ftx_pattern::dye::Regime3IntakeTimeline>, Refusal> {
    if let Some(knitout_path) = args.options.get("knitout") {
        if regime != DyeingRegime::Regime3InlineDancer {
            return Err(bad_input(
                "--knitout is only valid with --regime inline (Regime III dancer-arm intake synthesis)",
            ));
        }
        let knitout_txt = read_utf8(Path::new(knitout_path), "Knitout v2 program")?;
        let knitout_prog = ftx_pattern::knit::parse_knitout(&knitout_txt)?;
        let knit_profile = if let Some(mid) = args.options.get("knit-machine") {
            parse_machine(mid)?
        } else if let Some(prof) = knit_doc
            .and_then(|d| d.stitches.first())
            .and_then(|s| parse_machine(&s.cam_stitch_setting.machine_family).ok())
        {
            prof
        } else if let Ok(prof) = parse_machine(&knitout_prog.header.machine) {
            prof
        } else {
            return Err(bad_input(format!(
                "cannot infer knitting machine profile from Knitout header '{}'; pass --knit-machine ID",
                knitout_prog.header.machine
            )));
        };
        let mean_loop_mm =
            (stitch_map.total_yarn_length_m / (stitch_map.stitches.len().max(1) as f64)) * 1000.0;
        Ok(Some(ftx_pattern::knit::synthesize_regime3_intake_timeline(
            &knitout_prog,
            &knit_profile,
            mean_loop_mm,
            0.05,
        )?))
    } else {
        if args.options.contains_key("knit-machine") {
            return Err(bad_input("--knit-machine requires --knitout PROGRAM.k"));
        }
        if regime == DyeingRegime::Regime3InlineDancer {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "Regime III inline dancer dyeing requires --knitout PROGRAM.k to synthesize the downstream knitting intake timeline",
            )
            .repair(
                "compile the knit pattern to Knitout v2 (`ftx knit swatch` or `ftx knit export`) and pass --knitout PROGRAM.k [--knit-machine ID]",
            ));
        }
        Ok(None)
    }
}

fn parse_dye_transport_model(args: &Args) -> Result<Stage1TransportModel, Refusal> {
    let Some(raw) = args.options.get("transport-model").map(String::as_str) else {
        return Ok(Stage1TransportModel::GaussianCapillary);
    };
    let norm = raw.trim().to_ascii_lowercase();
    match norm.as_str() {
        "gaussian" | "gaussian_capillary" | "gaussian_capillary_surrogate" => {
            Ok(Stage1TransportModel::GaussianCapillary)
        }
        "porous"
        | "porous_pde"
        | "porous_yarn_pde"
        | "fs_transport"
        | "lifted_fs_transport_porous_pde" => Ok(Stage1TransportModel::porous_default()),
        _ => Err(bad_input(format!(
            "unknown --transport-model '{raw}' (expected gaussian or porous/porous_yarn_pde)"
        ))),
    }
}

fn cmd_dye_plan(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "dye plan",
        &[
            "machine",
            "machine-json",
            "applicator",
            "age-class",
            "regime",
            "transport-model",
            "knitout",
            "knit-machine",
            "drape",
            "image",
            "qual",
            "dye-qual",
            "material-sha256",
            "courses",
            "wales",
            "circular",
            "drift-eps",
            "drift-sigma",
            "wick-mm",
            "max-iters",
            "cells",
            "name",
            "yarn",
            "yarn-run",
            "out",
        ],
    )?;
    if args.positional.len() != 2 && args.positional.len() != 3 {
        return Err(bad_input(
            "usage: ftx dye plan [PATTERN.knit.json] [--yarn-run ID] --out NEW_DIR [--drape DRAPE.json] [--image PNG] [--qual Q.json [--material-sha256 SHA256]] [--applicator dip|piezo] [--machine ID | --machine-json PROFILE.json] [--regime stripes|pooling|fiducial|inline|jacquard] [--transport-model gaussian|porous|porous_yarn_pde] [--knitout PROGRAM.k [--knit-machine ID]]",
        ));
    }
    let transport_model = parse_dye_transport_model(args)?;
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx dye plan` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "dye plan")?;
    let has_knit_doc = args.positional.get(2).is_some();
    if has_knit_doc && (args.options.contains_key("courses") || args.options.contains_key("wales"))
    {
        return Err(bad_input(
            "--courses and --wales apply only to synthetic grids without a PATTERN.knit.json document",
        ));
    }
    let yarn_run_id = args
        .options
        .get("yarn-run")
        .map(|value| {
            value
                .parse::<u32>()
                .map_err(|_| bad_input("--yarn-run must be an unsigned run identifier"))
        })
        .transpose()?;
    if yarn_run_id.is_some() && !has_knit_doc {
        return Err(bad_input("--yarn-run requires a source knit document"));
    }
    if args.options.contains_key("drape") && !has_knit_doc {
        return Err(bad_input(
            "--drape requires a source PATTERN.knit.json document to verify pattern identity",
        ));
    }
    let expected_material_sha256 = expected_knit_material(args)?;
    if expected_material_sha256.is_some()
        && !args.options.contains_key("qual")
        && !args.options.contains_key("dye-qual")
    {
        return Err(bad_input(
            "--material-sha256 requires --qual or --dye-qual to verify against",
        ));
    }
    let machine = resolve_dye_machine(args)?;
    let resolved_optics = optics_for_machine(&machine)?;
    let optics = &resolved_optics.model;
    let regime = parse_regime(
        args.options
            .get("regime")
            .map(String::as_str)
            .unwrap_or("stripes"),
    )?;
    validate_dye_regime_preconditions(args, regime, &machine)?;
    let synthetic_grid = if has_knit_doc {
        None
    } else {
        let courses = opt_u32(args, "courses", 12)?;
        let wales = opt_u32(args, "wales", 12)?;
        if !(2..=256).contains(&courses) || !(2..=256).contains(&wales) {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "dye grid {courses}x{wales} must be within 2..=256 courses and 2..=256 wales"
                ),
            ));
        }
        Some((courses, wales))
    };
    let explicit_age = args
        .options
        .get("age-class")
        .map(|raw| parse_age_class(raw))
        .transpose()?;
    let knit_doc: Option<KnitDoc> = match args.positional.get(2) {
        Some(path) => {
            let txt = read_utf8(Path::new(path), "knit pattern document")?;
            let doc: KnitDoc = serde_json::from_str(&txt)
                .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
            doc.validate()?;
            Some(doc)
        }
        None => None,
    };
    let source_run = knit_doc
        .as_ref()
        .map(|doc| select_dye_yarn_run(doc, yarn_run_id))
        .transpose()?;
    if let (Some(run), Some(yarn)) = (source_run, args.options.get("yarn"))
        && yarn != &run.yarn_id
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "--yarn disagrees with the selected source yarn run",
        ));
    }
    let wearer_age_class = match (explicit_age, &knit_doc) {
        (Some(parsed), Some(doc)) => {
            if parsed != doc.wearer_age_class {
                return Err(Refusal::new(
                    RefusalCode::VerificationMismatch,
                    format!(
                        "--age-class {:?} conflicts with knit document wearer_age_class {:?}",
                        parsed, doc.wearer_age_class
                    ),
                )
                .repair("omit --age-class to inherit the knit document's wearer_age_class or match it exactly"));
            }
            parsed
        }
        (Some(parsed), None) => parsed,
        (None, Some(doc)) => doc.wearer_age_class,
        (None, None) => WearerAgeClass::CalibrationSwatchOnly,
    };
    if regime == DyeingRegime::Regime3InlineDancer
        && knit_doc
            .as_ref()
            .is_some_and(|doc| doc.yarn_runs.len() != 1)
    {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "inline dyeing requires a single-run knitting intake schedule; a whole multi-run garment cannot stand in for the selected carrier",
        ));
    }
    let qual = read_dye_qualification_opt(args)?;
    if let Some(q) = &qual {
        validate_dye_qualification_for_plan(
            q,
            &machine,
            wearer_age_class,
            expected_material_sha256,
        )?;
    }
    let knit_pattern_sha256 = knit_doc
        .as_ref()
        .map(KnitDoc::canonical_sha256)
        .transpose()?;
    let (aspect_ratio_stretch_bound, pore_open_fraction) = match args.options.get("drape") {
        Some(path) => parse_drape_dye_context(Path::new(path), knit_pattern_sha256.as_deref())?,
        None => (1.0, 0.05),
    };
    let drift = DriftParameters {
        systematic_eps: opt_f64(args, "drift-eps", 0.002)?,
        stochastic_sigma_eta: opt_f64(args, "drift-sigma", 0.015)?,
    };
    let wick_mm = match args.options.get("wick-mm") {
        Some(_) => opt_f64(args, "wick-mm", 1.5)?,
        None => qual.as_ref().map_or(1.5, |q| q.wick_dispersion_mm),
    };
    Refusal::finite("drift-eps", drift.systematic_eps)?;
    Refusal::finite("drift-sigma", drift.stochastic_sigma_eta)?;
    Refusal::finite("wick-mm", wick_mm)?;
    if drift.stochastic_sigma_eta < 0.0 || wick_mm < 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "--drift-sigma and --wick-mm cannot be negative",
        ));
    }
    let max_iters = opt_u32(args, "max-iters", 25)? as usize;
    if !(1..=200).contains(&max_iters) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("--max-iters {max_iters} must be within 1..=200"),
        ));
    }

    let (target, target_image_sha256) = if let Some(img_path) = args.options.get("image") {
        let bytes = crate::read_regular_bounded(
            Path::new(img_path),
            MAX_KNIT_FILE_BYTES,
            "dye target image",
        )?;
        let decoded = load_target_raster_with_limit(&bytes, 16_000_000)?;
        let sha = sha256_hex(&bytes);
        (decoded, Some(sha))
    } else {
        let mut px = Vec::with_capacity(64);
        for y in 0..8 {
            for _x in 0..8 {
                px.push(if y < 4 {
                    [35, 130, 185]
                } else {
                    [215, 165, 45]
                });
            }
        }
        (TargetRaster::from_opaque_srgb(8, 8, px)?, None)
    };

    let (stitch_map, w_min) = if let Some(doc) = &knit_doc {
        knit_doc_to_stitch_map(
            doc,
            yarn_run_id,
            args.options.contains_key("circular"),
            pore_open_fraction,
        )?
    } else {
        let (courses, wales) =
            synthetic_grid.expect("synthetic grid validated when knit_doc is None");
        (
            KnitStitchMap::regular_grid(
                0,
                courses,
                wales,
                0.010,
                args.options.contains_key("circular"),
                pore_open_fraction,
            ),
            0,
        )
    };

    let n_p = optics.primaries.len();
    let default_cells = stitch_map
        .courses
        .saturating_mul(stitch_map.stitches_per_course)
        .saturating_div(2)
        .clamp(8, 128);
    let n_cells = opt_u32(args, "cells", default_cells)? as usize;
    if !(1..=2048).contains(&n_cells) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("--cells {n_cells} must be within 1..=2048"),
        ));
    }
    let shrinkage_axial_frac = qual.as_ref().map_or(0.02, |q| q.shrinkage_axial_pct * 0.01);
    // Pre-compensate wet cell spacing so `ds_dry = ds_m * (1 - shrinkage_axial_frac)` maps all
    // `n_cells` evenly across the full dry garment yarn length without clipping tail stitches.
    let dry_scale = if (0.0..0.25).contains(&shrinkage_axial_frac) {
        1.0 - shrinkage_axial_frac
    } else {
        1.0
    };
    let tr_cfg = CapillaryTransportConfig {
        ds_m: stitch_map.total_yarn_length_m / ((n_cells as f64) * dry_scale),
        sigma_wick_m: wick_mm * 0.001,
        rf_retardations: machine
            .primaries
            .iter()
            .take(n_p)
            .map(|p| p.rf_retardation)
            .collect(),
        fixation_efficiency: vec![0.94; n_p],
        shrinkage_axial_frac,
    };
    let yarn_id = args
        .options
        .get("yarn")
        .cloned()
        .or_else(|| source_run.map(|run| run.yarn_id.clone()))
        .unwrap_or_else(|| "cotton-120tex".to_string());
    let inv_cfg = DyeInverseConfig {
        name: args
            .options
            .get("name")
            .cloned()
            .unwrap_or_else(|| "programmed_yarn_dye".to_string()),
        yarn_id,
        wearer_age_class,
        regime,
        n_cells,
        n_sobol_scenarios: DyeInverseConfig::DEFAULT_SOBOL_SCENARIOS,
        cvar_alpha: 0.90,
        cvar_tau: 0.5,
        lambda_smooth: 0.05,
        lambda_switch: 0.02,
        max_iters,
        skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
        ciede_eps_c: 1e-4,
        drift,
    };
    let regime3_intake_timeline =
        resolve_regime3_intake_timeline(args, regime, knit_doc.as_ref(), &stitch_map)?;
    let uncertainty_ctx = DyeUncertaintyContext {
        qualification_sha256: qual
            .as_ref()
            .map(YarnDyeingQualification::canonical_sha256)
            .transpose()?,
        aspect_ratio_stretch_bound,
        regime3_intake_timeline,
        ..DyeUncertaintyContext::default()
    };
    let opt = optimize_yarn_dye_program_with_transport(
        &target,
        &stitch_map,
        &machine,
        optics,
        &tr_cfg,
        &inv_cfg,
        &uncertainty_ctx,
        transport_model,
    )?;
    let pareto = rank_five_regime_pareto(&target, &stitch_map, &machine, drift, 4);

    let prog_json = serde_json::to_string_pretty(&opt.program)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let receipt_json = serde_json::to_string_pretty(&opt.uncertainty_receipt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let pareto_json = serde_json::to_string_pretty(&pareto)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let preview_png = render_dye_preview_png(&stitch_map, w_min, &opt.predicted_stitch_srgb);

    reserve_output(&out_dir, "dye plan")?;
    write_file(&out_dir, "dye_program.json", prog_json.as_bytes())?;
    write_file(
        &out_dir,
        "dye_uncertainty_receipt.json",
        receipt_json.as_bytes(),
    )?;
    write_file(&out_dir, "pareto_regimes.json", pareto_json.as_bytes())?;
    write_file(&out_dir, "simulated_preview.png", &preview_png)?;

    let files = vec![
        "dye_program.json",
        "dye_uncertainty_receipt.json",
        "pareto_regimes.json",
        "simulated_preview.png",
    ];
    let result = json!({
        "machine": machine.id,
        "uses_machine_spectra": resolved_optics.uses_machine_spectra,
        "regime": regime,
        "is_circular": stitch_map.is_circular,
        "stage1_transport_model": transport_model.metadata_tag(),
        "regime3_intake_events": opt.program.regime3_intake_timeline.as_ref().map(|t| t.events.len()),
        "target_image_sha256": target_image_sha256,
        "knit_pattern_sha256": knit_pattern_sha256,
        "source_yarn_run": source_run,
        "mapped_stitches": stitch_map.stitches.len(),
        "mapped_stitch_yarn_length_m": stitch_map.total_yarn_length_m,
        "aspect_ratio_stretch_bound": aspect_ratio_stretch_bound,
        "delta_e00_p50": opt.delta_e00_p50,
        "delta_e00_p95": opt.delta_e00_p95,
        "gamut_floor_delta_e00": opt.gamut_floor_delta_e00,
        "unreproducible_energy_fraction": opt.unreproducible_energy_fraction,
        "coherent_horizon_circular": opt.coherent_horizons.0,
        "coherent_horizon_flatbed": opt.coherent_horizons.1,
        "uncertainty_receipt_sha256": opt.uncertainty_receipt.payload_sha256,
        "uncertainty_receipt": opt.uncertainty_receipt,
        "pareto_regimes": pareto,
        "files": files,
        "out_dir": out_dir.display().to_string(),
        "hardware_execution_authorized": false,
        "physical_dyeing_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Planned yarn dye program ({} stitches, {} cells, {} iters): p50 dE00={:.2}, p95 dE00={:.2}, horizon circ/flat={}/{} st -> {}",
        stitch_map.stitches.len(),
        n_cells,
        opt.iterations,
        opt.delta_e00_p50,
        opt.delta_e00_p95,
        opt.coherent_horizons.0,
        opt.coherent_horizons.1,
        out_dir.display()
    );
    Ok((result, 0, text))
}

fn cmd_dye_optimize(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "dye optimize",
        &[
            "machine",
            "machine-json",
            "applicator",
            "age-class",
            "regime",
            "transport-model",
            "knitout",
            "knit-machine",
            "courses",
            "wales",
            "circular",
            "drift-eps",
            "drift-sigma",
            "wick-mm",
            "max-iters",
            "image",
            "cells",
            "name",
            "yarn",
            "qual",
            "dye-qual",
            "material-sha256",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        2,
        "ftx dye optimize --out NEW_DIR [--applicator dip|piezo] [--machine ID | --machine-json PROFILE.json] [--age-class CLASS] [--regime R] [--transport-model gaussian|porous|porous_yarn_pde] [--knitout PROGRAM.k [--knit-machine ID]] [--courses N] [--wales N] [--image PATH] [--qual Q.json [--material-sha256 SHA256]]",
    )?;
    let transport_model = parse_dye_transport_model(args)?;
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx dye optimize` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "dye optimize")?;
    let expected_material_sha256 = expected_knit_material(args)?;
    if expected_material_sha256.is_some()
        && !args.options.contains_key("qual")
        && !args.options.contains_key("dye-qual")
    {
        return Err(bad_input(
            "--material-sha256 requires --qual or --dye-qual to verify against",
        ));
    }
    let machine = resolve_dye_machine(args)?;
    let resolved_optics = optics_for_machine(&machine)?;
    let optics = &resolved_optics.model;
    let age_str = args
        .options
        .get("age-class")
        .map(String::as_str)
        .unwrap_or("swatch");
    let wearer_age_class = parse_age_class(age_str)?;
    let regime = parse_regime(
        args.options
            .get("regime")
            .map(String::as_str)
            .unwrap_or("stripes"),
    )?;
    validate_dye_regime_preconditions(args, regime, &machine)?;
    let courses = opt_u32(args, "courses", 12)?;
    let wales = opt_u32(args, "wales", 12)?;
    if !(2..=256).contains(&courses) || !(2..=256).contains(&wales) {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!("dye grid {courses}x{wales} must be within 2..=256 courses and 2..=256 wales"),
        ));
    }
    let is_circular = args.options.contains_key("circular");
    let drift = DriftParameters {
        systematic_eps: opt_f64(args, "drift-eps", 0.002)?,
        stochastic_sigma_eta: opt_f64(args, "drift-sigma", 0.015)?,
    };
    let qual = read_dye_qualification_opt(args)?;
    if let Some(q) = &qual {
        validate_dye_qualification_for_plan(
            q,
            &machine,
            wearer_age_class,
            expected_material_sha256,
        )?;
    }
    let wick_mm = match args.options.get("wick-mm") {
        Some(_) => opt_f64(args, "wick-mm", 1.5)?,
        None => qual.as_ref().map_or(1.5, |q| q.wick_dispersion_mm),
    };
    Refusal::finite("drift-eps", drift.systematic_eps)?;
    Refusal::finite("drift-sigma", drift.stochastic_sigma_eta)?;
    Refusal::finite("wick-mm", wick_mm)?;
    if drift.stochastic_sigma_eta < 0.0 || wick_mm < 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "--drift-sigma and --wick-mm cannot be negative",
        ));
    }
    let max_iters = opt_u32(args, "max-iters", 25)? as usize;
    if !(1..=200).contains(&max_iters) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("--max-iters {max_iters} must be within 1..=200"),
        ));
    }

    let (target, target_image_sha256) = if let Some(img_path) = args.options.get("image") {
        let p = PathBuf::from(img_path);
        let bytes = crate::read_regular_bounded(&p, MAX_KNIT_FILE_BYTES, "dye target image")?;
        let decoded = load_target_raster_with_limit(&bytes, 16_000_000)?;
        let sha = sha256_hex(&bytes);
        (decoded, Some(sha))
    } else {
        // Built-in synthetic two-band stripe test target
        let mut px = Vec::with_capacity(64);
        for y in 0..8 {
            for _x in 0..8 {
                px.push(if y < 4 {
                    [35, 130, 185]
                } else {
                    [215, 165, 45]
                });
            }
        }
        (TargetRaster::from_opaque_srgb(8, 8, px)?, None)
    };

    let stitch_map = KnitStitchMap::regular_grid(0, courses, wales, 0.010, is_circular, 0.05);
    let n_p = optics.primaries.len();
    let default_cells = courses
        .saturating_mul(wales)
        .saturating_div(2)
        .clamp(8, 128);
    let n_cells = opt_u32(args, "cells", default_cells)? as usize;
    if !(1..=2048).contains(&n_cells) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("--cells {n_cells} must be within 1..=2048"),
        ));
    }
    let shrinkage_axial_frac = qual.as_ref().map_or(0.02, |q| q.shrinkage_axial_pct * 0.01);
    // Pre-compensate wet cell spacing so `ds_dry = ds_m * (1 - shrinkage_axial_frac)` maps all
    // `n_cells` evenly across the full dry garment yarn length without clipping tail stitches.
    let dry_scale = if (0.0..0.25).contains(&shrinkage_axial_frac) {
        1.0 - shrinkage_axial_frac
    } else {
        1.0
    };
    let tr_cfg = CapillaryTransportConfig {
        ds_m: stitch_map.total_yarn_length_m / ((n_cells as f64) * dry_scale),
        sigma_wick_m: wick_mm * 0.001,
        rf_retardations: machine
            .primaries
            .iter()
            .take(n_p)
            .map(|p| p.rf_retardation)
            .collect(),
        fixation_efficiency: vec![0.94; n_p],
        shrinkage_axial_frac,
    };
    let inv_cfg = DyeInverseConfig {
        name: args
            .options
            .get("name")
            .cloned()
            .unwrap_or_else(|| "programmed_yarn_dye".to_string()),
        yarn_id: args
            .options
            .get("yarn")
            .cloned()
            .unwrap_or_else(|| "cotton-120tex".to_string()),
        wearer_age_class,
        regime,
        n_cells,
        n_sobol_scenarios: DyeInverseConfig::DEFAULT_SOBOL_SCENARIOS,
        cvar_alpha: 0.90,
        cvar_tau: 0.5,
        lambda_smooth: 0.05,
        lambda_switch: 0.02,
        max_iters,
        skin_underlayer_xyz: srgb_u8_to_xyz_d65([215, 180, 155]),
        ciede_eps_c: 1e-4,
        drift,
    };
    let regime3_intake_timeline = resolve_regime3_intake_timeline(args, regime, None, &stitch_map)?;
    // Even when a custom machine supplies 31-node primary K/S cards, substrate K/S and Saunderson
    // reflectances remain the synthetic cotton baseline rather than qualification-bound measured
    // substrate optics, so keep optical_measurement_basis UnqualifiedUncalibrated and evidence
    // Estimate even when binding `qualification_sha256`.
    let uncertainty_ctx = DyeUncertaintyContext {
        qualification_sha256: qual
            .as_ref()
            .map(YarnDyeingQualification::canonical_sha256)
            .transpose()?,
        regime3_intake_timeline,
        ..DyeUncertaintyContext::default()
    };
    let opt = optimize_yarn_dye_program_with_transport(
        &target,
        &stitch_map,
        &machine,
        optics,
        &tr_cfg,
        &inv_cfg,
        &uncertainty_ctx,
        transport_model,
    )?;
    let pareto = rank_five_regime_pareto(&target, &stitch_map, &machine, drift, 4);

    let prog_json = serde_json::to_string_pretty(&opt.program)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let receipt_json = serde_json::to_string_pretty(&opt.uncertainty_receipt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let pareto_json = serde_json::to_string_pretty(&pareto)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let controller_bundle =
        if wearer_age_class == WearerAgeClass::CalibrationSwatchOnly || qual.is_some() {
            Some(verify_and_export_dye_program_with_receipt(
                &opt.program,
                &machine,
                qual.as_ref(),
                expected_material_sha256,
                Some(&opt.uncertainty_receipt),
            )?)
        } else {
            None
        };

    reserve_output(&out_dir, "dye optimize")?;
    write_file(&out_dir, "dye_program.json", prog_json.as_bytes())?;
    write_file(
        &out_dir,
        "dye_uncertainty_receipt.json",
        receipt_json.as_bytes(),
    )?;
    write_file(&out_dir, "pareto_regimes.json", pareto_json.as_bytes())?;

    let emitted_controller = if let Some(bundle) = controller_bundle {
        write_file(&out_dir, "dye_schedule.csv", bundle.schedule_csv.as_bytes())?;
        write_file(
            &out_dir,
            "dye_controller.gcode",
            bundle.controller_gcode.as_bytes(),
        )?;
        write_file(&out_dir, "dye_cert.json", bundle.cert_json.as_bytes())?;
        true
    } else {
        false
    };

    let result = json!({
        "machine": machine.id,
        "uses_machine_spectra": resolved_optics.uses_machine_spectra,
        "regime": regime,
        "is_circular": stitch_map.is_circular,
        "stage1_transport_model": transport_model.metadata_tag(),
        "regime3_intake_events": opt.program.regime3_intake_timeline.as_ref().map(|t| t.events.len()),
        "target_image_sha256": target_image_sha256,
        "delta_e00_p50": opt.delta_e00_p50,
        "delta_e00_p95": opt.delta_e00_p95,
        "gamut_floor_delta_e00": opt.gamut_floor_delta_e00,
        "unreproducible_energy_fraction": opt.unreproducible_energy_fraction,
        "coherent_horizon_circular": opt.coherent_horizons.0,
        "coherent_horizon_flatbed": opt.coherent_horizons.1,
        "uncertainty_receipt_sha256": opt.uncertainty_receipt.payload_sha256,
        "uncertainty_receipt": opt.uncertainty_receipt,
        "emitted_controller_files": emitted_controller,
        "pareto_regimes": pareto,
        "out_dir": out_dir.display().to_string(),
        "hardware_execution_authorized": false,
        "physical_dyeing_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Optimized yarn dye program ({} cells, {} iters): p50 dE00={:.2}, p95 dE00={:.2}, horizon circ/flat={}/{} st -> {}",
        n_cells,
        opt.iterations,
        opt.delta_e00_p50,
        opt.delta_e00_p95,
        opt.coherent_horizons.0,
        opt.coherent_horizons.1,
        out_dir.display()
    );
    Ok((result, 0, text))
}

fn cmd_dye_verify(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "dye verify",
        &[
            "machine",
            "machine-json",
            "applicator",
            "qual",
            "dye-qual",
            "receipt",
            "material-sha256",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        3,
        "ftx dye verify PROGRAM.json [--applicator dip|piezo] [--machine ID | --machine-json PROFILE.json] [--qual Q.json] [--receipt RECEIPT.json] [--material-sha256 SHA] [--out NEW_DIR] [--json]",
    )?;
    if let Some(out) = args.options.get("out") {
        preflight_new_output(Path::new(out), "dye verify")?;
    }
    let expected_material_sha256 = expected_knit_material(args)?;
    if expected_material_sha256.is_some()
        && !args.options.contains_key("qual")
        && !args.options.contains_key("dye-qual")
    {
        return Err(bad_input(
            "--material-sha256 requires --qual or --dye-qual to verify against",
        ));
    }
    let prog_path = PathBuf::from(&args.positional[2]);
    let txt = read_utf8(&prog_path, "dye program document")?;
    let prog: YarnDyeProgram = serde_json::from_str(&txt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let machine = resolve_dye_machine(args)?;
    let qual = read_dye_qualification_opt(args)?;
    let receipt: Option<DyePlanUncertaintyReceipt> =
        read_optional_knit_json(args, "receipt", "dye plan uncertainty receipt")?;
    let bundle = verify_and_export_dye_program_with_receipt(
        &prog,
        &machine,
        qual.as_ref(),
        expected_material_sha256,
        receipt.as_ref(),
    )?;
    if let Some(out) = args.options.get("out") {
        let out_dir = PathBuf::from(out);
        reserve_output(&out_dir, "dye verify")?;
        write_file(&out_dir, "dye_schedule.csv", bundle.schedule_csv.as_bytes())?;
        write_file(
            &out_dir,
            "dye_controller.gcode",
            bundle.controller_gcode.as_bytes(),
        )?;
        write_file(&out_dir, "dye_cert.json", bundle.cert_json.as_bytes())?;
    }
    let result = json!({
        "verified": true,
        "gcode_sha256": bundle.gcode_sha256,
        "cert": bundle.cert,
        "hardware_execution_authorized": false,
        "physical_dyeing_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Verified dye program '{}' for {}: peak wet tension {:.2} N, dwell [{:.2}, {:.2}] s (hardware_execution_authorized=false)",
        prog.name,
        machine.id,
        bundle.cert.hazard_report.peak_wet_tension_n,
        bundle.cert.hazard_report.min_oven_dwell_s,
        bundle.cert.hazard_report.max_oven_dwell_s
    );
    Ok((result, 0, text))
}

fn cmd_dye_export(args: &Args) -> Result<(Value, i32, String), Refusal> {
    known_options(
        args,
        "dye export",
        &[
            "machine",
            "machine-json",
            "applicator",
            "qual",
            "dye-qual",
            "receipt",
            "material-sha256",
            "out",
        ],
    )?;
    no_extra_positional(
        args,
        3,
        "ftx dye export PROGRAM.json --out NEW_DIR [--qual Q.json] [--receipt RECEIPT.json] [--applicator dip|piezo] [--machine ID | --machine-json PROFILE.json] [--material-sha256 SHA] [--json]",
    )?;
    let out_dir = PathBuf::from(
        args.options
            .get("out")
            .ok_or_else(|| bad_input("`ftx dye export` requires --out NEW_DIR"))?,
    );
    preflight_new_output(&out_dir, "dye export")?;
    let expected_material_sha256 = expected_knit_material(args)?;
    if expected_material_sha256.is_some()
        && !args.options.contains_key("qual")
        && !args.options.contains_key("dye-qual")
    {
        return Err(bad_input(
            "--material-sha256 requires --qual or --dye-qual to verify against",
        ));
    }
    let prog_path = PathBuf::from(&args.positional[2]);
    let txt = read_utf8(&prog_path, "dye program document")?;
    let prog: YarnDyeProgram = serde_json::from_str(&txt)
        .map_err(|e| Refusal::new(RefusalCode::InvalidDocument, e.to_string()))?;
    let machine = resolve_dye_machine(args)?;
    let qual = read_dye_qualification_opt(args)?;
    let receipt: Option<DyePlanUncertaintyReceipt> =
        read_optional_knit_json(args, "receipt", "dye plan uncertainty receipt")?;
    let bundle = verify_and_export_dye_program_with_receipt(
        &prog,
        &machine,
        qual.as_ref(),
        expected_material_sha256,
        receipt.as_ref(),
    )?;

    reserve_output(&out_dir, "dye export")?;
    write_file(&out_dir, "dye_schedule.csv", bundle.schedule_csv.as_bytes())?;
    write_file(
        &out_dir,
        "dye_controller.gcode",
        bundle.controller_gcode.as_bytes(),
    )?;
    write_file(&out_dir, "dye_cert.json", bundle.cert_json.as_bytes())?;

    let files = vec!["dye_schedule.csv", "dye_controller.gcode", "dye_cert.json"];
    let result = json!({
        "verified": true,
        "machine": machine.id,
        "gcode_sha256": bundle.gcode_sha256,
        "cert": bundle.cert,
        "files": files,
        "out_dir": out_dir.display().to_string(),
        "hardware_execution_authorized": false,
        "physical_dyeing_validated": false,
        "fit_claimed": false,
    });
    let text = format!(
        "Exported dye controller for '{}' ({}): peak wet tension {:.2} N, dwell [{:.2}, {:.2}] s -> {} (hardware_execution_authorized=false)",
        prog.name,
        machine.id,
        bundle.cert.hazard_report.peak_wet_tension_n,
        bundle.cert.hazard_report.min_oven_dwell_s,
        bundle.cert.hazard_report.max_oven_dwell_s,
        out_dir.display()
    );
    Ok((result, 0, text))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::parse;
    use ftx_pattern::materials::Evidence;

    fn fresh_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ftx-knit-cli-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn swatch_defaults_export_without_rounding_explicit_cams() {
        let root = fresh_dir("default-cams");
        for (machine, expected) in [
            ("kniterate-7e", [5.0, 8.0]),
            ("shima-12e", [34.7, 54.5]),
            ("stoll-12e", [7.0, 11.0]),
        ] {
            let out = root.join(machine);
            let args = parse(
                &[
                    "knit",
                    "swatch",
                    "--machine",
                    machine,
                    "--needles",
                    "20",
                    "--courses-per-zone",
                    "8",
                    "--created",
                    "2026-11-27T12:00",
                    "--out",
                    out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let (result, code, _) = cmd_knit(&args).unwrap();
            assert_eq!(code, 0);
            let doc: KnitDoc =
                serde_json::from_slice(&std::fs::read(out.join("swatch.knit.json")).unwrap())
                    .unwrap();
            assert!(
                doc.stitches
                    .iter()
                    .all(|stitch| expected.contains(&stitch.cam_stitch_setting.setting))
            );
            for cam in expected {
                assert!(
                    doc.stitches
                        .iter()
                        .any(|stitch| stitch.cam_stitch_setting.setting == cam)
                );
            }
            if machine == "kniterate-7e" {
                assert!(out.join("swatch.kc").is_file());
                assert!(result["backend_export_refusal"].is_null());
                assert!(result["kcode_verification"].is_object());
            }
        }

        let rejected_out = root.join("explicit-quarter-cam");
        let args = parse(
            &[
                "knit",
                "swatch",
                "--cams",
                "5.25,8.25",
                "--created",
                "2026-11-27T12:00",
                "--out",
                rejected_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let refusal = cmd_knit(&args).unwrap_err();
        assert!(refusal.message.contains("integer tenths"));
        assert!(!rejected_out.exists());
    }

    #[test]
    fn knit_and_dye_cli_validate_options_bounds_and_round_trip() {
        let root = fresh_dir("roundtrip");
        let swatch_dir = root.join("swatch");
        let swatch_args = parse(
            &[
                "knit",
                "swatch",
                "--machine",
                "kniterate-7e",
                "--needles",
                "20",
                "--courses-per-zone",
                "8",
                "--cams",
                "5.5,7.5",
                "--created",
                "2026-11-27T12:00",
                "--out",
                swatch_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (swatch_val, code, _) = cmd_knit(&swatch_args).unwrap();
        assert_eq!(code, 0);
        assert_eq!(swatch_val["hardware_execution_authorized"], false);
        assert!(swatch_dir.join("swatch.knit.json").is_file());
        assert!(swatch_dir.join("swatch.k").is_file());
        assert!(!swatch_dir.join("swatch.kc").exists());
        assert_eq!(swatch_val["machine_executable"], false);
        assert_eq!(
            swatch_val["backend_export_refusal"]["code"],
            serde_json::to_value(RefusalCode::UnqualifiedProcess).unwrap()
        );

        // Reusing --out must refuse without overwriting.
        assert!(cmd_knit(&swatch_args).is_err());

        // Verify the generated swatch document cleanly.
        let verify_args = parse(
            &[
                "knit",
                "verify",
                swatch_dir.join("swatch.knit.json").to_str().unwrap(),
                "--machine",
                "kniterate-7e",
            ]
            .map(String::from),
        )
        .unwrap();
        let (ver_val, ver_code, _) = cmd_knit(&verify_args).unwrap();
        assert_eq!(ver_code, 0);
        assert_eq!(ver_val["verified"], true);

        // Unknown options and extra positionals must refuse (never silently drop safety flags).
        // A misspelled boolean flag with no value fails closed during CLI parsing.
        assert!(
            parse(
                &[
                    "knit",
                    "draft",
                    "--age-class",
                    "infant",
                    "--has-drawstrings",
                    "--out",
                    root.join("never-created-1").to_str().unwrap(),
                ]
                .map(String::from),
            )
            .is_err()
        );
        // An unknown valued option reaches `known_options` and must refuse before touching disk.
        let unknown_opt = parse(
            &[
                "knit",
                "draft",
                "--age-class",
                "infant",
                "--qual-file",
                "q.json",
                "--out",
                root.join("never-created-1").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&unknown_opt).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!root.join("never-created-1").exists());

        // Extra positional arguments must also refuse.
        let extra_pos = parse(
            &[
                "knit",
                "verify",
                swatch_dir.join("swatch.knit.json").to_str().unwrap(),
                "unexpected-extra.json",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&extra_pos).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // Invalid --yarn-tex must refuse instead of silently turning into None.
        let bad_tex = parse(
            &[
                "knit",
                "draft",
                "--age-class",
                "adult",
                "--yarn-tex",
                "not-a-number",
                "--out",
                root.join("never-created-2").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&bad_tex).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!root.join("never-created-2").exists());

        // Dye bounds refuse overflow/zero-cells/negative wick before touching disk.
        let bad_grid = parse(
            &[
                "dye",
                "optimize",
                "--courses",
                "100000",
                "--wales",
                "100000",
                "--out",
                root.join("never-created-3").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&bad_grid).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        let zero_cells = parse(
            &[
                "dye",
                "optimize",
                "--courses",
                "6",
                "--wales",
                "6",
                "--cells",
                "0",
                "--out",
                root.join("never-created-4").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&zero_cells).unwrap_err().code,
            RefusalCode::OutOfRange
        );

        // Valid dye optimize -> verify round-trip.
        let dye_dir = root.join("dye");
        let dye_args = parse(
            &[
                "dye",
                "optimize",
                "--courses",
                "6",
                "--wales",
                "6",
                "--max-iters",
                "6",
                "--out",
                dye_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (dye_val, dye_code, _) = cmd_dye(&dye_args).unwrap();
        assert_eq!(dye_code, 0);
        assert_eq!(dye_val["emitted_controller_files"], true);
        assert!(dye_dir.join("dye_uncertainty_receipt.json").is_file());
        assert_eq!(
            dye_val["uncertainty_receipt"]["four_claims"]["color_fidelity_claimed"],
            false
        );
        let dye_verify_args = parse(
            &[
                "dye",
                "verify",
                dye_dir.join("dye_program.json").to_str().unwrap(),
                "--machine",
                "piezo-cmyk",
                "--receipt",
                dye_dir
                    .join("dye_uncertainty_receipt.json")
                    .to_str()
                    .unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (dv_val, dv_code, _) = cmd_dye(&dye_verify_args).unwrap();
        assert_eq!(dv_code, 0);
        assert_eq!(dv_val["verified"], true);
        assert_eq!(
            dv_val["cert"]["uncertainty_receipt_sha256"].as_str(),
            dye_val["uncertainty_receipt_sha256"].as_str()
        );

        let mut tampered_receipt: Value = serde_json::from_str(
            &std::fs::read_to_string(dye_dir.join("dye_uncertainty_receipt.json")).unwrap(),
        )
        .unwrap();
        tampered_receipt["four_claims"]["color_fidelity_claimed"] = json!(true);
        let tampered_receipt_path = root.join("tampered_dye_receipt.json");
        std::fs::write(
            &tampered_receipt_path,
            serde_json::to_string_pretty(&tampered_receipt).unwrap(),
        )
        .unwrap();
        let bad_verify_args = parse(
            &[
                "dye",
                "verify",
                dye_dir.join("dye_program.json").to_str().unwrap(),
                "--machine",
                "piezo-cmyk",
                "--receipt",
                tampered_receipt_path.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&bad_verify_args).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );

        // Adult `dye optimize --dye-qual` binds qualification_sha256 and uses measured wick/shrinkage
        // while keeping `color_fidelity_claimed = false` because CLI still uses synthetic K/S optics.
        let piezo = DyeMachineProfile::benchtop_piezo_cmyk();
        let adult_qual = YarnDyeingQualification {
            id: "dq-cli-adult".to_string(),
            material_sha256: "cotton-120tex-sha".to_string(),
            dye_machine_sha256: piezo.canonical_sha256().unwrap(),
            yarn_lot_id: "lot-1".to_string(),
            dye_lot_id: "dye-1".to_string(),
            wick_dispersion_mm: 1.8,
            shrinkage_axial_pct: 4.5,
            wet_tenacity_retention_ratio: 0.92,
            yarn_breaking_force_n: 8.5,
            yarn_tg_c: None,
            optical_measurement_basis:
                ftx_pattern::dye::OpticalMeasurementBasis::SpectrophotometerD65_10Deg,
            washing_off_validated: true,
            iso_105_c06_grade: Some(4.5),
            iso_105_x12_wet_rub_grade: Some(4.5),
            saliva_fastness_validated: true,
            evidence: ftx_pattern::materials::Evidence::Measured,
            source: ftx_pattern::materials::Source {
                reference: "local:cli_exp4_test".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "synthetic test fixture".to_string(),
            },
            method: "steam fix + wash".to_string(),
            conditioning: std::collections::BTreeMap::new(),
            allow_estimates: false,
        };
        let adult_qual_path = root.join("adult_dye_qual.json");
        std::fs::write(
            &adult_qual_path,
            serde_json::to_string_pretty(&adult_qual).unwrap(),
        )
        .unwrap();
        let adult_dye_dir = root.join("dye-adult");
        let adult_dye_args = parse(
            &[
                "dye",
                "optimize",
                "--age-class",
                "adult",
                "--dye-qual",
                adult_qual_path.to_str().unwrap(),
                "--courses",
                "4",
                "--wales",
                "4",
                "--max-iters",
                "4",
                "--out",
                adult_dye_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (adult_dye_val, adult_dye_code, _) = cmd_dye(&adult_dye_args).unwrap();
        assert_eq!(adult_dye_code, 0);
        assert_eq!(adult_dye_val["emitted_controller_files"], true);
        assert_eq!(
            adult_dye_val["uncertainty_receipt"]["four_claims"]["color_fidelity_claimed"],
            false
        );
        assert_eq!(
            adult_dye_val["uncertainty_receipt"]["dressed_appearance"]["differential_shrinkage_stretch_perturbation_flagged"],
            true
        );
        assert_eq!(
            adult_dye_val["uncertainty_receipt"]["qualification_sha256"].as_str(),
            Some(adult_qual.canonical_sha256().unwrap().as_str())
        );

        // Brother KH-930 AYAB swatch emits 1-bit PNG + checklist and seals matching cert.json.
        let ayab_dir = root.join("ayab-swatch");
        let ayab_args = parse(
            &[
                "knit",
                "swatch",
                "--machine",
                "brother-kh930",
                "--needles",
                "16",
                "--courses-per-zone",
                "6",
                "--cams",
                "4.0,6.0",
                "--created",
                "2026-11-27T12:00",
                "--out",
                ayab_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (ayab_val, ayab_code, _) = cmd_knit(&ayab_args).unwrap();
        assert_eq!(ayab_code, 0);
        assert!(ayab_dir.join("swatch_ayab.png").is_file());
        assert!(ayab_dir.join("ayab_session_checklist.json").is_file());
        for name in ["ayab_instructions.txt", "ayab_schedule.csv"] {
            assert!(
                !std::fs::read_to_string(ayab_dir.join(name))
                    .unwrap()
                    .is_empty()
            );
            assert!(
                ayab_val["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|file| file == name)
            );
        }
        let cert_json: Value =
            serde_json::from_str(&std::fs::read_to_string(ayab_dir.join("cert.json")).unwrap())
                .unwrap();
        let qual_tpl_json: Value = serde_json::from_str(
            &std::fs::read_to_string(ayab_dir.join("qualification_template.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            qual_tpl_json["material_sha256"].as_str(),
            Some(SWATCH_MATERIAL_PLACEHOLDER)
        );
        assert_eq!(cert_json["automated_carriage_control"], false);
        assert_eq!(
            cert_json["cert_sha256"].as_str(),
            ayab_val["cert_sha256"].as_str()
        );

        // Tier-B Shima swatch emits verified Knitout v2 + vendor_handoff_manifest.json (machine_executable=false).
        let shima_swatch_dir = root.join("shima-swatch");
        let shima_swatch_args = parse(
            &[
                "knit",
                "swatch",
                "--machine",
                "shima-12e",
                "--needles",
                "16",
                "--courses-per-zone",
                "6",
                "--cams",
                "5.0,7.0",
                "--created",
                "2026-11-27T12:00",
                "--out",
                shima_swatch_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, shima_code, _) = cmd_knit(&shima_swatch_args).unwrap();
        assert_eq!(shima_code, 0);
        let manifest_json: Value = serde_json::from_str(
            &std::fs::read_to_string(shima_swatch_dir.join("vendor_handoff_manifest.json"))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(manifest_json["machine_executable"], false);
        assert_eq!(manifest_json["hardware_execution_authorized"], false);

        // Exp-4 dye swatch kit emits verified files with not_for_garment_wear=true.
        let dye_swatch_dir = root.join("dye-swatch");
        let dye_swatch_args = parse(
            &[
                "dye",
                "swatch",
                "--machine",
                "piezo-cmyk",
                "--yarn",
                "cotton-120tex",
                "--out",
                dye_swatch_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (ds_val, ds_code, _) = cmd_dye(&dye_swatch_args).unwrap();
        assert_eq!(ds_code, 0);
        assert_eq!(ds_val["not_for_garment_wear"], true);
        assert_eq!(ds_val["hardware_execution_authorized"], false);
        assert!(dye_swatch_dir.join("exp4_controller.gcode").is_file());
        assert!(dye_swatch_dir.join("qualification_template.json").is_file());

        // Hand-knit draft reports honesty flags & files; Shima proprietary binary refuses fail-closed.
        let hand_dir = root.join("hand-panel");
        let hand_args = parse(
            &[
                "knit",
                "draft",
                "--machine",
                "hand-knit",
                "--age-class",
                "infant",
                "--created",
                "2026-11-27T12:00",
                "--out",
                hand_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (hand_val, hand_code, _) = cmd_knit(&hand_args).unwrap();
        assert_eq!(hand_code, 0);
        assert_eq!(hand_val["hardware_execution_authorized"], false);
        assert_eq!(hand_val["physical_knitting_validated"], false);
        assert_eq!(hand_val["fit_claimed"], false);
        assert!(hand_dir.join("chart.svg").is_file());
        assert!(hand_dir.join("chart.pdf").is_file());

        let shima_prop = parse(
            &[
                "knit",
                "draft",
                "--machine",
                "shima-12e",
                "--age-class",
                "adult",
                "--allow-proprietary-binary",
                "--out",
                root.join("never-created-shima").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&shima_prop).unwrap_err().code,
            RefusalCode::OpaqueProprietaryTarget
        );
        assert!(!root.join("never-created-shima").exists());

        // Generic 12E V-bed and slider-bed profiles resolve via CLI `--machine`.
        for machine_id in ["generic-vbed-12e", "generic-slider-12e"] {
            let vbed_dir = root.join(format!("swatch-{machine_id}"));
            let vbed_args = parse(
                &[
                    "knit",
                    "swatch",
                    "--machine",
                    machine_id,
                    "--needles",
                    "16",
                    "--courses-per-zone",
                    "6",
                    "--created",
                    "2026-11-27T12:00",
                    "--out",
                    vbed_dir.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let (vbed_val, vbed_code, _) = cmd_knit(&vbed_args).unwrap();
            assert_eq!(vbed_code, 0);
            assert_eq!(vbed_val["machine"], machine_id);
            assert!(vbed_dir.join("swatch.k").is_file());
        }

        // `ftx dye plan` refuses unrecognized `--drape` JSON, refuses `--age-class` downgrades of
        // an infant knit doc, and refuses huge wale-span knit docs before preview allocation.
        let bogus_drape = root.join("bogus_drape.json");
        std::fs::write(&bogus_drape, br#"{"unrelated": true}"#).unwrap();
        let bad_drape_plan = parse(
            &[
                "dye",
                "plan",
                "--drape",
                bogus_drape.to_str().unwrap(),
                "--out",
                root.join("never-bad-drape").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&bad_drape_plan).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!root.join("never-bad-drape").exists());

        let infant_downgrade = parse(
            &[
                "dye",
                "plan",
                hand_dir.join("pattern.knit.json").to_str().unwrap(),
                "--age-class",
                "adult",
                "--out",
                root.join("never-downgrade").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&infant_downgrade).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        assert!(!root.join("never-downgrade").exists());

        let mut huge_knit: KnitDoc =
            serde_json::from_slice(&std::fs::read(swatch_dir.join("swatch.knit.json")).unwrap())
                .unwrap();
        huge_knit.stitches[0].wale = -500_000;
        huge_knit.stitches[1].wale = 500_000;
        let huge_knit_path = root.join("huge_span.knit.json");
        std::fs::write(&huge_knit_path, serde_json::to_vec(&huge_knit).unwrap()).unwrap();
        let huge_plan = parse(
            &[
                "dye",
                "plan",
                huge_knit_path.to_str().unwrap(),
                "--out",
                root.join("never-huge").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&huge_plan).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        assert!(!root.join("never-huge").exists());
    }

    #[test]
    fn published_force_comparison_reaches_cli_and_keeps_failed_physical_checks() {
        let args =
            parse(&["knit", "poincloux", "--dataset", "published-sliding"].map(String::from))
                .unwrap();
        let (result, code, text) = cmd_knit(&args).unwrap();
        assert_eq!(code, 2);
        assert_eq!(result["source_rows"], 18_141);
        assert_eq!(result["fit_cycles"], json!([1, 2, 3]));
        assert_eq!(result["check_cycles"], json!([4, 5]));
        assert_eq!(result["held_out_agreement"], false);
        assert!(result["branches"][1]["fit_refusal"].is_object());
        assert_eq!(result["local_production_qualified"], false);
        assert_eq!(result["wearer_fit_claimed"], false);
        assert!(text.contains("criteria failed"));
        let mixed = parse(
            &[
                "knit",
                "poincloux",
                "--dataset",
                "published-sliding",
                "--mu",
                "0.2",
            ]
            .map(String::from),
        )
        .unwrap();
        assert!(cmd_knit(&mixed).is_err());
        let legacy = parse(&["knit", "poincloux"].map(String::from)).unwrap();
        let (result, code, _) = cmd_knit(&legacy).unwrap();
        assert_eq!(code, 0);
        assert_eq!(result["independently_validated"], false);
        assert_eq!(result["published_equation_6"], false);
    }

    #[test]
    fn production_draft_uses_qualified_gauge_and_requires_independent_material_identity() {
        let root = fresh_dir("qualified-panel");
        let profile = MachineProfile::kniterate_7e();
        let material_sha256 = "a".repeat(64);
        let qualification = json!({
            "id": "synthetic-washed-swatch",
            "material_sha256": material_sha256,
            "machine_sha256": profile.canonical_sha256().unwrap(),
            "yarn_lot_id": "synthetic-lot",
            "was_washed_and_blocked": true,
            "wales_per_100mm": 20.0,
            "courses_per_100mm": 25.0,
            "thickness_mm": 1.6,
            "cam_stitch_setting": 6.0,
            "evidence": ftx_pattern::materials::Evidence::Measured,
            "source": {
                "reference": "synthetic:test",
                "accessed_on": "2026-11-27",
                "note": "synthetic compiler regression, not measured fabric"
            },
            "method": "synthetic exact gauge",
            "conditioning": {}
        });
        let qual_path = root.join("qualification.json");
        std::fs::write(&qual_path, serde_json::to_vec(&qualification).unwrap()).unwrap();
        let out_dir = root.join("panel");
        let mut args = parse(
            &[
                "knit",
                "draft",
                "--age-class",
                "adult",
                "--machine",
                "kniterate-7e",
                "--qual",
                qual_path.to_str().unwrap(),
                "--material-sha256",
                &material_sha256,
                "--width-mm",
                "100",
                "--chest-mm",
                "100",
                "--length-mm",
                "100",
                "--armhole-mm",
                "0",
                "--armhole-inset-mm",
                "0",
                "--rib-courses",
                "0",
                "--created",
                "2026-11-27T12:00",
                "--out",
                out_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();

        let selected_source = args.options.remove("material-sha256").unwrap();
        assert_eq!(
            cmd_knit(&args).unwrap_err().code,
            RefusalCode::UnqualifiedProcess
        );
        assert!(!out_dir.exists());
        args.options
            .insert("material-sha256".to_string(), selected_source);

        args.options.insert("wales".to_string(), "22".to_string());
        assert_eq!(
            cmd_knit(&args).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        assert!(!out_dir.exists());
        args.options.remove("wales");

        let (result, code, _) = cmd_knit(&args).unwrap();
        assert_eq!(code, 0);
        assert_eq!(result["machine_executable"], false);
        assert!(result["backend_export_refusal"].is_null());
        assert!(out_dir.join("program.kc").exists());
        assert!(out_dir.join("kcode_verification.json").exists());
        assert_eq!(
            result["kcode_verification"]["hardware_execution_authorized"],
            false
        );
        let pattern_path = out_dir.join("pattern.knit.json");
        let doc: KnitDoc = serde_json::from_slice(&std::fs::read(&pattern_path).unwrap()).unwrap();
        assert_eq!(doc.gauge.wales_per_100mm, 20.0);
        assert_eq!(doc.gauge.courses_per_100mm, 25.0);
        assert_eq!(doc.gauge.thickness_mm, Some(1.6));
        assert!(doc.gauge.relaxed_after_wash);
        assert_eq!(doc.metadata["material_sha256"], material_sha256);
        assert_eq!(doc.metadata["yarn_lot_id"], "synthetic-lot");
        assert!(
            doc.stitches
                .iter()
                .all(|st| st.cam_stitch_setting.setting == 6.0)
        );

        let cables_path = root.join("cables.json");
        std::fs::write(
            &cables_path,
            serde_json::to_vec(&json!([{
                "course": 4, "left_wales": [-2, -1], "right_wales": [0, 1], "left_in_front": true
            }]))
            .unwrap(),
        )
        .unwrap();
        let constructions: &[(&str, &[(&str, &str)])] = &[
            (
                "neckline",
                &[
                    ("neck-mm", "40"),
                    ("neck-depth-mm", "16"),
                    ("shoulder-short-row-pairs", "1"),
                ],
            ),
            (
                "ribbed-tube",
                &[
                    ("style", "tube"),
                    ("chest-mm", "120"),
                    ("neck-mm", "80"),
                    ("yoke-mm", "48"),
                    ("length-mm", "48"),
                    ("rib-courses", "2"),
                    ("collar-rib", "2"),
                ],
            ),
            (
                "branched",
                &[
                    ("style", "pullover"),
                    ("chest-mm", "120"),
                    ("neck-mm", "80"),
                    ("yoke-mm", "48"),
                    ("length-mm", "48"),
                    ("sleeve-cuff-mm", "40"),
                    ("upper-arm-mm", "60"),
                    ("sleeve-length-mm", "48"),
                    ("cuff-rib", "2"),
                    ("rib-courses", "2"),
                    ("collar-rib", "2"),
                ],
            ),
            ("cabled", &[("cables", cables_path.to_str().unwrap())]),
        ];
        for (label, options) in constructions {
            let mut request = Args {
                positional: args.positional.clone(),
                options: args.options.clone(),
                values: args.values.clone(),
                json: args.json,
            };
            let destination = root.join(label);
            request
                .options
                .insert("out".into(), destination.to_str().unwrap().into());
            // The base request is the panel's; a tube or pullover takes no panel shaping options.
            if options
                .iter()
                .any(|(key, value)| *key == "style" && *value != "panel")
            {
                for key in [
                    "width-mm",
                    "armhole-mm",
                    "armhole-inset-mm",
                    "neck-depth-mm",
                ] {
                    request.options.remove(key);
                }
            }
            for (key, value) in *options {
                request.options.insert((*key).into(), (*value).into());
            }
            let (output, exit, _) =
                cmd_knit(&request).unwrap_or_else(|error| panic!("{label}: {error:?}"));
            assert_eq!(exit, 0, "{label}");
            assert!(
                output["backend_export_refusal"].is_null(),
                "{label}: {}",
                output["backend_export_refusal"]
            );
            let saved: KnitDoc = serde_json::from_slice(
                &std::fs::read(destination.join("pattern.knit.json")).unwrap(),
            )
            .unwrap();
            let compiled = compile_knit_doc(
                &saved,
                &profile,
                Some(&serde_json::from_value(qualification.clone()).unwrap()),
                Some(&material_sha256),
                None,
            )
            .unwrap();
            let kc = std::fs::read_to_string(destination.join("program.kc")).unwrap();
            ftx_export::knit::verify_kniterate_kc_roundtrip(&kc, &compiled, &profile).unwrap();
            let budget = &output["kcode_verification"]["takedown"];
            assert_eq!(budget["physical_takedown_calibrated"], false);
            assert!(
                budget["max_held_advance_units"].as_u64().unwrap()
                    <= budget["limit_units"].as_u64().unwrap()
            );
            match *label {
                "neckline" => assert_eq!(saved.short_row_turns.len(), 2),
                "branched" => assert_eq!(
                    saved.metadata["boundary_rings"],
                    "waist_hem,neck,left_wrist_cuff,right_wrist_cuff"
                ),
                "cabled" => assert_eq!(saved.cable_groups.len(), 1),
                _ => assert_eq!(saved.metadata["tube_structure"], "half_gauge_1x1_rib"),
            }
        }

        let verify = parse(
            &[
                "knit",
                "verify",
                pattern_path.to_str().unwrap(),
                "--machine",
                "kniterate-7e",
                "--qual",
                qual_path.to_str().unwrap(),
                "--material-sha256",
                &material_sha256,
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(cmd_knit(&verify).unwrap().1, 0);
        let mut wrong_source = verify;
        wrong_source
            .options
            .insert("material-sha256".to_string(), "b".repeat(64));
        assert_eq!(
            cmd_knit(&wrong_source).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn knit_and_dye_cli_refuse_directories_and_unix_fifos_without_blocking() {
        let root = fresh_dir("nonregular");
        let dir_str = root.to_str().unwrap();

        let knit_dir = parse(&["knit", "verify", dir_str].map(String::from)).unwrap();
        assert_eq!(
            cmd_knit(&knit_dir).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let dye_dir = parse(&["dye", "verify", dir_str].map(String::from)).unwrap();
        assert_eq!(
            cmd_dye(&dye_dir).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        #[cfg(unix)]
        {
            let fifo = root.join("knit.fifo");
            let created = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .is_ok_and(|s| s.success());
            assert!(created, "mkfifo should create test FIFO");
            let fifo_str = fifo.to_str().unwrap();
            let knit_fifo = parse(&["knit", "verify", fifo_str].map(String::from)).unwrap();
            assert_eq!(
                cmd_knit(&knit_fifo).unwrap_err().code,
                RefusalCode::InvalidDocument
            );
            let dye_fifo = parse(&["dye", "verify", fifo_str].map(String::from)).unwrap();
            assert_eq!(
                cmd_dye(&dye_fifo).unwrap_err().code,
                RefusalCode::InvalidDocument
            );
        }
    }

    #[test]
    fn combined_panel_command_saves_connected_edges_and_anchored_shoulders() {
        let out = fresh_dir("combined-panel").join("panel");
        let args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--age-class",
                "adult",
                "--machine",
                "hand-knit",
                "--connected-increases",
                "--shoulder-short-row-pairs",
                "2",
                "--width-mm",
                "96",
                "--chest-mm",
                "120",
                "--length-mm",
                "160",
                "--armhole-mm",
                "48",
                "--armhole-inset-mm",
                "16",
                "--neck-mm",
                "40",
                "--neck-depth-mm",
                "40",
                "--rib-courses",
                "2",
                "--wales",
                "25",
                "--courses",
                "25",
                "--out",
                out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (result, exit, _) = cmd_knit(&args).unwrap();
        assert_eq!(exit, 0);
        assert_eq!(result["metadata"]["connected_split_count"], "6");
        let saved: KnitDoc =
            serde_json::from_slice(&std::fs::read(out.join("pattern.knit.json")).unwrap()).unwrap();
        assert_eq!(saved.short_row_turns.len(), 4);
        assert!(saved.short_row_turns.iter().all(|turn| turn.anchored));
    }

    #[test]
    fn connected_increase_flag_rejects_incompatible_drafting_options() {
        for extra in [
            vec!["--style", "tube"],
            vec!["--style", "pullover", "--shoulder-short-row-pairs", "1"],
        ] {
            let mut argv: Vec<_> = [
                "knit",
                "draft",
                "--age-class",
                "adult",
                "--connected-increases",
                "--out",
                "unused-connected-output",
            ]
            .into_iter()
            .map(String::from)
            .collect();
            argv.extend(extra.into_iter().map(String::from));
            let args = parse(&argv).unwrap();
            assert!(args.options.contains_key("connected-increases"));
            let refusal = cmd_knit(&args).unwrap_err();
            assert!(refusal.message.contains("--connected-increases"));
        }
        assert_eq!(
            parse_shell_region("full-lower-body").unwrap(),
            KnitShellRegion::FullLowerBody
        );
    }

    fn multi_run_dye_doc() -> KnitDoc {
        use ftx_pattern::knit::{CarrierId, CourseDir, KnitPass};

        let profile = MachineProfile::kniterate_7e();
        let mut doc =
            ftx_pattern::knit::draft_calibration_swatch(&profile, "first-yarn", 4, 2, &[7.0])
                .unwrap();
        let first = doc.yarn_runs[0].clone();
        let mut second = first.clone();
        second.run_id = 17;
        second.carrier_id = CarrierId("2".into());
        second.yarn_id = "second-yarn".into();
        let count = doc.stitches.len() as u32;
        let copies: Vec<_> = doc
            .stitches
            .iter()
            .map(|node| {
                let mut copy = node.clone();
                copy.id += count;
                copy.wale += 20;
                copy.carrier_ids = vec![second.carrier_id.clone()];
                copy.yarn_id = second.yarn_id.clone();
                copy.yarn_length_mm = Some(3.0 + f64::from(copy.id));
                for parent in &mut copy.parents {
                    parent.stitch_id += count;
                }
                copy
            })
            .collect();
        second.total_yarn_length_m = copies
            .iter()
            .map(|node| node.yarn_length_mm.unwrap() * 0.001)
            .sum();
        doc.stitches.extend(copies);
        doc.yarn_runs.push(second);
        // Complete alternating carriage passes intentionally differ from sorting every
        // carrier by course parity. The selected second yarn always travels left to right.
        for course in first.start_course..=first.end_course {
            for carrier in ["1", "2"] {
                let mut ids: Vec<_> = doc
                    .stitches
                    .iter()
                    .filter(|node| node.course == course && node.carrier_ids[0].as_str() == carrier)
                    .map(|node| (node.wale, node.id))
                    .collect();
                ids.sort_by_key(|&(wale, _)| wale);
                let direction = if carrier == "1" {
                    CourseDir::Minus
                } else {
                    CourseDir::Plus
                };
                if direction == CourseDir::Minus {
                    ids.reverse();
                }
                doc.passes.push(KnitPass {
                    direction,
                    stitch_ids: ids.into_iter().map(|(_, id)| id).collect(),
                });
            }
        }
        doc.validate().unwrap();
        doc
    }

    #[test]
    fn dye_mapping_selects_independent_runs_and_preserves_explicit_pass_order() {
        let mut doc = multi_run_dye_doc();
        assert!(knit_doc_to_stitch_map(&doc, None, false, 0.05).is_err());
        assert!(knit_doc_to_stitch_map(&doc, Some(999), false, 0.05).is_err());
        let (map, minimum_wale) = knit_doc_to_stitch_map(&doc, Some(17), false, 0.05).unwrap();
        assert!(
            !map.is_circular,
            "independent flat passes do not imply a tube"
        );
        assert_eq!(map.run_id, 17);
        assert_eq!(map.stitches.len() * 2, doc.stitches.len());
        assert!(minimum_wale >= 20);
        let expected: Vec<_> = doc
            .passes
            .iter()
            .flat_map(|pass| &pass.stitch_ids)
            .filter_map(|id| {
                doc.stitches
                    .iter()
                    .find(|node| node.id == *id && node.carrier_ids[0].as_str() == "2")
            })
            .collect();
        let mut arc = 0.0;
        for (mapped, source) in map.stitches.iter().zip(expected) {
            assert_eq!(mapped.wale, source.wale);
            assert_eq!(mapped.s_start_m, arc);
            arc += source.yarn_length_mm.unwrap() * 0.001;
            assert_eq!(mapped.s_end_m, arc);
        }
        assert_eq!(map.total_yarn_length_m, arc);
        let mut ambiguous = doc.clone();
        let mut overlapping = ambiguous.yarn_runs[1].clone();
        overlapping.run_id = 18;
        ambiguous.yarn_runs.push(overlapping);
        assert!(knit_doc_to_stitch_map(&ambiguous, Some(17), false, 0.05).is_err());
        let mut zero_length = doc.clone();
        zero_length
            .stitches
            .iter_mut()
            .find(|node| node.carrier_ids[0].as_str() == "2")
            .unwrap()
            .yarn_length_mm = Some(0.0);
        assert!(knit_doc_to_stitch_map(&zero_length, Some(17), false, 0.05).is_err());
        assert!(knit_doc_to_stitch_map(&doc, Some(17), false, 0.96).is_err());
        doc.passes.clear();
        assert_eq!(
            knit_doc_to_stitch_map(&doc, Some(17), false, 0.05)
                .unwrap_err()
                .code,
            RefusalCode::UnqualifiedProcess
        );
    }

    #[test]
    fn dye_plan_selected_run_is_bound_and_refusals_leave_no_output() {
        let root = fresh_dir("dye-runs");
        let doc = multi_run_dye_doc();
        let input = root.join("source.json");
        std::fs::write(&input, serde_json::to_vec(&doc).unwrap()).unwrap();
        for (label, extra) in [
            ("ambiguous", Vec::<&str>::new()),
            ("missing", vec!["--yarn-run", "999"]),
            (
                "changed-yarn",
                vec!["--yarn-run", "17", "--yarn", "unrelated-yarn"],
            ),
            (
                "wrong-intake",
                vec!["--yarn-run", "17", "--regime", "inline"],
            ),
        ] {
            let output = root.join(label);
            let mut argv = vec![
                "dye".to_string(),
                "plan".to_string(),
                input.display().to_string(),
                "--out".to_string(),
                output.display().to_string(),
            ];
            argv.extend(extra.into_iter().map(String::from));
            assert!(cmd_dye(&parse(&argv).unwrap()).is_err());
            assert!(!output.exists());
        }
        let output = root.join("selected");
        let argv = [
            "dye".to_string(),
            "plan".to_string(),
            input.display().to_string(),
            "--yarn-run".to_string(),
            "17".to_string(),
            "--max-iters".to_string(),
            "1".to_string(),
            "--cells".to_string(),
            "8".to_string(),
            "--out".to_string(),
            output.display().to_string(),
        ];
        let (result, code, _) = cmd_dye(&parse(&argv).unwrap()).unwrap();
        assert_eq!(code, 0);
        assert_eq!(result["source_yarn_run"]["run_id"], 17);
        assert_eq!(result["source_yarn_run"]["yarn_id"], "second-yarn");
        assert_eq!(result["mapped_stitches"], doc.stitches.len() / 2);
        let program: Value =
            serde_json::from_slice(&std::fs::read(output.join("dye_program.json")).unwrap())
                .unwrap();
        assert_eq!(program["yarn_id"], "second-yarn");
        assert_eq!(program["run_id"], 17);
    }

    #[test]
    fn dye_stitch_map_preserves_flat_rib_parity_and_drape_receipt_binding() {
        let profile = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let panel = ftx_pattern::knit::draft_shaped_panel(
            &ParametricPanelSpec {
                name: "ribbed_flat_panel".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 200.0,
                chest_width_mm: 220.0,
                length_mm: 200.0,
                armhole_depth_mm: 60.0,
                armhole_inset_total_mm: 24.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 4,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: ftx_pattern::knit::CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &profile,
        )
        .unwrap();
        let (panel_map, _) = knit_doc_to_stitch_map(&panel, None, false, 0.05).unwrap();
        assert!(
            !panel_map.is_circular,
            "flat panel with 1x1 rib hem must stay flatbed boustrophedon"
        );
        let c1_wales: Vec<i32> = panel_map
            .stitches
            .iter()
            .filter(|s| s.course == 1)
            .map(|s| s.wale)
            .collect();
        assert!(
            c1_wales.windows(2).all(|w| w[0] >= w[1]),
            "odd flatbed course must traverse right-to-left: {c1_wales:?}"
        );

        let tube_spec = RaglanPulloverSpec {
            name: "circular_tube".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            neck_girth_mm: 240.0,
            chest_girth_mm: 400.0,
            yoke_depth_mm: 60.0,
            body_length_below_arm_mm: 80.0,
            collar_rib_courses: 0,
            hem_rib_courses: 0,
            rib_kind: RibKind::Rib1x1,
            back_neck_short_row_pairs: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: ftx_pattern::knit::CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let tube = draft_seamless_raglan_tube(&tube_spec, &gauge, &profile).unwrap();
        let (tube_map, _) = knit_doc_to_stitch_map(&tube, None, false, 0.05).unwrap();
        assert!(tube_map.is_circular);
        let c0: Vec<i32> = tube_map
            .stitches
            .iter()
            .filter(|s| s.course == 0)
            .map(|s| s.wale)
            .collect();
        let half = c0.len() / 2;
        assert!(
            c0[..half].windows(2).all(|w| w[0] <= w[1]),
            "front half of circular tube must ascend"
        );
        assert!(
            c0[half..].windows(2).all(|w| w[0] >= w[1]),
            "back half of circular tube must descend seamlessly around the cylinder"
        );

        for (collar_rib_courses, hem_rib_courses) in [(4, 0), (0, 4), (4, 4)] {
            let rib_spec = RaglanPulloverSpec {
                collar_rib_courses,
                hem_rib_courses,
                ..tube_spec.clone()
            };
            let ribbed = draft_seamless_raglan_tube(&rib_spec, &gauge, &profile).unwrap();
            let (rib_map, _) = knit_doc_to_stitch_map(&ribbed, None, false, 0.05).unwrap();
            assert!(
                rib_map.is_circular,
                "collar={collar_rib_courses}, hem={hem_rib_courses} retain circular topology"
            );
            let nodes: BTreeMap<_, _> =
                ribbed.stitches.iter().map(|node| (node.id, node)).collect();
            let ordered: Vec<_> = ribbed
                .passes
                .iter()
                .flat_map(|pass| &pass.stitch_ids)
                .map(|id| nodes[id])
                .collect();
            assert_eq!(rib_map.stitches.len(), ordered.len());
            let mut arc = 0.0;
            for (mapped, source) in rib_map.stitches.iter().zip(ordered) {
                assert_eq!((mapped.course, mapped.wale), (source.course, source.wale));
                assert_eq!(mapped.s_start_m, arc);
                arc += source.yarn_length_mm.unwrap() * 0.001;
                assert_eq!(mapped.s_end_m, arc);
            }
            assert_eq!(rib_map.total_yarn_length_m, arc);
        }

        // Half-gauge beanie, branched trousers, and branched raglan runs also retain circular
        // topology even though front and back sides occupy disjoint even/odd wales.
        let beanie_body = ftx_pattern::Measurements(json!({ "head": 480.0 }));
        let beanie_profile = MachineProfile::kniterate_7e();
        let beanie_gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 25.0,
            needle_pitch_mm: beanie_profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        for brim_rib_courses in [0, 4] {
            let beanie_spec = ftx_pattern::knit::BodyBeanieSpec {
                name: "circular_beanie".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                head_ease_mm: -20.0,
                body_height_mm: 96.0,
                crown_depth_mm: 88.0,
                brim_rib_courses,
                rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: ftx_pattern::knit::CarrierId("1".to_string()),
            };
            let beanie = ftx_pattern::knit::draft_beanie_from_body(
                &beanie_body,
                ftx_pattern::knit::BodySizingBasis::FusedMeasurements,
                &beanie_spec,
                &beanie_gauge,
                &beanie_profile,
            )
            .unwrap()
            .doc;
            let (beanie_map, _) = knit_doc_to_stitch_map(&beanie, None, false, 0.05).unwrap();
            assert!(
                beanie_map.is_circular,
                "half-gauge beanie (brim_rib={brim_rib_courses}) must retain circular topology"
            );
        }

        let trousers_spec = ftx_pattern::knit::BranchedTrousersSpec {
            name: "circular_trousers".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            waist_girth_mm: 160.0,
            hip_girth_mm: 200.0,
            thigh_girth_mm: 120.0,
            cuff_girth_mm: 80.0,
            leg_length_below_crotch_mm: 80.0,
            crotch_to_hip_mm: 36.0,
            hip_to_waist_mm: 40.0,
            cuff_rib_courses: 2,
            waist_rib_courses: 2,
            rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            left_leg_carrier: ftx_pattern::knit::CarrierId("1".to_string()),
            right_leg_carrier: ftx_pattern::knit::CarrierId("2".to_string()),
        };
        let trousers = ftx_pattern::knit::draft_branched_trousers(
            &trousers_spec,
            &beanie_gauge,
            &beanie_profile,
        )
        .unwrap();
        for run_id in [0, 1] {
            let (leg_map, _) =
                knit_doc_to_stitch_map(&trousers, Some(run_id), false, 0.05).unwrap();
            assert!(
                leg_map.is_circular,
                "interleaved half-gauge trousers run {run_id} must retain circular topology"
            );
        }

        let branched_spec = BranchedPulloverSpec {
            torso: RaglanPulloverSpec {
                name: "circular_branched_raglan".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                neck_girth_mm: 140.0,
                chest_girth_mm: 200.0,
                yoke_depth_mm: 60.0,
                body_length_below_arm_mm: 40.0,
                collar_rib_courses: 2,
                hem_rib_courses: 2,
                rib_kind: RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: ftx_pattern::knit::CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            sleeve_cuff_girth_mm: 80.0,
            sleeve_upper_arm_girth_mm: 100.0,
            sleeve_length_mm: 40.0,
            cuff_rib_courses: 2,
            left_sleeve_carrier: ftx_pattern::knit::CarrierId("2".to_string()),
            right_sleeve_carrier: ftx_pattern::knit::CarrierId("3".to_string()),
        };
        let branched =
            draft_branched_raglan_pullover(&branched_spec, &beanie_gauge, &beanie_profile).unwrap();
        let (branched_map, _) = knit_doc_to_stitch_map(&branched, Some(0), false, 0.05).unwrap();
        assert!(
            branched_map.is_circular,
            "interleaved half-gauge branched raglan yarn run must retain circular topology"
        );

        // Sealed drape receipt from another pattern must refuse with VerificationMismatch.
        let root = fresh_dir("drape-bind");
        let receipt = DrapeUncertaintyReceipt::seal(
            panel.canonical_sha256().unwrap(),
            "mat-sha".to_string(),
            1.15,
            0.25,
            0.0,
            0.0,
            Vec::new(),
            Evidence::Estimate,
        )
        .unwrap();
        let receipt_path = root.join("receipt.json");
        std::fs::write(&receipt_path, serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
        assert!(
            parse_drape_dye_context(&receipt_path, Some(&panel.canonical_sha256().unwrap()))
                .is_ok()
        );
        assert_eq!(
            parse_drape_dye_context(&receipt_path, Some(&tube.canonical_sha256().unwrap()))
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn regime3_inline_dye_plan_synthesizes_knitout_timeline_and_exports_through_accumulator_ode() {
        let root = fresh_dir("regime3-inline");
        let swatch_dir = root.join("swatch");
        let swatch_args = parse(
            &[
                "knit",
                "swatch",
                "--machine",
                "kniterate-7e",
                "--needles",
                "12",
                "--courses-per-zone",
                "4",
                "--cams",
                "7.0",
                "--created",
                "2026-11-27T12:00",
                "--out",
                swatch_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, code, _) = cmd_knit(&swatch_args).unwrap();
        assert_eq!(code, 0);

        let knit_json = swatch_dir.join("swatch.knit.json");
        let knitout_k = swatch_dir.join("swatch.k");
        assert!(knitout_k.is_file());

        // Regime III without --knitout must refuse fail-closed (never emit un-exportable null timeline).
        let no_knitout_out = root.join("no_knitout");
        let no_knitout_args = parse(
            &[
                "dye",
                "plan",
                knit_json.to_str().unwrap(),
                "--regime",
                "inline",
                "--applicator",
                "piezo",
                "--out",
                no_knitout_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&no_knitout_args).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!no_knitout_out.exists());

        // Passing --knitout with a non-Regime-III regime must refuse rather than silently ignoring it.
        let ignored_out = root.join("ignored_knitout");
        let ignored_args = parse(
            &[
                "dye",
                "plan",
                knit_json.to_str().unwrap(),
                "--regime",
                "stripes",
                "--knitout",
                knitout_k.to_str().unwrap(),
                "--applicator",
                "piezo",
                "--out",
                ignored_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert!(cmd_dye(&ignored_args).is_err());
        assert!(!ignored_out.exists());

        // Regime III with --knitout synthesizes the exact Knitout intake timeline and exports cleanly!
        let plan_dir = root.join("plan_r3");
        let plan_args = parse(
            &[
                "dye",
                "plan",
                knit_json.to_str().unwrap(),
                "--regime",
                "inline",
                "--knitout",
                knitout_k.to_str().unwrap(),
                "--applicator",
                "piezo",
                "--max-iters",
                "4",
                "--out",
                plan_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (plan_res, plan_code, _) = cmd_dye(&plan_args).unwrap();
        assert_eq!(plan_code, 0);
        assert!(
            plan_res["regime3_intake_events"].as_u64().unwrap() >= 4,
            "expected synthesized Knitout intake events"
        );

        let export_dir = root.join("export_r3");
        let export_args = parse(
            &[
                "dye",
                "export",
                plan_dir.join("dye_program.json").to_str().unwrap(),
                "--receipt",
                plan_dir
                    .join("dye_uncertainty_receipt.json")
                    .to_str()
                    .unwrap(),
                "--applicator",
                "piezo",
                "--out",
                export_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (exp_res, exp_code, _) = cmd_dye(&export_args).unwrap();
        assert_eq!(exp_code, 0);
        assert_eq!(exp_res["verified"], true);
        assert_eq!(exp_res["hardware_execution_authorized"], false);
        assert_eq!(exp_res["physical_dyeing_validated"], false);
        assert_eq!(exp_res["fit_claimed"], false);
        assert!(
            exp_res["cert"]["hazard_report"]["accumulator_buffer_range_m"]
                .as_array()
                .is_some_and(|arr| arr.len() == 2)
        );
        assert!(export_dir.join("dye_controller.gcode").is_file());

        // `ftx dye swatch --material-sha256` binds the caller's selected material identity cleanly.
        let dye_sw_dir = root.join("dye_sw");
        let mat_sha = "d".repeat(64);
        let dye_sw_args = parse(
            &[
                "dye",
                "swatch",
                "--applicator",
                "piezo",
                "--material-sha256",
                &mat_sha,
                "--out",
                dye_sw_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, sw_code, _) = cmd_dye(&dye_sw_args).unwrap();
        assert_eq!(sw_code, 0);
        let tpl: YarnDyeingQualification = serde_json::from_slice(
            &std::fs::read(dye_sw_dir.join("qualification_template.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(tpl.material_sha256, mat_sha);
    }

    #[test]
    fn knit_import_rve_validates_estimate_enforces_coupon_provenance_and_writes_create_only() {
        use ftx_pattern::material_catalog::rve_import::{RVE_CARD_SCHEMA, RveKnitCard};
        use ftx_pattern::material_knit::{KnitBendingParameters, KnitMembraneParameters};

        let root = fresh_dir("import-rve");
        let mut card = RveKnitCard {
            schema: RVE_CARD_SCHEMA.to_string(),
            id: "rve-cli-jersey-7e".to_string(),
            name: Some("CLI Jersey RVE Estimate".to_string()),
            frankensim_rve_sha256: "2".repeat(64),
            accessed_on: Some("2026-11-28".to_string()),
            specimen: None,
            conditioning: None,
            evidence: Evidence::Estimate,
            hill_mandel_residual: 2.0e-7,
            membrane: KnitMembraneParameters {
                q11: 180.0,
                q22: 95.0,
                q12: 32.0,
                q66: 48.0,
                c1111: 900.0,
                c2222: 420.0,
                c1122: 180.0,
                e1_jam: 0.45,
                e2_jam: 0.75,
                gamma_jam: 0.65,
                kappa_jam: 1.5,
            },
            bending: Some(KnitBendingParameters {
                d_plus: [1.4e-5, 1.1e-5],
                d_minus: [0.9e-5, 0.8e-5],
                d12: 2.0e-6,
                d66: 5.0e-6,
                kappa0: [12.0, -8.0, 0.0],
                delta_kappa: 5.0,
            }),
            hysteresis: None,
            rest_pore_fraction: 0.14,
            pore_strain_slope: 0.25,
            areal_density_kg_m2: Some(0.24),
            thickness_m: Some(0.0018),
            coupon_provenance: None,
        };

        let card_path = root.join("rve_card.json");
        std::fs::write(&card_path, serde_json::to_vec_pretty(&card).unwrap()).unwrap();
        let out_mat = root.join("material.json");
        let args = parse(
            &[
                "knit",
                "import-rve",
                card_path.to_str().unwrap(),
                "--out",
                out_mat.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (res, code, _) = cmd_knit(&args).unwrap();
        assert_eq!(code, 0);
        assert_eq!(res["id"], "rve-cli-jersey-7e");
        assert_eq!(res["rve_claim_basis"], "MODEL_FIT_ESTIMATE_ONLY");
        assert_eq!(res["mechanics_readiness_promoted"], false);
        assert_eq!(res["card_sha256_verified"], false);
        let digest = sha256_hex(&std::fs::read(&card_path).unwrap());
        assert_eq!(res["card_sha256"], digest);
        assert_eq!(res["hardware_execution_authorized"], false);
        assert_eq!(res["physical_knitting_validated"], false);
        assert_eq!(res["fit_claimed"], false);
        assert!(out_mat.is_file());
        // Emitted `selection` must resolve through the exact production fabric path with matching `material_sha256`.
        let resolved_back = resolve_fabric(&json!({ "material": res["selection"] }))
            .unwrap()
            .unwrap();
        assert_eq!(res["material_sha256"], resolved_back.sha256());
        assert_eq!(res["selection"]["allow_estimates"], false);

        // Create-only output must refuse overwriting an existing material JSON.
        assert_eq!(cmd_knit(&args).unwrap_err().code, RefusalCode::Io);

        let pinned = |path: &std::path::Path, out: &std::path::Path| {
            let args = parse(
                &[
                    "knit",
                    "import-rve",
                    path.to_str().unwrap(),
                    "--card-sha256",
                    &digest,
                    "--out",
                    out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            cmd_knit(&args)
        };
        let verified = root.join("verified.json");
        let (checked, _, _) = pinned(&card_path, &verified).unwrap();
        assert_eq!(checked["card_sha256_verified"], true);
        assert_eq!(
            std::fs::read(verified).unwrap(),
            std::fs::read(out_mat).unwrap()
        );
        let changed = root.join("changed.json");
        let refused = root.join("refused.json");
        card.frankensim_rve_sha256 = "3".repeat(64);
        std::fs::write(&changed, serde_json::to_vec_pretty(&card).unwrap()).unwrap();
        assert_eq!(
            pinned(&changed, &refused).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        assert!(!refused.exists());

        // Unverified Evidence::Measured without coupon_provenance must refuse fail-closed.
        card.evidence = Evidence::Measured;
        let bad_path = root.join("rve_measured_no_coupon.json");
        std::fs::write(&bad_path, serde_json::to_vec_pretty(&card).unwrap()).unwrap();
        let bad_args =
            parse(&["knit", "import-rve", bad_path.to_str().unwrap()].map(String::from)).unwrap();
        assert_eq!(
            cmd_knit(&bad_args).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
    }

    #[test]
    fn dye_plan_and_optimize_refuse_mismatched_machine_or_out_of_range_qualification() {
        let root = fresh_dir("dye-qual-check");
        let dip = DyeMachineProfile::multi_bath_dip_rig();
        let bad_qual = YarnDyeingQualification {
            id: "mismatch-qual".to_string(),
            material_sha256: "a".repeat(64),
            dye_machine_sha256: dip.canonical_sha256().unwrap(),
            yarn_lot_id: "lot-1".to_string(),
            dye_lot_id: "dye-1".to_string(),
            wick_dispersion_mm: 1.5,
            shrinkage_axial_pct: 2.0,
            wet_tenacity_retention_ratio: 0.9,
            yarn_breaking_force_n: 8.0,
            yarn_tg_c: None,
            optical_measurement_basis:
                ftx_pattern::dye::OpticalMeasurementBasis::CalibratedChartScanner,
            washing_off_validated: true,
            iso_105_c06_grade: Some(4.5),
            iso_105_x12_wet_rub_grade: Some(4.5),
            saliva_fastness_validated: true,
            evidence: Evidence::Measured,
            source: ftx_pattern::materials::Source {
                reference: "synthetic:mismatch".to_string(),
                accessed_on: "2026-11-28".to_string(),
                note: "test".to_string(),
            },
            method: "test".to_string(),
            conditioning: std::collections::BTreeMap::new(),
            allow_estimates: false,
        };
        let qual_path = root.join("dip_qual.json");
        std::fs::write(&qual_path, serde_json::to_vec_pretty(&bad_qual).unwrap()).unwrap();

        // Passing dip qualification to piezo machine must refuse fail-closed before output reservation.
        let plan_args = parse(
            &[
                "dye",
                "plan",
                "--applicator",
                "piezo",
                "--qual",
                qual_path.to_str().unwrap(),
                "--out",
                root.join("never_plan").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&plan_args).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        assert!(!root.join("never_plan").exists());

        let opt_args = parse(
            &[
                "dye",
                "optimize",
                "--applicator",
                "piezo",
                "--qual",
                qual_path.to_str().unwrap(),
                "--out",
                root.join("never_opt").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&opt_args).unwrap_err().code,
            RefusalCode::VerificationMismatch
        );
        assert!(!root.join("never_opt").exists());

        // Conflicting --applicator and --machine must refuse fail-closed on both plan and optimize.
        for sub in ["plan", "optimize"] {
            let conflict_out = root.join(format!("never_conflict_{sub}"));
            let conflict_args = parse(
                &[
                    "dye",
                    sub,
                    "--applicator",
                    "dip",
                    "--machine",
                    "piezo-cmyk",
                    "--out",
                    conflict_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            assert_eq!(
                cmd_dye(&conflict_args).unwrap_err().code,
                RefusalCode::InvalidDocument
            );
            assert!(!conflict_out.exists());
        }
    }

    #[test]
    fn drape_audit_patch_rung1_refuses_unknown_zone_and_non_knit_patterns_before_io() {
        let root = fresh_dir("audit-rung1-gate");
        let pat_path = root.join("woven.pattern.json");
        std::fs::write(
            &pat_path,
            serde_json::to_vec(&json!({
                "schema": "fabric-pattern/1",
                "name": "woven-dummy",
                "units": "mm",
                "pieces": []
            }))
            .unwrap(),
        )
        .unwrap();
        let woven_args = parse(
            &[
                "drape",
                pat_path.to_str().unwrap(),
                "--audit-patch-rung1",
                "cable",
                "--measurements",
                root.join("nonexistent_meas.json").to_str().unwrap(),
                "--out",
                root.join("never_out").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let err = crate::cmd_drape(&woven_args).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("ftx-knit/1"));
        assert!(!root.join("never_out").exists());

        // Knit pattern with unsupported --audit-patch-rung1 zone must refuse before fabric/output I/O.
        let doc = export_calibration_swatch_kit(
            &MachineProfile::kniterate_7e(),
            "merino-200tex",
            SWATCH_MATERIAL_PLACEHOLDER,
            20,
            8,
            &[5.0],
        )
        .unwrap()
        .doc;
        let knit_path = root.join("panel.knit.json");
        std::fs::write(&knit_path, serde_json::to_vec(&doc).unwrap()).unwrap();
        let bad_zone_args = parse(
            &[
                "drape",
                knit_path.to_str().unwrap(),
                "--audit-patch-rung1",
                "collar",
                "--measurements",
                root.join("nonexistent_meas.json").to_str().unwrap(),
                "--out",
                root.join("never_out_knit").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let err = crate::cmd_drape(&bad_zone_args).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("audit-patch-rung1"));
        assert!(!root.join("never_out_knit").exists());

        // Knit pattern with unsupported --audit-patch zone must also refuse before fabric/output I/O.
        let bad_continuum_args = parse(
            &[
                "drape",
                knit_path.to_str().unwrap(),
                "--audit-patch",
                "cable",
                "--measurements",
                root.join("nonexistent_meas.json").to_str().unwrap(),
                "--out",
                root.join("never_out_knit_continuum").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let err = crate::cmd_drape(&bad_continuum_args).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("audit-patch"));
        assert!(!root.join("never_out_knit_continuum").exists());
    }

    #[test]
    fn dye_plan_supports_lifted_porous_transport_model_and_refuses_unknown_model() {
        let root = fresh_dir("dye-porous-model");
        let out_dir = root.join("porous_plan");
        let args = parse(
            &[
                "dye",
                "plan",
                "--transport-model",
                "porous",
                "--courses",
                "4",
                "--wales",
                "4",
                "--cells",
                "8",
                "--max-iters",
                "8",
                "--circular",
                "--out",
                out_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (res, code, _) = cmd_dye(&args).unwrap();
        assert_eq!(code, 0);
        assert_eq!(
            res["stage1_transport_model"],
            "lifted_fs_transport_porous_pde"
        );
        let prog: YarnDyeProgram =
            serde_json::from_slice(&std::fs::read(out_dir.join("dye_program.json")).unwrap())
                .unwrap();
        assert_eq!(
            prog.metadata["stage1_transport_model"],
            "lifted_fs_transport_porous_pde"
        );
        assert_eq!(prog.metadata["transport_pde_steps"], "4");

        // Unknown --transport-model must refuse fail-closed before reserving output.
        let bad_out = root.join("never_bad_model");
        let bad_args = parse(
            &[
                "dye",
                "plan",
                "--transport-model",
                "bogus",
                "--out",
                bad_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&bad_args).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!bad_out.exists());
    }

    #[test]
    fn dye_cli_supports_custom_machine_json_fiducial_roundtrip_and_fail_fast_guards() {
        let root = fresh_dir("dye-custom-machine");
        let mut custom = DyeMachineProfile::benchtop_piezo_cmyk();
        custom.id = "lab-fiducial-piezo-v1".to_string();
        custom.has_optical_fiducial_sensor = true;
        let machine_path = root.join("fiducial_rig.json");
        std::fs::write(&machine_path, serde_json::to_vec_pretty(&custom).unwrap()).unwrap();

        // 1. Combining --machine-json with --machine or --applicator must refuse fail-closed.
        let conflict_out = root.join("never_conflict");
        let conflict_args = parse(
            &[
                "dye",
                "swatch",
                "--machine-json",
                machine_path.to_str().unwrap(),
                "--machine",
                "piezo-cmyk",
                "--out",
                conflict_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&conflict_args).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!conflict_out.exists());

        // 1b. Swatch kit supports --machine-json and refuses rigs above the 16-primary cap.
        let swatch_dir = root.join("fiducial_swatch");
        let swatch_args = parse(
            &[
                "dye",
                "swatch",
                "--machine-json",
                machine_path.to_str().unwrap(),
                "--out",
                swatch_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (swatch_val, swatch_code, _) = cmd_dye(&swatch_args).unwrap();
        assert_eq!(swatch_code, 0);
        assert_eq!(swatch_val["machine"], "lab-fiducial-piezo-v1");
        assert!(swatch_dir.join("exp4_controller.gcode").is_file());

        let mut oversized = custom.clone();
        while oversized.primaries.len() < 17 {
            let mut p = oversized.primaries[0].clone();
            p.id = format!("p{}", oversized.primaries.len());
            oversized.primaries.push(p);
        }
        let oversized_path = root.join("oversized_rig.json");
        std::fs::write(
            &oversized_path,
            serde_json::to_vec_pretty(&oversized).unwrap(),
        )
        .unwrap();
        let oversized_out = root.join("never_oversized");
        let oversized_args = parse(
            &[
                "dye",
                "swatch",
                "--machine-json",
                oversized_path.to_str().unwrap(),
                "--out",
                oversized_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&oversized_args).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );
        assert!(!oversized_out.exists());

        // 2. End-to-end Regime II fiducial-synced plan (with porous_yarn_pde alias) -> verify -> export.
        let plan_dir = root.join("fiducial_plan");
        let plan_args = parse(
            &[
                "dye",
                "plan",
                "--machine-json",
                machine_path.to_str().unwrap(),
                "--regime",
                "fiducial",
                "--transport-model",
                "porous_yarn_pde",
                "--courses",
                "4",
                "--wales",
                "4",
                "--cells",
                "8",
                "--max-iters",
                "6",
                "--circular",
                "--out",
                plan_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (plan_val, plan_code, _) = cmd_dye(&plan_args).unwrap();
        assert_eq!(plan_code, 0);
        assert_eq!(plan_val["machine"], "lab-fiducial-piezo-v1");
        assert_eq!(
            plan_val["stage1_transport_model"],
            "lifted_fs_transport_porous_pde"
        );

        let verify_args = parse(
            &[
                "dye",
                "verify",
                plan_dir.join("dye_program.json").to_str().unwrap(),
                "--machine-json",
                machine_path.to_str().unwrap(),
                "--receipt",
                plan_dir
                    .join("dye_uncertainty_receipt.json")
                    .to_str()
                    .unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (verify_val, verify_code, _) = cmd_dye(&verify_args).unwrap();
        assert_eq!(verify_code, 0);
        assert_eq!(verify_val["verified"], true);

        let export_dir = root.join("fiducial_export");
        let export_args = parse(
            &[
                "dye",
                "export",
                plan_dir.join("dye_program.json").to_str().unwrap(),
                "--machine-json",
                machine_path.to_str().unwrap(),
                "--receipt",
                plan_dir
                    .join("dye_uncertainty_receipt.json")
                    .to_str()
                    .unwrap(),
                "--out",
                export_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (export_val, export_code, _) = cmd_dye(&export_args).unwrap();
        assert_eq!(export_code, 0);
        assert_eq!(export_val["machine"], "lab-fiducial-piezo-v1");
        let gcode = std::fs::read_to_string(export_dir.join("dye_controller.gcode")).unwrap();
        assert!(
            gcode.contains("M401"),
            "Regime II export on optical-sensor custom rig must emit M401 fiducial marks"
        );

        // 3. `dye optimize` accepts --machine-json, reports regime3_intake_events, and fails fast on existing --out.
        let opt_dir = root.join("fiducial_opt");
        let opt_args = parse(
            &[
                "dye",
                "optimize",
                "--machine-json",
                machine_path.to_str().unwrap(),
                "--regime",
                "fiducial",
                "--transport-model",
                "porous_yarn_pde",
                "--courses",
                "4",
                "--wales",
                "4",
                "--cells",
                "8",
                "--max-iters",
                "4",
                "--circular",
                "--out",
                opt_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (opt_val, opt_code, _) = cmd_dye(&opt_args).unwrap();
        assert_eq!(opt_code, 0);
        assert_eq!(opt_val["machine"], "lab-fiducial-piezo-v1");
        assert!(opt_val.get("regime3_intake_events").is_some());
        assert_eq!(opt_val["emitted_controller_files"], true);

        // Re-running with the existing --out fails fast before optimization/image reads.
        let dup_opt_args = parse(
            &[
                "dye",
                "optimize",
                "--image",
                root.join("nonexistent_image.png").to_str().unwrap(),
                "--out",
                opt_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let dup_err = cmd_dye(&dup_opt_args).unwrap_err();
        assert_eq!(dup_err.code, RefusalCode::InvalidDocument);
        assert!(dup_err.message.contains("already exists"));

        // 4. Legacy knit_shell drape fallback refuses mismatched AND missing pattern_sha256,
        //    and `ftx dye plan --drape` refuses running without a source PATTERN.knit.json.
        let legacy_drape = root.join("legacy_sim_report.json");
        std::fs::write(
            &legacy_drape,
            serde_json::to_vec(&json!({
                "pattern_sha256": "a".repeat(64),
                "knit_shell": { "maximum_principal_stretch": 1.1 }
            }))
            .unwrap(),
        )
        .unwrap();
        let mismatch = parse_drape_dye_context(&legacy_drape, Some(&"b".repeat(64))).unwrap_err();
        assert_eq!(mismatch.code, RefusalCode::VerificationMismatch);
        let matched = parse_drape_dye_context(&legacy_drape, Some(&"a".repeat(64))).unwrap();
        assert!((matched.0 - 1.1).abs() < 1e-12);

        let missing_sha_drape = root.join("legacy_missing_sha.json");
        std::fs::write(
            &missing_sha_drape,
            serde_json::to_vec(&json!({
                "knit_shell": { "maximum_principal_stretch": 1.1 }
            }))
            .unwrap(),
        )
        .unwrap();
        let missing_sha_err =
            parse_drape_dye_context(&missing_sha_drape, Some(&"a".repeat(64))).unwrap_err();
        assert_eq!(missing_sha_err.code, RefusalCode::VerificationMismatch);

        let unbound_drape_plan = parse(
            &[
                "dye",
                "plan",
                "--drape",
                legacy_drape.to_str().unwrap(),
                "--out",
                root.join("never-unbound-drape").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let unbound_err = cmd_dye(&unbound_drape_plan).unwrap_err();
        assert_eq!(unbound_err.code, RefusalCode::InvalidDocument);
        assert!(unbound_err.message.contains("PATTERN.knit.json"));
        assert!(!root.join("never-unbound-drape").exists());

        // 5. `ftx dye plan` reports resolved `is_circular` and `target_image_sha256` when given `--image`.
        let img_png = root.join("plan_target.png");
        let preview_ref = opt_dir.join("simulated_preview.png");
        let img_bytes = if preview_ref.is_file() {
            std::fs::read(&preview_ref).unwrap()
        } else {
            let map = KnitStitchMap::regular_grid(0, 4, 4, 0.01, false, 0.05);
            render_dye_preview_png(&map, 0, &[[35, 130, 185]; 16])
        };
        std::fs::write(&img_png, &img_bytes).unwrap();
        let plan_img_dir = root.join("plan_with_image");
        let plan_img_args = parse(
            &[
                "dye",
                "plan",
                "--courses",
                "4",
                "--wales",
                "4",
                "--max-iters",
                "4",
                "--image",
                img_png.to_str().unwrap(),
                "--out",
                plan_img_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (plan_val, plan_code, _) = cmd_dye(&plan_img_args).unwrap();
        assert_eq!(plan_code, 0);
        assert_eq!(plan_val["is_circular"], false);
        assert_eq!(plan_val["target_image_sha256"], sha256_hex(&img_bytes));

        let opt_img_dir = root.join("opt_with_image");
        let opt_img_args = parse(
            &[
                "dye",
                "optimize",
                "--courses",
                "4",
                "--wales",
                "4",
                "--circular",
                "--max-iters",
                "4",
                "--image",
                img_png.to_str().unwrap(),
                "--out",
                opt_img_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (opt_img_val, opt_img_code, _) = cmd_dye(&opt_img_args).unwrap();
        assert_eq!(opt_img_code, 0);
        assert_eq!(opt_img_val["is_circular"], true);
        assert_eq!(opt_img_val["target_image_sha256"], sha256_hex(&img_bytes));
    }

    #[test]
    fn knit_and_dye_cli_fail_fast_guards_cover_verify_shape_shell_and_optics() {
        let root = fresh_dir("knit-fail-fast");
        let existing_out = root.join("existing_out");
        std::fs::create_dir_all(&existing_out).unwrap();

        // 1. Draft a minimal Adult hand-knit panel so we have real PATTERN.knit.json + .k files.
        let panel_dir = root.join("adult_panel");
        let draft_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--machine",
                "hand-knit",
                "--age-class",
                "adult",
                "--width-mm",
                "160",
                "--chest-mm",
                "160",
                "--length-mm",
                "140",
                "--armhole-mm",
                "40",
                "--armhole-inset-mm",
                "12",
                "--rib-courses",
                "0",
                "--out",
                panel_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, draft_code, _) = cmd_knit(&draft_args).unwrap();
        assert_eq!(draft_code, 0);
        let pattern_path = panel_dir.join("pattern.knit.json");
        let knitout_path = panel_dir.join("program.k");
        assert!(pattern_path.is_file() && knitout_path.is_file());

        // 1a. `knit verify` refuses `--age-class` conflicting with KnitDoc wearer_age_class.
        let bad_age_args = parse(
            &[
                "knit",
                "verify",
                pattern_path.to_str().unwrap(),
                "--machine",
                "hand-knit",
                "--age-class",
                "infant",
            ]
            .map(String::from),
        )
        .unwrap();
        let bad_age_err = cmd_knit(&bad_age_args).unwrap_err();
        assert_eq!(bad_age_err.code, RefusalCode::VerificationMismatch);
        assert!(bad_age_err.message.contains("wearer_age_class"));

        // Matching `--age-class adult` verifies cleanly.
        let ok_age_args = parse(
            &[
                "knit",
                "verify",
                pattern_path.to_str().unwrap(),
                "--machine",
                "hand-knit",
                "--age-class",
                "adult",
            ]
            .map(String::from),
        )
        .unwrap();
        let (ok_val, ok_code, _) = cmd_knit(&ok_age_args).unwrap();
        assert_eq!(ok_code, 0);
        assert_eq!(ok_val["verified"], true);

        // 1b. `knit verify` on raw Knitout v2 refuses ignored `--qual` or `--material-sha256`.
        let k_qual_args = parse(
            &[
                "knit",
                "verify",
                knitout_path.to_str().unwrap(),
                "--machine",
                "hand-knit",
                "--qual",
                root.join("missing_qual.json").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let k_qual_err = cmd_knit(&k_qual_args).unwrap_err();
        assert_eq!(k_qual_err.code, RefusalCode::InvalidDocument);
        assert!(k_qual_err.message.contains("raw Knitout v2"));

        let k_sha_args = parse(
            &[
                "knit",
                "verify",
                knitout_path.to_str().unwrap(),
                "--machine",
                "hand-knit",
                "--material-sha256",
                &"a".repeat(64),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&k_sha_args).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // 2. `knit shape` refuses conflicting sources and body-only options with `--shell`.
        let shape_conflict_out = root.join("shape_conflict");
        let shape_conflict = parse(
            &[
                "knit",
                "shape",
                "--age-class",
                "adult",
                "--shell",
                root.join("missing_shell.json").to_str().unwrap(),
                "--input",
                root.join("missing_input.json").to_str().unwrap(),
                "--out",
                shape_conflict_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&shape_conflict).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!shape_conflict_out.exists());

        let shape_mixed_opts = parse(
            &[
                "knit",
                "shape",
                "--age-class",
                "adult",
                "--shell",
                root.join("missing_shell.json").to_str().unwrap(),
                "--region",
                "torso",
                "--out",
                shape_conflict_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&shape_mixed_opts).unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        // 3. `knit shell` fails fast on `--region tube` and negative ease before reading `--model`.
        let good_ease_path = root.join("ease_ok.json");
        std::fs::write(
            &good_ease_path,
            serde_json::to_vec(&EaseProfile::relaxed_pullover()).unwrap(),
        )
        .unwrap();
        let shell_tube_out = root.join("shell_tube_out");
        let shell_tube_args = parse(
            &[
                "knit",
                "shell",
                "--body-fit",
                root.join("missing_fit.json").to_str().unwrap(),
                "--model",
                root.join("missing_model.anny").to_str().unwrap(),
                "--region",
                "tube",
                "--ease",
                good_ease_path.to_str().unwrap(),
                "--out",
                shell_tube_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let shell_tube_err = cmd_knit(&shell_tube_args).unwrap_err();
        assert_eq!(shell_tube_err.code, RefusalCode::InvalidDocument);
        assert!(shell_tube_err.message.contains("named body region"));
        assert!(!shell_tube_out.exists());

        let bad_ease_path = root.join("ease_bad.json");
        std::fs::write(
            &bad_ease_path,
            serde_json::to_vec(&EaseProfile {
                torso_radial_mm: -5.0,
                limb_radial_mm: 2.0,
                min_clearance_mm: 1.0,
                allow_negative_ease: false,
            })
            .unwrap(),
        )
        .unwrap();
        let shell_bad_ease_args = parse(
            &[
                "knit",
                "shell",
                "--body-fit",
                root.join("missing_fit.json").to_str().unwrap(),
                "--model",
                root.join("missing_model.anny").to_str().unwrap(),
                "--region",
                "torso",
                "--ease",
                bad_ease_path.to_str().unwrap(),
                "--out",
                shell_tube_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&shell_bad_ease_args).unwrap_err().code,
            RefusalCode::OutOfRange
        );

        // 4. `dye plan` and `dye optimize` fail fast with UnqualifiedProcess on 5-primary rigs
        //    before reading a missing `--image` and without creating `--out`.
        let mut five_primary = DyeMachineProfile::benchtop_piezo_cmyk();
        five_primary.id = "custom-5-primary-rig".to_string();
        let mut orange = five_primary.primaries[0].clone();
        orange.id = "orange".to_string();
        five_primary.primaries.push(orange);
        let five_path = root.join("five_primary.json");
        std::fs::write(&five_path, serde_json::to_vec(&five_primary).unwrap()).unwrap();
        let five_out = root.join("five_primary_out");
        for sub in ["plan", "optimize"] {
            let args = parse(
                &[
                    "dye",
                    sub,
                    "--machine-json",
                    five_path.to_str().unwrap(),
                    "--image",
                    root.join("missing_target.png").to_str().unwrap(),
                    "--out",
                    five_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let err = cmd_dye(&args).unwrap_err();
            assert_eq!(err.code, RefusalCode::UnqualifiedProcess);
            assert!(
                err.message.contains("supports 1..=4 primaries")
                    && err.message.contains("without 31-node K/S spectra"),
                "unexpected 5-primary refusal message: {}",
                err.message
            );
            assert!(!five_out.exists());
        }

        // 5. Knit commands preflight existing `--out` before reading missing inputs.
        let missing_path = root.join("missing_input.json");
        let missing_str = missing_path.to_str().unwrap();
        let existing_str = existing_out.to_str().unwrap();
        let preflight_cases: Vec<Vec<&str>> = vec![
            vec!["knit", "swatch", "--out", existing_str],
            vec![
                "knit",
                "draft",
                "--age-class",
                "adult",
                "--measurements",
                missing_str,
                "--out",
                existing_str,
            ],
            vec![
                "knit",
                "shape",
                "--age-class",
                "adult",
                "--shell",
                missing_str,
                "--out",
                existing_str,
            ],
            vec![
                "knit",
                "shape",
                missing_str,
                "--config",
                missing_str,
                "--gauge",
                missing_str,
                "--out",
                existing_str,
            ],
            vec![
                "knit",
                "pullover",
                missing_str,
                "--gauge",
                missing_str,
                "--out",
                existing_str,
            ],
            vec!["knit", "export", missing_str, "--out", existing_str],
            vec![
                "knit",
                "measured",
                "--input",
                missing_str,
                "--measurements",
                missing_str,
                "--out",
                existing_str,
            ],
        ];
        for argv in preflight_cases {
            let parsed = parse(&argv.iter().map(|s| (*s).to_string()).collect::<Vec<_>>()).unwrap();
            let err = cmd_knit(&parsed).unwrap_err();
            assert_eq!(err.code, RefusalCode::InvalidDocument, "case {argv:?}");
            assert!(
                err.message.contains("already exists"),
                "case {argv:?}: {}",
                err.message
            );
        }
    }

    #[test]
    fn dye_cli_enforces_wearer_fastness_material_binding_and_fail_fast_regime_guards() {
        let root = fresh_dir("dye-fail-fast");
        let missing_img = root.join("missing_target.png");
        let missing_pat = root.join("missing_pattern.knit.json");
        let missing_k = root.join("missing.k");
        let piezo = DyeMachineProfile::benchtop_piezo_cmyk();
        let mat_sha = "c".repeat(64);
        let mut qual = YarnDyeingQualification {
            id: "dq-infant-check".to_string(),
            material_sha256: mat_sha.clone(),
            dye_machine_sha256: piezo.canonical_sha256().unwrap(),
            yarn_lot_id: "lot-1".to_string(),
            dye_lot_id: "dye-1".to_string(),
            wick_dispersion_mm: 1.5,
            shrinkage_axial_pct: 2.0,
            wet_tenacity_retention_ratio: 0.9,
            yarn_breaking_force_n: 8.5,
            yarn_tg_c: None,
            optical_measurement_basis:
                ftx_pattern::dye::OpticalMeasurementBasis::SpectrophotometerD65_10Deg,
            washing_off_validated: true,
            iso_105_c06_grade: Some(4.5),
            iso_105_x12_wet_rub_grade: Some(4.5),
            saliva_fastness_validated: false,
            evidence: Evidence::Measured,
            source: ftx_pattern::materials::Source {
                reference: "local:cli_infant_test".to_string(),
                accessed_on: "2026-11-29".to_string(),
                note: "synthetic test fixture".to_string(),
            },
            method: "steam fix + wash".to_string(),
            conditioning: std::collections::BTreeMap::new(),
            allow_estimates: false,
        };
        let no_saliva_path = root.join("no_saliva_qual.json");
        std::fs::write(&no_saliva_path, serde_json::to_vec_pretty(&qual).unwrap()).unwrap();

        // 1. Infant `dye plan` and `dye optimize` must fail fast on missing saliva fastness
        //    before reading `--image` and without creating `--out`.
        for sub in ["plan", "optimize"] {
            let out = root.join(format!("infant_no_saliva_{sub}"));
            let args = parse(
                &[
                    "dye",
                    sub,
                    "--age-class",
                    "infant",
                    "--qual",
                    no_saliva_path.to_str().unwrap(),
                    "--image",
                    missing_img.to_str().unwrap(),
                    "--out",
                    out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let err = cmd_dye(&args).unwrap_err();
            assert_eq!(err.code, RefusalCode::MaterialProcessHazard, "sub={sub}");
            assert!(!out.exists());
        }

        // 2. `--material-sha256` requires `--qual`/`--dye-qual` (never silently ignored) and
        //    mismatched digests refuse fail-fast before reading `--image`.
        qual.saliva_fastness_validated = true;
        let valid_qual_path = root.join("valid_qual.json");
        std::fs::write(&valid_qual_path, serde_json::to_vec_pretty(&qual).unwrap()).unwrap();
        let wrong_sha = "d".repeat(64);
        for sub in ["plan", "optimize"] {
            let orphan_out = root.join(format!("orphan_sha_{sub}"));
            let orphan_args = parse(
                &[
                    "dye",
                    sub,
                    "--material-sha256",
                    &mat_sha,
                    "--out",
                    orphan_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            assert_eq!(
                cmd_dye(&orphan_args).unwrap_err().code,
                RefusalCode::InvalidDocument
            );

            let mismatch_out = root.join(format!("mismatch_sha_{sub}"));
            let mismatch_args = parse(
                &[
                    "dye",
                    sub,
                    "--age-class",
                    "infant",
                    "--qual",
                    valid_qual_path.to_str().unwrap(),
                    "--material-sha256",
                    &wrong_sha,
                    "--image",
                    missing_img.to_str().unwrap(),
                    "--out",
                    mismatch_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            assert_eq!(
                cmd_dye(&mismatch_args).unwrap_err().code,
                RefusalCode::VerificationMismatch
            );
            assert!(!mismatch_out.exists());
        }
        for sub in ["verify", "export"] {
            let mut argv = vec![
                "dye",
                sub,
                missing_pat.to_str().unwrap(),
                "--material-sha256",
                &mat_sha,
            ];
            let orphan_out = root.join(format!("orphan_sha_{sub}"));
            if sub == "export" {
                argv.push("--out");
                argv.push(orphan_out.to_str().unwrap());
            }
            let args = parse(&argv.into_iter().map(String::from).collect::<Vec<_>>()).unwrap();
            assert_eq!(
                cmd_dye(&args).unwrap_err().code,
                RefusalCode::InvalidDocument
            );
        }

        // 3. Matching `--qual` + `--material-sha256` succeeds on `dye optimize --age-class infant`.
        let ok_infant_out = root.join("ok_infant_opt");
        let ok_infant_args = parse(
            &[
                "dye",
                "optimize",
                "--age-class",
                "infant",
                "--qual",
                valid_qual_path.to_str().unwrap(),
                "--material-sha256",
                &mat_sha,
                "--courses",
                "4",
                "--wales",
                "4",
                "--max-iters",
                "2",
                "--out",
                ok_infant_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (ok_val, ok_code, _) = cmd_dye(&ok_infant_args).unwrap();
        assert_eq!(ok_code, 0);
        assert_eq!(ok_val["emitted_controller_files"], true);

        // 4. `dye plan PATTERN.knit.json` refuses silently ignored `--courses` / `--wales` before I/O.
        let ignored_grid_out = root.join("ignored_grid");
        let ignored_grid_args = parse(
            &[
                "dye",
                "plan",
                missing_pat.to_str().unwrap(),
                "--courses",
                "8",
                "--out",
                ignored_grid_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_dye(&ignored_grid_args).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert!(!ignored_grid_out.exists());

        // 5. Regime II on sensorless piezo and Regime III on accumulator-less dip fail fast before I/O.
        for sub in ["plan", "optimize"] {
            let r2_out = root.join(format!("r2_sensorless_{sub}"));
            let r2_args = parse(
                &[
                    "dye",
                    sub,
                    "--machine",
                    "piezo-cmyk",
                    "--regime",
                    "fiducial",
                    "--image",
                    missing_img.to_str().unwrap(),
                    "--out",
                    r2_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            assert_eq!(
                cmd_dye(&r2_args).unwrap_err().code,
                RefusalCode::MachineStateInfeasible
            );

            let r3_out = root.join(format!("r3_no_acc_{sub}"));
            let r3_args = parse(
                &[
                    "dye",
                    sub,
                    "--machine",
                    "dip-3bath",
                    "--regime",
                    "inline",
                    "--knitout",
                    missing_k.to_str().unwrap(),
                    "--image",
                    missing_img.to_str().unwrap(),
                    "--out",
                    r3_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            assert_eq!(
                cmd_dye(&r3_args).unwrap_err().code,
                RefusalCode::MachineStateInfeasible
            );
        }

        // 6. Custom 5-primary machine with complete 31-node K/S spectra succeeds in `plan` and
        //    `optimize` (`uses_machine_spectra == true`, 5 dose channels, claims false), while
        //    partial spectra refuse `InvalidDocument` before creating `--out`.
        let mut five_ks = DyeMachineProfile::benchtop_piezo_cmyk();
        five_ks.id = "cli-five-primary-ks".to_string();
        let mut orange = five_ks.primaries[0].clone();
        orange.id = "orange".to_string();
        five_ks.primaries.push(orange);
        let synth = DyeOpticsModel::synthetic_cmyk_cotton();
        for (idx, p) in five_ks.primaries.iter_mut().enumerate() {
            if idx < synth.primaries.len() {
                p.k_spectrum = synth.primaries[idx].k_unit.to_vec();
                p.s_spectrum = synth.primaries[idx].s_unit.to_vec();
            } else {
                p.k_spectrum = (0..31).map(|i| if i <= 14 { 10.0 } else { 0.3 }).collect();
                p.s_spectrum = vec![0.0; 31];
            }
        }
        let five_ks_path = root.join("five_ks_machine.json");
        std::fs::write(&five_ks_path, serde_json::to_vec(&five_ks).unwrap()).unwrap();

        let mut partial_ks = five_ks.clone();
        partial_ks.primaries.truncate(3);
        partial_ks.primaries[2].k_spectrum.clear();
        partial_ks.primaries[2].s_spectrum.clear();
        let partial_ks_path = root.join("partial_ks_machine.json");
        std::fs::write(&partial_ks_path, serde_json::to_vec(&partial_ks).unwrap()).unwrap();

        for sub in ["plan", "optimize"] {
            let bad_out = root.join(format!("never_partial_ks_{sub}"));
            let bad_args = parse(
                &[
                    "dye",
                    sub,
                    "--machine-json",
                    partial_ks_path.to_str().unwrap(),
                    "--courses",
                    "4",
                    "--wales",
                    "4",
                    "--max-iters",
                    "4",
                    "--out",
                    bad_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            assert_eq!(
                cmd_dye(&bad_args).unwrap_err().code,
                RefusalCode::InvalidDocument
            );
            assert!(!bad_out.exists());

            let ok_out = root.join(format!("five_ks_{sub}"));
            let ok_args = parse(
                &[
                    "dye",
                    sub,
                    "--machine-json",
                    five_ks_path.to_str().unwrap(),
                    "--courses",
                    "4",
                    "--wales",
                    "4",
                    "--max-iters",
                    "4",
                    "--out",
                    ok_out.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let (val, code, _) = cmd_dye(&ok_args).unwrap();
            assert_eq!(code, 0);
            assert_eq!(val["uses_machine_spectra"], true);
            assert_eq!(val["hardware_execution_authorized"], false);
            assert_eq!(val["physical_dyeing_validated"], false);
            assert_eq!(val["fit_claimed"], false);
            assert_eq!(
                val["uncertainty_receipt"]["four_claims"]["color_fidelity_claimed"],
                false
            );
            let prog: YarnDyeProgram =
                serde_json::from_slice(&std::fs::read(ok_out.join("dye_program.json")).unwrap())
                    .unwrap();
            assert_eq!(prog.segments[0].doses.len(), 5);
        }
    }

    #[test]
    fn hand_knit_parameterized_machine_ids_infer_cleanly_in_regime3_dye_planning() {
        assert_eq!(
            parse_machine("hand-knit-4.0mm").unwrap().id,
            "hand-knit-4.0mm"
        );
        assert_eq!(
            parse_machine("hand-knit-5.5mm").unwrap().needle_pitch_mm,
            5.5
        );
        assert_eq!(
            parse_machine("hand-knit-bogus").unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            parse_machine("hand-knit-0.5mm").unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        let root = std::env::temp_dir().join(format!(
            "ftx_cli_hand_knit_r3_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        let swatch_dir = root.join("swatch_5mm");
        let swatch_args = parse(
            &[
                "knit",
                "swatch",
                "--machine",
                "hand-knit-5.0mm",
                "--needles",
                "8",
                "--courses-per-zone",
                "4",
                "--cams",
                "7.0",
                "--out",
                swatch_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, swatch_code, _) = cmd_knit(&swatch_args).unwrap();
        assert_eq!(swatch_code, 0);

        let mut dancer_rig = ftx_pattern::dye::DyeMachineProfile::benchtop_piezo_cmyk();
        dancer_rig.accumulator = Some(ftx_pattern::dye::DancerAccumulatorSpec::standard(5.0, 0.25));
        let rig_path = root.join("dancer_rig.json");
        std::fs::write(&rig_path, serde_json::to_vec(&dancer_rig).unwrap()).unwrap();

        let dye_out = root.join("dye_r3_inferred");
        let dye_args = parse(
            &[
                "dye",
                "plan",
                swatch_dir.join("swatch.knit.json").to_str().unwrap(),
                "--machine-json",
                rig_path.to_str().unwrap(),
                "--regime",
                "inline",
                "--knitout",
                swatch_dir.join("swatch.k").to_str().unwrap(),
                "--out",
                dye_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (val, code, _) = cmd_dye(&dye_args).unwrap();
        assert_eq!(code, 0);
        assert!(val["regime3_intake_events"].as_u64().unwrap() > 0);
        assert_eq!(val["hardware_execution_authorized"], false);
        assert_eq!(val["physical_dyeing_validated"], false);
    }

    #[test]
    fn knit_drape_solver_options_metadata_omits_defaults_and_records_opt_in_controls() {
        let defaults = ftx_drape::run::DrapeOptions::default();
        let mut baseline = json!({});
        attach_knit_drape_solver_options(&mut baseline, &defaults);
        assert_eq!(baseline, json!({}));

        let configured = ftx_drape::run::DrapeOptions {
            newton_strategy: ftx_drape::NewtonStrategy::adaptive_ilu_default(),
            integrator: ftx_drape::TimeIntegrator::GeneralizedAlpha { rho_inf: 0.75 },
            bending_model: ftx_drape::BendingModel::DiscreteShells,
            damping: ftx_drape::DampingOptions {
                rayleigh_membrane_s: 0.002,
                ..ftx_drape::DampingOptions::default()
            },
            adaptive_barrier: Some(ftx_drape::AdaptiveBarrierPolicy::default()),
            time_subdivision: Some(ftx_drape::stepping::SubdivisionOptions::default()),
            ..defaults
        };
        let mut report = json!({});
        attach_knit_drape_solver_options(&mut report, &configured);
        assert_eq!(report["newton_strategy"]["kind"], "adaptive_ilu");
        assert_eq!(report["integrator"]["kind"], "generalized_alpha");
        assert_eq!(report["integrator"]["rho_inf"], 0.75);
        assert_eq!(report["bending_model"], "discrete_shells");
        assert_eq!(report["damping"]["rayleigh_membrane_s"], 0.002);
        assert!(report["adaptive_barrier"].is_object());
        assert!(report["time_subdivision"].is_object());
    }

    #[test]
    fn cmd_drape_knit_refuses_incompatible_solver_options_before_reserving_output_dir() {
        let root = std::env::temp_dir().join(format!(
            "ftx_cli_knit_drape_preflight_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        let profile = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 22.0,
            courses_per_100mm: 30.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let panel = ParametricPanelSpec {
            name: "preflight_panel".into(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: 120.0,
            chest_width_mm: 120.0,
            length_mm: 120.0,
            armhole_depth_mm: 30.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".into(),
            carrier_id: ftx_pattern::knit::CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = ftx_pattern::knit::draft_shaped_panel(&panel, &gauge, &profile).unwrap();
        let pat_val = serde_json::to_value(&doc).unwrap();
        let pat_path = root.join("panel.knit.json");
        std::fs::write(&pat_path, serde_json::to_vec_pretty(&pat_val).unwrap()).unwrap();

        let sel_json: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/materials/synthetic-coupled-knit.json"
        ))
        .unwrap();
        let fabric_path = root.join("fabric.json");
        std::fs::write(
            &fabric_path,
            serde_json::to_vec_pretty(&json!({"material": sel_json})).unwrap(),
        )
        .unwrap();

        let out_dir = root.join("never_created");
        let missing_meas = root.join("missing_measurements.json");
        let args = parse(
            &[
                "drape",
                pat_path.to_str().unwrap(),
                "--fabric",
                fabric_path.to_str().unwrap(),
                "--measurements",
                missing_meas.to_str().unwrap(),
                "--out",
                out_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();

        let bad_opts = ftx_drape::run::DrapeOptions {
            integrator: ftx_drape::TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 },
            ..ftx_drape::run::DrapeOptions::default()
        };
        let err = cmd_drape_knit(
            &args,
            pat_path.to_str().unwrap(),
            &pat_val,
            &bad_opts,
            None,
            ftx_body::Pose::a_pose(35.0),
            None,
            ftx_body::SkinningMode::LinearBlend,
            ftx_body::HandCollider::Wrist,
            ftx_body::FootCollider::Ankle,
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(
            !out_dir.exists(),
            "incompatible knit solver options must refuse before reserving --out"
        );
    }

    #[test]
    fn knit_texture_cli_overlays_seed_and_trapped_fair_isle_and_verifies() {
        let root = fresh_dir("knit-texture-cli");
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(1.6),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "cli_texture_panel".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            hem_width_mm: 100.0,
            chest_width_mm: 100.0,
            length_mm: 50.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 4.0,
            yarn_id: "merino-cream".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let base = ftx_pattern::knit::draft_shaped_panel(&spec, &gauge, &profile).unwrap();
        let base_path = root.join("base.knit.json");
        std::fs::write(&base_path, serde_json::to_vec_pretty(&base).unwrap()).unwrap();

        // 1) Seed stitch overlay writes new validated KnitDoc JSON
        let seed_out = root.join("seed.knit.json");
        let args = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "seed",
                "--machine",
                "hand-knit",
                "--out",
                seed_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (val, code, text) = cmd_knit(&args).unwrap();
        assert_eq!(code, 0);
        assert!(val["texture_report"]["modified_stitches"].as_u64().unwrap() > 0);
        assert!(text.contains("seed"));
        assert!(seed_out.exists());

        // 2) Stranded Fair Isle with --trap-floats produces an infant-safe multi-carrier panel
        let fi_out = root.join("fair_isle.knit.json");
        let fi_args = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "2",
                "--secondary-yarn",
                "merino-navy",
                "--motif",
                "#.......#......./.#.......#......",
                "--trap-floats",
                "--out",
                fi_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (fi_val, fi_code, _) = cmd_knit(&fi_args).unwrap();
        assert_eq!(fi_code, 0);
        assert!(
            fi_val["texture_report"]["trapped_float_cells"]
                .as_u64()
                .unwrap()
                > 0
        );
        // Verify the emitted Fair Isle pattern passes `ftx knit verify` for InfantUnder3!
        let verify_args = parse(
            &[
                "knit",
                "verify",
                fi_out.to_str().unwrap(),
                "--machine",
                "hand-knit",
            ]
            .map(String::from),
        )
        .unwrap();
        let (v_val, v_code, _) = cmd_knit(&verify_args).unwrap();
        assert_eq!(v_code, 0);
        assert_eq!(v_val["verified"], true);

        // 3) Options belonging to a different texture must refuse rather than be silently ignored
        let mismatched = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "seed",
                "--trap-floats",
            ]
            .map(String::from),
        )
        .unwrap();
        let err = cmd_knit(&mismatched).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("trap-floats"));
    }

    #[test]
    fn knit_fair_isle_cli_textures_and_exports_brother_ayab_needle_selection() {
        let root = fresh_dir("knit-fair-isle-ayab-cli");
        let profile = MachineProfile::brother_kh930_ayab();
        let mat_sha = "a".repeat(64);
        let qual_path = root.join("kh930_qual.json");
        let qual_json = json!({
            "id": "synthetic-kh930-fi-qual",
            "material_sha256": mat_sha,
            "machine_sha256": profile.canonical_sha256().unwrap(),
            "yarn_lot_id": "merino-cream",
            "was_washed_and_blocked": true,
            "wales_per_100mm": 22.5,
            "courses_per_100mm": 30.0,
            "thickness_mm": 1.6,
            "cam_stitch_setting": 6.0,
            "evidence": "measured",
            "source": {
                "reference": "local:synthetic-kh930-swatch",
                "accessed_on": "2026-11-30",
                "note": "synthetic CLI software test only"
            },
            "method": "washed flat",
            "conditioning": {},
            "allow_estimates": false
        });
        std::fs::write(&qual_path, serde_json::to_vec_pretty(&qual_json).unwrap()).unwrap();

        let gauge = GaugeSpec {
            wales_per_100mm: 22.5,
            courses_per_100mm: 30.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(150.0),
            thickness_mm: Some(1.6),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "cli_ayab_fair_isle_panel".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            hem_width_mm: 72.0,
            chest_width_mm: 72.0,
            length_mm: 35.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 6.0,
            yarn_id: "merino-cream".to_string(),
            carrier_id: CarrierId("A".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let base = ftx_pattern::knit::draft_shaped_panel(&spec, &gauge, &profile).unwrap();
        let base_path = root.join("base_ayab.knit.json");
        std::fs::write(&base_path, serde_json::to_vec_pretty(&base).unwrap()).unwrap();

        // 1) Trapped infant Fair Isle textures cleanly and exports Brother AYAB 2-color bundle.
        let trapped_path = root.join("trapped_ayab.knit.json");
        let tex_args = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "brother-kh930-ayab",
                "--secondary-carrier",
                "B",
                "--secondary-yarn",
                "merino-navy",
                "--motif",
                "#......#/.#......",
                "--trap-floats",
                "--out",
                trapped_path.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (tex_val, tex_code, _) = cmd_knit(&tex_args).unwrap();
        assert_eq!(tex_code, 0);
        assert!(
            tex_val["texture_report"]["trapped_float_cells"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(tex_val["texture_report"]["max_float_mm"].as_f64().unwrap() <= 12.0);

        let export_dir = root.join("ayab_fair_isle_export");
        let exp_args = parse(
            &[
                "knit",
                "export",
                trapped_path.to_str().unwrap(),
                "--machine",
                "brother-kh930-ayab",
                "--qual",
                qual_path.to_str().unwrap(),
                "--material-sha256",
                &mat_sha,
                "--created",
                "2026-11-30T12:00",
                "--out",
                export_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (exp_val, exp_code, _) = cmd_knit(&exp_args).unwrap();
        assert_eq!(exp_code, 0);
        assert_eq!(exp_val["hardware_execution_authorized"], false);
        assert_eq!(exp_val["fit_claimed"], false);
        assert!(export_dir.join("pattern_ayab.png").is_file());
        let checklist: Value = serde_json::from_str(
            &std::fs::read_to_string(export_dir.join("ayab_session_checklist.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(checklist["automated_needle_selection"], true);
        assert_eq!(checklist["automated_carriage_control"], false);
        assert!(
            checklist["passes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["carriage_mode"] == "KC-I+MC" && p["feeder"] == "A+B")
        );
        let actions: Vec<&str> = checklist["operator_steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["action"].as_str())
            .collect();
        assert!(actions.contains(&"preselect_kc_i"));
        assert!(actions.contains(&"engage_fair_isle_kc_mc"));
        assert!(actions.contains(&"disengage_fair_isle_kc_mc"));
        let instr = std::fs::read_to_string(export_dir.join("ayab_instructions.txt")).unwrap();
        assert!(instr.contains("2-COLOR FAIR ISLE"));
        assert!(instr.contains("Feeder B"));

        // 2) Untrapped infant Fair Isle (> 12 mm float) refuses fail-closed on Brother AYAB export.
        let untrapped_path = root.join("untrapped_ayab.knit.json");
        let untrapped_args = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "brother-kh930-ayab",
                "--secondary-carrier",
                "B",
                "--secondary-yarn",
                "merino-navy",
                "--motif",
                "#......#/.#......",
                "--out",
                untrapped_path.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, ut_code, _) = cmd_knit(&untrapped_args).unwrap();
        assert_eq!(ut_code, 0);
        let bad_export_dir = root.join("ayab_untrapped_refused");
        let bad_exp_args = parse(
            &[
                "knit",
                "export",
                untrapped_path.to_str().unwrap(),
                "--machine",
                "brother-kh930-ayab",
                "--qual",
                qual_path.to_str().unwrap(),
                "--material-sha256",
                &mat_sha,
                "--out",
                bad_export_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let refusal = cmd_knit(&bad_exp_args).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
        assert!(!bad_export_dir.exists());
    }

    #[test]
    fn knit_draft_brother_ayab_panel_defaults_compile_and_export_cleanly() {
        use ftx_pattern::knit::{KnitDoc, KnitSwatchQualification, LoopKind};
        use ftx_pattern::materials::{Evidence, Source};

        let root = std::env::temp_dir().join(format!(
            "ftx_cli_ayab_draft_defaults_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        for (machine_id, profile) in [
            ("brother-kh930-ayab", MachineProfile::brother_kh930_ayab()),
            ("brother-kh270-ayab", MachineProfile::brother_kh270_ayab()),
        ] {
            let mat_sha = "d".repeat(64);
            let qual = KnitSwatchQualification {
                id: format!("qual-{machine_id}-defaults"),
                material_sha256: mat_sha.clone(),
                machine_sha256: profile.canonical_sha256().unwrap(),
                yarn_lot_id: "merino-main".to_string(),
                was_washed_and_blocked: true,
                wales_per_100mm: 100.0 / profile.needle_pitch_mm,
                courses_per_100mm: 100.0 / (profile.needle_pitch_mm * 0.8),
                thickness_mm: 2.0,
                cam_stitch_setting: 5.0,
                wick_dispersion_mm: None,
                shrinkage_axial_pct: Some(0.0),
                yarn_intake_drift_eps: Some(0.0),
                yarn_intake_drift_sigma_eta: Some(0.01),
                evidence: Evidence::Measured,
                source: Source {
                    reference: "test:synthetic-ayab-defaults".to_string(),
                    accessed_on: "2026-11-30".to_string(),
                    note: "Synthetic CLI default Brother AYAB test fixture only.".to_string(),
                },
                method: "synthetic test fixture".to_string(),
                conditioning: std::collections::BTreeMap::new(),
                allow_estimates: false,
            };
            let qual_path = root.join(format!("qual_{machine_id}.json"));
            std::fs::write(&qual_path, serde_json::to_vec_pretty(&qual).unwrap()).unwrap();

            let draft_dir = root.join(format!("draft_{machine_id}"));
            let draft_args = parse(
                &[
                    "knit",
                    "draft",
                    "--style",
                    "panel",
                    "--machine",
                    machine_id,
                    "--age-class",
                    "adult",
                    "--qual",
                    qual_path.to_str().unwrap(),
                    "--material-sha256",
                    &mat_sha,
                    "--out",
                    draft_dir.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let (_, draft_code, _) = cmd_knit(&draft_args).unwrap();
            assert_eq!(draft_code, 0);

            let pattern_path = draft_dir.join("pattern.knit.json");
            let drafted: KnitDoc =
                serde_json::from_str(&std::fs::read_to_string(&pattern_path).unwrap()).unwrap();
            assert!(
                drafted
                    .stitches
                    .iter()
                    .all(|s| s.kind != LoopKind::BindOff && s.kind != LoopKind::Decrease),
                "{machine_id} default CLI panel must omit motorized decreases and chain bind-off"
            );
            assert_eq!(
                drafted.metadata.get("bind_off_mode").map(String::as_str),
                Some("manual_flatbed_bind_off")
            );

            let tex_path = root.join(format!("fair_isle_{machine_id}.knit.json"));
            let tex_args = parse(
                &[
                    "knit",
                    "texture",
                    pattern_path.to_str().unwrap(),
                    "--machine",
                    machine_id,
                    "--texture",
                    "stranded_fair_isle",
                    "--secondary-carrier",
                    "B",
                    "--secondary-yarn",
                    "merino-contrast",
                    "--motif",
                    "#.../.#..",
                    "--trap-floats",
                    "--out",
                    tex_path.to_str().unwrap(),
                ]
                .map(String::from),
            )
            .unwrap();
            let (_, tex_code, _) = cmd_knit(&tex_args).unwrap();
            assert_eq!(tex_code, 0);

            let export_dir = root.join(format!("export_{machine_id}"));
            let export_args = parse(
                &[
                    "knit",
                    "export",
                    tex_path.to_str().unwrap(),
                    "--target",
                    "ayab",
                    "--machine",
                    machine_id,
                    "--qual",
                    qual_path.to_str().unwrap(),
                    "--material-sha256",
                    &mat_sha,
                    "--out",
                    export_dir.to_str().unwrap(),
                    "--created",
                    "2026-11-30T12:00",
                ]
                .map(String::from),
            )
            .unwrap();
            let (exp_val, exp_code, _) = cmd_knit(&export_args).unwrap();
            assert_eq!(exp_code, 0);
            assert_eq!(exp_val["hardware_execution_authorized"], false);
            assert!(export_dir.join("pattern_ayab.png").exists());
            let checklist: Value = serde_json::from_str(
                &std::fs::read_to_string(export_dir.join("ayab_session_checklist.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(checklist["automated_needle_selection"], true);
            assert_eq!(checklist["automated_carriage_control"], false);
        }
    }

    #[test]
    fn knit_draft_panel_supports_rib_kind_and_refuses_zero_rib_or_back_neck_short_rows() {
        let root = fresh_dir("knit-draft-panel-rib-kind");
        let out_ok = root.join("panel_rib2x2");
        let ok_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--age-class",
                "adult",
                "--machine",
                "hand-knit",
                "--width-mm",
                "160",
                "--chest-mm",
                "160",
                "--length-mm",
                "120",
                "--armhole-mm",
                "0",
                "--armhole-inset-mm",
                "0",
                "--rib-courses",
                "4",
                "--rib-kind",
                "rib_2x2",
                "--out",
                out_ok.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (_, code, _) = cmd_knit(&ok_args).unwrap();
        assert_eq!(code, 0);
        let doc: KnitDoc = serde_json::from_str(
            &std::fs::read_to_string(out_ok.join("pattern.knit.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            doc.metadata.get("rib_kind").map(String::as_str),
            Some("rib_2x2")
        );
        assert!(!doc.metadata.contains_key("stitch_texture"));

        let out_zero = root.join("panel_zero_rib");
        let zero_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--age-class",
                "adult",
                "--machine",
                "hand-knit",
                "--rib-courses",
                "0",
                "--rib-kind",
                "seed",
                "--out",
                out_zero.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let err = cmd_knit(&zero_args).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("rib_kind 'seed'"));
        assert!(!out_zero.exists());

        let out_sr = root.join("panel_short_row_refused");
        let sr_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--age-class",
                "adult",
                "--machine",
                "hand-knit",
                "--back-neck-short-rows",
                "2",
                "--out",
                out_sr.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let sr_err = cmd_knit(&sr_args).unwrap_err();
        assert_eq!(sr_err.code, RefusalCode::InvalidDocument);
        assert!(sr_err.message.contains("--back-neck-short-rows"));
    }

    #[test]
    fn knit_surface_cli_writes_mesh_and_obj_and_refuses_budget_or_existing_dir() {
        let root = fresh_dir("knit-surface-cli");
        let draft_dir = root.join("draft_panel");
        let draft_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--age-class",
                "child",
                "--machine",
                "hand-knit",
                "--neck-mm",
                "100",
                "--neck-depth-mm",
                "40",
                "--out",
                draft_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        cmd_knit(&draft_args).unwrap();
        let pattern_path = draft_dir.join("pattern.knit.json");

        // Read-only summary without --out works and preserves no-claim boundaries.
        let ro_args =
            parse(&["knit", "surface", pattern_path.to_str().unwrap()].map(String::from)).unwrap();
        let (ro_val, ro_code, ro_text) = cmd_knit(&ro_args).unwrap();
        assert_eq!(ro_code, 0);
        assert_eq!(ro_val["schema"], "ftx-knit-surface/1");
        assert_eq!(ro_val["topology"], "panel");
        assert_eq!(ro_val["boundary_loop_count"], 1);
        assert_eq!(ro_val["fit_claimed"], false);
        assert_eq!(ro_val["hardware_execution_authorized"], false);
        assert!(ro_val["vertex_count"].as_u64().unwrap() > 100);
        assert!(ro_val["area_m2"].as_f64().unwrap() > 0.0);
        assert!(ro_text.contains("open boundary loop"));
        assert!(ro_val.get("out_dir").is_none());

        // With --out NEW_DIR writes canonical knit_surface.json and Wavefront surface.obj.
        let out_dir = root.join("surface_out");
        let out_args = parse(
            &[
                "knit",
                "surface",
                pattern_path.to_str().unwrap(),
                "--out",
                out_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (out_val, out_code, _) = cmd_knit(&out_args).unwrap();
        assert_eq!(out_code, 0);
        assert!(out_dir.join("knit_surface.json").is_file());
        let obj = std::fs::read_to_string(out_dir.join("surface.obj")).unwrap();
        let v_count = obj.lines().filter(|l| l.starts_with("v ")).count();
        let f_count = obj.lines().filter(|l| l.starts_with("f ")).count();
        assert_eq!(v_count as u64, out_val["vertex_count"].as_u64().unwrap());
        assert_eq!(f_count as u64, out_val["triangle_count"].as_u64().unwrap());

        // Refuses existing output directory without overwriting it.
        let dup_err = cmd_knit(&out_args).unwrap_err();
        assert_eq!(dup_err.code, RefusalCode::InvalidDocument);

        // Refuses explicit --max-vertices below vertex count without creating --out.
        let small_out = root.join("surface_refused");
        let small_args = parse(
            &[
                "knit",
                "surface",
                pattern_path.to_str().unwrap(),
                "--max-vertices",
                "10",
                "--out",
                small_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let budget_err = cmd_knit(&small_args).unwrap_err();
        assert_eq!(budget_err.code, RefusalCode::BudgetExceeded);
        assert!(!small_out.exists());

        // Also verify a tubular garment (--style tube) produces 2 open boundary loops and 3D OBJ depth.
        let tube_draft_dir = root.join("draft_tube");
        let tube_draft_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "tube",
                "--age-class",
                "child",
                "--machine",
                "hand-knit",
                "--out",
                tube_draft_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        cmd_knit(&tube_draft_args).unwrap();
        let tube_out_dir = root.join("tube_surface_out");
        let tube_args = parse(
            &[
                "knit",
                "surface",
                tube_draft_dir.join("pattern.knit.json").to_str().unwrap(),
                "--out",
                tube_out_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (tube_val, tube_code, tube_text) = cmd_knit(&tube_args).unwrap();
        assert_eq!(tube_code, 0);
        assert_eq!(tube_val["topology"], "tube");
        assert_eq!(tube_val["boundary_loop_count"], 2);
        assert!(tube_text.contains("2 open boundary loops"));
        let tube_obj = std::fs::read_to_string(tube_out_dir.join("surface.obj")).unwrap();
        let has_nonzero_y = tube_obj.lines().filter(|l| l.starts_with("v ")).any(|l| {
            l.split_whitespace()
                .nth(2)
                .and_then(|y| y.parse::<f64>().ok())
                .is_some_and(|y| y.abs() > 1e-3)
        });
        assert!(has_nonzero_y, "tube OBJ must have 3D radial depth in y");
    }

    #[test]
    fn knit_texture_cli_auto_scopes_ribbed_and_split_shoulder_panels_and_refuses_explicit_overlap()
    {
        let root = fresh_dir("knit-texture-auto-scope-cli");
        let draft_dir = root.join("draft_rib_split");
        let draft_args = parse(
            &[
                "knit",
                "draft",
                "--style",
                "panel",
                "--age-class",
                "child",
                "--machine",
                "hand-knit",
                "--width-mm",
                "200",
                "--chest-mm",
                "200",
                "--length-mm",
                "160",
                "--armhole-mm",
                "60",
                "--armhole-inset-mm",
                "20",
                "--neck-mm",
                "80",
                "--neck-depth-mm",
                "36",
                "--rib-courses",
                "4",
                "--out",
                draft_dir.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        cmd_knit(&draft_args).unwrap();
        let base_path = draft_dir.join("pattern.knit.json");
        let base_doc: KnitDoc =
            serde_json::from_str(&std::fs::read_to_string(&base_path).unwrap()).unwrap();
        let split: u32 = base_doc.metadata["shoulder_start_course"].parse().unwrap();

        // 1) Default Fair Isle (omitting --start-course and --end-course) preserves leading rib
        //    courses 1..=4, ends on an even actual two-color count before split, and verifies.
        let fi_out = root.join("textured_auto.knit.json");
        let fi_args = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "6",
                "--secondary-yarn",
                "merino-contrast",
                "--motif",
                "......../.#.#.#.#/#.#.#.#./........",
                "--trap-floats",
                "--out",
                fi_out.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let (val, code, _) = cmd_knit(&fi_args).unwrap();
        assert_eq!(code, 0);
        let notes: Vec<&str> = val["texture_report"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            notes
                .iter()
                .any(|n| n.contains("preserving leading back-bed rib courses 1..=4")),
            "expected rib preservation note, got {notes:?}"
        );
        assert!(
            notes
                .iter()
                .any(|n| n.contains(&format!("split shoulders beginning at course {split}"))),
            "expected split-shoulder preservation note, got {notes:?}"
        );
        let textured_doc: KnitDoc =
            serde_json::from_str(&std::fs::read_to_string(&fi_out).unwrap()).unwrap();
        assert!(
            textured_doc
                .stitches
                .iter()
                .filter(|st| st.course <= 4 || st.course >= split)
                .all(|st| st.yarn_id != "merino-contrast"),
            "contrast yarn must stay strictly between rib hem and split shoulders"
        );
        assert!(
            textured_doc
                .stitches
                .iter()
                .any(|st| st.course > 4 && st.course < split && st.yarn_id == "merino-contrast")
        );
        let verify_args = parse(
            &[
                "knit",
                "verify",
                fi_out.to_str().unwrap(),
                "--machine",
                "hand-knit",
            ]
            .map(String::from),
        )
        .unwrap();
        let (v_val, v_code, _) = cmd_knit(&verify_args).unwrap();
        assert_eq!(v_code, 0);
        assert_eq!(v_val["verified"], true);

        // 2) Explicit --start-course 1 overlapping the back-bed rib still refuses fail-closed.
        let rib_overlap = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "6",
                "--secondary-yarn",
                "merino-contrast",
                "--motif",
                ".#/#.",
                "--start-course",
                "1",
            ]
            .map(String::from),
        )
        .unwrap();
        let rib_err = cmd_knit(&rib_overlap).unwrap_err();
        assert_eq!(rib_err.code, RefusalCode::MachineStateInfeasible);
        assert!(rib_err.message.contains("back-bed"), "{rib_err}");

        // 3) Explicit --end-course overlapping split shoulders still refuses fail-closed.
        let split_str = split.to_string();
        let split_overlap = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "6",
                "--secondary-yarn",
                "merino-contrast",
                "--motif",
                ".#/#.",
                "--start-course",
                "5",
                "--end-course",
                &split_str,
            ]
            .map(String::from),
        )
        .unwrap();
        let split_err = cmd_knit(&split_overlap).unwrap_err();
        assert_eq!(split_err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            split_err
                .message
                .contains("overlaps held-neckline shoulder split"),
            "{split_err}"
        );

        // 4) Explicit --end-course strictly inside the rib hem without --start-course must still
        //    refuse for back-bed stitches (never jump start_course past end_course).
        let end_in_rib = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "6",
                "--secondary-yarn",
                "merino-contrast",
                "--motif",
                ".#/#.",
                "--end-course",
                "4",
            ]
            .map(String::from),
        )
        .unwrap();
        let end_in_rib_err = cmd_knit(&end_in_rib).unwrap_err();
        assert_eq!(end_in_rib_err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            end_in_rib_err.message.contains("back-bed"),
            "expected back-bed refusal, got {end_in_rib_err}"
        );

        // 5) Reversed wale range on a split-shoulder panel must refuse as InvalidDocument (never
        //    misclassified as MachineStateInfeasible by split auto-scoping).
        let reversed_wales = parse(
            &[
                "knit",
                "texture",
                base_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "6",
                "--secondary-yarn",
                "merino-contrast",
                "--motif",
                ".#/#.",
                "--start-wale",
                "8",
                "--end-wale",
                "2",
            ]
            .map(String::from),
        )
        .unwrap();
        let reversed_err = cmd_knit(&reversed_wales).unwrap_err();
        assert_eq!(reversed_err.code, RefusalCode::InvalidDocument);
        assert!(
            reversed_err.message.contains("start_wale"),
            "{reversed_err}"
        );

        // 6) Empty KnitDoc with shoulder_start_course validates before auto-scoping
        //    (DegenerateGeometry from doc.validate(), never MachineStateInfeasible from split scope).
        let mut malformed = base_doc.clone();
        malformed.stitches.clear();
        let malformed_path = root.join("malformed.knit.json");
        std::fs::write(&malformed_path, serde_json::to_vec(&malformed).unwrap()).unwrap();
        let malformed_args = parse(
            &[
                "knit",
                "texture",
                malformed_path.to_str().unwrap(),
                "--texture",
                "stranded_fair_isle",
                "--machine",
                "hand-knit",
                "--secondary-carrier",
                "6",
                "--secondary-yarn",
                "merino-contrast",
                "--motif",
                ".#/#.",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            cmd_knit(&malformed_args).unwrap_err().code,
            RefusalCode::DegenerateGeometry
        );

        // 7) Specific Brother KH-930 target refuses a conflicting KH-270 machine profile.
        let mismatch = parse(
            &[
                "knit",
                "export",
                base_path.to_str().unwrap(),
                "--target",
                "brother-kh930",
                "--machine",
                "brother-kh270",
                "--out",
                root.join("mismatch_out").to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
        let mismatch_err = cmd_knit(&mismatch).unwrap_err();
        assert_eq!(mismatch_err.code, RefusalCode::InvalidDocument);
        assert!(
            mismatch_err
                .message
                .contains("conflicts with --target brother-kh930"),
            "{mismatch_err}"
        );

        // 8) Malformed hem_join_course or shoulder_start_course metadata refuses as InvalidDocument
        //    instead of silently falling back during CLI auto-scoping.
        for key in ["hem_join_course", "shoulder_start_course"] {
            let mut bad_meta = base_doc.clone();
            bad_meta
                .metadata
                .insert(key.to_string(), "not-a-course".to_string());
            let bad_meta_path = root.join(format!("bad_{key}.knit.json"));
            std::fs::write(&bad_meta_path, serde_json::to_vec(&bad_meta).unwrap()).unwrap();
            let bad_meta_args = parse(
                &[
                    "knit",
                    "texture",
                    bad_meta_path.to_str().unwrap(),
                    "--texture",
                    "stranded_fair_isle",
                    "--machine",
                    "hand-knit",
                    "--secondary-carrier",
                    "6",
                    "--secondary-yarn",
                    "merino-contrast",
                    "--motif",
                    ".#/#.",
                ]
                .map(String::from),
            )
            .unwrap();
            let meta_err = cmd_knit(&bad_meta_args).unwrap_err();
            assert_eq!(meta_err.code, RefusalCode::InvalidDocument);
            assert!(meta_err.message.contains(key), "{meta_err}");
        }
    }

    #[test]
    fn knit_draft_refuses_unknown_and_mismatched_style_options_before_io() {
        let cases: &[(&[&str], &str)] = &[
            (
                &[
                    "knit",
                    "draft",
                    "--style",
                    "cardigan",
                    "--age-class",
                    "adult",
                    "--out",
                    "/nonexistent/should_not_touch",
                ],
                "unknown --style 'cardigan'",
            ),
            (
                &[
                    "knit",
                    "draft",
                    "--style",
                    "panel",
                    "--age-class",
                    "adult",
                    "--machine",
                    "hand-knit",
                    "--yoke-mm",
                    "100",
                    "--out",
                    "/nonexistent/should_not_touch",
                ],
                "apply only to tubular styles",
            ),
            (
                &[
                    "knit",
                    "draft",
                    "--style",
                    "panel",
                    "--age-class",
                    "adult",
                    "--machine",
                    "hand-knit",
                    "--collar-rib",
                    "4",
                    "--out",
                    "/nonexistent/should_not_touch",
                ],
                "apply only to tubular styles",
            ),
            (
                &[
                    "knit",
                    "draft",
                    "--style",
                    "tube",
                    "--age-class",
                    "adult",
                    "--machine",
                    "hand-knit",
                    "--width-mm",
                    "240",
                    "--out",
                    "/nonexistent/should_not_touch",
                ],
                "require --style panel",
            ),
            (
                &[
                    "knit",
                    "draft",
                    "--style",
                    "pullover",
                    "--age-class",
                    "adult",
                    "--machine",
                    "hand-knit",
                    "--neck-depth-mm",
                    "30",
                    "--out",
                    "/nonexistent/should_not_touch",
                ],
                "require --style panel",
            ),
        ];
        for &(argv, expected) in cases {
            let parsed = parse(&argv.iter().map(|s| (*s).to_string()).collect::<Vec<_>>()).unwrap();
            let err = cmd_knit(&parsed).unwrap_err();
            assert_eq!(err.code, RefusalCode::InvalidDocument, "{argv:?}: {err}");
            assert!(
                err.message.contains(expected),
                "{argv:?}: expected '{expected}' in '{err}'"
            );
        }
    }

    #[test]
    fn knit_texture_and_import_rve_preflight_out_paths_and_create_nested_parents() {
        use ftx_pattern::material_catalog::rve_import::{RVE_CARD_SCHEMA, RveKnitCard};
        use ftx_pattern::material_knit::{KnitBendingParameters, KnitMembraneParameters};

        let root = fresh_dir("knit-out-preflight");
        let existing_dir = root.join("existing_dir");
        std::fs::create_dir(&existing_dir).unwrap();
        let existing_file = root.join("occupied.json");
        std::fs::write(&existing_file, b"keep\n").unwrap();
        let stray_parent = root.join("stray_parent");
        let trailing = format!("{}/out.json/", stray_parent.display());

        let mut invalid_outputs = vec![
            "".to_string(),
            "   ".to_string(),
            ".".to_string(),
            "..".to_string(),
            existing_dir.display().to_string(),
            trailing,
        ];
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = root.join("out_link.json");
            symlink(root.join("never.json"), &link).unwrap();
            invalid_outputs.push(link.display().to_string());
        }

        let missing_input = root.join("missing.json").display().to_string();
        for bad in &invalid_outputs {
            let tex_args = parse(&[
                "knit".to_string(),
                "texture".to_string(),
                missing_input.clone(),
                "--texture".to_string(),
                "seed".to_string(),
                "--out".to_string(),
                bad.clone(),
            ])
            .unwrap();
            let err = cmd_knit(&tex_args).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "texture --out {bad:?}: {err}"
            );

            let rve_args = parse(&[
                "knit".to_string(),
                "import-rve".to_string(),
                missing_input.clone(),
                "--out".to_string(),
                bad.clone(),
            ])
            .unwrap();
            let err = cmd_knit(&rve_args).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "import-rve --out {bad:?}: {err}"
            );
        }
        assert!(!stray_parent.exists());

        // Existing regular files refuse create-only up front with RefusalCode::Io without touching them.
        for argv in [
            vec![
                "knit".to_string(),
                "texture".to_string(),
                missing_input.clone(),
                "--texture".to_string(),
                "seed".to_string(),
                "--out".to_string(),
                existing_file.display().to_string(),
            ],
            vec![
                "knit".to_string(),
                "import-rve".to_string(),
                missing_input,
                "--out".to_string(),
                existing_file.display().to_string(),
            ],
        ] {
            let err = cmd_knit(&parse(&argv).unwrap()).unwrap_err();
            assert_eq!(err.code, RefusalCode::Io, "{argv:?}: {err}");
        }
        assert_eq!(std::fs::read(&existing_file).unwrap(), b"keep\n");

        // Valid nested --out creates missing parent directories cleanly and writes exact SHA bytes.
        let card = RveKnitCard {
            schema: RVE_CARD_SCHEMA.to_string(),
            id: "rve-nested-out-test".to_string(),
            name: Some("Nested Output RVE Test".to_string()),
            frankensim_rve_sha256: "3".repeat(64),
            accessed_on: Some("2026-12-05".to_string()),
            specimen: None,
            conditioning: None,
            evidence: Evidence::Estimate,
            hill_mandel_residual: 1.5e-7,
            membrane: KnitMembraneParameters {
                q11: 180.0,
                q22: 95.0,
                q12: 32.0,
                q66: 48.0,
                c1111: 900.0,
                c2222: 420.0,
                c1122: 180.0,
                e1_jam: 0.45,
                e2_jam: 0.75,
                gamma_jam: 0.65,
                kappa_jam: 1.5,
            },
            bending: Some(KnitBendingParameters {
                d_plus: [1.4e-5, 1.1e-5],
                d_minus: [0.9e-5, 0.8e-5],
                d12: 2.0e-6,
                d66: 5.0e-6,
                kappa0: [12.0, -8.0, 0.0],
                delta_kappa: 5.0,
            }),
            hysteresis: None,
            rest_pore_fraction: 0.14,
            pore_strain_slope: 0.25,
            areal_density_kg_m2: Some(0.24),
            thickness_m: Some(0.0018),
            coupon_provenance: None,
        };
        let card_path = root.join("card.json");
        std::fs::write(&card_path, serde_json::to_vec_pretty(&card).unwrap()).unwrap();
        let nested_out = root.join("nested/sub/material.json");
        let ok_args = parse(&[
            "knit".to_string(),
            "import-rve".to_string(),
            card_path.display().to_string(),
            "--out".to_string(),
            nested_out.display().to_string(),
        ])
        .unwrap();
        let (res, code, _) = cmd_knit(&ok_args).unwrap();
        assert_eq!(code, 0);
        let written = std::fs::read(&nested_out).unwrap();
        assert_eq!(res["material_record_sha256"], sha256_hex(&written));
    }
}
