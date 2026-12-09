//! Bounded file boundary for the self-serve bench characterization kit (`ftx-bench-kit/1`),
//! D-optimal Fisher-information excitation advisor (`--check-design`), and fail-closed
//! observation ingestion (`bench-ingest`).

use ftx_core::{Refusal, RefusalCode};
use ftx_drape::strip::doe;
use ftx_pattern::material_bench_kit::{
    BenchKitRequest, BenchObservations, generate_bench_kit, ingest_bench_observations,
};
use ftx_pattern::textile_import::catalog;
use serde_json::{Value, json};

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
