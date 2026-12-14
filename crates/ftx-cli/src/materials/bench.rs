//! Bounded file boundary for the self-serve bench characterization kit (`ftx-bench-kit/1`),
//! D-optimal Fisher-information excitation advisor (`--check-design`), turnkey Plan §25.1
//! 3-archetype lab binder (`--preset plan-25-trio`), fail-closed observation ingestion
//! (`bench-ingest`), and trio-to-fixed-jacket replay (`bench-ingest-trio`).

use std::collections::BTreeSet;
use std::path::Path;

use ftx_core::{Refusal, RefusalCode, det, receipt::sha256_hex};
use ftx_drape::strip::doe;
use ftx_export::material_study::{Request as StudyRequest, Variant};
use ftx_pattern::Pattern;
use ftx_pattern::material_bench_kit::{
    BENCH_TRIO_BINDER_SCHEMA, BenchKitRequest, BenchObservations, GRAVITY_M_S2,
    PLAN_25_TRIO_PRESET, generate_bench_kit, ingest_bench_observations, plan_25_trio_specs,
};
use ftx_pattern::material_binding::{Changes, InterfacePool};
use ftx_pattern::textile_import::catalog;
use serde_json::{Value, json};

const BENCH_TRIO_INGEST_REPORT_SCHEMA: &str = "ftx-bench-trio-ingest-report/1";

fn invalid(error: impl std::fmt::Display) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, error.to_string())
}

fn read(path: &str) -> Result<String, Refusal> {
    read_with_budget(path, &mut (64 * 1024 * 1024))
}

fn read_with_budget(path: &str, remaining: &mut u64) -> Result<String, Refusal> {
    let bytes = super::calibration::read_bounded_bytes(
        path,
        *remaining,
        "bench input",
        RefusalCode::BudgetExceeded,
        "bench JSON input budget exceeds 64 MiB",
    )?;
    *remaining -= bytes.len() as u64;
    String::from_utf8(bytes).map_err(|e| invalid(format!("{path}: {e}")))
}

fn create_new_dir(out_dir: &str) -> Result<(), Refusal> {
    let p = Path::new(out_dir);
    if p.exists() {
        return Err(Refusal::new(
            RefusalCode::Io,
            format!(
                "{out_dir}: output directory already exists; every round must write to a new directory"
            ),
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
    write_bytes(path, &bytes)
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<String, Refusal> {
    let digest = sha256_hex(bytes);
    let path_str = path
        .to_str()
        .ok_or_else(|| invalid("non-UTF-8 output path"))?;
    super::calibration::write_new_file(path_str, bytes)?;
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

#[derive(Default)]
pub(super) struct TrioOptions<'a> {
    pub(super) pieces: Option<&'a str>,
    pub(super) interface_pool: Option<&'a str>,
    pub(super) study_options: Option<&'a str>,
    pub(super) scenario: Option<&'a str>,
    pub(super) model: Option<&'a str>,
    pub(super) nedo_weights: Option<&'a str>,
}

/// The same source IDs must receive all three substitutions. A changed default that only
/// reaches excluded trim would otherwise compare the original simulated cloth three times.
fn substitution_targets<'a>(
    pattern: &'a Pattern,
    requested: Option<&[String]>,
) -> Result<(Vec<&'a str>, Vec<&'a str>), Refusal> {
    let mut pending = BTreeSet::new();
    if let Some(ids) = requested {
        if !(1..=4096).contains(&ids.len()) {
            return Err(invalid("--pieces needs 1..4096 source piece IDs"));
        }
        for id in ids {
            if id.trim().is_empty() || !pending.insert(id.as_str()) {
                return Err(invalid("--pieces needs unique, nonempty source piece IDs"));
            }
        }
    }
    let mut targets = Vec::new();
    let mut simulated = Vec::new();
    let pieces = pattern.raw()["pieces"]
        .as_array()
        .ok_or_else(|| invalid("pattern needs source pieces"))?;
    for piece in pieces {
        let id = piece["id"]
            .as_str()
            .ok_or_else(|| invalid("source piece ID must be text"))?;
        let targeted = if requested.is_some() {
            pending.remove(id)
        } else {
            piece.get("fabric").is_none()
        };
        if targeted {
            targets.push(id);
            if piece["sim"] != false {
                simulated.push(id);
            }
        }
    }
    if let Some(id) = pending.first() {
        return Err(invalid(format!("unknown source piece {id}")));
    }
    if simulated.is_empty() {
        return Err(invalid(
            "no simulated piece receives the bench material; use --pieces with active source piece IDs",
        ));
    }
    Ok((targets, simulated))
}

/// Ingest all 3 Plan §25.1 archetype observation JSONs through the unchanged fail-closed
/// `ingest_bench_observations` pipeline, freeze their fixed-pattern bindings, and optionally run
/// the ordinary fixed-body scenario study. Preparation alone never claims a completed solve.
pub(super) fn bench_ingest_trio(
    dir: &str,
    pattern_path: &str,
    measurements_path: &str,
    out_dir: &str,
    options: TrioOptions<'_>,
) -> Result<Value, Refusal> {
    let TrioOptions {
        pieces,
        interface_pool,
        study_options,
        scenario: scenario_path,
        model: model_path,
        nedo_weights: nedo_weights_path,
    } = options;
    if scenario_path.is_some() != model_path.is_some() {
        return Err(invalid(
            "bench-ingest-trio replay requires both --scenario and --model",
        ));
    }
    if nedo_weights_path.is_some() && scenario_path.is_none() {
        return Err(invalid(
            "bench-ingest-trio --nedo-weights requires --scenario and --model",
        ));
    }
    let mut remaining = 64 * 1024 * 1024;
    let pattern_raw_text = read_with_budget(pattern_path, &mut remaining)?;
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
    let requested = pieces
        .map(|raw| serde_json::from_str::<Vec<String>>(raw).map_err(invalid))
        .transpose()?;
    let (target_ids, simulated_ids) = substitution_targets(&pattern, requested.as_deref())?;
    let pool_text = interface_pool
        .map(|path| read_with_budget(path, &mut remaining))
        .transpose()?;
    let pairs = pool_text
        .as_deref()
        .map(|text| serde_json::from_str::<Vec<Value>>(text).map_err(invalid))
        .transpose()?;
    let pool = pairs.as_deref().map(InterfacePool::new).transpose()?;

    let meas_raw_text = read_with_budget(measurements_path, &mut remaining)?;
    let measurements_sha256 = sha256_hex(meas_raw_text.as_bytes());
    let meas_val: Value = serde_json::from_str(&meas_raw_text).map_err(invalid)?;
    // Validate the same body/measurement document accepted by scenario-study; actual fitting is
    // deferred to that consumer, where body or model refusals remain visible for every alternative.
    super::scenario::read_body_request(&meas_val)?;

    let in_dir = Path::new(dir);
    let specs = plan_25_trio_specs();
    let db = catalog()?;
    let mut ingested = Vec::with_capacity(specs.len());
    // Explicit targeting embeds one complete record per piece. Bound the expansion
    // before cloning, independently of the size of the three input files.
    let mut selection_budget = 16 * 1024 * 1024_usize;
    let mut variants = Vec::with_capacity(specs.len() + 1);
    variants.push(Variant {
        key: "baseline".into(),
        changes: Changes {
            schema: "ftx-material-bindings/1".into(),
            ..Changes::default()
        },
    });
    for spec in &specs {
        let obs_path = find_archetype_observations(in_dir, &spec.archetype)?;
        let raw = read_with_budget(&obs_path, &mut remaining)?;
        let obs: BenchObservations = serde_json::from_str(&raw).map_err(invalid)?;
        if obs.form != spec.request.form
            || obs
                .structure
                .get("archetype")
                .is_some_and(|key| key != &spec.archetype)
        {
            return Err(invalid(format!(
                "{obs_path}: observations do not match '{}' (expected {:?} form and matching declared archetype)",
                spec.archetype, spec.request.form
            )));
        }
        let report = ingest_bench_observations(&obs)?;
        let snapshot = db.resolve(&report.selection)?;
        let material_readiness = super::calibration::simulation_readiness(&snapshot);
        let mechanics = report
            .material
            .mechanics(report.selection.allow_estimates)?;
        let copies = if requested.is_some() {
            target_ids.len()
        } else {
            1
        };
        let bytes = serde_json::to_vec(&report.selection)
            .map_err(invalid)?
            .len();
        selection_budget = selection_budget
            .checked_sub(bytes.saturating_mul(copies))
            .ok_or_else(|| {
                Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "expanded bench selections exceed 16 MiB",
                )
            })?;
        let mut changes = Changes {
            schema: "ftx-material-bindings/1".into(),
            ..Changes::default()
        };
        if requested.is_some() {
            changes.pieces = target_ids
                .iter()
                .map(|&id| (id.to_owned(), report.selection.clone()))
                .collect();
        } else {
            changes.default = Some(report.selection.clone());
        }
        // Validate untouched linings and cuffs through the same binding as the final study.
        let binding = match &pool {
            Some(pool) => changes.apply_with_interface_pool(&pattern, pool)?,
            None => changes.apply(&pattern)?,
        };
        if let Some(selected) = &changes.interfaces {
            selection_budget = selection_budget
                .checked_sub(serde_json::to_vec(selected).map_err(invalid)?.len())
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::BudgetExceeded,
                        "expanded bench selections and interfaces exceed 16 MiB",
                    )
                })?;
        }
        let bound = Pattern::new(binding["pattern"].clone());
        let mut opts = ftx_drape::run::DrapeOptions::default();
        let readiness = material_readiness
            .clone()
            .and_then(|()| ftx_drape::material::resolve(&bound, &opts).map(|_| ()));
        opts.self_contact = Some(opts.contact);
        let self_contact = material_readiness
            .and_then(|()| ftx_drape::material::resolve(&bound, &opts).map(|_| ()));
        variants.push(Variant {
            key: spec.archetype.clone(),
            changes,
        });
        let peirce_bending_length_mm =
            det::cbrt(mechanics.bending_nm / (mechanics.areal_kg_m2 * GRAVITY_M_S2)) * 1000.0;
        ingested.push((
            spec.archetype.clone(),
            obs_path,
            raw,
            report,
            readiness,
            self_contact,
            mechanics,
            peirce_bending_length_mm,
            binding,
        ));
    }

    // The caller owns inventory, process conditions, and comparison objectives. Only the
    // frozen bench inputs may choose alternatives, and a trio never alters garment geometry.
    let mut study_input = if let Some(path) = study_options {
        let raw = read_with_budget(path, &mut remaining)?;
        let input: Value = serde_json::from_str(&raw).map_err(invalid)?;
        if input["schema"] != "ftx-material-study/1"
            || [
                "variants",
                "screened",
                "combinations",
                "designs",
                "design_fit",
                "design_grid",
                "design_adaptive",
            ]
            .iter()
            .any(|field| input.get(*field).is_some())
        {
            return Err(invalid(
                "--study-options needs ftx-material-study/1 consumer settings without variants, screening, combinations or designs",
            ));
        }
        input
    } else {
        json!({"schema":"ftx-material-study/1"})
    };
    study_input["variants"] = serde_json::to_value(variants).map_err(invalid)?;
    if serde_json::to_vec(&study_input["variants"])
        .map_err(invalid)?
        .len()
        > 16 * 1024 * 1024
    {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "expanded bench variants exceed 16 MiB",
        ));
    }
    let request: StudyRequest = serde_json::from_value(study_input.clone()).map_err(invalid)?;
    let mut manufacturing = None;
    let mut simulation = json!({"status":"not_requested"});
    let mut scenario_raw_text = None;
    if let (Some(scenario_path), Some(model_path)) = (scenario_path, model_path) {
        let raw = read_with_budget(scenario_path, &mut remaining)?;
        let scenario_input = serde_json::from_str(&raw).map_err(invalid)?;
        let model_bytes = super::calibration::read_bounded_bytes(
            model_path,
            512 * 1024 * 1024,
            "body model",
            RefusalCode::BudgetExceeded,
            "bench body model exceeds 512 MiB",
        )?;
        let model_sha256 = sha256_hex(&model_bytes);
        let result = super::scenario::run_inputs(
            pattern_val,
            request,
            scenario_input,
            meas_val,
            model_bytes,
            nedo_weights_path,
        )?;
        // Available means the study report exists, not that every numerical consumer succeeded.
        // Preserve its per-alternative refusals and its independent fit/physical-claim boundaries.
        simulation = json!({"status":"available", "result":result,
            "scenario_path":scenario_path, "scenario_input_sha256":sha256_hex(raw.as_bytes()),
            "model_path":model_path, "model_sha256":model_sha256});
        scenario_raw_text = Some(raw);
    } else if study_options.is_some() {
        manufacturing = Some(serde_json::to_value(request.evaluate(&pattern)?).map_err(invalid)?);
    }

    // No outputs are published until all observations, bindings and requested study admission pass.
    create_new_dir(out_dir)?;
    let root = Path::new(out_dir);
    write_bytes(
        &root.join("source_pattern.json"),
        pattern_raw_text.as_bytes(),
    )?;
    write_bytes(&root.join("body_input.json"), meas_raw_text.as_bytes())?;
    let study_sha256 = write_pretty_json(&root.join("study_request.json"), &study_input)?;
    if let Some(raw) = scenario_raw_text {
        write_bytes(&root.join("scenario.json"), raw.as_bytes())?;
        let sha256 = write_pretty_json(&root.join("scenario_study.json"), &simulation["result"])?;
        simulation["report_path"] = json!("scenario_study.json");
        simulation["report_sha256"] = json!(sha256);
    }
    let mut rows = Vec::with_capacity(ingested.len());
    let mut all_simulation_ready = true;
    let mut all_self_contact_ready = true;
    let mut all_real_specimen_qualified = true;
    let mut any_synthetic_lab_only = false;

    for (
        archetype,
        obs_path,
        obs_raw,
        report,
        readiness,
        self_contact,
        mechanics,
        peirce_len_mm,
        binding,
    ) in ingested
    {
        let sim_ready = readiness.is_ok();
        all_simulation_ready &= sim_ready;
        all_self_contact_ready &= self_contact.is_ok();
        all_real_specimen_qualified &= report.real_specimen_qualified;
        any_synthetic_lab_only |= report.synthetic_lab_only;

        let sub = root.join(&archetype);
        std::fs::create_dir(&sub)
            .map_err(|e| Refusal::new(RefusalCode::Io, format!("{}: {e}", sub.display())))?;
        let sel_val = serde_json::to_value(&report.selection).map_err(invalid)?;
        let sel_sha = write_pretty_json(&sub.join("selection.json"), &sel_val)?;
        let rep_val = serde_json::to_value(&report).map_err(invalid)?;
        let rep_sha = write_pretty_json(&sub.join("ingest_report.json"), &rep_val)?;
        let obs_sha = write_bytes(&sub.join("observations.json"), obs_raw.as_bytes())?;
        let binding_sha = write_pretty_json(&sub.join("binding_report.json"), &binding)?;
        let bound_pattern_sha =
            write_pretty_json(&sub.join("bound_pattern.json"), &binding["pattern"])?;

        rows.push(json!({
            "archetype": archetype,
            "observations_path": obs_path,
            "material_id": report.material.id,
            "material_sha256": report.material_sha256,
            "input_sha256": report.input_sha256,
            "observations_file_sha256": obs_sha,
            "selection_sha256": sel_sha,
            "ingest_report_sha256": rep_sha,
            "bound_pattern_sha256": bound_pattern_sha,
            "binding_report_sha256": binding_sha,
            "material_assignments": binding["pieces"],
            "geometry_changed": false,
            "simulation_ready": sim_ready,
            "mechanics_refusal": readiness.err(),
            "self_contact_ready": self_contact.is_ok(),
            "self_contact_refusal": self_contact.err(),
            "matched_interface_count": pool.as_ref().map(|_| binding["pattern"]["fabric"]["interfaces"].as_array().map_or(0, Vec::len)),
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
                "observations_json": format!("{archetype}/observations.json"),
                "ingest_report_json": format!("{archetype}/ingest_report.json"),
                "binding_report_json": format!("{archetype}/binding_report.json"),
                "bound_pattern_json": format!("{archetype}/bound_pattern.json")
            }
        }));
    }

    let mut summary = json!({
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
        "simulation": simulation,
        "study_request_sha256": study_sha256,
        "files": {
            "source_pattern_json": "source_pattern.json",
            "body_input_json": "body_input.json",
            "study_request_json": "study_request.json"
        },
        "substitution_scope": if requested.is_some() {
            "named_pieces; the default and other source selections are retained"
        } else {
            "default_material; explicit piece selections are retained"
        },
        "interface_scope": if pool.is_some() { "replace_with_matching_pairs_except_baseline" } else { "preserve_original" },
        "target_piece_ids": target_ids,
        "simulated_target_piece_ids": simulated_ids,
        "simulation_readiness_basis": "Bound-pattern material admission without self-contact. self_contact_ready additionally checks pair coverage with self-contact enabled. Scenario outcomes are separate.",
        "all_simulation_ready": all_simulation_ready,
        "all_self_contact_ready": all_self_contact_ready,
        "all_real_specimen_qualified": all_real_specimen_qualified,
        "any_synthetic_lab_only": any_synthetic_lab_only,
        "fit_claim": false,
        "empirical_validation_claim": false,
        "hardware_execution_authorized": false
    });
    if let Some(raw) = pool_text {
        let digest = write_bytes(&root.join("interface_pool.json"), raw.as_bytes())?;
        summary["files"]["interface_pool_json"] = json!("interface_pool.json");
        summary["interface_pool_sha256"] = json!(digest);
    }
    if let Some(result) = manufacturing {
        let digest = write_pretty_json(&root.join("material_study.json"), &result)?;
        summary["manufacturing"] = json!({
            "status": "available", "report_path": "material_study.json",
            "report_sha256": digest, "result": result,
        });
    }
    write_pretty_json(&root.join("trio_ingest_report.json"), &summary)?;
    Ok(summary)
}
