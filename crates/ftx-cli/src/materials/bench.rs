//! Bounded file boundary for the self-serve bench characterization kit (`ftx-bench-kit/1`),
//! D-optimal Fisher-information excitation advisor (`--check-design`), turnkey Plan §25.1
//! 3-archetype lab binder (`--preset plan-25-trio`), fail-closed observation ingestion
//! (`bench-ingest`), and trio-to-fixed-jacket replay (`bench-ingest-trio`).

use std::path::Path;

use ftx_core::{Refusal, RefusalCode, det, receipt::sha256_hex};
use ftx_drape::strip::doe;
use ftx_pattern::Pattern;
use ftx_pattern::material_bench_kit::{
    BENCH_TRIO_BINDER_SCHEMA, BenchKitRequest, BenchObservations, GRAVITY_M_S2,
    PLAN_25_TRIO_PRESET, generate_bench_kit, ingest_bench_observations, plan_25_trio_specs,
};
use ftx_pattern::textile_import::catalog;
use serde_json::{Value, json};

const BENCH_TRIO_INGEST_REPORT_SCHEMA: &str = "ftx-bench-trio-ingest-report/1";

fn invalid(error: impl std::fmt::Display) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, error.to_string())
}

fn read(path: &str) -> Result<String, Refusal> {
    const MAX: u64 = 64 * 1024 * 1024;
    let bytes = super::calibration::read_bounded_bytes(
        path,
        MAX,
        "bench input",
        RefusalCode::BudgetExceeded,
        "bench input exceeds 64 MiB",
    )?;
    String::from_utf8(bytes).map_err(|e| invalid(format!("{path}: {e}")))
}

fn create_new_dir(out_dir: &str) -> Result<(), Refusal> {
    let p = Path::new(out_dir);
    if p.exists() {
        return Err(Refusal::new(
            RefusalCode::Io,
            format!("{out_dir}: output directory already exists; every round must write to a new directory"),
        ));
    }
    if let Some(parent) = p.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| Refusal::new(RefusalCode::Io, format!("{out_dir}: {e}")))?;
    }
    std::fs::create_dir(p).map_err(|e| Refusal::new(RefusalCode::Io, format!("{out_dir}: {e}")))
}

fn write_pretty_json(path: &Path, val: &Value) -> Result<String, Refusal> {
    let mut bytes = serde_json::to_vec_pretty(val).map_err(invalid)?;
    bytes.push(b'\n');
    let digest = sha256_hex(&bytes);
    let path_str = path
        .to_str()
        .ok_or_else(|| invalid("non-UTF-8 output path"))?;
    super::calibration::write_new_file(path_str, &bytes)?;
    Ok(digest)
}

pub(super) fn bench_kit(
    path: &str,
    check_design: bool,
    out: Option<&str>,
    svg_out: Option<&str>,
) -> Result<Value, Refusal> {
    let raw = read(path)?;
    if check_design {
        if svg_out.is_some() {
            return Err(invalid("--svg cannot be combined with --check-design"));
        }
        let report = doe::analyze_design_json(&raw)?;
        let val = serde_json::to_value(&report).map_err(invalid)?;
        if let Some(out_path) = out {
            let mut bytes = serde_json::to_vec_pretty(&val).map_err(invalid)?;
            bytes.push(b'\n');
            super::calibration::write_new_file(out_path, &bytes)?;
        }
        return Ok(val);
    }
    let req: BenchKitRequest = serde_json::from_str(&raw).map_err(invalid)?;
    let worksheet = generate_bench_kit(&req)?;
    if let Some(svg_path) = svg_out {
        super::calibration::write_new_file(svg_path, worksheet.gauge_checklist_svg.as_bytes())?;
    }
    let val = serde_json::to_value(&worksheet).map_err(invalid)?;
    if let Some(out_path) = out {
        let mut bytes = serde_json::to_vec_pretty(&val).map_err(invalid)?;
        bytes.push(b'\n');
        super::calibration::write_new_file(out_path, &bytes)?;
    }
    Ok(val)
}

/// Generate the turnkey Plan §25.1 3-archetype physical bench-kit lab binder (`woven_linen`,
/// `bovine_leather`, `performance_knit`) with pre-checked 7/7 Fisher D-optimal certificates,
/// printable SVG calibration rulers / 41.5° Peirce guides, and blank observation templates.
pub(super) fn bench_kit_preset(preset: &str, out_dir: &str) -> Result<Value, Refusal> {
    if preset != PLAN_25_TRIO_PRESET {
        return Err(invalid(format!(
            "unknown bench-kit preset '{preset}'; expected '{PLAN_25_TRIO_PRESET}'"
        )));
    }
    // Validate and compute all 3 worksheets + 7/7 Fisher certificates BEFORE touching disk.
    let specs = plan_25_trio_specs();
    let design_reports = doe::check_plan_25_trio_designs()?;
    let mut built = Vec::with_capacity(specs.len());
    for (spec, (arch_key, design_report)) in specs.into_iter().zip(design_reports) {
        debug_assert_eq!(spec.archetype, arch_key);
        let worksheet = generate_bench_kit(&spec.request)?;
        built.push((spec, worksheet, design_report));
    }

    create_new_dir(out_dir)?;
    let root = Path::new(out_dir);
    let mut archetypes_json = Vec::with_capacity(built.len());
    for (spec, worksheet, design_report) in built {
        let sub = root.join(&spec.archetype);
        std::fs::create_dir(&sub)
            .map_err(|e| Refusal::new(RefusalCode::Io, format!("{}: {e}", sub.display())))?;

        let worksheet_val = serde_json::to_value(&worksheet).map_err(invalid)?;
        let worksheet_sha = write_pretty_json(&sub.join("worksheet.json"), &worksheet_val)?;

        let svg_path = sub.join("gauge_checklist.svg");
        let svg_str = svg_path
            .to_str()
            .ok_or_else(|| invalid("non-UTF-8 SVG output path"))?;
        super::calibration::write_new_file(svg_str, worksheet.gauge_checklist_svg.as_bytes())?;
        let svg_sha = sha256_hex(worksheet.gauge_checklist_svg.as_bytes());

        let obs_val = serde_json::to_value(&worksheet.observation_template).map_err(invalid)?;
        let obs_sha = write_pretty_json(&sub.join("observations_template.json"), &obs_val)?;

        let cert_val = serde_json::to_value(&design_report).map_err(invalid)?;
        let cert_sha = write_pretty_json(&sub.join("fisher_design_certificate.json"), &cert_val)?;

        archetypes_json.push(json!({
            "archetype": spec.archetype,
            "label": spec.label,
            "material_id": spec.request.material_id,
            "form": spec.request.form,
            "recommended_strain_stations": spec.recommended_strain_stations,
            "fisher_rank": design_report.rank,
            "fisher_parameter_count": design_report.parameter_count,
            "fisher_identifiable": design_report.identifiable,
            "fisher_relative_log_det_f": design_report.relative_log_det_f,
            "fisher_relative_condition_number": design_report.relative_condition_number,
            "files": {
                "worksheet_json": format!("{}/worksheet.json", spec.archetype),
                "worksheet_sha256": worksheet_sha,
                "gauge_checklist_svg": format!("{}/gauge_checklist.svg", spec.archetype),
                "gauge_checklist_svg_sha256": svg_sha,
                "observations_template_json": format!("{}/observations_template.json", spec.archetype),
                "observations_template_sha256": obs_sha,
                "fisher_design_certificate_json": format!("{}/fisher_design_certificate.json", spec.archetype),
                "fisher_design_certificate_sha256": cert_sha
            }
        }));
    }

    let manifest = json!({
        "schema": BENCH_TRIO_BINDER_SCHEMA,
        "preset": PLAN_25_TRIO_PRESET,
        "out_dir": out_dir,
        "all_full_rank_7_of_7": true,
        "archetype_count": archetypes_json.len(),
        "archetypes": archetypes_json,
        "intake_checklist": [
            "Condition all swatches at recorded temperature (°C) and relative humidity (%) for > 0 h (recommended >= 24 h) before testing.",
            "Print each archetype's gauge_checklist.svg at 100% scale and verify the 100 mm bar with a physical ruler before cutting strips.",
            "Tare the gram scale before each areal-mass repeat (record in g/m2 or kg/m2; mg/cm2 is refused fail-closed).",
            "Measure unloaded stack-caliper thickness with zero applied pressure (presser-foot thicknesses are refused fail-closed).",
            "Record >= 3 FIT repeats plus >= 1 independent held-out CHECK coupon per scalar channel and 0°/90°/45° tensile strips.",
            "Never enter real-person names, emails, or PII in supplier_id, lot_id, or notes.",
            "Save completed readings as <DIR>/<archetype>/observations.json and run `ftx materials bench-ingest-trio <DIR> --pattern PATTERN.json --measurements MEAS.json --out NEW_DIR`."
        ],
        "planning_prior_only": true,
        "real_specimen_qualified": false,
        "fit_claim": false,
        "empirical_validation_claim": false,
        "hardware_execution_authorized": false
    });
    write_pretty_json(&root.join("binder_manifest.json"), &manifest)?;
    Ok(manifest)
}

pub(super) fn bench_ingest(path: &str, out: Option<&str>) -> Result<Value, Refusal> {
    let raw = read(path)?;
    let obs: BenchObservations = serde_json::from_str(&raw).map_err(invalid)?;
    let report = ingest_bench_observations(&obs)?;
    let snapshot = catalog()?.resolve(&report.selection)?;
    let readiness = super::calibration::simulation_readiness(&snapshot);
    let selection_json = serde_json::to_string_pretty(&report.selection).map_err(invalid)?;
    let val = json!({
        "report": report,
        "selection": report.selection,
        "selection_json": selection_json,
        "simulation_ready": readiness.is_ok(),
        "mechanics_refusal": readiness.err(),
        "fit_claim": false,
        "empirical_validation_claim": false
    });
    if let Some(out_path) = out {
        let mut bytes = serde_json::to_vec_pretty(&val).map_err(invalid)?;
        bytes.push(b'\n');
        super::calibration::write_new_file(out_path, &bytes)?;
    }
    Ok(val)
}

fn find_archetype_observations(dir: &Path, archetype: &str) -> Result<String, Refusal> {
    let nested = dir.join(archetype).join("observations.json");
    if nested.is_file() {
        return nested
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid("non-UTF-8 observation path"));
    }
    let flat = dir.join(format!("{archetype}.json"));
    if flat.is_file() {
        return flat
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid("non-UTF-8 observation path"));
    }
    Err(invalid(format!(
        "missing observations for Plan 25 archetype '{archetype}': expected '{}' or '{}'",
        nested.display(),
        flat.display()
    )))
}

fn bind_pattern_json(
    pattern_raw: &Value,
    selection: &ftx_pattern::material_catalog::Selection,
) -> Result<(Value, String), Refusal> {
    let mut raw = pattern_raw.clone();
    let root = raw
        .as_object_mut()
        .ok_or_else(|| invalid("pattern must be a JSON object"))?;
    let fabric = root.entry("fabric").or_insert_with(|| json!({}));
    let fabric = fabric
        .as_object_mut()
        .ok_or_else(|| invalid("pattern fabric must be a JSON object"))?;
    for key in [
        "areal_g_m2",
        "tensile_N_m",
        "bending_Nm",
        "material_id",
        "material",
    ] {
        fabric.remove(key);
    }
    fabric.insert(
        "material".into(),
        serde_json::to_value(selection).map_err(invalid)?,
    );
    let bytes = serde_json::to_vec_pretty(&raw).map_err(invalid)?;
    let digest = sha256_hex(&bytes);
    Ok((raw, digest))
}

/// Ingest all 3 Plan §25.1 archetype observation JSONs through the unchanged fail-closed
/// `ingest_bench_observations` pipeline and bind each onto the exact same unchanged garment
/// pattern + measurement record for fixed-jacket substitution replay.
pub(super) fn bench_ingest_trio(
    dir: &str,
    pattern_path: &str,
    measurements_path: &str,
    out_dir: &str,
) -> Result<Value, Refusal> {
    let pattern_raw_text = read(pattern_path)?;
    let pattern_sha256 = sha256_hex(pattern_raw_text.as_bytes());
    let pattern_val: Value = serde_json::from_str(&pattern_raw_text).map_err(invalid)?;
    let pattern = Pattern::new(pattern_val.clone());
    let pattern_errors = pattern.structure_errors();
    if !pattern_errors.is_empty() {
        return Err(invalid(format!(
            "{pattern_path}: invalid pattern: {}",
            pattern_errors.join("; ")
        )));
    }
    let piece_count = pattern_val["pieces"].as_array().map_or(0, Vec::len);

    let meas_raw_text = read(measurements_path)?;
    let measurements_sha256 = sha256_hex(meas_raw_text.as_bytes());
    let meas_val: Value = serde_json::from_str(&meas_raw_text).map_err(invalid)?;
    if !meas_val.is_object() {
        return Err(invalid(format!(
            "{measurements_path}: measurements must be a JSON object"
        )));
    }
    if meas_val.get("records").is_some() {
        let _ = ftx_measure::fuse(&meas_val, true)?;
    }

    let in_dir = Path::new(dir);
    let specs = plan_25_trio_specs();
    let db = catalog()?;
    let mut ingested = Vec::with_capacity(specs.len());
    for spec in &specs {
        let obs_path = find_archetype_observations(in_dir, &spec.archetype)?;
        let raw = read(&obs_path)?;
        let obs: BenchObservations = serde_json::from_str(&raw).map_err(invalid)?;
        let report = ingest_bench_observations(&obs)?;
        let snapshot = db.resolve(&report.selection)?;
        let readiness = super::calibration::simulation_readiness(&snapshot);
        let mechanics = report
            .material
            .mechanics(report.selection.allow_estimates)?;
        let (bound_pattern, bound_pattern_sha) =
            bind_pattern_json(&pattern_val, &report.selection)?;
        let peirce_bending_length_mm =
            det::cbrt(mechanics.bending_nm / (mechanics.areal_kg_m2 * GRAVITY_M_S2)) * 1000.0;
        ingested.push((
            spec.archetype.clone(),
            obs_path,
            report,
            readiness.is_ok(),
            mechanics,
            peirce_bending_length_mm,
            bound_pattern,
            bound_pattern_sha,
        ));
    }

    create_new_dir(out_dir)?;
    let root = Path::new(out_dir);
    let mut rows = Vec::with_capacity(ingested.len());
    let mut all_simulation_ready = true;
    let mut all_real_specimen_qualified = true;
    let mut any_synthetic_lab_only = false;

    for (
        archetype,
        obs_path,
        report,
        sim_ready,
        mechanics,
        peirce_len_mm,
        bound_pattern,
        bound_pattern_sha,
    ) in ingested
    {
        all_simulation_ready &= sim_ready;
        all_real_specimen_qualified &= report.real_specimen_qualified;
        any_synthetic_lab_only |= report.synthetic_lab_only;

        let sub = root.join(&archetype);
        std::fs::create_dir(&sub)
            .map_err(|e| Refusal::new(RefusalCode::Io, format!("{}: {e}", sub.display())))?;
        let sel_val = serde_json::to_value(&report.selection).map_err(invalid)?;
        let sel_sha = write_pretty_json(&sub.join("selection.json"), &sel_val)?;
        let rep_val = serde_json::to_value(&report).map_err(invalid)?;
        let rep_sha = write_pretty_json(&sub.join("ingest_report.json"), &rep_val)?;
        let _ = write_pretty_json(&sub.join("bound_pattern.json"), &bound_pattern)?;

        rows.push(json!({
            "archetype": archetype,
            "observations_path": obs_path,
            "material_id": report.material.id,
            "material_sha256": report.material_sha256,
            "input_sha256": report.input_sha256,
            "selection_sha256": sel_sha,
            "ingest_report_sha256": rep_sha,
            "bound_pattern_sha256": bound_pattern_sha,
            "geometry_changed": false,
            "simulation_ready": sim_ready,
            "synthetic_lab_only": report.synthetic_lab_only,
            "real_specimen_qualified": report.real_specimen_qualified,
            "mechanics": {
                "areal_density_g_m2": mechanics.areal_kg_m2 * 1000.0,
                "thickness_mm": mechanics.thickness_m * 1000.0,
                "warp_stiffness_n_m": mechanics.warp_n_m,
                "weft_stiffness_n_m": mechanics.weft_n_m,
                "poisson_warp_weft": mechanics.poisson,
                "shear_stiffness_n_m": mechanics.shear_n_m,
                "bending_rigidity_n_m": mechanics.bending_nm,
                "peirce_bending_length_mm": peirce_len_mm,
                "friction_skin": mechanics.friction_skin,
                "friction_self": mechanics.friction_self
            },
            "files": {
                "selection_json": format!("{archetype}/selection.json"),
                "ingest_report_json": format!("{archetype}/ingest_report.json"),
                "bound_pattern_json": format!("{archetype}/bound_pattern.json")
            }
        }));
    }

    let summary = json!({
        "schema": BENCH_TRIO_INGEST_REPORT_SCHEMA,
        "source_dir": dir,
        "out_dir": out_dir,
        "fixed_pattern": {
            "path": pattern_path,
            "sha256": pattern_sha256,
            "piece_count": piece_count,
            "geometry_changed": false
        },
        "measurements": {
            "path": measurements_path,
            "sha256": measurements_sha256
        },
        "archetypes": rows,
        "all_simulation_ready": all_simulation_ready,
        "all_real_specimen_qualified": all_real_specimen_qualified,
        "any_synthetic_lab_only": any_synthetic_lab_only,
        "fit_claim": false,
        "empirical_validation_claim": false,
        "hardware_execution_authorized": false
    });
    write_pretty_json(&root.join("trio_ingest_report.json"), &summary)?;
    Ok(summary)
}
