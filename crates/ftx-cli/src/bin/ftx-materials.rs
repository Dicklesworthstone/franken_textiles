//! Material workbench companion to `ftx`: the same catalog, selection and drape resolution APIs.
//! This executable does no network access and never overwrites a pattern when binding a material.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use ftx_core::{Refusal, RefusalCode};
use ftx_drape::{material, run::DrapeOptions};
use ftx_pattern::Pattern;
use ftx_pattern::material_catalog::Selection;
use ftx_pattern::material_cost::{QuoteBook, Scope};
use ftx_pattern::materials::ThermalStack;
use ftx_pattern::textile_import::{catalog, resolve_fabric};
use serde::Deserialize;
use serde_json::{Value, json};

#[path = "../materials/bench.rs"]
mod bench;
#[path = "../materials/stock.rs"]
mod finite_stock;
#[path = "../materials/nonlinear.rs"]
mod nonlinear_calibration;
#[path = "../say.rs"]
mod say;
#[path = "../materials/scenario.rs"]
mod scenario;
#[path = "../materials/screen.rs"]
mod screening;
#[path = "../materials/sewing_selection.rs"]
mod sewing_selection;
#[path = "../materials/thermal.rs"]
mod steady_workbench;
#[path = "../materials/strip.rs"]
mod strips;
#[path = "material_workbench/coverage.rs"]
mod thermal_coverage;
#[path = "material_workbench/motion.rs"]
mod thermal_motion;
#[path = "material_workbench/projection.rs"]
mod thermal_projection;
#[path = "material_workbench/surface.rs"]
mod thermal_surface;
#[path = "material_workbench/thermal.rs"]
mod thermal_transient;

#[path = "material_workbench/bending.rs"]
mod bending_calibration;
#[path = "material_workbench/calibration.rs"]
mod calibration;
#[path = "material_workbench/cutting.rs"]
mod cutting;
#[path = "material_workbench/friction.rs"]
mod friction_calibration;
#[path = "material_workbench/membrane_plasticity.rs"]
mod membrane_plasticity_calibration;
#[path = "material_workbench/relaxation.rs"]
mod relaxation_calibration;

use calibration::{read, simulation_readiness, write_new_file};

const USAGE: &str = "ftx-materials list
ftx-materials catalog [SEARCH]
ftx-materials freeze ID [--allow-estimates]
ftx-materials compare FIRST_ID SECOND_ID [--allow-estimates]
ftx-materials screen REQUEST.json
ftx-materials study PATTERN.json REQUEST.json [--adopt KEY --out NEW-PATTERN.json]
ftx-materials scenario-study PATTERN.json STUDY.json SCENARIO.json MEASUREMENTS.json MODEL.ftxbody [--adopt KEY --out NEW-PATTERN.json] [--nedo-weights PATH]
ftx-materials study-on-body PATTERN.json STUDY.json BODY.json MODEL.ftxbody [--adopt KEY --out NEW-PATTERN.json]
ftx-materials stock-plan PATTERN.json STOCK.json
ftx-materials stock-identities PATTERN.json STOCK.json
ftx-materials stock-price PATTERN.json STOCK.json PRICING.json
ftx-materials stock-residual PATTERN.json STOCK.json
ftx-materials stock-svg PATTERN.json STOCK.json STOCK-INDEX NEW.svg
ftx-materials show ID [--allow-estimates]
ftx-materials inspect SELECTION.json
ftx-materials resolve PATTERN.json
ftx-materials bind PATTERN.json SELECTION.json NEW-PATTERN.json
ftx-materials bind-changes PATTERN.json CHANGES.json NEW-PATTERN.json
ftx-materials price PATTERN.json QUOTES.json SCOPE.json
ftx-materials thermal STACK.json
ftx-materials thermal-at ID TEMPERATURE-C [--allow-estimates]
ftx-materials thermal-at --selection SELECTION.json TEMPERATURE-C
ftx-materials pressure-condition REQUEST.json
ftx-materials compression-stack REQUEST.json
ftx-materials treatment REQUEST.json
ftx-materials treatment-pattern PATTERN.json REQUEST.json [NEW-PATTERN.json]
ftx-materials calibrate SWATCHES.json [--allow-estimates]
ftx-materials linearize-origin REQUEST.json
ftx-materials calibrate-nonlinear SWATCHES.json [--allow-estimates]
ftx-materials calibrate-relaxation HISTORIES.json [--allow-estimates]
ftx-materials calibrate-membrane-plasticity HISTORIES.json [--allow-estimates]
ftx-materials strip-acquisition ACQUISITION.json
ftx-materials strip-experiment REQUEST.json
ftx-materials strip-history REQUEST.json
ftx-materials cylinder-experiment REQUEST.json
ftx-materials calibrate-strip REQUEST.json [--allow-estimates]
ftx-materials calibrate-cylinder REQUEST.json [--allow-estimates]
ftx-materials calibrate-bending COUPONS.json [--allow-estimates]
ftx-materials calibrate-friction SLIDING.json [--allow-estimates]
ftx-materials bench-kit REQUEST.json [--check-design] [--out NEW.json] [--svg NEW.svg]
ftx-materials bench-kit --preset plan-25-trio --out NEW_DIR
ftx-materials bench-ingest OBSERVATIONS.json [--out NEW.json]
ftx-materials bench-ingest-trio DIR --pattern PATTERN.json --measurements BODY.json --out NEW_DIR [--pieces JSON_ARRAY] [--interface-pool PAIRS.json] [--study-options OPTIONS.json] [--scenario SCENARIO.json --model MODEL.ftxbody] [--nedo-weights PATH]
ftx-materials thermal-transient STACK.json
ftx-materials thermal-compression HISTORY.json
ftx-materials thermal-vapor STACK.json
ftx-materials thermal-vapor-coverage REQUEST.json
ftx-materials thermal-vapor-coverage-history HISTORY.json
ftx-materials thermal-vapor-surface SIM_REPORT.json CONDITIONS.json
ftx-materials thermal-steady STACK.json
ftx-materials thermal-steady-surface SIM_REPORT.json CONDITIONS.json
ftx-materials thermal-steady-coverage REQUEST.json
ftx-materials thermal-steady-coverage SIM_REPORT.json MAP.json CONDITIONS.json
ftx-materials thermal-surface SIM_REPORT.json CONDITIONS.json
ftx-materials thermal-coverage SIM_REPORT.json COVERAGE.json CONDITIONS.json
ftx-materials thermal-map SIM_REPORT.json BODY.obj PROJECTION.json
ftx-materials thermal-motion MOTION.json
ftx-materials microclimate REQUEST.json
ftx-materials lower-visco REQUEST.json
ftx-materials cut-plan PATTERN.json OPTIONS.json
ftx-materials cut-job PATTERN.json REQUEST.json
ftx-materials cut-price PATTERN.json OPTIONS.json QUOTES.json MARKET.json
ftx-materials cut-svg PATTERN.json OPTIONS.json ROLL-INDEX NEW.svg
ftx-materials sew-plan PATTERN.json OPTIONS.json
ftx-materials sew-select PATTERN.json REQUEST.json
ftx-materials sew-stitches PATTERN.json OPTIONS.json
ftx-materials sew-svg PATTERN.json OPTIONS.json OPERATION-ID NEW.svg
ftx-materials sew-cell-svg PATTERN.json OPTIONS.json CELL-ID OPERATION-ID NEW.svg

`--adopt` saves the named evaluated alternative's exact bound pattern to a new file. Requested comparison policies must admit the alternative.

JSON output. `show` includes a portable selection, missing-property coverage and separate steady/transient readiness.
`inspect` reads a selection file and shares the browser's source/capability report; consent comes from the file.
`resolve` invokes the actual drape resolver without meshing; missing mechanics refuse.
`bind` preserves geometry and embeds a locked selection; its output path must not exist.
`bind-changes` atomically replaces named/default selections and optional exact pair-friction evidence, with separate mechanical readiness; its output path must not exist.
`price` is a dated offer sample, not a checkout or a worldwide market price.
`thermal` is a dry 1D layer calculation, not a human comfort or survival rating.
`thermal-compression` retains material heat state across qualified gap changes and thermal holds; mechanical work is not converted to heat.
`thermal-vapor` computes potential evaporative exchange from source-qualified vapor resistances and explicit boundary pressures; it does not infer sweat availability, condensation or wearer comfort.
`thermal-vapor-coverage` recomputes layered vapor paths from declared body/cloth geometry and source-locked materials; uncovered body fractions remain unknown.
`thermal-vapor-coverage-history` replays bounded moving layered vapor potentials with an explicit integration rule; no moisture supply or latent cooling is inferred.
`thermal-vapor-surface` evaluates independent sheet potentials on retained current drape geometry, without requiring dry heat or storage data; it does not establish actual wearer evaporation.
`thermal-at` evaluates a complete source-qualified effective sheet at one temperature, never extrapolating.
`pressure-condition` prepares a frozen material at a declared normal pressure from qualified observations; it does not infer contact pressure.
`compression-stack` infers common pressure from a rigid-face stack clearance and qualified branches, returning one frozen selection per layer; it is not a garment-contact or recovery simulation.
`treatment` resolves exact source-qualified before/after material states and directional shrinkage.
`treatment-pattern` applies treatment or cutting compensation in declared material axes, with ordinary frozen pattern output and fresh seam checks.
`thermal-steady` solves source-qualified conduction without requiring mass or heat capacity; its frozen request replays offline.
`thermal-steady-surface` evaluates source-locked drape triangles without requiring heat storage; no inferred body coverage.
`thermal-steady-coverage` recomputes layered body coverage and heat directly from retained drape materials, without invented storage.
`calibrate` fits observed swatches, retaining the receipt and a portable locked selection.
`linearize-origin` creates an explicitly estimated, bounded membrane approximation from published Wang2011 origin coefficients; its request owns the domain, estimate consent and operator rationale.
`calibrate-nonlinear` identifies signed nonlinear membrane curves from nominal forces without extrapolating.
`calibrate-membrane-plasticity` identifies permanent stretch and hardening from source-qualified loading cycles; unresolved fits retain their report without publishing a selection.
`strip-acquisition` preserves the complete retained source curves, protocol, metadata and hashes without inferring local strain or transverse width.
`strip-experiment` runs the production planar membrane with declared ideal grips and reports total reactions and equilibrium residuals.
`strip-history` retains production membrane history and inertia through prescribed grip loading, holds and unloading, with separate stored energy and physical dissipation.
`cylinder-experiment` runs the production 3D shell on coaxial cylindrical holders with explicit pretension, tare, twist, compression and clamp-slip offset/limit auditing, without promoting garment readiness.
`calibrate-strip` identifies bounded coefficients from grip forces and optional measured widths; rejected candidates retain their diagnostics without a selection. --allow-estimates controls admission of fitted coefficients; the request separately owns allow_estimated_observations.
`calibrate-cylinder` identifies bounded canonical membrane/bending coefficients from 3D cylindrical-holder force, torque and optional mid-radius observations with independent CHECK replay; rejected candidates retain their diagnostics without a selection, and reported_thickness is never promoted to unloaded contact thickness. --allow-estimates controls admission of fitted coefficients.
`calibrate-bending` fits source-bearing moment/curvature coupons into the panel-bending tensor.
`calibrate-friction` identifies explicit pair/self/body kinetic coefficients from corrected steady sliding forces.
`bench-kit` generates a deterministic `ftx-bench-kit/1` acquisition worksheet + printable SVG ruler/Peirce checklist, or with `--check-design` computes the exact gripped-strip FE Fisher information matrix, Cramér–Rao bounds, and D-optimal next-cut recommendations before cutting swatches.
`bench-ingest` validates repeats, conditioning metadata, unit boundaries (`g/m2` vs `mg/cm2`, `deg` vs `rad`, unloaded caliper vs presser-foot), held-out CHECK residuals, and zero-PII rules, publishing a source-bearing frozen selection without promoting `Evidence::Estimate` to `Measured`.
`bench-ingest-trio` prepares frozen alternatives and replay inputs for all three bench materials. Add both --scenario and --model to evaluate the original material and all three substitutions on one fixed body, retaining every solver refusal. Explicit piece selections and pair-friction evidence stay in place; preparation alone reports simulation as not_requested.
`thermal-surface` calculates dry heat maps on frozen drape geometry, not whole-wearer comfort.
`thermal-coverage` couples mapped layers and bare body areas; generated geometry receipts are replayed.
`thermal-map` derives coverage polygons from actual cloth and body geometry under a local-normal closure.
`thermal-motion` evolves a timed sequence of verified maps, conservatively remaps heat, and can resume saved states.
`microclimate` evaluates validity-gated moist-air Nusselt convection correlations (`Evidence::Estimate`) with explicit discrepancy bounds; not a measured garment film.
`lower-visco` lowers a source-qualified Prony/exact-exponential relaxation model to discrete branch weights without extrapolating beyond its characterized range.
`cut-plan` derives material-specific roll requirements from real cut instances and sourced width.
`cut-job` routes every source piece to roll or finite inventory and produces one complete allocation with independent purchasing outcomes.
`stock-plan` allocates every cutter to finite hide/remnant polygons, with defect exclusions and exact material matching.
`stock-residual` emits the next frozen request with accepted cuts retained as occupied physical stock.
`stock-svg` writes a new finite-stock review; stock boundaries/defects are not machine cut paths.
`cut-price` prices gross marker stock, including layout waste; missing offers remain unknown.
`cut-svg` writes a new source-locked planning preview, not device execution code.
`sew-plan` checks material thickness, allowances, local feed and multi-pass/reverse/backtack order.
`sew-select` searches explicit qualified recipes by feed time, feed plus setup time or complete thread order cost; its exact selected options replay through `sew-plan`.
`sew-stitches` expands all directed stitch travel in paired pattern frames; neither command authorizes hardware.
`sew-svg` writes a new operation preview with source/offset paths and needle stations; never a machine file.
`sew-cell-svg` selects an explicit parallel cell's actual admitted machine/recipe geometry and source locks.
Fitted coefficients are estimates: --allow-estimates explicitly admits them for commands listing that flag; forward strip requests retain their frozen selection's policy.";

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn selected(raw: &Value) -> Result<ftx_pattern::material_catalog::ResolvedMaterial, Refusal> {
    if !raw.is_object() || !raw["fabric"].is_object() {
        return Err(invalid(
            "pattern needs an object-valued fabric with a material selection",
        ));
    }
    if let Some(pieces) = raw["pieces"].as_array() {
        for p in pieces {
            // Match the drape resolver: a string is a cutting label, not a physical selection.
            if p.get("material").is_some_and(|m| !m.is_string())
                || p.get("material_id").is_some()
                || p["fabric"].get("material").is_some()
                || p["fabric"].get("material_id").is_some()
            {
                return Err(invalid(
                    "heterogeneous piece assignments need separate material requirements",
                ));
            }
        }
    }
    resolve_fabric(&raw["fabric"])?
        .ok_or_else(|| invalid("pattern has no explicit material selection"))
}

fn bind(raw: Value, selection: &Selection, out: &str) -> Result<Value, Refusal> {
    let pattern = Pattern::new(raw);
    let errors = pattern.structure_errors();
    if !errors.is_empty() {
        return Err(invalid(errors.join("; ")));
    }
    let snapshot = catalog()?.resolve(selection)?;
    let mut raw = pattern.raw().clone();
    let root = raw
        .as_object_mut()
        .ok_or_else(|| invalid("pattern must be an object"))?;
    let fabric = root.entry("fabric").or_insert_with(|| json!({}));
    let fabric = fabric
        .as_object_mut()
        .ok_or_else(|| invalid("fabric must be an object"))?;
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
        serde_json::to_value(snapshot.frozen_selection()).map_err(|e| invalid(e.to_string()))?,
    );
    // The same selection policy used by purchasing; don't bind a global material over heterogeneous pieces.
    selected(&raw)?;
    let mut bytes = serde_json::to_vec_pretty(&raw).map_err(|e| invalid(e.to_string()))?;
    bytes.push(b'\n');
    write_new_file(out, &bytes)?;
    Ok(json!({"out":out,"material_sha256":snapshot.sha256(),
        "missing_mechanics":snapshot.material().missing_mechanics(),
        "simulation_ready":simulation_readiness(&snapshot).is_ok(),"geometry_changed":false}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StackInput {
    layers: Vec<Selection>,
    area_m2: f64,
    inside_c: f64,
    outside_c: f64,
    boundary_resistance_m2_k_w: f64,
}

type StudyArgs<'a> = (
    Vec<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
);

fn parse_study_args<'a>(words: &[&'a str]) -> Result<StudyArgs<'a>, Refusal> {
    let mut inputs = Vec::with_capacity(words.len());
    let mut adopt: Option<&'a str> = None;
    let mut out: Option<&'a str> = None;
    let mut nedo_weights: Option<&'a str> = None;
    let mut i = 0;
    while i < words.len() {
        match words[i] {
            "--adopt" => {
                if adopt.is_some() {
                    return Err(invalid("duplicate --adopt option"));
                }
                let Some(&val) = words.get(i + 1) else {
                    return Err(invalid("--adopt requires an alternative key"));
                };
                adopt = Some(val);
                i += 2;
            }
            "--out" => {
                if out.is_some() {
                    return Err(invalid("duplicate --out option"));
                }
                let Some(&val) = words.get(i + 1) else {
                    return Err(invalid("--out requires a new pattern file path"));
                };
                out = Some(val);
                i += 2;
            }
            "--nedo-weights" => {
                if nedo_weights.is_some() {
                    return Err(invalid("duplicate --nedo-weights option"));
                }
                let Some(&val) = words.get(i + 1) else {
                    return Err(invalid(
                        "--nedo-weights requires a .ftxnedo or NEDW file path",
                    ));
                };
                nedo_weights = Some(val);
                i += 2;
            }
            "--" => {
                inputs.extend_from_slice(&words[i + 1..]);
                break;
            }
            flag if flag.starts_with("--") => {
                return Err(invalid(format!("unknown option {flag}")));
            }
            other => {
                inputs.push(other);
                i += 1;
            }
        }
    }
    Ok((inputs, adopt, out, nedo_weights))
}

fn run(args: &[String]) -> Result<Value, Refusal> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["linearize-origin", path] => calibration::linearize_origin(path),
        ["microclimate", path] => steady_workbench::microclimate(path),
        ["lower-visco", path] => steady_workbench::lower_visco(path),
        ["calibrate-nonlinear", path] => nonlinear_calibration::run(path, false),
        ["calibrate-nonlinear", path, "--allow-estimates"] => {
            nonlinear_calibration::run(path, true)
        }
        ["calibrate-friction", path] => friction_calibration::run(path, false),
        ["calibrate-friction", path, "--allow-estimates"] => friction_calibration::run(path, true),
        ["screen", path] => screening::run(path),
        ["strip-acquisition", path] => strips::acquisition(path),
        ["strip-experiment", path] => strips::experiment(path),
        ["strip-history", path] => strips::history(path),
        ["cylinder-experiment", path] => strips::cylinder(path),
        ["calibrate-strip", path] => strips::run(path, false),
        ["calibrate-strip", path, "--allow-estimates"] => strips::run(path, true),
        ["calibrate-cylinder", path] => strips::calibrate_cylinder(path, false),
        ["calibrate-cylinder", path, "--allow-estimates"] => strips::calibrate_cylinder(path, true),
        ["pressure-condition", path] => screening::pressure_condition(path),
        ["compression-stack", path] => screening::compression_stack(path),
        ["treatment", path] => screening::treatment(path),
        ["treatment-pattern", pattern, request] => {
            screening::treatment_pattern(pattern, request, None)
        }
        ["treatment-pattern", pattern, request, out] => {
            screening::treatment_pattern(pattern, request, Some(out))
        }
        ["study" | "study-on-body" | "scenario-study", ..] => {
            let (inputs, key, out, nedo_weights) = parse_study_args(&words)?;
            screening::study_command(&inputs, key, out, nedo_weights)
        }
        ["stock-plan", pattern, request] => finite_stock::plan(pattern, request),
        ["stock-identities", pattern, request] => finite_stock::identities(pattern, request),
        ["stock-price", pattern, request, pricing] => {
            finite_stock::price(pattern, request, pricing)
        }
        ["stock-residual", pattern, request] => finite_stock::residual(pattern, request),
        ["stock-svg", pattern, request, index, out] => {
            finite_stock::preview(pattern, request, index, out)
        }
        ["thermal-at", "--selection", path, t] => thermal_transient::selection_point(path, t),
        ["thermal-at", "--selection", ..] => Err(invalid(
            "thermal-at --selection SELECTION.json TEMPERATURE-C uses estimate consent from the file",
        )),
        ["thermal-at", id, t] => thermal_transient::point(id, t, false),
        ["thermal-at", id, t, "--allow-estimates"] => thermal_transient::point(id, t, true),
        ["calibrate-bending", path] => bending_calibration::run(path, false),
        ["calibrate-bending", path, "--allow-estimates"] => bending_calibration::run(path, true),
        ["calibrate-membrane-plasticity", path] => {
            membrane_plasticity_calibration::run(path, false)
        }
        ["calibrate-membrane-plasticity", path, "--allow-estimates"] => {
            membrane_plasticity_calibration::run(path, true)
        }
        ["calibrate-relaxation", path] => relaxation_calibration::run(path, false),
        ["calibrate-relaxation", path, "--allow-estimates"] => {
            relaxation_calibration::run(path, true)
        }
        ["cut-plan", pattern, options] => cutting::plan(pattern, options),
        ["cut-job", pattern, request] => cutting::job(pattern, request),
        ["sew-select", pattern, request] => {
            sewing_selection::run(pattern, request).map(|(report, _, _)| report)
        }
        ["sew-plan", pattern, options] => sewing_selection::plan(pattern, options, false),
        ["sew-stitches", pattern, options] => sewing_selection::plan(pattern, options, true),
        ["sew-svg", pattern, options, operation, out] => {
            let pattern = Pattern::new(read::<Value>(pattern)?);
            let options = read::<ftx_export::sewing::SewOptions>(options)?;
            let svg = ftx_export::sewing::preview::svg(&pattern, &options, operation)?;
            write_new_file(out, svg.as_bytes())?;
            Ok(json!({"out":out,"operation":operation,
                "svg_sha256":ftx_core::receipt::sha256_hex(svg.as_bytes()),
                "hardware_execution_authorized":false}))
        }
        ["sew-cell-svg", pattern, options, cell, operation, out] => {
            let pattern = Pattern::new(read::<Value>(pattern)?);
            let options = read::<ftx_export::sewing::SewOptions>(options)?;
            let svg = ftx_export::sewing::preview::svg_cell(&pattern, &options, cell, operation)?;
            write_new_file(out, svg.as_bytes())?;
            Ok(json!({"out":out,"cell":cell,"operation":operation,
                "svg_sha256":ftx_core::receipt::sha256_hex(svg.as_bytes()),
                "hardware_execution_authorized":false}))
        }
        ["cut-price", pattern, options, quotes, market] => {
            cutting::price(pattern, options, quotes, market)
        }
        ["cut-svg", pattern, options, index, out] => cutting::preview(pattern, options, index, out),
        ["thermal-surface", report, conditions] => thermal_surface::run(report, conditions),
        ["thermal-coverage", report, mapping, conditions] => {
            thermal_coverage::run(report, mapping, conditions)
        }
        ["thermal-map", report, body, settings] => thermal_projection::run(report, body, settings),
        ["thermal-motion", schedule] => thermal_motion::run(schedule),
        ["thermal-transient", path] => thermal_transient::run(path),
        ["thermal-compression", path] => steady_workbench::compression_history(path),
        ["thermal-vapor", path] => steady_workbench::vapor(path),
        ["thermal-vapor-coverage", path] => steady_workbench::vapor_coverage(path),
        ["thermal-vapor-coverage-history", path] => steady_workbench::vapor_coverage_history(path),
        ["thermal-vapor-surface", report, conditions] => {
            steady_workbench::vapor_surface(report, conditions)
        }
        ["thermal-steady", path] => steady_workbench::stack(path),
        ["thermal-steady-surface", report, conditions] => {
            steady_workbench::surface(report, conditions)
        }
        ["thermal-steady-coverage", path] => steady_workbench::coverage_request(path),
        ["thermal-steady-coverage", report, map, conditions] => {
            steady_workbench::coverage(report, map, conditions)
        }
        ["calibrate", path] => calibration::run(path, false),
        ["calibrate", path, "--allow-estimates"] => calibration::run(path, true),
        ["list"] => {
            let db = catalog()?;
            let mut entries: Vec<Value> = db
                .materials
                .iter()
                .map(|m| {
                    json!({"id":m.id, "name":m.name, "form":m.form,
                        "mechanics_missing":m.missing_mechanics(), "properties":m.properties.len()})
                })
                .collect();
            entries.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
            Ok(json!({"schema":"ftx-material-list/1","count":entries.len(),"materials":entries}))
        }
        ["bench-kit", rest @ ..] => {
            let mut path: Option<&str> = None;
            let mut preset: Option<&str> = None;
            let mut check_design = false;
            let mut out: Option<&str> = None;
            let mut svg: Option<&str> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i] {
                    "--check-design" => {
                        check_design = true;
                        i += 1;
                    }
                    "--preset" => {
                        let Some(v) = rest.get(i + 1) else {
                            return Err(invalid("bench-kit --preset requires a preset name"));
                        };
                        preset = Some(v);
                        i += 2;
                    }
                    "--out" => {
                        let Some(v) = rest.get(i + 1) else {
                            return Err(invalid(
                                "bench-kit --out requires a file or directory path",
                            ));
                        };
                        out = Some(v);
                        i += 2;
                    }
                    "--svg" => {
                        let Some(v) = rest.get(i + 1) else {
                            return Err(invalid("bench-kit --svg requires a file path"));
                        };
                        svg = Some(v);
                        i += 2;
                    }
                    flag if flag.starts_with("--") => {
                        return Err(invalid(format!("unknown bench-kit option {flag}")));
                    }
                    p if path.is_none() => {
                        path = Some(p);
                        i += 1;
                    }
                    extra => {
                        return Err(invalid(format!("unexpected bench-kit argument {extra}")));
                    }
                }
            }
            if let Some(preset_name) = preset {
                if path.is_some() || check_design || svg.is_some() {
                    return Err(invalid(
                        "usage: ftx-materials bench-kit --preset plan-25-trio --out NEW_DIR",
                    ));
                }
                let Some(out_dir) = out else {
                    return Err(invalid(
                        "usage: ftx-materials bench-kit --preset plan-25-trio --out NEW_DIR",
                    ));
                };
                return bench::bench_kit_preset(preset_name, out_dir);
            }
            let Some(path) = path else {
                return Err(invalid(
                    "usage: ftx-materials bench-kit REQUEST.json [--check-design] [--out NEW.json] [--svg NEW.svg] | bench-kit --preset plan-25-trio --out NEW_DIR",
                ));
            };
            bench::bench_kit(path, check_design, out, svg)
        }
        ["bench-ingest", path] => bench::bench_ingest(path, None),
        ["bench-ingest", path, "--out", out] => bench::bench_ingest(path, Some(out)),
        ["bench-ingest-trio", rest @ ..] => {
            let mut dir: Option<&str> = None;
            let mut pattern: Option<&str> = None;
            let mut measurements: Option<&str> = None;
            let mut out: Option<&str> = None;
            let mut options = bench::TrioOptions::default();
            let mut i = 0;
            while i < rest.len() {
                match rest[i] {
                    "--pattern" => {
                        let Some(v) = rest.get(i + 1) else {
                            return Err(invalid("bench-ingest-trio --pattern requires a path"));
                        };
                        pattern = Some(v);
                        i += 2;
                    }
                    "--measurements" => {
                        let Some(v) = rest.get(i + 1) else {
                            return Err(invalid(
                                "bench-ingest-trio --measurements requires a path",
                            ));
                        };
                        measurements = Some(v);
                        i += 2;
                    }
                    "--out" => {
                        let Some(v) = rest.get(i + 1) else {
                            return Err(invalid(
                                "bench-ingest-trio --out requires a new directory",
                            ));
                        };
                        out = Some(v);
                        i += 2;
                    }
                    "--pieces" | "--interface-pool" | "--study-options" | "--scenario"
                    | "--model" | "--nedo-weights" => {
                        let Some(v) = rest.get(i + 1).filter(|v| !v.starts_with("--")) else {
                            return Err(invalid(format!(
                                "bench-ingest-trio {} requires a value",
                                rest[i]
                            )));
                        };
                        let slot = match rest[i] {
                            "--pieces" => &mut options.pieces,
                            "--interface-pool" => &mut options.interface_pool,
                            "--study-options" => &mut options.study_options,
                            "--scenario" => &mut options.scenario,
                            "--model" => &mut options.model,
                            _ => &mut options.nedo_weights,
                        };
                        if slot.replace(*v).is_some() {
                            return Err(invalid(format!("duplicate option {}", rest[i])));
                        }
                        i += 2;
                    }
                    flag if flag.starts_with("--") => {
                        return Err(invalid(format!("unknown bench-ingest-trio option {flag}")));
                    }
                    d if dir.is_none() => {
                        dir = Some(d);
                        i += 1;
                    }
                    extra => {
                        return Err(invalid(format!(
                            "unexpected bench-ingest-trio argument {extra}"
                        )));
                    }
                }
            }
            let (Some(dir), Some(pattern), Some(measurements), Some(out)) =
                (dir, pattern, measurements, out)
            else {
                return Err(invalid(
                    "usage: ftx-materials bench-ingest-trio DIR --pattern PATTERN.json --measurements BODY.json --out NEW_DIR [--pieces JSON_ARRAY] [--interface-pool PAIRS.json] [--study-options OPTIONS.json] [--scenario SCENARIO.json --model MODEL.ftxbody] [--nedo-weights PATH]",
                ));
            };
            bench::bench_ingest_trio(dir, pattern, measurements, out, options)
        }
        ["freeze", id] | ["freeze", id, "--allow-estimates"] => {
            let snapshot = catalog()?.resolve(&Selection {
                id: (*id).into(),
                allow_estimates: words.len() == 3,
                ..Selection::default()
            })?;
            Ok(json!({
                "schema": "ftx-material-selection/1",
                "selection": snapshot.frozen_selection(),
                "mechanics_missing": snapshot.material().missing_mechanics(),
                "sha256": snapshot.sha256()
            }))
        }
        ["compare", first_id, second_id]
        | ["compare", first_id, second_id, "--allow-estimates"] => {
            let db = catalog()?;
            let permit = words.len() == 4;
            let select = |id: &str| {
                db.resolve(&Selection {
                    id: id.into(),
                    allow_estimates: permit,
                    ..Selection::default()
                })
            };
            let first = select(first_id)?;
            let second = select(second_id)?;
            let a = first.material();
            let b = second.material();
            let mut properties = serde_json::Map::new();
            for (key, x) in &a.properties {
                if let Some(y) = b.properties.get(key)
                    && x.unit == y.unit
                    && (permit
                        || (x.evidence != ftx_pattern::materials::Evidence::Estimate
                            && y.evidence != ftx_pattern::materials::Evidence::Estimate))
                {
                    properties.insert(
                        key.clone(),
                        json!({
                            "unit": x.unit,
                            "first": x.value,
                            "second": y.value,
                            "ratio_second_to_first": if x.value != 0.0 { Some(y.value / x.value) } else { None },
                            "first_evidence": x.evidence,
                            "second_evidence": y.evidence,
                            "first_source": a.sources[&x.source],
                            "second_source": b.sources[&y.source]
                        }),
                    );
                }
            }
            Ok(json!({
                "schema": "ftx-material-comparison/1",
                "first": {
                    "id": a.id,
                    "sha256": first.sha256(),
                    "mechanics_ready": first.mechanics().is_ok(),
                    "missing_mechanics": a.missing_mechanics()
                },
                "second": {
                    "id": b.id,
                    "sha256": second.sha256(),
                    "mechanics_ready": second.mechanics().is_ok(),
                    "missing_mechanics": b.missing_mechanics()
                },
                "comparable_properties": properties,
                "note": "Observed properties; not an inferred fit, safety or thermal-comfort rating."
            }))
        }
        ["catalog"] | ["catalog", _] => {
            let needle = words.get(1).copied().unwrap_or("").to_lowercase();
            let mut db = catalog()?;
            db.materials.retain(|m| {
                m.id.to_lowercase().contains(&needle)
                    || m.name.to_lowercase().contains(&needle)
                    || m.composition
                        .iter()
                        .any(|c| c.fiber.to_lowercase().contains(&needle))
            });
            serde_json::to_value(db).map_err(|e| invalid(e.to_string()))
        }
        ["inspect", path] => catalog()?.resolve(&read::<Selection>(path)?)?.inspection(),
        ["show", id] | ["show", id, "--allow-estimates"] => {
            let snapshot = catalog()?.resolve(&Selection {
                id: (*id).into(),
                allow_estimates: words.len() == 3,
                ..Selection::default()
            })?;
            let steady = ftx_pattern::material_thermal::ConductionLaw::from_material(
                snapshot.material(),
                snapshot.allows_estimates(),
            )
            .map(|law| law.domain());
            let transient = ftx_pattern::material_thermal::ThermalLaw::from_material(
                snapshot.material(),
                snapshot.allows_estimates(),
            )
            .map(|law| law.domain());
            let readiness = |result: Result<Option<[f64; 2]>, Refusal>| match result {
                Ok(domain) => json!({"ready":true,"temperature_domain_c":domain}),
                Err(refusal) => json!({"ready":false,"refusal":refusal}),
            };
            let sewing = match snapshot.unloaded_thickness() {
                Ok(quantity) => json!({"ready":true,"value":quantity.value}),
                Err(refusal) => json!({"ready":false,"refusal":refusal}),
            };
            Ok(
                json!({"snapshot":snapshot,"selection":snapshot.frozen_selection(),
                "missing_mechanics":snapshot.material().missing_mechanics(),
                "sewing_thickness_m":sewing,
                "steady_conduction":readiness(steady),"transient_thermal":readiness(transient),
                "simulation_ready":simulation_readiness(&snapshot).is_ok()}),
            )
        }
        ["resolve", path] => {
            let pattern = Pattern::new(read(path)?);
            Ok(material::resolve(&pattern, &DrapeOptions::default())?.report)
        }
        ["bind", pattern, selection, out] => bind(read(pattern)?, &read(selection)?, out),
        ["bind-changes", pattern, changes, out] => screening::bind_changes(pattern, changes, out),
        ["price", pattern, quotes, scope] => {
            let m = selected(&read(pattern)?)?;
            let result = read::<QuoteBook>(quotes)?.evaluate(&m, &read::<Scope>(scope)?)?;
            serde_json::to_value(result).map_err(|e| invalid(e.to_string()))
        }
        ["thermal", path] => {
            let input: StackInput = read(path)?;
            let db = catalog()?;
            let layers = input
                .layers
                .iter()
                .map(|s| db.resolve(s))
                .collect::<Result<Vec<_>, _>>()?;
            // Enforce EACH layer's evidence policy before evaluation, rather than weakening all of
            // them when just one layer grants consent. The validated snapshots are immutable.
            for layer in &layers {
                layer.thermal_resistance()?;
            }
            let refs: Vec<_> = layers.iter().map(|l| l.material()).collect();
            let result = ThermalStack::evaluate(
                &refs,
                input.area_m2,
                input.inside_c,
                input.outside_c,
                input.boundary_resistance_m2_k_w,
                true,
            )?;
            Ok(
                json!({"dry_1d_stack":result,"layers":layers,"comfort_claim":false,
                "area_m2":input.area_m2,"inside_c":input.inside_c,"outside_c":input.outside_c,
                "boundary_resistance_m2_k_w":input.boundary_resistance_m2_k_w,
                "not_simulated":["wind","air gaps","moisture","compression","human thermoregulation"]}),
            )
        }
        _ => Err(invalid(USAGE)),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] || args == ["help"] {
        say::say(USAGE);
        return ExitCode::SUCCESS;
    }
    if args == ["--version"] {
        // The same form as `ftx --version`: a published build also names itself.
        match option_env!("FTX_BUILD_INFO") {
            Some(build) if !build.is_empty() => {
                println!("ftx-materials {} ({build})", env!("CARGO_PKG_VERSION"));
            }
            _ => println!("ftx-materials {}", env!("CARGO_PKG_VERSION")),
        }
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(value) => match serde_json::to_string_pretty(&value) {
            Ok(text) => {
                say::say(&text);
                if args.first().is_some_and(|arg| arg == "sew-select")
                    && !value["selected_options_json"].is_string()
                {
                    ExitCode::from(2)
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(2)
            }
        },
        Err(error) => {
            eprintln!("{}", json!({"refusal":error}));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swatches_produce_a_locked_selection_for_the_actual_drape_resolver() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/materials/synthetic-swatch.json"
        );
        let denied = run(&["calibrate".into(), path.into()]).unwrap();
        assert_eq!(denied["simulation_ready"], false);
        assert_eq!(denied["selection"]["allow_estimates"], false);
        let out = run(&["calibrate".into(), path.into(), "--allow-estimates".into()]).unwrap();
        assert_eq!(out["simulation_ready"], true);
        assert_eq!(out["fit_claim"], false);
        let selection: Selection = serde_json::from_value(out["selection"].clone()).unwrap();
        let frozen = catalog().unwrap().resolve(&selection).unwrap();
        assert_eq!(Some(frozen.sha256()), selection.expected_sha256.as_deref());
        let p = Pattern::new(json!({"fabric":{"material":selection}}));
        let physical = material::resolve(&p, &DrapeOptions::default()).unwrap();
        let q = physical.fabric.membrane(1.0).q;
        assert!((q[0][0] - 9000.0).abs() < 1e-8);
        assert!((q[1][1] - 4000.0).abs() < 1e-8);
        assert!((q[2][2] - 700.0).abs() < 1e-8);
        assert_eq!(physical.options.contact.thickness, 0.00035);
        assert_eq!(out["calibration"]["check"]["components"], 4);
    }

    #[test]
    fn calibration_does_not_accept_an_unrecognized_permission_flag() {
        assert!(
            run(&[
                "calibrate".into(),
                "unused.json".into(),
                "--allow-anything".into()
            ])
            .is_err()
        );
    }

    #[test]
    fn discovery_and_real_drape_refusals_are_exposed() {
        let rows = run(&["catalog".into(), "bamboo".into()]).unwrap();
        let ids: Vec<_> = rows["materials"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        for id in [
            "fiber/bamboo-viscose",
            "nf_bamboo_viscose_jersey_240",
            "blackbird/FT4148999",
        ] {
            assert!(ids.contains(&id), "missing bamboo search result: {id}");
        }
        assert!(!ids.contains(&"fs_il019_natural"));
        assert_eq!(run(&["catalog".into(), "BAMBOO".into()]).unwrap(), rows);
        let shown = run(&["show".into(), "fs_il019_natural".into()]).unwrap();
        assert_eq!(shown["simulation_ready"], false);
        assert!(
            !shown["selection"]["expected_sha256"]
                .as_str()
                .unwrap()
                .is_empty()
        );
        assert!(run(&["show".into(), "misspelled".into()]).is_err());
    }

    #[test]
    fn binding_preserves_geometry_and_never_overwrites() {
        let path = std::env::temp_dir().join(format!(
            "ftx-material-bind-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let out = path.to_str().unwrap();
        let raw = json!({"schema":"fabric-pattern/1","units":"mm","style":"test", "seams":[],
            "fabric":{"areal_g_m2":200,"user_note":"preserve me"},
            "pieces":[{"id":"test","material":"shell","vertices":{"a":[0,0],"b":[10,0],"c":[0,10]},
                "edges":[{"id":"ab","from":"a","to":"b"},{"id":"bc","from":"b","to":"c"},
                    {"id":"ca","from":"c","to":"a"}],"cut":{"qty":1},"grain":[[0,0],[0,10]]}]});
        let selection = Selection {
            id: "fs_il019_natural".into(),
            ..Selection::default()
        };
        bind(raw.clone(), &selection, out).unwrap();
        let saved: Value = read(out).unwrap();
        assert_eq!(raw["pieces"], saved["pieces"]);
        assert_eq!(saved["fabric"]["user_note"], "preserve me");
        assert!(saved["fabric"].get("areal_g_m2").is_none());
        assert!(selected(&saved).is_ok());
        let before = std::fs::read(&path).unwrap();
        assert!(bind(raw, &selection, out).is_err());
        assert_eq!(before, std::fs::read(&path).unwrap());
        // Keep the test output: this repository forbids deleting files without explicit permission.
    }

    #[test]
    fn bind_creates_missing_parent_directories_only_after_validation_succeeds() {
        let root = std::env::temp_dir().join(format!(
            "ftx-materials-nested-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let raw = json!({"schema":"fabric-pattern/1","units":"mm","style":"test","seams":[],
            "pieces":[{"id":"test","material":"shell","vertices":{"a":[0,0],"b":[10,0],"c":[0,10]},
                "edges":[{"id":"ab","from":"a","to":"b"},{"id":"bc","from":"b","to":"c"},
                    {"id":"ca","from":"c","to":"a"}],"cut":{"qty":1},"grain":[[0,0],[0,10]]}]});
        let bad_dir = root.join("refused/nested");
        let bad_out = bad_dir.join("bound.json");
        assert!(
            bind(
                raw.clone(),
                &Selection {
                    id: "absent-material".into(),
                    ..Selection::default()
                },
                bad_out.to_str().unwrap(),
            )
            .is_err()
        );
        assert!(!bad_dir.exists());

        let nested = root.join("ok/nested/bound.json");
        let selection = Selection {
            id: "fs_il019_natural".into(),
            ..Selection::default()
        };
        bind(raw, &selection, nested.to_str().unwrap()).unwrap();
        assert!(nested.is_file());
        // Keep the test output: this repository forbids deleting files without explicit permission.
    }

    #[test]
    fn study_adopt_option_parsing_matches_main_cli_rules() {
        let missing_out = run(&[
            "study".into(),
            "pattern.json".into(),
            "study.json".into(),
            "--adopt".into(),
            "cotton".into(),
        ])
        .unwrap_err();
        assert!(
            missing_out
                .message
                .contains("use --adopt KEY together with --out"),
            "{missing_out}"
        );

        let missing_adopt = run(&[
            "study".into(),
            "pattern.json".into(),
            "study.json".into(),
            "--out".into(),
            "out.json".into(),
        ])
        .unwrap_err();
        assert!(
            missing_adopt
                .message
                .contains("use --adopt KEY together with --out"),
            "{missing_adopt}"
        );

        let dup = run(&[
            "study".into(),
            "pattern.json".into(),
            "study.json".into(),
            "--adopt".into(),
            "a".into(),
            "--adopt".into(),
            "b".into(),
            "--out".into(),
            "out.json".into(),
        ])
        .unwrap_err();
        assert!(dup.message.contains("duplicate --adopt"), "{dup}");

        let unknown = run(&[
            "study".into(),
            "pattern.json".into(),
            "study.json".into(),
            "--bogus".into(),
        ])
        .unwrap_err();
        assert!(
            unknown.message.contains("unknown option --bogus"),
            "{unknown}"
        );

        let (inputs, adopt, out, nedo_weights) = parse_study_args(&[
            "study",
            "--out",
            "out.json",
            "pattern.json",
            "--adopt",
            "cotton",
            "study.json",
        ])
        .unwrap();
        assert_eq!(inputs, vec!["study", "pattern.json", "study.json"]);
        assert_eq!(adopt, Some("cotton"));
        assert_eq!(out, Some("out.json"));
        assert_eq!(nedo_weights, None);
        assert!(parse_study_args(&["study", "pattern.json", "study.json", "--adopt"]).is_err());
        assert!(parse_study_args(&["study", "pattern.json", "study.json", "--out"]).is_err());
        assert!(
            parse_study_args(&["study", "p", "r", "--out", "a.json", "--out", "b.json"]).is_err()
        );
        assert!(parse_study_args(&["scenario-study", "p", "--nedo-weights"]).is_err());
        assert!(
            parse_study_args(&[
                "scenario-study",
                "p",
                "--nedo-weights",
                "a.ftxnedo",
                "--nedo-weights",
                "b.ftxnedo",
            ])
            .is_err()
        );
        // `--` terminates option parsing so input paths starting with `--` are treated positionally.
        let (sep_inputs, sep_adopt, sep_out, sep_nedo) = parse_study_args(&[
            "scenario-study",
            "--adopt",
            "cotton",
            "--out",
            "out.json",
            "--nedo-weights",
            "w.ftxnedo",
            "--",
            "--pattern.json",
            "--study.json",
        ])
        .unwrap();
        assert_eq!(
            sep_inputs,
            vec!["scenario-study", "--pattern.json", "--study.json"]
        );
        assert_eq!(sep_adopt, Some("cotton"));
        assert_eq!(sep_out, Some("out.json"));
        assert_eq!(sep_nedo, Some("w.ftxnedo"));
    }
}
